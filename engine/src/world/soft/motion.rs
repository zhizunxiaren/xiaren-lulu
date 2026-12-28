//! 绳和布怎么动：垂下来、被风吹、碰到东西，以及绳子绷紧时拉住两头。
use rapier3d::prelude::*;

use super::*;
use crate::content::geom::{self, Shape as Geo};

/// 离玩家这么远就不算怎么飘了，看不见
const SIGHT: f32 = 55.0;
/// 一步里反复拉直几遍
const PASSES: usize = 10;
/// 布被拉长一成要多大的力（牛），拉长多少就撕开
const STIFF: f32 = 900.0;
const TEAR: f32 = 0.4;
/// 一个人拽绳子最多使多大的劲（牛）
const ARM: f32 = 1100.0;

/// 挡着绳和布的东西
struct Block {
    pose: Pose,
    he: Vec3,
    round: bool,
    vel: Vec3,
    /// 能被布兜住的刚体
    body: Option<RigidBodyHandle>,
}
impl Block {
    /// 点陷进去了的话，推到哪、朝哪推
    fn push(&self, p: Vec3, was: Vec3, r: f32) -> Option<(Vec3, Vec3)> {
        let q = self.pose.inverse_transform_point(p);
        if self.round {
            let l = q.length();
            let n = if l > 1e-4 { q / l } else { Vec3::Y };
            return (l < self.he.x + r).then(|| (self.pose.transform_point(n * (self.he.x + r)), self.pose.rotation * n));
        }
        let e = self.he + r;
        let d = e - q.abs();
        if d.min_element() <= 0.0 {
            return None;
        }
        // 从哪一面进来的就从哪一面出去，不会一步穿到背面；本来就在里面的从最浅的一面出去
        let from = self.pose.inverse_transform_point(was + self.vel * DT);
        let out = from.abs() - self.he;
        let k = (0..3).max_by(|a, b| out[*a].total_cmp(&out[*b])).unwrap();
        let (a, side) = if out[k] > 0.0 { (k, from[k].signum()) } else {
            let a = (0..3).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap();
            (a, q[a].signum())
        };
        let mut to = q;
        to[a] = side * e[a];
        Some((self.pose.transform_point(to), self.pose.rotation * (Vec3::AXES[a] * side)))
    }
}
/// 关节这一步拉得多用力（牛）
fn strain(j: &ImpulseJoint) -> f32 {
    j.data.limits[..3].iter().map(|l| l.impulse.abs()).fold(0.0, f32::max) / DT * SUBSTEPS as f32
}
impl Sim {
    /// 每步在物理之后走一次
    pub(crate) fn sway(&mut self) {
        if self.softs.is_empty() {
            return;
        }
        let mut own: Vec<usize> = self.softs.iter().filter_map(|s| s.ent).collect();
        own.dedup();
        for e in own {
            self.sag(e);
        }
        let mut k = 0;
        while k < self.softs.len() {
            self.mind_lash(k);
            let mut s = std::mem::take(&mut self.softs[k]);
            self.regrip(&mut s);
            let broke = self.pull(&mut s);
            let ripped = self.drift(&mut s);
            let (id, n) = (s.id, self.softs.len());
            self.softs[k] = s;
            if let Some(at) = broke {
                self.sever(k, at);
                self.event("snap");
            } else if ripped {
                self.torn(k);
                self.event("rip");
            }
            // 断开、撕光之后，表里的位置会变
            if self.softs.len() == n && self.softs[k].id == id {
                k += 1;
            }
        }
    }
    /// 系着的部件没了：旁边有碎块就抓住，没有就松开
    fn regrip(&mut self, s: &mut Soft) {
        if s.pins.iter().all(|p| p.part.is_none_or(|i| self.parts[i].alive)) {
            return;
        }
        let mut pins = std::mem::take(&mut s.pins);
        pins.retain_mut(|p| {
            if p.part.is_none_or(|i| self.parts[i].alive) {
                return true;
            }
            let at = s.pts[p.k];
            let Some(i) = self.grip(at, None) else { return false };
            (p.part, p.at) = (Some(i), self.pose(i).inverse_transform_point(at));
            true
        });
        s.pins = pins;
        (s.whole, s.still) = (false, 0);
        for l in s.links.drain(..).flatten() {
            self.phys.remove_impulse_joint(l.joint);
        }
    }
    /// 绳子上相邻的系点之间拉一个“最长这么远”的关节；太重拉断了，返回断在哪个点
    fn pull(&mut self, s: &mut Soft) -> Option<usize> {
        if s.w > 1 || s.wound() {
            return None;
        }
        self.grasp(s);
        let last = s.pins.len().saturating_sub(1);
        // 相邻的系点之间一段一段拉；中间系着东西的长绳，每处再和两头拉一次，不然一长串会越坠越长
        let mut spans: Vec<(usize, usize)> = (0..last).map(|n| (n, n + 1)).collect();
        spans.extend((2..last).map(|n| (0, n)));
        spans.extend((1..last.saturating_sub(1)).map(|n| (n, last)));
        s.links.resize(spans.len(), None);
        for (n, (x, y)) in spans.into_iter().enumerate() {
            let ends = [&s.pins[x], &s.pins[y]];
            if ends.iter().any(|p| p.hand.is_some()) {
                continue;
            }
            let [a, b] = ends.map(|p| match p.part {
                Some(i) => (self.parts[i].body, self.parts[i].local.transform_point(p.at)),
                None => (self.peg(), p.at),
            });
            if let Some(l) = s.links[n] {
                let force = self.phys.impulse_joints.get(l.joint).map(|j| strain(j));
                match force {
                    Some(f) if (l.a, l.b, l.pa, l.pb) == (a.0, b.0, a.1, b.1) => {
                        let (from, to) = (s.pins[x].k, s.pins[y].k);
                        let weak = (from..=to).max_by(|a, b| s.char[*a].total_cmp(&s.char[*b])).unwrap();
                        if f > self.strength(s, weak) {
                            return Some(if s.char[weak] > 0.0 { weak } else { (from + to) / 2 });
                        }
                        // 晃着晃着会停
                        if f > 1.0 {
                            for h in [a.0, b.0] {
                                if let Some(r) = self.phys.bodies.get_mut(h).filter(|r| r.is_dynamic() && !r.is_sleeping()) {
                                    let (v, w) = (r.linvel() * 0.997, r.angvel() * 0.99);
                                    r.set_linvel(v, false);
                                    r.set_angvel(w, false);
                                }
                            }
                        }
                        continue;
                    }
                    _ => {
                        self.phys.remove_impulse_joint(l.joint);
                        s.links[n] = None;
                    }
                }
            }
            let still = |s: &Sim, h| s.phys.bodies.get(h).is_none_or(|b| !b.is_dynamic());
            if a.0 == b.0 || still(self, a.0) && still(self, b.0) {
                continue;
            }
            let len = s.span(s.pins[x].k, s.pins[y].k);
            let mut j: GenericJoint = RopeJointBuilder::new(len.max(0.02)).local_anchor1(a.1).local_anchor2(b.1).into();
            j.contacts_enabled = true;
            let joint = self.phys.insert_impulse_joint(a.0, b.0, j);
            for h in [a.0, b.0] {
                if let Some(r) = self.phys.bodies.get_mut(h).filter(|r| r.is_dynamic()) {
                    r.wake_up(true);
                }
            }
            s.links[n] = Some(Link { joint, a: a.0, b: b.0, pa: a.1, pb: b.1 });
        }
        None
    }
    /// 手里的绳头：绷紧以后按手劲往回拽，不用关节，再重的东西也不会被猛地一扯
    fn grasp(&mut self, s: &mut Soft) {
        for n in 0..s.pins.len() {
            let Some(hand) = s.pins[n].hand else { continue };
            s.pins[n].at = hand;
            if s.pins.len() < 2 {
                continue;
            }
            let m = if n == 0 { 1 } else { n - 1 };
            let (a, b) = (s.pins[n].k.min(s.pins[m].k), s.pins[n].k.max(s.pins[m].k));
            let (to, len) = (self.pinned(&s.pins[m]), s.span(a, b));
            let d = hand - to;
            let far = d.length() - len;
            if far <= 0.0 {
                continue;
            }
            let dir = d.normalize();
            // 拽不动的时候绳子从手里滑出去
            s.pins[n].at = to + dir * (len + far.min(0.1));
            // 正被人拽着的，再慢也不算停下来了
            if let Some(i) = s.pins[m].part {
                self.tugged(i);
            }
            // 绳子套着圆球会跟着滑，不会被压到球底下：力作用在球心，球就一直滚
            let ball = s.pins[m].part.filter(|i| matches!(self.parts[*i].geo, Geo::Sph) && self.siblings(*i).len() == 1).map(|i| self.pos(i));
            let Some(rb) = s.pins[m].part.and_then(|i| self.phys.bodies.get_mut(self.parts[i].body)).filter(|b| b.is_dynamic()) else { continue };
            let slow = rb.velocity_at_point(to).dot(dir).max(0.0);
            // 像弹簧加一点阻尼：手走远了照样使满劲，停下来不会来回弹
            let stiff = ARM / 0.12;
            let f = (stiff * far - slow * 1.4 * (stiff * rb.mass()).sqrt()).clamp(0.0, ARM);
            // 很轻的东西一步只拉到手边，不会甩过头
            let j = (f * DT).min(rb.mass() * far / DT * 0.4);
            rb.apply_impulse_at_point(dir * j, ball.unwrap_or(to), true);
        }
    }
    /// 系在地上的绳子拉着的那个“地”
    fn peg(&mut self) -> RigidBodyHandle {
        if let Some(h) = self.ground_peg {
            return h;
        }
        let h = self.phys.insert_body(RigidBodyBuilder::fixed());
        self.ground_peg = Some(h);
        h
    }
    /// 点往下落、随风走、被拉住、被挡住。布被撑破时返回 true
    fn drift(&mut self, s: &mut Soft) -> bool {
        let pins: Vec<(usize, Vec3)> = s.pins.iter().map(|p| (p.k, self.pinned(p))).collect();
        let moved = pins.iter().any(|(k, p)| s.pts[*k].distance_squared(*p) > 1e-6);
        s.old.copy_from_slice(&s.pts);
        if s.lo.distance(self.focus) - (s.hi - s.lo).length() > SIGHT {
            // 看不见时只跟着系的地方平移
            if moved {
                let by = pins.iter().map(|(k, p)| *p - s.pts[*k]).sum::<Vec3>() / pins.len() as f32;
                s.pts.iter_mut().for_each(|p| *p += by);
                pins.iter().for_each(|(k, p)| s.pts[*k] = *p);
                s.old.copy_from_slice(&s.pts);
                s.bound();
            }
            s.vel.fill(Vec3::ZERO);
            return false;
        }
        // 整块布绷在一个会动的架子上：点先跟着架子挪、跟着转，再算它自己怎么飘，架子动得再快也扯不坏
        let ride = if moved { self.frame(s, &pins) } else { None };
        if let Some(by) = ride {
            s.pts.iter_mut().for_each(|p| *p = by.transform_point(*p));
            s.old.copy_from_slice(&s.pts);
        }
        let back = ride.map(|by| by.inverse());
        let wind = self.field.wind;
        if moved || s.w > 1 && s.calm.distance(wind) > 0.6 {
            s.still = 0;
        }
        let blocks = if s.still < 60 || (self.ticks + s.id as u64) % 6 == 0 { self.blocks(s) } else { vec![] };
        if blocks.iter().any(|b| b.1) {
            s.still = 0;
        }
        if s.still >= 60 {
            return false;
        }
        let density = self.lib().get(s.mat).density;
        let soaked = 1.0 + s.wet.iter().sum::<f32>() / s.wet.len() as f32;
        let gust = |p: Vec3, t: f32| 1.0 + 0.35 * (t * 2.7 + p.x * 1.3 + p.z * 0.9).sin() + 0.2 * (t * 6.1 - p.x * 2.1 + p.y * 1.7).sin();
        let mut push = vec![Vec3::ZERO; s.pts.len()];
        if s.w > 1 && !self.sheltered(s) {
            // 风吹在布面上，迎风的一面受力
            let (t, air) = (self.time as f32, vec3(wind.x, 0.0, wind.y) * 1.6);
            for c in (0..s.gone.len()).filter(|c| !s.gone[*c]) {
                let q = s.corners(c);
                let n = (s.pts[q[3]] - s.pts[q[0]]).cross(s.pts[q[2]] - s.pts[q[1]]).normalize_or_zero();
                let along = back.map_or(Vec3::ZERO, |b| (s.pts[q[0]] - b.transform_point(s.pts[q[0]])) / DT);
                let v = air * gust(s.pts[q[0]], t) - s.vel[q[0]] - along;
                // 正面顶着风的力大；顺着布面刮过去的也带着它走，旗子才飘得起来
                let (over, kg) = (v.dot(n), density * s.r * 2.0 * soaked);
                let f = (n * (over * over.abs() * 0.6) + (v - n * over) * v.length() * 0.35) / kg;
                let f = f.clamp_length_max(25.0);
                q.iter().for_each(|k| push[*k] += f * 0.25);
            }
        }
        let damp = if s.w > 1 { 0.985 } else { 0.99 };
        for k in 0..s.pts.len() {
            s.vel[k] = (s.vel[k] * damp + (push[k] - Vec3::Y * 9.81) * DT).clamp_length_max(20.0);
            s.pts[k] += s.vel[k] * DT;
        }
        let r = s.r.max(0.012);
        for _ in 0..PASSES {
            for (k, p) in &pins {
                s.pts[*k] = *p;
            }
            for (a, b, l) in &s.edges {
                let (a, b) = (*a as usize, *b as usize);
                let d = s.pts[b] - s.pts[a];
                let n = d.length();
                // 只能拉，不能顶：软的东西一挤就弯
                if n > *l {
                    let m = d * (0.5 * (n - l) / n);
                    s.pts[a] += m;
                    s.pts[b] -= m;
                } else if s.w > 1 && n < l * 0.6 && n > 1e-5 {
                    let m = d * (0.1 * (n - l * 0.6) / n);
                    s.pts[a] += m;
                    s.pts[b] -= m;
                }
            }
            for (b, _) in &blocks {
                for (p, was) in s.pts.iter_mut().zip(&s.old) {
                    if let Some((to, _)) = b.push(*p, *was, r) {
                        *p = to;
                    }
                }
            }
        }
        for (k, p) in &pins {
            s.pts[*k] = *p;
        }
        for p in &mut s.pts {
            if self.field.cell(p.x, p.z).is_some() {
                p.y = p.y.max(self.field.ground(p.x, p.z) + r);
            }
        }
        let mut most = 0.0f32;
        for k in 0..s.pts.len() {
            let v = (s.pts[k] - s.old[k]) / DT;
            most = most.max(v.length_squared());
            s.vel[k] = v;
        }
        // 贴着地或东西的点被摩擦拖住，免得一直滑
        for k in 0..s.pts.len() {
            let p = s.pts[k];
            if blocks.iter().any(|b| b.0.push(p, p, r + 0.004).is_some()) || self.field.cell(p.x, p.z).is_some() && p.y < self.field.ground(p.x, p.z) + r + 0.004 {
                s.vel[k] *= 0.6;
            }
        }
        (s.still, s.calm) = if most < 0.0012 { (s.still + 1, wind) } else { (0, wind) };
        s.bound();
        if s.w == 1 {
            return false;
        }
        self.cradle(s, &blocks, r);
        // 撑得太长的地方裂开
        let long = |s: &Soft, a: usize, b: usize, l: f32| s.pts[a].distance(s.pts[b]) > l * (1.0 + TEAR * (1.0 - 0.8 * s.char[a].max(s.char[b])));
        let mut rip = false;
        for c in 0..s.gone.len() {
            if s.gone[c] {
                continue;
            }
            let [a, b, d, e] = s.corners(c);
            if long(s, a, b, s.du) || long(s, d, e, s.du) || long(s, a, d, s.dv) || long(s, b, e, s.dv) {
                s.gone[c] = true;
                rip = true;
            }
        }
        rip
    }
    /// 布系在同一件刚体上时，这件刚体从上一步到现在挪了多少、转了多少。pins 是各系点现在该在哪
    fn frame(&self, s: &Soft, pins: &[(usize, Vec3)]) -> Option<Pose> {
        if s.w == 1 || pins.len() < 3 {
            return None;
        }
        let h = self.parts[s.pins[0].part?].body;
        if s.pins.iter().any(|p| p.part.is_none_or(|i| self.parts[i].body != h)) {
            return None;
        }
        // 挑三个不在一条线上的系点，比较它们上一步和现在的位置
        let was = |n: usize| s.pts[pins[n].0];
        let far = |f: &dyn Fn(usize) -> f32| (0..pins.len()).max_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap_or(0);
        let b = far(&|n| was(n).distance_squared(was(0)));
        let c = far(&|n| (was(n) - was(0)).cross(was(b) - was(0)).length_squared());
        let axes = |o: Vec3, x: Vec3, y: Vec3| {
            let (x, z) = ((x - o).try_normalize()?, (x - o).cross(y - o).try_normalize()?);
            Some(Pose::from_parts(o, Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))))
        };
        Some(axes(pins[0].1, pins[b].1, pins[c].1)? * axes(was(0), was(b), was(c))?.inverse())
    }
    /// 布兜着的东西：布绷长了多少，就往回弹多少
    fn cradle(&mut self, s: &Soft, blocks: &[(Block, bool)], r: f32) {
        for (b, _) in blocks {
            let Some(h) = b.body else { continue };
            let touch: Vec<(usize, Vec3)> = (0..s.pts.len()).filter_map(|k| b.push(s.pts[k], s.old[k], r + 0.01).map(|q| (k, q.1))).collect();
            if touch.is_empty() {
                continue;
            }
            let on = |k: u32| touch.iter().any(|t| t.0 == k as usize);
            let mut f = Vec3::ZERO;
            for (a, c, l) in &s.edges {
                let (x, y) = (on(*a), on(*c));
                if x == y {
                    continue;
                }
                let d = (s.pts[*c as usize] - s.pts[*a as usize]) * if x { 1.0 } else { -1.0 };
                let n = d.length();
                if n > *l {
                    f += d / n * ((n - l) / l * 10.0 * STIFF);
                }
            }
            let Some(rb) = self.phys.bodies.get_mut(h) else { continue };
            // 一步里最多把它拦停再轻轻弹回去，不会越弹越高
            let m = rb.mass();
            let j = (f * DT).clamp_length_max(m * (rb.linvel().length() * 0.6 + 0.35));
            rb.apply_impulse(j, true);
            let (v, w) = (rb.linvel() * 0.985, rb.angvel() * 0.97);
            rb.set_linvel(v, true);
            rb.set_angvel(w, true);
        }
    }
    /// 整块布都在屋里，风吹不到
    fn sheltered(&self, s: &Soft) -> bool {
        let p = s.pts[s.pts.len() / 2] + Vec3::Y * 0.1;
        self.ray(p, Vec3::Y, 8.0).is_some_and(|h| h.0.is_some_and(|i| !s.pins.iter().any(|q| q.part == Some(i))))
    }
    /// 近旁挡得住它的东西，和它们有没有在动
    fn blocks(&self, s: &Soft) -> Vec<(Block, bool)> {
        let e = Vec3::splat(0.15);
        let (lo, hi) = (s.lo - e, s.hi + e);
        let bb = rapier3d::parry::bounding_volume::Aabb::new(lo, hi);
        let mut v: Vec<(u128, Block, bool)> = vec![];
        let mut seen: Vec<RigidBodyHandle> = vec![];
        for (_, c) in self.phys.intersect_aabb_conservative(bb, QueryFilter::default()) {
            let u = c.user_data;
            if u == u128::MAX || u == NOT_PART {
                continue;
            }
            if u >= AGENT {
                // 举在手里的布，人就在它底下撑着，不拿身子去顶
                if s.pins.iter().any(|q| q.part.is_some_and(|q| Some(self.parts[q].body) == self.held)) {
                    continue;
                }
                // 人和动物：盒子近似
                let a = c.compute_aabb();
                let half = (a.maxs - a.mins) / 2.0;
                let pose = Pose::from_translation((a.mins + a.maxs) / 2.0);
                v.push((u, Block { pose, he: half, round: false, vel: Vec3::ZERO, body: None }, true));
                continue;
            }
            let i = u as usize;
            let p = &self.parts[i];
            if !p.alive || self.lib().get(p.mat).soft || s.pins.iter().any(|q| q.part.is_some_and(|q| q == i || self.parts[q].body == p.body)) {
                continue;
            }
            let mut he = geom::half_extents(&p.geo, p.size * p.scale);
            let mut pose = self.pose(i);
            let rb = self.phys.bodies.get(p.body);
            let vel = rb.map_or(Vec3::ZERO, |b| b.linvel());
            // 木箱是几块薄板拼的，布会从板缝里漏过去，能动的东西整个当成一个盒子
            let kin = self.siblings(i);
            if kin.len() > 1 && rb.is_some_and(|b| b.is_dynamic()) {
                if seen.contains(&p.body) {
                    continue;
                }
                seen.push(p.body);
                let edge = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                let (a, b) = kin.iter().map(|j| {
                    let q = &self.parts[*j];
                    aabb(q.local.translation, q.local.rotation, geom::half_extents(&q.geo, q.size * q.scale))
                }).fold(edge, |x, y| (x.0.min(y.0), x.1.max(y.1)));
                he = (b - a) / 2.0;
                pose = *rb.unwrap().position() * Pose::from_translation((a + b) / 2.0);
            }
            let free = rb.is_some_and(|b| b.is_dynamic()) && Some(p.body) != self.held;
            let awake = rb.is_some_and(|b| b.is_dynamic() && !b.is_sleeping());
            let u = kin.iter().min().map_or(u, |j| *j as u128);
            v.push((u, Block { pose, he, round: kin.len() == 1 && matches!(p.geo, Geo::Sph), vel, body: free.then_some(p.body) }, awake));
        }
        // 玩家自己：在 focus 站着
        let me = self.focus;
        if me.cmpgt(lo - 0.9).all() && me.cmplt(hi + 0.9).all() {
            v.push((u128::MAX, Block { pose: Pose::from_translation(me), he: vec3(0.26, 0.85, 0.26), round: false, vel: Vec3::ZERO, body: None }, true));
        }
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| (x.1, x.2)).collect()
    }
}
