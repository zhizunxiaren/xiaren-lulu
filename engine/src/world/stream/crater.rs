//! 玩家不在的时候发生的爆炸：把炸得到的东西先摆出来，一起挨这一下，再收回去；没加载的地面也留下坑。
use super::*;
use crate::world::sim::forces::blast_reach;

/// 早就炸过了，碎片不该还像刚炸开一样飞（米每秒、弧度每秒）
const SPENT: (f32, f32) = (4.0, 3.0);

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
            self.scar(b.at, b.e);
            let hit = self.close(b.at - Vec3::splat(r), b.at + Vec3::splat(r));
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
    /// 没加载的地面：坑、焦土直接写进地表记录，和 explode 里对加载着的地面做的一样
    fn scar(&mut self, at: Vec3, e: f32) {
        let r = blast_reach(e);
        let depth = r - (at.y - self.ground(at.x, at.z)).max(0.0) * 1.5;
        let (a, b) = (tile_of(at.x - r, at.z - r), tile_of(at.x + r, at.z + r));
        for t in (a.1..=b.1).flat_map(|z| (a.0..=b.0).map(move |x| (x, z))) {
            if self.field.has(t) {
                continue;
            }
            let base = self.stream.terrain.tile(t);
            let mut all: BTreeMap<u16, Vec<f32>> = self.stream.patches.remove(&t).map(Arc::unwrap_or_clone).unwrap_or_default().into_iter().collect();
            for k in 0..T * T {
                let q = vec2((t.0 * T as i32 + (k % T) as i32) as f32, (t.1 * T as i32 + (k / T) as i32) as f32) * CELL;
                let flat = q.distance(vec2(at.x, at.z));
                if flat > r {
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
            }
            if !all.is_empty() {
                self.stream.patches.insert(t, Arc::new(all.into_iter().collect()));
                self.stream.since.entry(t).or_insert(self.time);
                self.stream.faded.push(t);
                self.stream.mark(t);
            }
        }
    }
}
