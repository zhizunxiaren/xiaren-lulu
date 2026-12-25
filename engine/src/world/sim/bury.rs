//! 填土把东西整个盖住：它就埋在下面，不会被地面顶上来；挖开露出来，又能动了。
use super::*;

/// 比地面低这么多才算埋住；露出几成高才算挖出来
const DEEP: f32 = 0.02;
const SHOWS: f32 = 0.25;
/// 底下掏空多深就悬了
const HOLLOW: f32 = 0.2;

impl Sim {
    /// a 到 b 这一片刚挖过：本来扎在地里的，底下全掏空了就不再算固定。剩下的支点撑不撑得住由重组去算。
    /// 本来就架在半空、钉在崖壁上的不靠地面，不管
    pub(crate) fn undermine(&mut self, a: Vec3, b: Vec3) {
        let terrain = self.stream.terrain.clone();
        let mut loose = vec![];
        for i in (0..self.parts.len()).filter(|i| self.parts[*i].alive && self.parts[*i].anchor) {
            let (lo, hi) = self.part_aabb(i);
            if hi.x < a.x || lo.x > b.x || hi.z < a.z || lo.z > b.z {
                continue;
            }
            let mid = (lo + hi) / 2.0;
            if lo.y > terrain.at(mid.x, mid.z).h + HOLLOW {
                continue;
            }
            let feet = [(mid.x, mid.z), (lo.x, lo.z), (hi.x, lo.z), (lo.x, hi.z), (hi.x, hi.z)];
            if feet.iter().all(|(x, z)| self.ground(*x, *z) < lo.y - HOLLOW) {
                loose.push(i);
            }
        }
        for i in loose {
            self.parts[i].anchor = false;
            self.dirty.insert(self.parts[i].body);
        }
        self.rebuild();
    }
    /// 看看 a 到 b 这一片里，哪些东西该埋住，哪些露出来了
    pub(crate) fn bury(&mut self, a: Vec3, b: Vec3) {
        let mut turn = vec![];
        for (h, body) in &self.bodies {
            if body.fixed || self.held == Some(*h) || body.parts.is_empty() {
                continue;
            }
            let Some(r) = self.phys.bodies.get(*h) else { continue };
            let p = r.translation();
            if p.x < a.x || p.x > b.x || p.z < a.z || p.z > b.z {
                continue;
            }
            // 每一块最高处比脚下的地面高多少，占自己高度几成
            let over = |i: &usize| {
                let (lo, hi) = self.part_aabb(*i);
                (hi.y - self.ground((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0), hi.y - lo.y)
            };
            let on = r.is_enabled();
            if on && body.parts.iter().all(|i| over(i).0 < -DEEP) || !on && body.parts.iter().any(|i| over(i).0 > over(i).1 * SHOWS) {
                turn.push((*h, !on));
            }
        }
        for (h, on) in turn {
            let r = &mut self.phys.bodies[h];
            r.set_enabled(on);
            if on {
                r.wake_up(true);
            }
        }
    }
}
