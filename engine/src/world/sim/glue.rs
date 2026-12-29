//! 粘合：两件散着的东西靠在一起，中间垫上一层胶，从此是一件。
//!
//! 胶就是一个普通部件，材料是内容里写了 `binds = true` 的那种，两边各有一处连接。所以它看得见、烧得化、
//! 砸得开，存档和背包也不用另外记；拆开就是把胶拿掉。
use rapier3d::parry::query;
use rapier3d::parry::shape::SharedShape;

use super::*;

/// 扯开一处要多大的能量（焦），寻常摔一下、碰一下扯不开
const HOLD: f32 = 2600.0;
/// 胶层半厚，从缝里挤出来多宽（米）
const THIN: f32 = 0.012;
const OOZE: f32 = 0.014;
/// 贴上去时歪得不多就摆正：面对面差多少以内，绕着转差多少以内（弧度）
const SQUARE: f32 = 0.62;
const TWIST: f32 = 0.30;
/// 错开得不多就对齐，最多挪多少米
const SLIDE: f32 = 0.30;

/// 两件东西挨得最近的地方
#[derive(Debug, Clone, Copy)]
pub struct Meet {
    /// 手上这件的哪个部件，和另一件的哪个部件
    pub mine: usize,
    pub other: usize,
    /// 在 other 的表面上哪一点，从 mine 指向 other 的方向，隔多远（负的是已经嵌进去）
    pub at: Vec3,
    pub n: Vec3,
    pub gap: f32,
}
impl Sim {
    fn is_glue(&self, i: usize) -> bool {
        self.lib().get(self.parts[i].mat).binds
    }
    /// 这个部件上粘不粘得住
    pub fn sticks(&self, i: usize) -> bool {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        p.alive && p.mix.is_none() && p.col.is_some() && !m.soft && m.phase == Phase::Solid && !self.is_fixed(i) && !self.is_glue(i)
    }
    fn outline(&self, i: usize) -> Option<SharedShape> {
        Some(self.phys.colliders.get(self.parts[i].col?)?.shared_shape().clone())
    }
    /// i 所在的这件东西，离别的散件最近的一处。隔得比 reach 远就没有
    pub fn mate(&self, i: usize, reach: f32) -> Option<Meet> {
        let own = self.siblings(i);
        let boxes: Vec<_> = own.iter().filter(|k| self.sticks(**k)).map(|k| (*k, self.part_aabb(*k))).collect();
        let (lo, hi) = boxes.iter().fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.1.0), a.1.max(b.1.1)));
        if boxes.is_empty() {
            return None;
        }
        let mut best: Option<Meet> = None;
        for j in self.near(lo - reach, hi + reach) {
            if self.parts[j].body == self.parts[i].body || !self.sticks(j) || self.parts[j].mass < 0.2 {
                continue;
            }
            let (a, b) = self.part_aabb(j);
            for (k, (c, d)) in &boxes {
                if (*c - b).max(a - *d).max_element() > best.map_or(reach, |m| m.gap.max(0.0)) {
                    continue;
                }
                if let Some(m) = self.touch_at(*k, &self.pose(*k), j, reach).filter(|m| best.is_none_or(|b| m.gap < b.gap)) {
                    best = Some(m);
                }
            }
        }
        best
    }
    fn touch_at(&self, mine: usize, at: &Pose, other: usize, reach: f32) -> Option<Meet> {
        let (a, b) = (self.outline(mine)?, self.outline(other)?);
        let c = query::contact(at, &*a, &self.pose(other), &*b, reach).ok()??;
        Some(Meet { mine, other, at: c.point2, n: c.normal1, gap: c.dist })
    }
    /// 贴过去：mine 那件整个挪到 m 这一处，面对面摆正，两样中间粘上。返回胶。粘不了时世界不变
    pub fn glue(&mut self, m: &Meet) -> Result<usize, &'static str> {
        let glue = self.lib().paste().ok_or("没有胶")?;
        for i in [m.mine, m.other] {
            if self.parts.get(i).is_none_or(|p| !p.alive) {
                return Err("已经没有了");
            }
            if !self.sticks(i) {
                return Err(if self.is_fixed(i) { "它是固定住的，粘不上去" } else { "这东西粘不住" });
            }
        }
        let (ha, hb) = (self.parts[m.mine].body, self.parts[m.other].body);
        if ha == hb {
            return Err("已经是一件了");
        }
        // 摆正了会撞上别的，就照原来的角度贴
        let was = *self.phys.bodies[ha].position();
        let up = self.upright(m);
        let tries = [(up, true), (up, false), (Quat::IDENTITY, false)];
        let own = self.parts[m.mine].local;
        let placed = tries.iter().filter_map(|(turn, neat)| {
            let mut to = Pose::from_parts(m.at + *turn * (was.translation - m.at), (*turn * was.rotation).normalize());
            // 转过以后最近的地方会变，再贴一两回
            let mut met = None;
            for k in 0..4 {
                if k == 1 && *neat {
                    to.translation += self.line_up(ha, &to, m);
                }
                let t = self.touch_at(m.mine, &(to * own), m.other, 2.0)?;
                to.translation += t.n * (t.gap - THIN);
                met = Some(t);
            }
            let clear = self.clear_at(ha, &to, hb);
            met.map(|t| (to, t, clear))
        });
        let mut all: Vec<_> = placed.collect();
        let k = all.iter().position(|p| p.2).unwrap_or(all.len().saturating_sub(1));
        if all.is_empty() {
            return Err("这样摆着粘不住");
        }
        let (to, met, _) = all.swap_remove(k);
        let mine = to * own;
        let Some((mid, turn, half)) = self.patch(m.mine, &mine, m.other, &met) else { return Err("这样摆着粘不住") };
        self.phys.bodies[ha].set_position(to, true);
        let kg = (half.x * half.z * THIN * 8.0 * self.lib().get(glue).density).clamp(0.02, 2.0);
        let t = (self.parts[m.mine].t + self.parts[m.other].t) / 2.0;
        // 胶总是凉的时候才粘得住，贴着烧红的东西马上就化
        let g = self.spawn_piece(glue, Geo::Box, vec3(half.x, THIN, half.z), Pose::from_parts(mid, turn), kg, Vec3::ZERO, t.clamp(0.0, 60.0));
        for i in [m.mine, m.other] {
            self.parts[g].bonds.push((i, HOLD));
            self.parts[i].bonds.push((g, HOLD));
        }
        self.fuse(ha, self.parts[g].body);
        self.fuse(hb, ha);
        self.event("joined");
        Ok(g)
    }
    /// 贴上去之前该转多少：离另一件最近的那个面正对过去，边也对齐
    fn upright(&self, m: &Meet) -> Quat {
        let flat = |i: usize| matches!(self.parts[i].geo, Geo::Box | Geo::Cyl(_));
        if !flat(m.mine) {
            return Quat::IDENTITY;
        }
        let r = self.pose(m.mine).rotation;
        let axes = |r: Quat| Vec3::AXES.into_iter().flat_map(move |a| [r * a, r * -a]);
        let Some(face) = axes(r).max_by(|a, b| a.dot(m.n).total_cmp(&b.dot(m.n))).filter(|a| a.dot(m.n) > SQUARE.cos()) else { return Quat::IDENTITY };
        let first = Quat::from_rotation_arc(face, m.n);
        if !matches!((&self.parts[m.mine].geo, &self.parts[m.other].geo), (Geo::Box, Geo::Box)) {
            return first;
        }
        // 绕着这条线再转一点，让两边的棱平行
        let side = |r: Quat| axes(r).filter(|a| a.dot(m.n).abs() < 0.3).map(|a| a.reject_from_normalized(m.n).normalize_or_zero()).collect::<Vec<_>>();
        let (a, b) = (side(first * r), side(self.pose(m.other).rotation));
        let turn = a.iter().flat_map(|x| b.iter().map(|y| x.cross(*y).dot(m.n).atan2(x.dot(*y)))).min_by(|x, y| x.abs().total_cmp(&y.abs()));
        turn.filter(|t| t.abs() < TWIST).map_or(first, |t| Quat::from_axis_angle(m.n, t) * first)
    }
    /// 差得不多就对齐：两件的中线对中线，或者边对边。返回顺着面挪多少
    fn line_up(&self, h: RigidBodyHandle, to: &Pose, m: &Meet) -> Vec3 {
        if !matches!(self.parts[m.other].geo, Geo::Box) {
            return Vec3::ZERO;
        }
        let r = self.pose(m.other).rotation;
        let theirs = self.siblings(m.other);
        let mine = &self.bodies[&h].parts;
        let span = |ids: &[usize], d: Vec3, at: &dyn Fn(usize) -> Pose| ids.iter().filter(|i| self.parts[**i].col.is_some() && !self.is_glue(**i)).fold((f32::MAX, f32::MIN), |s, i| {
            let (p, q) = (at(*i), &self.parts[*i]);
            let e = geom::half_extents(&q.geo, self.girth(*i));
            let half = Vec3::AXES.into_iter().zip(e.to_array()).map(|(k, h)| (p.rotation * k).dot(d).abs() * h).sum::<f32>();
            let c = p.translation.dot(d);
            (s.0.min(c - half), s.1.max(c + half))
        });
        Vec3::AXES.into_iter().map(|k| r * k).filter(|d| d.dot(m.n).abs() < 0.3).map(|d| {
            let (a, b) = (span(mine, d, &|i| *to * self.parts[i].local), span(theirs, d, &|i| self.pose(i)));
            let near = SLIDE.min((a.1 - a.0).min(b.1 - b.0) * 0.35);
            let by = [(b.0 + b.1 - a.0 - a.1) / 2.0, b.0 - a.0, b.1 - a.1].into_iter().min_by(|x, y| x.abs().total_cmp(&y.abs())).unwrap();
            if by.abs() < near { d * by } else { Vec3::ZERO }
        }).sum()
    }
    /// 刚体 h 摆到 to，除了 with 会不会嵌进别的东西
    fn clear_at(&self, h: RigidBodyHandle, to: &Pose, with: RigidBodyHandle) -> bool {
        let phys = &self.phys;
        let f = QueryFilter::default().groups(groups(u32::MAX, G_TERRAIN | G_SOLID)).exclude_rigid_body(h);
        self.bodies.get(&h).is_none_or(|b| b.parts.iter().all(|i| {
            let Some(c) = self.parts[*i].col.and_then(|c| phys.colliders.get(c)) else { return true };
            phys.intersect_shape(*to * self.parts[*i].local, c.shape(), f).all(|(_, c)| c.parent() == Some(with))
        }))
    }
    /// 两个面贴上以后，挨着的那一片有多大：中心、朝向（y 是缝的法线）、半边长
    fn patch(&self, mine: usize, at: &Pose, other: usize, m: &Meet) -> Option<(Vec3, Quat, Vec3)> {
        let (a, b) = (self.outline(mine)?, self.outline(other)?);
        let q = self.pose(other);
        // 顺着另一件的边量，方的贴方的正好满
        let x = Vec3::AXES.into_iter().map(|k| (q.rotation * k).reject_from_normalized(m.n)).max_by(|a, b| a.length().total_cmp(&b.length()))?.normalize_or(m.n.any_orthonormal_vector());
        let z = x.cross(m.n);
        let span = |s: &SharedShape, p: &Pose| {
            let e = s.compute_local_aabb();
            let c = p.transform_point(e.center()) - m.at;
            let h = e.half_extents();
            let half = |d: Vec3| Vec3::AXES.into_iter().zip(h.to_array()).map(|(k, h)| (p.rotation * k).dot(d).abs() * h).sum::<f32>();
            [x, z].map(|d| (c.dot(d) - half(d), c.dot(d) + half(d)))
        };
        let (sa, sb) = (span(&a, at), span(&b, &q));
        let lim: [(f32, f32); 2] = std::array::from_fn(|k| (sa[k].0.max(sb[k].0), sa[k].1.min(sb[k].1)));
        const N: usize = 14;
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for k in 0..N * N {
            let f = |k: usize, l: (f32, f32)| l.0 + (l.1 - l.0) * (k as f32 + 0.5) / N as f32;
            let (u, v) = (f(k % N, lim[0]), f(k / N, lim[1]));
            let p = m.at + x * u + z * v;
            let by = |s: &SharedShape, q: &Pose| s.distance_to_point(q, p, true);
            if by(&a, at) < THIN * 2.0 + 0.02 && by(&b, &q) < THIN + 0.02 {
                (lo, hi) = (lo.min(vec2(u, v)), hi.max(vec2(u, v)));
            }
        }
        if lo.x > hi.x {
            // 尖碰尖、圆碰圆，只有一小点
            (lo, hi) = (Vec2::ZERO, Vec2::ZERO);
        } else {
            let step = vec2(lim[0].1 - lim[0].0, lim[1].1 - lim[1].0) / N as f32 / 2.0;
            (lo, hi) = (lo - step, hi + step);
        }
        let half = ((hi - lo) / 2.0 + OOZE).max(Vec2::splat(0.045));
        let c = (lo + hi) / 2.0;
        let mid = m.at + x * c.x + z * c.y - m.n * THIN / 2.0;
        Some((mid, Quat::from_mat3(&Mat3::from_cols(x, m.n, z)), vec3(half.x, 0.0, half.y)))
    }
    /// 不隔着胶，和 i 连成一块的部件，和粘着这一块的胶
    fn clump(&self, i: usize) -> (Vec<usize>, Vec<usize>) {
        let (mut own, mut glue) = (vec![i], vec![]);
        let mut k = 0;
        while k < own.len() {
            for (j, _) in &self.parts[own[k]].bonds {
                let to = if self.is_glue(*j) { &mut glue } else { &mut own };
                if !to.contains(j) {
                    to.push(*j);
                }
            }
            k += 1;
        }
        (own, glue)
    }
    /// i 这一块是不是粘着别的
    pub fn glued(&self, i: usize) -> bool {
        self.parts[i].alive && (self.is_glue(i) || !self.clump(i).1.is_empty())
    }
    /// 把 i 这一块从粘着的东西上拆下来，胶没了。本来没粘着就返回 false
    pub fn unglue(&mut self, i: usize) -> bool {
        if !self.glued(i) {
            return false;
        }
        let glue = if self.is_glue(i) { vec![i] } else { self.clump(i).1 };
        for g in glue {
            self.remove(g);
        }
        self.rebuild();
        self.event("parted");
        true
    }
}
