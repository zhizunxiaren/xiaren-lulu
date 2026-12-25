//! 没加载的地方的草火。火会蔓延到别的区块，不能等玩家回来再补算，所以一直算着：
//! 只算烧着的格子，和 field.rs 里的草火同一套规律，步子大一些。
use super::*;
use crate::world::terrain::Tile;

/// 一个烧着的区块
pub(super) struct Blaze {
    grass: Vec<f32>,
    fire: Vec<f32>,
    soot: Vec<f32>,
    damp: Vec<f32>,
    /// 有水的格子烧不起来
    pool: Vec<bool>,
    pub(super) lit: Vec<u16>,
    /// 烧过、还没写回地表记录的格子
    fresh: Vec<u16>,
}
/// 收着的地表记录里各项的位置
pub(super) const GRASS: usize = 3;
pub(super) const DAMP: usize = 4;
pub(super) const FIRE: usize = 5;
const SOOT: usize = 6;
const DIR: [(i32, i32); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];

impl Blaze {
    pub(super) fn new(base: &Tile, patch: Option<&Patch>) -> Blaze {
        let zero = || vec![0.0; T * T];
        let pool = base.water.iter().zip(&base.lava).map(|(w, l)| w.max(*l) >= 0.01).collect();
        let mut b = Blaze { grass: base.grass.clone(), fire: zero(), soot: zero(), damp: zero(), pool, lit: vec![], fresh: vec![] };
        for (k, v) in patch.into_iter().flatten() {
            let i = *k as usize;
            (b.grass[i], b.damp[i], b.fire[i], b.soot[i]) = (v[GRASS], v[DAMP], v[FIRE], v[SOOT]);
            b.pool[i] = v[7..].iter().sum::<f32>() >= 0.01;
            if v[FIRE] > 0.0 && !b.pool[i] {
                b.lit.push(*k);
            }
        }
        b
    }
    /// 同一片地上的两份火合成一份：哪份烧得多听哪份的
    pub(super) fn join(&mut self, b: &Blaze) {
        for i in 0..T * T {
            self.grass[i] = self.grass[i].min(b.grass[i]);
            self.soot[i] = self.soot[i].max(b.soot[i]);
            self.fire[i] = if self.grass[i] <= 0.05 { 0.0 } else { self.fire[i].max(b.fire[i]) };
        }
        self.fresh.extend(self.lit.iter().chain(&b.fresh).chain(&b.lit));
        self.lit = (0..(T * T) as u16).filter(|k| self.fire[*k as usize] > 0.0).collect();
    }
    /// 点着了就返回真
    fn ignite(&mut self, k: usize, soak: f32) -> bool {
        let ok = self.grass[k] > 0.12 && self.fire[k] <= 0.0 && self.damp[k].max(soak) < 0.35 && !self.pool[k];
        if ok {
            self.fire[k] = 0.05;
            self.lit.push(k as u16);
        }
        ok
    }
}
/// 挑一个方向，顺风蔓延得快；返回方向、这一步传不传、和草密不密比的运气
fn toss(rng: &mut Rng, dt: f32, wind: Vec2) -> (i32, i32, bool, f32) {
    let (x, z) = DIR[(rng.next() % 8) as usize];
    let k = (1.0 + vec2(x as f32, z as f32).normalize().dot(wind) * 0.28).clamp(0.15, 3.5);
    (x, z, rng.f() < dt * 0.42 * k, rng.f())
}
/// 世界上第几格 → 区块和区块里的格号
pub(super) fn split(x: i32, z: i32) -> (Tid, usize) {
    let m = T as i32;
    ((x.div_euclid(m), z.div_euclid(m)), (z.rem_euclid(m) * m + x.rem_euclid(m)) as usize)
}

