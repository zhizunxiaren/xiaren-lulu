use super::*;

/// 格心相对极的偏移为 p，整格平均 1/(x²+y²+z)²。远处四角相消，用双精度。
pub fn pole_mean(p: Vec2, z: f32) -> f32 {
    let (x, y, h, z) = (p.x as f64, p.y as f64, CELL as f64 * 0.5, z as f64);
    let side = |x: f64, y: f64| {
        let a = (x * x + z).sqrt();
        x / a * (y / a).atan()
    };
    let corner = |x, y| side(x, y) + side(y, x);
    let sum = corner(x + h, y + h) - corner(x + h, y - h) - corner(x - h, y + h) + corner(x - h, y - h);
    (sum / (2.0 * z * AREA as f64)) as f32
}

pub const MIN_LIFT: f32 = 0.001;

fn cross(i: usize) -> impl Iterator<Item = usize> {
    [i, i.wrapping_sub(1), i + 1, i.wrapping_sub(N), i + N].into_iter()
        .filter(move |j| *j < N * N && (i % N).abs_diff(*j % N) <= 1)
}

impl Field {
    pub(crate) fn lifted(&self) -> bool {
        !self.lift.is_empty()
    }
    pub(crate) fn magnetic_near(&self, i: usize, neighbors: bool) -> bool {
        let wet = |j| self.magnetic.iter().any(|(k, _)| self.liq[*k].at(j) > 0.0);
        if neighbors { cross(i).any(wet) } else { wet(i) }
    }
    /// 空格也能吸进四邻的液体，远处有磁流体却不该惊动这里的水。
    pub(crate) fn set_lift(&mut self, mut next: BTreeMap<u32, f32>) {
        let mut old = std::mem::take(&mut self.lift);
        next.retain(|g, head| {
            let i = self.local(*g).unwrap();
            let mut best = 0.0f32;
            for j in cross(i) {
                for (k, m) in &self.magnetic {
                    if self.liq[*k].at(j) > 0.0 && !self.holds(j) {
                        best = best.max(m.magnetic * m.lure(self.t[j]) / m.density);
                    }
                }
            }
            if *head * best < MIN_LIFT {
                return false;
            }
            // 和上次叫醒时比，慢慢挪动也能叫醒
            let was = old.remove(g).unwrap_or(0.0);
            if (*head - was).abs() * best > 0.0001 {
                cross(i).for_each(|j| self.wake(j));
            } else {
                *head = was;
            }
            true
        });
        for g in old.keys() {
            if let Some(i) = self.local(*g) {
                cross(i).for_each(|j| self.wake(j));
            }
        }
        self.lift = next;
    }
    #[inline]
    pub(super) fn drawn(&self, i: usize) -> bool {
        !self.lift.is_empty() && self.magnetic.iter().any(|(k, m)| self.liq[*k].at(i) > 0.0 && m.lure(self.t[i]) > 0.0)
    }
    pub(super) fn pull(&self, i: usize, j: usize) -> f32 {
        let head = |i| self.lift.get(&self.global(i)).copied().unwrap_or(0.0);
        head(j) - head(i)
    }
    fn drops(&self, i: usize, diff: f32, pull: f32) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.liq.iter().enumerate().filter(move |(_, l)| l.at(i) > 0.0).map(move |(k, _)| {
            let m = self.magnetic.iter().find(|x| x.0 == k);
            let gain = m.map_or(0.0, |(_, m)| m.magnetic * m.lure(self.t[i]) / m.density);
            (k, diff + gain * pull)
        })
    }
    pub(super) fn downhill(&self, i: usize, a: f32, limit: f32) -> bool {
        let neighbors = [i - 1, i + 1, i - N, i + N];
        if !self.drawn(i) {
            return neighbors.into_iter().any(|j| !self.holds(j) && self.h[i] + a - self.h[j] - self.depth(j) > limit);
        }
        neighbors.into_iter().any(|j| {
            if self.holds(j) {
                return false;
            }
            let diff = self.h[i] + a - self.h[j] - self.depth(j);
            let pull = self.pull(i, j);
            if pull == 0.0 {
                diff > limit
            } else {
                self.drops(i, diff, pull).any(|(_, d)| d > limit && self.ooze(i, j, d, 1.0, d > diff) > 0.0)
            }
        })
    }
    /// 各按自己的落差流，合起来仍留一层薄膜。先算齐，免得前一种流走改变后一种的黏度。
    pub(super) fn separate(&mut self, lib: &Matter, i: usize, j: usize, a: f32, diff: f32, pull: f32) -> (f32, f32, f32) {
        let mut amounts: Vec<_> = self.drops(i, diff, pull).filter(|(_, d)| *d > 0.002).collect();
        if amounts.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let cb = self.capacity(j, lib);
        let (mut moved, mut heat) = (0.0, 0.0);
        let n = amounts.len() as f32;
        for (k, d) in &mut amounts {
            let mv = (*d * 0.22).min((a - 0.004) * 0.25) / n;
            *d = self.ooze(i, j, *d, mv, *d > diff).min(self.liq[*k][i]);
        }
        for (k, q) in amounts {
            let m = lib.get(self.kinds[k]);
            self.liq[k][i] -= q;
            self.liq[k][j] += q;
            moved += q;
            heat += q * AREA * m.density * m.cp;
        }
        (moved, heat * (0.15 / a).min(1.0), cb)
    }
}
