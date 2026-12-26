//! 绑死：用绳子把两件东西缠成一件，拿在手里不晃。
//!
//! 绑好的两件合成一个刚体，中间有一处连接；缠着的绳子每一点都贴在它们身上。
//! 绳子烧穿、砍断、解开，连接就断；连接被砸断，绳子就松脱掉下来。
//! 是不是“缠着的绳子”从系点就看得出来，所以存档和背包不用另外记。
use rapier3d::parry::query;
use rapier3d::prelude::Ray;

use super::*;
use crate::content::geom;

/// 两样东西隔多远还能拉到一起（米）
const APART: f32 = 0.4;
/// 砸断一处绑扎要多大的能量 J：绳子每一分韧度多少
const HOLD: f32 = 1500.0 / 900.0;
/// 绳子半径，绕几圈
const CORD: f32 = 0.009;
const TURNS: usize = 3;
/// 最多用多长的绳子（米）
const LONG: f32 = 8.0;

impl Soft {
    /// 每一点都贴在部件上的是缠着的绳子
    pub(crate) fn wound(&self) -> bool {
        self.w == 1 && self.pts.len() >= 3 * TURNS && self.pins.len() == self.pts.len() && self.pins.iter().all(|p| p.part.is_some())
    }
    /// 缠着哪些部件
    fn bound_to(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.pins.iter().filter_map(|p| p.part).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}
/// 平面上一些点的凸包，逆时针
fn ring(mut v: Vec<Vec2>) -> Vec<Vec2> {
    v.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |v: &mut dyn Iterator<Item = Vec2>| {
        let mut h: Vec<Vec2> = vec![];
        for p in v {
            while h.len() > 1 && (h[h.len() - 1] - h[h.len() - 2]).perp_dot(p - h[h.len() - 1]) <= 1e-7 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
        h
    };
    let (mut a, b) = (half(&mut v.iter().copied()), half(&mut v.iter().rev().copied()));
    a.extend(b);
    a
}
impl Sim {
    /// 把两件东西绑死成一件（石头绑在木棍上就是锤子）。绳子烧断、砸断就散开。
    /// 隔着一点缝会拉到一起；手里拿着的、重的不动，另一件过来。返回 a。绑不了时说明原因，世界不变
    pub fn lash(&mut self, a: usize, b: usize) -> Result<usize, &'static str> {
        self.lash_with(self.lib().plain_cord().ok_or("没有绳子")?, a, b)
    }
    /// 同上，指明用哪种绳子：越韧的绑得越牢
    pub fn lash_with(&mut self, mat: MatId, a: usize, b: usize) -> Result<usize, &'static str> {
        for i in [a, b] {
            let p = self.parts.get(i).filter(|p| p.alive).ok_or("已经没有了")?;
            let m = self.lib().get(p.mat);
            if p.mix.is_some() || p.col.is_none() || m.soft || m.phase != Phase::Solid {
                return Err("这东西绑不住");
            }
            if p.burning {
                return Err("还在烧，绑不上");
            }
            if self.is_fixed(i) {
                return Err("它是固定住的");
            }
        }
        let (ha, hb) = (self.parts[a].body, self.parts[b].body);
        if ha == hb {
            return Err("已经是一件了");
        }
        let shape = |s: &Sim, i: usize| s.parts[i].col.map(|c| s.phys.colliders[c].shared_shape().clone()).unwrap();
        let (sa, sb) = (shape(self, a), shape(self, b));
        let near = query::contact(&self.pose(a), &*sa, &self.pose(b), &*sb, APART).ok().flatten().ok_or("离得太远，绑不到一起")?;
        // 谁挪过去：没拿在手里的，轻的
        let b_moves = if self.held == Some(ha) { true } else { self.held != Some(hb) && self.body_mass(b) <= self.body_mass(a) };
        let shut = near.normal1 * near.dist.max(0.0);
        let (by_a, by_b) = if b_moves { (Vec3::ZERO, -shut) } else { (shut, Vec3::ZERO) };
        let (pa, pb) = (Pose::from_translation(by_a) * self.pose(a), Pose::from_translation(by_b) * self.pose(b));
        let mid = if b_moves { near.point1 } else { near.point2 };
        let axis = self.lengthwise(a, b, near.normal1);
        let (x, y) = axis.any_orthonormal_pair();
        // 一圈一圈贴着两样东西的外轮廓绕
        let mut pts: Vec<Vec3> = vec![];
        for n in 0..TURNS {
            let c = mid + axis * (n as f32 - (TURNS - 1) as f32 / 2.0) * CORD * 2.2;
            let far = 2.0;
            let hits = (0..48).filter_map(|k| {
                let d = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 48.0);
                let out = x * d.x + y * d.y;
                let ray = Ray::new(c + out * far, -out);
                let hit = [(&pa, &sa), (&pb, &sb)].into_iter().filter_map(|(p, s)| s.cast_ray(p, &ray, far, true)).fold(f32::MAX, f32::min);
                (hit < far).then(|| d * (far - hit + CORD))
            });
            let round = ring(hits.collect());
            if round.len() < 3 {
                continue;
            }
            for k in 0..round.len() {
                let (p, q) = (round[k], round[(k + 1) % round.len()]);
                let m = (p.distance(q) / 0.06).ceil().max(1.0);
                pts.extend((0..m as usize).map(|j| p.lerp(q, j as f32 / m)).map(|p| c + x * p.x + y * p.y));
            }
        }
        // 转角太密的点并掉
        pts.dedup_by(|p, q| p.distance(*q) < 0.012);
        let len: f32 = pts.windows(2).map(|p| p[0].distance(p[1])).sum();
        if pts.len() < 3 * TURNS {
            return Err("这样摆着绑不住");
        }
        if len > LONG {
            return Err("太粗了，绳子绕不过来");
        }
        for (h, by) in [(ha, by_a), (hb, by_b)] {
            let b = &mut self.phys.bodies[h];
            b.set_translation(b.translation() + by, true);
        }
        let held = self.held;
        self.fuse(ha, hb);
        let hold = HOLD * self.lib().get(mat).tough;
        self.parts[a].bonds.push((b, hold));
        self.parts[b].bonds.push((a, hold));
        let gap = len / (pts.len() - 1) as f32;
        let gaps = pts.windows(2).map(|p| p[0].distance(p[1])).collect();
        let mut s = Soft::new(mat, 1, pts, gap, gap, CORD, self.air(mid));
        s.gaps = gaps;
        s.weave();
        let side = |s: &Sim, p: Vec3| if s.surface_dist(a, p) <= s.surface_dist(b, p) { a } else { b };
        let mut on: Vec<usize> = s.pts.iter().map(|p| side(self, *p)).collect();
        // 两边都要沾着
        for i in [a, b] {
            if !on.contains(&i) {
                let k = (0..on.len()).min_by(|p, q| self.surface_dist(i, s.pts[*p]).total_cmp(&self.surface_dist(i, s.pts[*q]))).unwrap();
                on[k] = i;
            }
        }
        s.pins = on.into_iter().enumerate().map(|(k, i)| Pin { k, part: Some(i), at: self.pose(i).inverse_transform_point(s.pts[k]), hand: None }).collect();
        s.whole = false;
        self.add_soft(s);
        if held.is_some_and(|h| h == ha || h == hb) {
            self.hold(Some(ha));
        }
        self.event("lash");
        Ok(a)
    }
    /// 把这两件绑在一起的那根绳子
    pub fn lashed(&self, a: usize, b: usize) -> Option<usize> {
        self.softs.iter().rev().find(|s| s.wound() && [a, b].iter().all(|i| s.bound_to().contains(i))).map(|s| s.id)
    }
    /// 绳子顺着哪根轴绕：两件里更细长的那件的长边
    fn lengthwise(&self, a: usize, b: usize, normal: Vec3) -> Vec3 {
        let long = |i: usize| {
            let p = &self.parts[i];
            let he = geom::half_extents(&p.geo, p.size * p.scale);
            let k = he.max_position();
            (he[k] / (he.x + he.y + he.z - he[k]).max(1e-4), self.pose(i).rotation * Vec3::AXES[k])
        };
        let (p, q) = (long(a), long(b));
        let (r, axis) = if p.0 >= q.0 { p } else { q };
        // 两件都是圆墩墩的：横着绕过接缝
        if r < 0.8 { normal.any_orthonormal_vector() } else { axis }
    }
    /// 缠着的绳子不再管用：两件东西分开，绳子还在原处，接着往下掉
    fn unwind(&mut self, k: usize) {
        let on = self.softs[k].bound_to();
        for (n, i) in on.iter().enumerate() {
            for j in &on[..n] {
                if self.parts[*i].alive && self.parts[*i].bonds.iter().any(|b| b.0 == *j) {
                    self.unbond(*i, *j);
                }
            }
        }
        let s = &mut self.softs[k];
        s.pins.clear();
        (s.whole, s.still) = (false, 0);
        self.event("unlash");
    }
    /// 断、烧、解都先走这里
    pub(super) fn loosen(&mut self, k: usize) {
        if self.softs[k].wound() {
            self.unwind(k);
        }
    }
    /// 每步看一眼缠着的绳子：部件碎了就改贴碎块，两件已经分开就松脱
    pub(super) fn mind_lash(&mut self, k: usize) {
        if !self.softs[k].wound() {
            return;
        }
        let on = self.softs[k].bound_to();
        let live: Vec<usize> = on.iter().copied().filter(|i| self.parts[*i].alive).collect();
        if live.len() < on.len() {
            // 碎块接着那处连接，绳子就贴着那一块
            let next: Vec<usize> = live.iter().flat_map(|i| self.parts[*i].bonds.iter().map(|b| b.0)).filter(|j| self.parts[*j].level > 0 && self.parts[*j].mix.is_none()).collect();
            let mut s = std::mem::take(&mut self.softs[k]);
            for p in s.pins.iter_mut().filter(|p| p.part.is_some_and(|i| !self.parts[i].alive)) {
                let at = s.pts[p.k];
                let to = next.iter().copied().min_by(|a, b| self.surface_dist(*a, at).total_cmp(&self.surface_dist(*b, at)));
                if let Some(i) = to {
                    (p.part, p.at) = (Some(i), self.pose(i).inverse_transform_point(at));
                }
            }
            self.softs[k] = s;
        }
        let on = self.softs[k].bound_to();
        let one = on.iter().all(|i| self.parts[*i].alive && self.parts[*i].body == self.parts[on[0]].body);
        if on.len() < 2 || !one {
            self.unwind(k);
        }
    }
}
