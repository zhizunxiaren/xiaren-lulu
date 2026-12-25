//! 填土把东西整个盖住：它就埋在下面，不会被地面顶上来；挖开露出来，又能动了。
use super::*;

/// 比地面低这么多才算埋住；露出几成高才算挖出来
const DEEP: f32 = 0.02;
const SHOWS: f32 = 0.25;

impl Sim {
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
