//! 表面先凉会被里头拉开，先热会被挤紧。越厚、导热越慢，里外越难匀开。
//! 埋在土里、盖在沙里、关在炉子里的，热散得慢，应力来得及松开，整块留得住。
use super::*;
use rapier3d::prelude::{Ray, QueryFilter};
use crate::content::geom;

/// 锅里的玻璃：比这还热就是软的，没有应力（度）
const SOFT: f32 = 560.0;
/// 里外差到这么多度就裂
const LIMIT: f32 = 100.0;
/// 从熔点的几成起，材料软得绷不住
const RELAX: f32 = 0.56;
/// 热在玻璃里传得多快（平方米每秒）。和散热用同一个加快的倍数
const SPREAD: f32 = 5e-6 * SPEED;
/// 盖着的东西散热剩几成
pub(super) const SHELTER: f32 = 0.17;

/// 沙土盖着、锅里凝住时按玻璃算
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

/// 半边厚 thin 米，里外的温差多久松开一大半（秒）
fn slack(thin: f32, spread: f32) -> f32 {
    (thin * thin / spread).max(0.01)
}
/// 脆的东西耐挤不耐拉
fn splits(s: f32, limit: f32) -> bool {
    s > limit || s < -6.0 * limit
}
/// 一块东西平均 t 度、里头比表面热 s 度，正中间多少度：从里到外按抛物线降下来，平均的比正中间低三分之一
fn heart(t: f32, s: f32) -> f32 {
    t + s / 3.0
}
/// 表面再冷也冷不过外头 floor 度，里外最多差这么多
fn bounded(s: f32, t: f32, floor: f32) -> f32 {
    s.min(1.5 * (t - floor).max(0.0))
}
impl Sim {
    /// 里头比表面热多少度
    pub fn strained(&self, i: usize) -> f32 {
        self.strain.get(&i).map_or(0.0, |s| s.1)
    }
    /// 会因温差开裂的部件，返回能承受的度数
    fn cracks(&self, i: usize) -> Option<f32> {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        let limit = self.shock[p.mat.0 as usize];
        (p.mix.is_none() && m.phase == Phase::Solid && matches!(m.brk, Break::Shatter | Break::Crumble) && !icy(m) && limit.is_finite()).then_some(limit)
    }
    /// 部件 i 里外的温差多久松开一大半（秒）
    fn ease(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        let relative = (m.k / (m.cp * m.density)) / (0.4 / (0.84 * 2500.0));
        slack(geom::half_extents(&p.geo, p.size * p.scale).min_element(), SPREAD * relative)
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
            ((s + was - t) * (-dt / slack(deep / 2.0, SPREAD)).exp()).max(0.0)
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
    pub(super) fn split_hot(&mut self, i: usize) {
        self.strain.remove(&i);
        self.fracture_at(i, self.pos(i), true);
        // 四周碎块太多、先欠着的，隔开一轮再说，不然每一步都从头试一遍
        if self.parts[i].alive {
            self.shocked.insert(i, self.ticks);
        }
        self.event("crack");
    }
    /// 凉透以后不再走换热，别留下旧温差和尺寸
    pub(super) fn settled_heat(&mut self, i: usize) {
        if !self.strain.is_empty() {
            self.strain.remove(&i);
        }
        if !self.grown.is_empty() && self.grown.contains_key(&i) {
            self.swell(i);
        }
    }
    /// 每次换热都算表面的变化，里外匀开只在轮到散热时算一次
    pub(super) fn anneal(&mut self, i: usize, was: f32, dt: f32) {
        let Some(limit) = self.cracks(i) else { return };
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        let (t, soft) = (p.t, m.melt * RELAX);
        if t >= soft {
            self.strain.remove(&i);
            return;
        }
        let last = self.strain.get(&i).copied();
        // 浇铸的玻璃从变硬那一刻开始退火。读档时已经凝好的，不从半截重算
        if last.is_none() && dt > 0.0 && was < soft && p.lump.is_some() && glassy(m) {
            return;
        }
        let (was, s) = last.unwrap_or((was, 0.0));
        let change = was.min(soft) - t;
        let relax = if dt > 0.0 { (-dt / self.ease(i)).exp() } else { 1.0 };
        let s = bounded((s + change) * relax, t, AMBIENT.min(self.air(self.pos(i))));
        // 一轮只凉一点也会攒起来。照这个速度连攒到门槛都不够，才略去
        let small = limit * 0.05;
        if splits(s, limit) {
            self.split_hot(i);
        } else if s.abs() < small && ((t - AMBIENT).abs() < small || change.abs() * relax <= small * (1.0 - relax)) {
            self.strain.remove(&i);
        } else {
            self.strain.insert(i, (t, s));
        }
    }
    /// 骤冷、贴上热物时接触面先变温，整块仍按实际换热算。碎块不重复受同一次冲击
    pub(super) fn contact_shock(&mut self, i: usize, skin: f32) {
        if !self.parts[i].alive {
            return;
        }
        let Some(limit) = self.cracks(i) else { return };
        // 浸水和接触导热每四步才看一次，隔开一轮才算新的接触
        if let Some(last) = self.shocked.get_mut(&i) {
            if self.ticks <= *last + 4 {
                *last = self.ticks;
                return;
            }
            self.shocked.remove(&i);
        }
        let p = &self.parts[i];
        let soft = self.lib().get(p.mat).melt * RELAX;
        if skin < soft && splits(heart(p.t.min(soft), self.strained(i)) - skin, limit) {
            self.split_hot(i);
        }
    }
    /// 离开后一步可能跨过几十秒，按这段里匀速变温算。裂过就记住那一刻
    pub(super) fn cooled(&self, i: usize, s: f32, was: f32, t: f32, dt: f32) -> f32 {
        let Some(limit) = self.cracks(i) else { return 0.0 };
        if splits(s, limit) {
            return s;
        }
        let m = self.lib().get(self.parts[i].mat);
        let soft = m.melt * RELAX;
        if t >= soft || glassy(m) && m.melts.is_some() {
            return 0.0;
        }
        let change = was.min(soft) - t;
        let dt = if was > soft { dt * change / (was - t) } else { dt };
        let x = dt / self.ease(i);
        let s = if x == 0.0 { s + change } else { s * (-x).exp() - change * (-x).exp_m1() / x };
        bounded(s, t, AMBIENT.min(self.air(self.pos(i))))
    }
    /// 离开的时候在外面敞着凉，会不会裂
    pub(super) fn would_crack(&self, i: usize, air: f32, shelter: f32, s: f32) -> bool {
        let Some(limit) = self.cracks(i) else { return false };
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        if !glassy(m) || m.melts.is_none() {
            return splits(s, limit);
        }
        // 玻璃从刚变硬到可以挖开，仍按四百五十度时的散热估这三百度
        if p.t < m.melt * RELAX {
            return false;
        }
        let fall = airing(m, 450.0, air) * p.area * p.scale * p.scale * SPEED * shelter / self.capacity(i);
        let ease = self.ease(i);
        fall > 0.0 && fall * ease * (1.0 - (-(300.0 / fall) / ease).exp()) > limit
    }
}
