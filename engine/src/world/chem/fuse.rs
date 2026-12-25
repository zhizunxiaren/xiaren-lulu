//! 离开以后才被引着的火药桶：桶板着火以后把火药烤到炸为止，和守着看时一样一步步算。
use super::*;

/// 一次算多久，最多算多久（秒）
const BITE: f32 = 0.2;
const LONG: f64 = 120.0;

/// 离开期间的一次爆炸：在哪、放多少热（kJ）、什么时候
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bang {
    pub at: Vec3,
    pub e: f32,
    pub when: f64,
}

impl Sim {
    /// 容器里装着一受热就炸的东西
    pub(super) fn touchy(&self, i: usize) -> bool {
        let lib = self.lib();
        self.parts[i].mix.as_ref().is_some_and(|x| lib.reactions.iter().any(|r| r.blast && r.air <= 0.0 && r.input.iter().all(|k| x.items.iter().any(|q| q.0 == k.0 && q.1 > 1e-2))))
    }
    /// walls：烧起来的桶板，和各自着火的时刻。炸了就返回这一炸；没炸的话桶板停在 now 的样子
    pub(super) fn cook(&mut self, keg: usize, mut walls: Vec<(usize, f64)>, now: f64) -> Option<Bang> {
        walls.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut t = walls.first()?.1;
        let end = now.min(t + LONG);
        let mut lit = 0;
        while t < end {
            while lit < walls.len() && walls[lit].1 <= t {
                let i = walls[lit].0;
                let at = self.lib().solo.get(&self.parts[i].mat).map_or(300.0, |r| self.lib().reactions[*r].at);
                let p = &mut self.parts[i];
                (p.burning, p.wet, p.t) = (true, 0.0, p.t.max(at));
                lit += 1;
            }
            for (i, _) in &walls[..lit] {
                if self.parts[*i].alive {
                    self.thermal(*i, BITE * SPEED);
                }
            }
            if !self.parts[keg].alive || self.parts[keg].mix.is_none() {
                break;
            }
            self.vessel(keg, BITE, BITE * SPEED);
            t += BITE as f64;
            if let Some((at, e)) = self.pending.pop() {
                return Some(Bang { at, e, when: t });
            }
            if lit == walls.len() && !walls.iter().any(|w| self.parts[w.0].alive && self.parts[w.0].burning) {
                break;
            }
        }
        None
    }
}
