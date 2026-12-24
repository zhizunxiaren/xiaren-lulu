//! 走开时，几十秒里就有结果的反应（酸在蚀、铝热在烧、点着了的火药桶、锅里正炼着的铁）当场做完再收起来。
//! 收起来以后只补算烧、化、凉、干，这些反应要靠周围的东西都在，离开前做最准。
use super::*;

/// 一次算多久（秒）
const BITE: f32 = 0.2;
/// 最多往前做多久：粉末、容器
const POWDER: f32 = 20.0;
const VESSEL: f32 = 60.0;

impl Sim {
    /// going：马上要收起来的部件，从小到大
    pub(crate) fn hasten(&mut self, going: Vec<usize>) {
        if going.is_empty() {
            return;
        }
        if !self.smears.is_empty() {
            let (go, stay) = std::mem::take(&mut self.smears).into_iter().partition(|s| going.binary_search(&s.part).is_ok());
            self.smears = go;
            self.settle_smears();
            self.smears = stay;
        }
        self.hasten_powder(&going);
        for i in going {
            if self.parts[i].alive && self.brewing(i) {
                self.hasten_vessel(i);
            }
        }
        let blasts: Vec<Vec3> = self.pending.iter().map(|x| x.0).collect();
        self.explode_pending();
        // 碎片收起来时还在飞，回来时不该像刚炸开一样
        for at in blasts {
            for i in self.near(at - Vec3::splat(12.0), at + Vec3::splat(12.0)) {
                let b = &mut self.phys.bodies[self.parts[i].body];
                b.set_linvel(b.linvel().clamp_length_max(4.0), true);
                b.set_angvel(b.angvel().clamp_length_max(3.0), true);
            }
        }
    }
    fn hasten_powder(&mut self, going: &[usize]) {
        let pg = self.pg.clone();
        let powder = |s: &Sim, i: usize| s.parts[i].mix.is_none() && pg.lib.get(s.parts[i].mat).phase == Phase::Powder;
        let mut pairs = vec![];
        for a in going.iter().copied().filter(|i| self.parts[*i].alive && self.parts[*i].t > 500.0 && powder(self, *i)) {
            let (m, c, e) = (self.parts[a].mat, self.pos(a), Vec3::splat(0.35));
            let near = self.near(c - e, c + e).into_iter().filter(|b| powder(self, *b) && pg.lib.pair.contains_key(&(m, self.parts[*b].mat)));
            for b in near {
                if !pairs.contains(&(b, a)) {
                    pairs.push((a, b));
                }
            }
        }
        for _ in 0..(POWDER / BITE) as usize {
            let mut busy = false;
            for &(a, b) in &pairs {
                if self.parts[a].alive && self.parts[b].alive {
                    self.conduct(a, b, BITE * SPEED);
                    busy |= self.mingle(a, b, BITE * SPEED);
                }
                for i in [a, b] {
                    if self.parts[i].alive {
                        self.thermal(i, BITE * SPEED);
                    }
                }
            }
            if !busy {
                break;
            }
        }
    }
    /// 容器里正在反应，或者装着火药、桶板已经烧着了
    fn brewing(&self, i: usize) -> bool {
        let (p, lib) = (&self.parts[i], self.lib());
        let Some(x) = &p.mix else { return false };
        let lit = p.bonds.iter().any(|b| self.parts[b.0].burning);
        let have = |m: MatId| x.items.iter().any(|q| q.0 == m && q.1 > 1e-2);
        lib.reactions.iter().any(|r| (r.air <= 0.0 || x.open) && (p.t >= r.at || r.blast && lit) && r.input.iter().all(|k| have(k.0)))
    }
    fn hasten_vessel(&mut self, i: usize) {
        for _ in 0..(VESSEL / BITE) as usize {
            for (j, _) in self.parts[i].bonds.clone() {
                if self.parts[j].alive {
                    self.thermal(j, BITE * SPEED);
                }
            }
            if !self.parts[i].alive || self.parts[i].mix.is_none() || !self.brewing(i) {
                break;
            }
            self.vessel(i, BITE, BITE * SPEED);
            if !self.pending.is_empty() {
                break;
            }
        }
    }
}
