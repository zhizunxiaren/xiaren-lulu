//! 焖烧：木头着了火又被石板、砖、铁或土坑盖严，气进不来，不起明火，慢慢焖成木炭。
//! 木炭盖着的时候不接着烧，等凉了再掀开；还烫着就掀开，会自己着起来。
use super::*;
use rapier3d::prelude::{Collider, ColliderHandle, QueryFilter, Ray};

/// 焖烧出多少炭（敞开烧只剩 0.15）
pub(super) const YIELD: f32 = 0.32;
/// 焖着的时候热到多少度
pub(super) const DULL: f32 = 520.0;
/// 盖子最远多远，九个方向里几个方向挡住才算盖严
pub(super) const LID: f32 = 1.6;
const SHUT: usize = 8;
/// 每秒几米以上的风正对着口子，就灌得进来
pub(super) const GUST: f32 = 0.6;
/// 隔多少步再看一次
const AGAIN: u64 = 90;

impl Sim {
    /// 会烧的东西挡不住气；湿透的可以
    pub(super) fn airy(&self, i: usize) -> bool {
        let p = &self.parts[i];
        let lib = self.lib();
        lib.get(p.mat).soft || p.wet < 0.05 * p.mass && lib.solo.get(&p.mat).is_some_and(|r| lib.reactions[*r].air > 0.0)
    }
    /// 部件 i 是不是被盖严了
    pub(crate) fn smothered(&mut self, i: usize) -> bool {
        let now = self.ticks;
        if let Some((shut, _)) = self.shut.get(&i).filter(|s| now < s.1 + AGAIN && now >= s.1) {
            return *shut;
        }
        let shut = self.enclosed(i);
        self.shut.insert(i, (shut, now));
        if self.shut.len() > 4000 {
            self.shut.retain(|_, s| now < s.1 + AGAIN);
        }
        shut
    }
    fn enclosed(&self, i: usize) -> bool {
        let at = self.pos(i);
        let solid = |_: ColliderHandle, c: &Collider| {
            let u = c.user_data;
            u == u128::MAX || u < NOT_PART && u as usize != i && !self.airy(u as usize)
        };
        let q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER)).predicate(&solid);
        let blocked = |d: Vec3| self.phys.cast_ray(&Ray::new(at, d.normalize()), LID, true, q).is_some();
        // 头顶敞着的占绝大多数，一条线就知道
        if !blocked(Vec3::Y) {
            return false;
        }
        let round = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0f32)];
        let sides = round.iter().flat_map(|(x, z)| [vec3(*x, 1.0, *z), vec3(*x, 0.05, *z)]);
        if 1 + sides.filter(|d| blocked(*d)).count() < SHUT {
            return false;
        }
        // 留的口子迎着风，风灌进来，绕过锅吹到每一堆炭：炉子要这样砌
        let w = self.field.wind_on(vec2(at.x, at.z));
        if w.length() < GUST {
            return true;
        }
        let up = -vec3(w.x, 0.0, w.y).normalize() + Vec3::Y * 0.05;
        let side = vec3(w.y, 0.0, -w.x).normalize();
        let free = |from: Vec3, d: Vec3, l: f32| self.phys.cast_ray(&Ray::new(from, d.normalize()), l, true, q).is_none();
        let blown = free(at, up, LID) || [side, -side].iter().any(|s| (1..4).any(|k| {
            let k = k as f32 * 0.25;
            free(at, *s, k) && free(at + *s * k, up, LID)
        }));
        !blown
    }
    /// 四面有几面被墙、土坑围住：围住的几面把热照回来，敞着的才散掉
    pub(super) fn hearth(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        if p.t < DULL || p.burning || p.mix.is_none() && self.lib().get(p.mat).brk != Break::Ductile {
            return 1.0;
        }
        let at = self.pos(i);
        let wall = |_: ColliderHandle, c: &Collider| {
            let u = c.user_data;
            u == u128::MAX || u < NOT_PART && self.lib().get(self.parts[u as usize].mat).k < WALL && !self.airy(u as usize)
        };
        let q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER)).predicate(&wall);
        let n = [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z].iter().filter(|d| self.phys.cast_ray(&Ray::new(at, **d), LID, true, q).is_some()).count();
        1.0 - n as f32 * 0.2
    }
    /// 焖着烧一轮。烧完了返回真
    pub(super) fn char_slowly(&mut self, i: usize, r: usize, area: f32, ct: f32) {
        let pg = self.pg.clone();
        let rx = &pg.lib.reactions[r];
        let at = self.pos(i);
        let coal = rx.out.iter().map(|o| o.0).find(|m| pg.lib.get(*m).phase == Phase::Powder && pg.lib.solo.contains_key(m));
        let Some(coal) = coal else {
            // 木炭、干草这些，没有气就灭了
            self.parts[i].burning = false;
            return;
        };
        let x = (rx.rate * area * ct).min(self.parts[i].mass);
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        p.mass -= x;
        p.char = (p.char + x / p.mass0 * 2.5).min(1.0);
        p.t += (DULL - p.t) * (x * rx.heat * 0.35 / c / 400.0).min(0.5);
        let done = p.mass < p.mass0 * 0.12;
        let all = if done { x + p.mass } else { x };
        self.emit(coal, all * YIELD, at, DULL * 0.8);
        self.spread(i, x * rx.heat * 0.3);
        if done {
            self.remove(i);
            self.event("charcoal");
        } else {
            self.resize(i);
        }
    }
}