impl Sim {
    /// 离开的区块里还有草在烧就接着算
    pub(super) fn kindle(&mut self, t: Tid, p: &Patch) {
        if p.iter().any(|(_, v)| v[FIRE] > 0.0) {
            let b = Blaze::new(&self.stream.terrain.tile(t), Some(p));
            for k in &b.lit {
                self.singe(t, *k as usize, b.grass[*k as usize], self.time);
            }
            if !b.lit.is_empty() {
                self.stream.blazes.insert(t, b);
            }
        }
    }
    /// 地形原样里第 i 格的地表记录
    pub(super) fn unmarked(&self, base: &Tile, i: usize) -> Vec<f32> {
        let [water, lava] = ["water", "lava"].map(|n| self.lib().find(n).and_then(|w| self.field.slot(w)));
        let mut v = vec![base.h[i], calm(base, i), 0.0, 0.0, 0.0, 0.0, 0.0];
        v.extend((0..self.field.liq.len()).map(|l| if Some(l) == water { base.water[i] } else if Some(l) == lava { base.lava[i] } else { 0.0 }));
        v
    }
    /// 把烧过的样子写回地表记录
    pub(super) fn embers(&mut self, t: Tid) {
        let Some(b) = self.stream.blazes.get_mut(&t) else { return };
        let mut fresh = std::mem::take(&mut b.fresh);
        fresh.extend(&b.lit);
        fresh.sort_unstable();
        fresh.dedup();
        let base = self.stream.terrain.tile(t);
        let mut all: BTreeMap<u16, Vec<f32>> = self.stream.patches.remove(&t).map(Arc::unwrap_or_clone).unwrap_or_default().into_iter().collect();
        let b = &self.stream.blazes[&t];
        for k in fresh {
            let i = k as usize;
            let v = all.entry(k).or_insert_with(|| self.unmarked(&base, i));
            (v[GRASS], v[FIRE], v[SOOT]) = (b.grass[i], b.fire[i], b.soot[i]);
        }
        self.stream.patches.insert(t, Arc::new(all.into_iter().collect()));
        self.stream.since.entry(t).or_insert(self.time);
        self.stream.faded.push(t);
        self.stream.mark(t);
    }
    /// 没加载的地方正烧着的草火，每 4 米一堆：位置和旺不旺（0..1）。画面用
    pub fn far_fires(&self) -> Vec<(Vec3, f32)> {
        const Q: usize = 8;
        let mut out = vec![];
        for (t, b) in &self.stream.blazes {
            let mut heap = [(Vec2::ZERO, 0.0f32); (T / Q) * (T / Q)];
            for k in &b.lit {
                let (x, z) = (*k as usize % T, *k as usize / T);
                let h = &mut heap[z / Q * (T / Q) + x / Q];
                h.0 += vec2(x as f32, z as f32) * b.fire[*k as usize];
                h.1 += b.fire[*k as usize];
            }
            for (sum, n) in heap.into_iter().filter(|h| h.1 > 0.1) {
                let q = sum / n * CELL + vec2(t.0 as f32, t.1 as f32) * TILE;
                out.push((vec3(q.x, self.ground(q.x, q.y), q.y), (n / 12.0).min(1.0)));
            }
        }
        out
    }
    /// 远处的草火走一步
    pub(super) fn creep(&mut self, dt: f32, now: f64) {
        let wind = self.field.wind;
        // 烧出自己区块的火：世界上第几格
        let mut out: Vec<(i32, i32, f32)> = vec![];
        for e in 0..N {
            for i in [e, (N - 1) * N + e, e * N, e * N + N - 1] {
                if self.field.fire[i] > 0.5 {
                    let (x, z, go, luck) = toss(&mut self.rng, dt, wind);
                    let at = (self.field.at.0 + (i % N) as i32 + x, self.field.at.1 + (i / N) as i32 + z);
                    if go && !self.field.has(split(at.0, at.1).0) {
                        out.push((at.0, at.1, luck));
                    }
                }
            }
        }
        self.crawl(dt, now, out);
    }
    /// 没加载的地方烧着的草走一步；out 是从别处传过来的
    pub(super) fn crawl(&mut self, dt: f32, now: f64, mut out: Vec<(i32, i32, f32)>) {
        let (soak, wind) = (self.field.soak, self.field.wind);
        for (t, b) in &mut self.stream.blazes {
            for k in std::mem::take(&mut b.lit) {
                let i = k as usize;
                b.fire[i] = (b.fire[i] + dt * 1.5).min(1.0);
                b.grass[i] = (b.grass[i] - dt * 0.16).max(0.0);
                b.soot[i] = (b.soot[i] + dt * 0.4).min(1.0);
                if b.grass[i] <= 0.05 || b.damp[i] > 0.5 || soak > 0.4 && self.rng.f() < dt * 0.5 {
                    b.fire[i] = 0.0;
                    b.fresh.push(k);
                    continue;
                }
                b.lit.push(k);
                if b.fire[i] <= 0.5 {
                    continue;
                }
                let (dx, dz, go, luck) = toss(&mut self.rng, dt, wind);
                let (x, z) = ((i % T) as i32 + dx, (i / T) as i32 + dz);
                if go {
                    out.push((t.0 * T as i32 + x, t.1 * T as i32 + z, luck));
                }
            }
        }
        let edge = self.field.bound / CELL;
        for (x, z, luck) in out {
            let (t, k) = split(x, z);
            if let Some(i) = self.field.cell(x as f32 * CELL, z as f32 * CELL) {
                if luck < self.field.grass[i] * (1.0 - self.field.moist(i)) {
                    self.field.ignite(i);
                }
                continue;
            }
            if x.abs().max(z.abs()) as f32 >= edge {
                continue;
            }
            if !self.stream.blazes.contains_key(&t) {
                let b = Blaze::new(&self.stream.terrain.tile(t), self.stream.patches.get(&t).map(|p| &**p));
                self.stream.blazes.insert(t, b);
                // 火迟早烧到隔壁，先请后台把那里的地形备好
                self.stream.terrain.ask((-1..=1).flat_map(|a| (-1..=1).map(move |b| (t.0 + a, t.1 + b))));
            }
            let b = self.stream.blazes.get_mut(&t).unwrap();
            let grass = b.grass[k];
            if luck < grass * (1.0 - b.damp[k].max(soak)) && b.ignite(k, soak) {
                self.singe(t, k, grass, now);
            }
        }
        // 烧完的写回去；还在烧的隔几秒写一次，远景跟着变黑
        let turn = (self.ticks / 15) as i32;
        let due = |t: &Tid, b: &Blaze| b.lit.is_empty() || (t.0 + t.1 * 3 + turn).rem_euclid(16) == 0;
        for t in self.stream.blazes.iter().filter(|(t, b)| due(t, b)).map(|x| *x.0).collect::<Vec<_>>() {
            let b = &self.stream.blazes[&t];
            let done = b.lit.is_empty();
            if !done || !b.fresh.is_empty() {
                self.embers(t);
            }
            if done {
                self.stream.blazes.remove(&t);
            }
        }
    }
}
