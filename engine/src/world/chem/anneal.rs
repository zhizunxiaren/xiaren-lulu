//! 玻璃怎么凉：里外凉得不一样快就有应力，越厚、凉得越快，应力越大，大到一定就裂。
//! 埋在土里、盖在沙里、关在炉子里的，热散得慢，应力来得及松开，整块留得住。
use super::*;
use rapier3d::prelude::{Ray, QueryFilter};
use crate::content::geom;

/// 比这还热就是软的，没有应力（度）
const SOFT: f32 = 560.0;
/// 里外差到这么多度就裂
const LIMIT: f32 = 100.0;
/// 热在玻璃里传得多快（平方米每秒）。和散热用同一个加快的倍数
const SPREAD: f32 = 5e-6 * SPEED;
/// 盖着的东西散热剩几成
pub(super) const SHELTER: f32 = 0.17;

/// 会因为凉得急而裂的
pub(super) fn glassy(m: &Material) -> bool {
    m.brk == Break::Shatter && !icy(m)
}
/// 一件东西（外接盒 a）顶上的五处，有四处上面不远就压着别的东西才算盖住
pub(super) fn tops(a: (Vec3, Vec3)) -> [Vec3; 5] {
    let (c, r) = ((a.0 + a.1) / 2.0, (a.1 - a.0) * 0.3);
    [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0f32)].map(|(x, z)| vec3(c.x + x * r.x, a.1.y, c.z + z * r.z))
}
/// 锅里的玻璃已经是碎的
pub(super) const BROKEN: f32 = f32::INFINITY;
/// 锅里的玻璃热到这样就又连成一整块
const FUSED: f32 = 980.0;
/// 沙土挨着玻璃，传热剩几成
pub(super) const LOOSE: f32 = 0.02;
pub(super) const COVERED: usize = 4;
pub(super) const OVER: f32 = 0.4;

/// 半边厚 thin 米的玻璃，里外的温差多久松开一大半（秒）：厚一倍，慢三倍
fn slack(thin: f32) -> f32 {
    (thin * thin / SPREAD).max(0.01)
}
impl Sim {
    /// 正在凉的玻璃，里外差多少度；到一百度就裂
    pub fn strained(&self, i: usize) -> f32 {
        self.strain.get(&i).map_or(0.0, |s| s.1)
    }
    /// 部件 i 里外的温差多久松开一大半（秒）
    pub(super) fn ease(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        slack(geom::half_extents(&p.geo, p.size * p.scale).min_element())
    }
    /// 锅里凝住的玻璃是不是碎的
    pub(super) fn broken(&self, i: usize) -> bool {
        self.strain.get(&i).is_some_and(|s| s.1 == BROKEN)
    }
    /// 锅 i 里有 deep 米厚的玻璃，过了 dt 秒。裂了的留在锅里，重新烧化又是一整块
    pub(super) fn anneal_in(&mut self, i: usize, deep: f32, dt: f32) {
        let t = self.parts[i].t;
        let (was, s) = self.strain.get(&i).copied().unwrap_or((t, 0.0));
        let s = if t > FUSED {
            0.0
        } else if s == BROKEN {
            s
        } else if t > SOFT {
            0.0
        } else {
            ((s + was - t) * (-dt / slack(deep / 2.0)).exp()).max(0.0)
        };
        if s > LIMIT && s < BROKEN {
            self.event("crack");
        }
        self.strain.insert(i, (t, if s > LIMIT { BROKEN } else { s }));
    }
    /// 还软着的玻璃
    pub(crate) fn pliant(&self, i: usize) -> bool {
        self.parts[i].t > SOFT && glassy(self.lib().get(self.parts[i].mat))
    }
    /// 整个埋在地面以下
    pub(super) fn buried(&self, i: usize) -> bool {
        let (lo, hi) = self.part_aabb(i);
        let c = (lo + hi) / 2.0;
        self.ground(c.x, c.z) > hi.y + 0.01
    }
    /// 上面盖满了沙土、砖石
    fn covered(&self, i: usize) -> bool {
        let q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER)).exclude_rigid_body(self.parts[i].body);
        let n = tops(self.part_aabb(i)).iter().filter(|p| self.phys.cast_ray(&Ray::new(**p, Vec3::Y), OVER, true, q).is_some()).count();
        n >= COVERED
    }
    /// 盖着、埋着，散热剩几成
    pub(super) fn shelter(&mut self, i: usize) -> f32 {
        if self.buried(i) || self.covered(i) || self.smothered(i) { SHELTER } else { 1.0 }
    }
    /// 过了 dt 秒，看看玻璃有没有凉得太急。was 是上一次的温度和应力
    pub(super) fn anneal(&mut self, i: usize, dt: f32) {
        let t = self.parts[i].t;
        if t > SOFT {
            self.strain.insert(i, (t, 0.0));
            return;
        }
        let Some((was, s)) = self.strain.get(&i).copied() else { return };
        let s = ((s + was - t) * (-dt / self.ease(i)).exp()).max(0.0);
        if s > LIMIT {
            self.strain.remove(&i);
            let at = self.pos(i);
            self.fracture(i, at);
            self.event("crack");
        } else if t < 60.0 && s < 20.0 {
            self.strain.remove(&i);
        } else {
            self.strain.insert(i, (t, s));
        }
    }
    /// 离开的时候在外面敞着凉，会不会裂
    pub(super) fn would_crack(&self, i: usize, air: f32, shelter: f32) -> bool {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        if !glassy(m) || p.mix.is_some() || p.t < SOFT {
            return false;
        }
        let fall = airing(m, 450.0, air) * p.area * p.scale * p.scale * SPEED * shelter / self.capacity(i);
        let ease = self.ease(i);
        fall * ease * (1.0 - (-(300.0 / fall) / ease).exp()) > LIMIT
    }
}
