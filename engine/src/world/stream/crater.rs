//! 玩家不在的时候发生的爆炸：把炸得到的东西先摆出来，一起挨这一下，再收回去；没加载的地面也留下坑。
use super::blaze::{split, Blaze, DAMP, FIRE, GRASS};
use super::*;
use std::collections::BTreeSet;
use crate::world::sim::forces::blast_reach;

/// 早就炸过了，碎片不该还像刚炸开一样飞（米每秒、弧度每秒）
const SPENT: (f32, f32) = (4.0, 3.0);
/// 草火最多往回补算多久（秒）
const LONGEST: f64 = 300.0;
const G: f32 = 9.81;
/// 炸飞的碎片：方向散开多少（弧度），落地时走了抛物线的几成，最后几成是在地上滚。照守着看时落的地方定
const SPRAY: f32 = 2.4;
const TUMBLE: (f32, f32) = (0.05, 0.45);
const SKID: f32 = 0.2;

impl Sim {
    /// 把离开期间的爆炸一个个算完；炸着了别的火药桶就接着炸
    pub(super) fn detonate(&mut self, flames: &[scorch::Flame]) {
        // 一批桶互相引着也有个头
        for _ in 0..64 {
            let Some(b) = self.stream.bangs.pop() else { return };
            let r = blast_reach(b.e);
            self.gather(b.at, r, flames);
            let (fx, log) = (self.fx.len(), self.log.len());
            self.explode_late(b.at, b.e);
            let hit = self.close(b.at - Vec3::splat(r), b.at + Vec3::splat(r));
            let sparks = self.sparks(&hit);
            self.scar(b.at, b.e, b.when, &sparks);
            for i in &hit {
                if let Some(q) = self.phys.bodies.get_mut(self.parts[*i].body) {
                    q.set_linvel(q.linvel().clamp_length_max(SPENT.0), true);
                    q.set_angvel(q.angvel().clamp_length_max(SPENT.1), true);
                }
            }
            // 炸着的、炸烫的，从那一刻接着烧、接着凉
            let hot = hit.into_iter().filter(|i| self.parts[*i].burning || self.parts[*i].t > 100.0).map(|i| (i, b.when)).collect();
            self.lapse(hot, flames);
            self.fx.truncate(fx);
            self.log.truncate(log);
        }
    }
    /// 摆出这一圈里还没放出来的东西
    fn gather(&mut self, at: Vec3, r: f32, flames: &[scorch::Flame]) {
        let (a, b) = (tile_of(at.x - r, at.z - r), tile_of(at.x + r, at.z + r));
        let tiles: Vec<Tid> = (a.1..=b.1).flat_map(|z| (a.0..=b.0).map(move |x| (x, z))).collect();
        let terrain = self.stream.terrain.clone();
        for t in &tiles {
            for k in self.stream.plan.get(t).cloned().unwrap_or_default() {
                let id = self.stream.placed[k].0;
                if !self.stream.gone.contains(&id) && !self.stream.src.contains_key(&id) {
                    self.raise(k);
                }
            }
            if !self.stream.green.contains(t) {
                for (k, p) in terrain.plants(*t).iter().enumerate() {
                    let id = plant_id(*t, k);
                    if p.at.distance(at) < r && !self.stream.src.contains_key(&id) && !self.stream.gone.contains(&id) && !self.stream.crowded(*t, p) {
                        let burnt = self.scorched(p.at);
                        self.plant(id, p, burnt);
                    }
                }
            }
        }
        if tiles.iter().any(|t| self.stream.asleep.contains_key(t)) {
            self.thaw_out(&tiles, vec![], flames);
        }
    }
    /// 炸飞的、着着火的碎片会落在哪几格。远处的碎片不真的飞出去，它们点着的草要补上
    fn sparks(&mut self, hit: &[usize]) -> BTreeSet<(i32, i32)> {
        let mut out = BTreeSet::new();
        for i in hit.iter().copied().filter(|i| self.parts[*i].burning) {
            let (p, (lo, hi)) = (self.pos(i), self.part_aabb(i));
            let Some(v) = self.phys.bodies.get(self.parts[i].body).map(|b| b.linvel()) else { continue };
            let up = (p.y - self.ground(p.x, p.z)).max(0.0);
            let t = (v.y + (v.y * v.y + 2.0 * G * up).max(0.0).sqrt()) / G;
            // 互相撞、着地翻滚，方向散开，也到不了抛物线那么远
            let (turn, keep) = ((self.rng.f() - 0.5) * SPRAY, TUMBLE.0 + (TUMBLE.1 - TUMBLE.0) * self.rng.f());
            let far = Vec2::from_angle(turn).rotate(vec2(v.x, v.z)) * t * keep;
            // 着地以后滚过的那一截草也点着
            let n = (far.length() * SKID / CELL).ceil().max(1.0);
            for k in 0..=n as i32 {
                let far = far * (1.0 - SKID * k as f32 / n);
                for q in [p, lo, hi] {
                    let q = vec2(q.x, q.z) + far;
                    out.insert(((q.x / CELL).round() as i32, (q.y / CELL).round() as i32));
                }
            }
        }
        for c in &out {
            if let Some(i) = self.field.cell(c.0 as f32 * CELL, c.1 as f32 * CELL) {
                self.field.ignite(i);
            }
        }
        out
    }
    /// 没加载的地面：坑、焦土、点着的草直接写进地表记录，和 explode 里对加载着的地面做的一样
    fn scar(&mut self, at: Vec3, e: f32, when: f64, sparks: &BTreeSet<(i32, i32)>) {
        let r = blast_reach(e);
        let depth = r - (at.y - self.ground(at.x, at.z)).max(0.0) * 1.5;
        let (a, b) = (tile_of(at.x - r, at.z - r), tile_of(at.x + r, at.z + r));
        let mut tiles: BTreeSet<Tid> = (a.1..=b.1).flat_map(|z| (a.0..=b.0).map(move |x| (x, z))).collect();
        tiles.extend(sparks.iter().map(|c| split(c.0, c.1).0));
        let mut new = vec![];
        for t in tiles {
            if self.field.has(t) {
                continue;
            }
            // 这里正有草火在烧，先把烧到的样子写下来，免得两边各记各的
            self.embers(t);
            self.stream.blazes.remove(&t);
            let base = self.stream.terrain.tile(t);
            let soak = self.field.soak;
            let mut lit = vec![];
            let mut all: BTreeMap<u16, Vec<f32>> = self.stream.patches.remove(&t).map(Arc::unwrap_or_clone).unwrap_or_default().into_iter().collect();
            for k in 0..T * T {
                let c = (t.0 * T as i32 + (k % T) as i32, t.1 * T as i32 + (k / T) as i32);
                let (q, spark) = (vec2(c.0 as f32, c.1 as f32) * CELL, sparks.contains(&c));
                let flat = q.distance(vec2(at.x, at.z));
                if flat > r && !spark {
                    continue;
                }
                let v = all.entry(k as u16).or_insert_with(|| self.unmarked(&base, k));
                let pit = 1.0 - (flat / (depth * 0.55)).powi(2);
                if depth > 0.8 && pit > 0.0 {
                    v[0] = (v[0] - depth * 0.16 * pit).max(base.h[k] - 4.0);
                    v[3] *= 1.0 - pit;
                }
                let d = vec3(q.x, v[0], q.y).distance(at) / r;
                if d < 0.7 {
                    v[6] = v[6].max(1.0 - d);
                    v[3] *= d;
                    v[2] = 0.0;
                }
                // 和守着看时一样，十格里点着一格；着火的碎片落在哪，哪里也着
                let dry = v[GRASS] > 0.12 && v[FIRE] <= 0.0 && v[DAMP].max(soak) < 0.35 && v[7..].iter().sum::<f32>() < 0.01;
                if (d < 0.9 && self.rng.f() < 0.10 || spark) && dry {
                    v[FIRE] = 0.05;
                    lit.push((k, v[GRASS]));
                }
            }
            if !all.is_empty() {
                let p: Arc<Patch> = Arc::new(all.into_iter().collect());
                self.stream.patches.insert(t, p.clone());
                // 新点着的才记一笔，烧了一阵的早就记过
                for (k, grass) in lit {
                    self.singe(t, k, grass, when);
                    new.push(t);
                }
                let b = Blaze::new(&base, Some(&p));
                if !b.lit.is_empty() {
                    self.stream.blazes.insert(t, b);
                }
                self.stream.since.entry(t).or_insert(self.time);
                self.stream.faded.push(t);
                self.stream.mark(t);
            }
        }
        if new.is_empty() {
            return;
        }
        // 草从炸的那一刻起就在烧，补算到现在；别处的草火一直算着，不跟着快进
        let rest: Vec<Tid> = self.stream.blazes.keys().copied().filter(|t| !new.contains(t)).collect();
        let rest: Vec<_> = rest.into_iter().filter_map(|t| Some((t, self.stream.blazes.remove(&t)?))).collect();
        let secs = (self.time - when).clamp(0.0, LONGEST);
        for k in 0..(secs * 4.0) as usize {
            self.crawl(0.25, when + k as f64 * 0.25, vec![]);
        }
        for (t, b) in rest {
            // 补算时烧到了那边：那边的火也已经写在地表记录里，合到一起
            if self.stream.blazes.contains_key(&t) {
                self.embers(t);
            }
            self.stream.blazes.entry(t).and_modify(|n| n.join(&b)).or_insert(b);
        }
    }
}
