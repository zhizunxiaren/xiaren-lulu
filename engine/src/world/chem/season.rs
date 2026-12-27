//! 放久了自己慢慢变的：糖水成酒，奶酸了结块，沾了土的生鲜烂掉。哪些会变、多快，从成分推，见 content/laws.rs。
use super::flow::SLOW;
use super::*;

/// 隔多少步看一回
const EVERY: u64 = 120;
/// 还剩几成没变时，才看得出它变了
const SEEN: f32 = 0.9;

impl Sim {
    /// 轮到的部件、锅里的东西、地上的液体各变一点
    pub(super) fn seasons(&mut self) {
        if self.pg.lib.slow.is_empty() {
            return;
        }
        let secs = EVERY as f32 / 60.0;
        for i in 0..self.parts.len() {
            if self.parts[i].alive && self.ticks % EVERY == i as u64 % EVERY {
                self.season(i, secs);
            }
        }
        if self.ticks % EVERY == 0 {
            self.season_pools(secs);
        }
    }
    /// 部件 i 放了 secs 秒
    pub(super) fn season(&mut self, i: usize, secs: f32) {
        if self.parts[i].mix.is_some() {
            return self.season_pot(i, secs);
        }
        let pg = self.pg.clone();
        let p = &self.parts[i];
        let Some(s) = pg.lib.slow.get(&p.mat).filter(|s| (s.low..s.high).contains(&p.t) && !p.burning) else { return };
        // 架子上、箱子里的放得住，掉在土里的才烂
        let (lo, hi) = self.part_aabb(i);
        let c = (lo + hi) / 2.0;
        let airy = pg.lib.get(s.out[0].0).phase == Phase::Gas && s.out.len() == 1;
        if !airy && lo.y > self.ground(c.x, c.z) + 0.02 {
            return;
        }
        // 泡在酸、碱里的不生霉
        let sharp = |m: MatId| pg.lib.get(m).nature.sour + pg.lib.get(m).nature.alkali > 0.0;
        if self.field.contact(lo, hi).is_some_and(|(_, k)| self.field.kinds.iter().zip(&self.field.liq).any(|(m, l)| l.at(k) > 5e-4 && sharp(*m))) {
            return;
        }
        let kg = self.parts[i].mass * (1.0 - (-s.rate * secs).exp());
        self.parts[i].mass -= kg;
        self.unburnt(i, kg);
        // 烂下来的淌在旁边，不把剩下的垫起来
        let x = hi.x + 0.12;
        let side = vec3(x, self.ground(x, c.z), c.z);
        for (o, w) in &s.out {
            if pg.lib.get(*o).phase == Phase::Gas {
                self.emit(*o, kg * w, c, self.parts[i].t);
            } else {
                self.litter(*o, kg * w, side, self.parts[i].t, None);
            }
        }
        // 看得出来了才算发生过
        if self.parts[i].mass < self.parts[i].mass0 * SEEN {
            self.happened.insert(s.name.clone());
        }
        self.shrunk(i);
    }
    /// 部件 i 在地上的液体里泡了 secs 秒，没人看着：一次算完锈掉、蚀掉多少。热早散了，气早飘走了
    pub(super) fn soak(&mut self, i: usize, secs: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        if !self.parts[i].alive || self.parts[i].mix.is_some() {
            return;
        }
        let (lo, hi) = self.part_aabb(i);
        let Some((lv, cell)) = self.field.contact(lo, hi).filter(|c| lo.y <= c.0 + 0.05) else { return };
        let f = ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.15, 1.0);
        let c = self.pos(i);
        let mut near = self.field.around(vec2(c.x, c.z), 1.2);
        if !near.contains(&cell) {
            near.push(cell);
        }
        for k in 0..self.field.kinds.len() {
            let (own, wet) = (self.parts[i].mat, self.field.kinds[k]);
            let Some(&r) = lib.pair.get(&(own, wet)).filter(|_| self.field.liq[k][cell] > 5e-4) else { continue };
            let rx = &lib.reactions[r];
            if self.parts[i].t.max(self.field.t[cell]) < rx.at {
                continue;
            }
            // 四周的也会流过来，按各处深浅一起变少
            let each = AREA * lib.get(wet).density;
            let have: f32 = near.iter().map(|j| self.field.liq[k][*j]).sum::<f32>() * each;
            let ka = rx.input.iter().find(|x| x.0 == own).map_or(1.0, |x| x.1);
            let x = (rx.rate * self.parts[i].area * f * secs * SPEED).min(self.parts[i].mass / ka).min(have / (1.0 - ka).max(1e-6));
            if x <= 0.0 {
                continue;
            }
            self.parts[i].mass -= x * ka;
            let left = 1.0 - x * (1.0 - ka) / have;
            near.iter().for_each(|j| self.field.liq[k][*j] *= left);
            let t = self.field.t[cell];
            for (o, w) in rx.out.iter().filter(|o| lib.get(o.0).phase != Phase::Gas) {
                if lib.get(*o).phase == Phase::Liquid {
                    near.iter().for_each(|j| self.field.blend(lib, *j, *o, x * w / near.len() as f32, t));
                } else {
                    self.litter(*o, x * w, vec3(c.x, lv + 0.1, c.z), t, Some(i));
                }
            }
            if rx.rate < SLOW {
                self.tarnish(i, rx.out[0].0, x * ka);
            }
            self.field.wake(cell);
            self.happened.insert(rx.name.clone());
            self.shrunk(i);
            if !self.parts[i].alive || self.parts[i].mat != own {
                return;
            }
        }
    }
    fn season_pot(&mut self, i: usize, secs: f32) {
        let pg = self.pg.clone();
        let t = self.parts[i].t;
        // 盖严的放得住
        let Some(x) = self.parts[i].mix.as_mut().filter(|x| x.open) else { return };
        let all = x.mass();
        let (mut done, mut gas) = (vec![], vec![]);
        for k in 0..x.items.len() {
            let (m, kg) = x.items[k];
            let Some(s) = pg.lib.slow.get(&m).filter(|s| pg.lib.get(m).phase == Phase::Liquid && (s.low..s.high).contains(&t)) else { continue };
            let kg = kg * (1.0 - (-s.rate * secs).exp());
            x.items[k].1 -= kg;
            for (o, w) in &s.out {
                if pg.lib.get(*o).phase == Phase::Gas { gas.push((*o, kg * w)) } else { x.add(*o, kg * w) }
            }
            let made = x.items.iter().filter(|q| q.0 == s.out[0].0).map(|q| q.1).sum::<f32>();
            if made > (1.0 - SEEN) * all * s.out[0].1 {
                done.push(s.name.clone());
            }
        }
        if x.mass() != all {
            self.parts[i].mass = x.mass().max(0.001);
        }
        self.happened.extend(done);
        let at = self.pos(i) + Vec3::Y * 0.3;
        gas.into_iter().for_each(|(o, kg)| self.emit(o, kg, at, t));
    }
    /// 地上的一摊摊
    fn season_pools(&mut self, secs: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        for k in 0..self.field.kinds.len() {
            let m = self.field.kinds[k];
            let Some(s) = lib.slow.get(&m).filter(|_| !self.field.liq[k].is_dry()) else { continue };
            let part = 1.0 - (-s.rate * secs).exp();
            let each = lib.get(m).density * AREA;
            for i in 0..N * N {
                let (d, t) = (self.field.liq[k][i], self.field.t[i]);
                if d < 1e-4 || !(s.low..s.high).contains(&t) || self.field.ice[i] > 0.0 {
                    continue;
                }
                self.field.liq[k][i] = d * (1.0 - part);
                let p = self.field.pos(i);
                let at = vec3(p.x, self.field.h[i] + 0.02, p.y);
                for (o, w) in &s.out {
                    if lib.get(*o).phase == Phase::Liquid {
                        self.field.blend(lib, i, *o, d * part * each * w, t);
                    } else {
                        self.emit(*o, d * part * each * w, at, t);
                    }
                }
                self.happened.insert(s.name.clone());
            }
        }
    }
}
