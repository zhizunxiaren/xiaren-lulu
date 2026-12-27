//! 电流发热。电池的两极接通才有大电流，灯和电机只用一点；一段导体有多少电阻，看材料、长短和粗细。
//! 粗铜条不温不火，铁条慢慢烫起来，细铁丝几下烧红、熔断。湿木头电阻大，边烫边干，干透就不通了。
use super::*;
use rapier3d::parry::query::{closest_points, ClosestPoints::WithinMargin};

/// 电池的电压（伏）和自己的电阻（欧）：再怎么短路，也只出得了两万四千安，导体上最多一百四十四千瓦
const VOLTS: f64 = 24.0;
const INNER: f64 = 0.001;
/// 灯、电机的电阻（欧）
const LOAD: f64 = 0.1;
/// 湿木头、湿布吸满水时的电阻率（微欧米）
const SOGGY: f32 = 80.0;
/// 金属每热一度，电阻大几成
const HOTTER: f32 = 0.004;
/// 一次最多算多少件，从离电池近的算起
const MOST: usize = 160;
/// 烧断的两头各缩回去多少米
pub(crate) const GAPE: f32 = 0.04;

/// 两件挨着的导体，和挨着的地方
pub(super) struct Joint {
    pub a: usize,
    pub b: usize,
    pub at: Vec3,
}
impl Sim {
    /// 两件离多远，最近的地方在哪
    pub(super) fn meet(&self, i: usize, j: usize) -> (f32, Vec3) {
        let c = |i: usize| self.parts[i].col.and_then(|c| self.phys.colliders.get(c));
        if let (Some(a), Some(b)) = (c(i), c(j)) {
            return match closest_points(&self.pose(i), a.shape(), &self.pose(j), b.shape(), 0.1) {
                Ok(WithinMargin(p, q)) => (p.distance(q), (p + q) / 2.0),
                Ok(rapier3d::parry::query::ClosestPoints::Intersecting) => {
                    let (a, b) = (self.part_aabb(i), self.part_aabb(j));
                    (0.0, (a.0.max(b.0) + a.1.min(b.1)) / 2.0)
                }
                _ => (9.0, Vec3::ZERO),
            };
        }
        (self.gap(i, j), (self.pos(i) + self.pos(j)) / 2.0)
    }
    /// 从 i 的中间到 at 这一段的电阻（欧）
    fn ohms(&self, i: usize, at: Vec3) -> f64 {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        if p.mix.is_some() {
            return 1e-6;
        }
        let long = 2.0 * crate::content::geom::half_extents(&p.geo, p.size * p.scale).max_element();
        let thick = p.mass / m.density / long.max(1e-3);
        let rho = if m.conducts {
            m.ohm * (1.0 + HOTTER * (p.t - AMBIENT).max(0.0))
        } else {
            // 吸了几成满；自己里头就是汁水的，算吸满
            if m.juicy() { SOGGY } else { SOGGY * m.absorb * p.mass / p.wet.max(1e-3) }
        };
        if p.turns > 0.0 {
            return self.coil_ohms(i, rho);
        }
        let far = at.distance(self.pos(i)).clamp(long * 0.05, long * 0.5);
        (rho * 1e-6 * far / thick.max(1e-7)) as f64
    }
    /// 电池的哪一极：两头都有铜板、铜柱的，一头正一头负；只有一块的算正极
    fn pole(&self, i: usize) -> Option<bool> {
        let p = &self.parts[i];
        let side = |k: usize| self.parts[k].local.translation.x;
        let v = self.ents[p.ent].parts.iter().copied().filter(|k| self.parts[*k].alive && self.parts[*k].battery && self.parts[*k].body == p.body);
        let (lo, hi) = v.fold((f32::MAX, f32::MIN), |a, k| (a.0.min(side(k)), a.1.max(side(k))));
        p.battery.then(|| hi - lo < 0.1 || side(i) > (lo + hi) / 2.0)
    }
    /// 电池带着的这些导体过了 dt 秒
    pub(super) fn joule(&mut self, live: &[usize], joints: &[Joint], dt: f32) {
        self.magnets.disconnect();
        let live = &live[..live.len().min(MOST)];
        let poles: Vec<Option<bool>> = live.iter().map(|i| self.pole(*i)).collect();
        let load: Vec<bool> = live.iter().map(|i| self.parts[*i].lamp || self.has_motor(*i)).collect();
        // 有来有回才有电流
        if !poles.contains(&Some(false)) && !load.contains(&true) || !poles.contains(&Some(true)) {
            return;
        }
        // 每件一个点，每个电池的正负极再各一个点
        let mut hubs: Vec<(usize, bool)> = vec![];
        let mut wires: Vec<(usize, usize, f64)> = vec![];
        for (k, i) in live.iter().enumerate() {
            let Some(plus) = poles[k] else { continue };
            let h = (self.parts[*i].ent, plus);
            let n = hubs.iter().position(|x| *x == h).unwrap_or_else(|| {
                hubs.push(h);
                hubs.len() - 1
            });
            wires.push((k, live.len() + n, 1e5));
        }
        let mut legs = vec![];
        for j in joints {
            let (Some(a), Some(b)) = (live.iter().position(|i| *i == j.a), live.iter().position(|i| *i == j.b)) else { continue };
            let (ra, rb) = (self.ohms(j.a, j.at), self.ohms(j.b, j.at));
            wires.push((a, b, 1.0 / (ra + rb)));
            legs.push((wires.len() - 1, ra, rb, j.at));
        }
        // 每一点流进的和流出的一样多，解出各点的电压
        let n = live.len() + hubs.len();
        let mut m = vec![vec![0.0f64; n + 1]; n];
        for (a, b, g) in &wires {
            m[*a][*a] += g;
            m[*b][*b] += g;
            m[*a][*b] -= g;
            m[*b][*a] -= g;
        }
        for (k, row) in m.iter_mut().enumerate() {
            row[k] += 1e-6;
            if k < live.len() {
                row[k] += if load[k] { 1.0 / LOAD } else { 0.0 };
            } else {
                row[k] += 2.0 / INNER;
                row[n] = if hubs[k - live.len()].1 { VOLTS * 2.0 / INNER } else { 0.0 };
            }
        }
        for k in 0..n {
            let (top, rest) = m.split_at_mut(k + 1);
            let top = &top[k];
            for row in rest.iter_mut().filter(|r| r[k] != 0.0) {
                let f = row[k] / top[k];
                (k..=n).for_each(|c| row[c] -= f * top[c]);
            }
        }
        let mut v = vec![0.0f64; n];
        for k in (0..n).rev() {
            v[k] = (m[k][n] - (k + 1..n).map(|c| m[k][c] * v[c]).sum::<f64>()) / m[k][k];
        }
        let mut heat = vec![0.0f64; live.len()];
        for (w, ra, rb, at) in legs {
            let (a, b, g) = wires[w];
            let amps = (v[a] - v[b]) * g;
            self.current(live[a], at, amps as f32);
            self.current(live[b], at, -amps as f32);
            heat[a] += amps * amps * ra;
            heat[b] += amps * amps * rb;
        }
        for (k, i) in live.iter().copied().enumerate() {
            let kj = heat[k] as f32 / 1000.0 * dt * SPEED;
            if kj < 1e-3 || !self.parts[i].alive {
                continue;
            }
            let hot = self.parts[i].t + kj / self.capacity(i);
            let m = self.lib().get(self.parts[i].mat);
            if m.conducts && hot >= m.melt * 0.98 && self.parts[i].mix.is_none() {
                // 中间最先烧软，断开，两头缩回去，电就停了
                self.parts[i].t = m.melt * 0.95;
                self.event("fused");
                let at = self.pos(i);
                self.fx.push(Fx::Spark { a: at, b: at + Vec3::Y * 0.2 });
                self.burst(i, at, 0);
            } else {
                if hot - self.parts[i].t > 0.5 {
                    self.wires.insert(i);
                }
                self.heat_part(i, kj);
            }
        }
    }
}
