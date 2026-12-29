//! 绳和布怎么动：垂下来、被风吹、碰到东西，以及绳子绷紧时拉住两头。
use rapier3d::prelude::*;

use super::*;
use crate::world::sim::aero::{ahead, sail, slim, suction, Push};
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

/// 只系住一条边的布抖起来，风带着它走的系数；四面绷着的光擦过去，小得多
const FLUTTER: f32 = 0.12;
const SKIN: f32 = 0.02;
/// 画面上的旗子比真的厚得多，照真的系数在微风里抬不起来，算样子时用大一些的；传给架子的力还是用真的
const SHOW: f32 = 2.5;
/// 两头的距离到了绳长的几成就算绷着
const TAUT: f32 = 0.985;
/// 吊着人的绳子每一步记进多少新的拉力：约十分之一秒里抹平
const GIVE: f32 = 0.15;
/// 一步最多把布推开网眼的几成，再多网就散了。形状绷直以后和风多大无关，多出来的力照样传给系点
const NUDGE: f32 = 0.05;

/// 挡着绳和布的东西
struct Block {
    pose: Pose,
    he: Vec3,
    round: bool,
    vel: Vec3,
    /// 能被布兜住的刚体
    body: Option<RigidBodyHandle>,
}
/// 绳和布的点每几个一包，先拿包去比，整包挨不着的就不逐点算了
const PACK: usize = 8;
/// 一包点占的地方
fn span_of(pts: &[Vec3]) -> (Vec3, Vec3) {
    pts.iter().fold((Vec3::MAX, Vec3::MIN), |a, p| (a.0.min(*p), a.1.max(*p)))
}
impl Block {
    /// 外接的正盒子：点在它外面，push 一定是 None。r 是点有多粗
    fn hull(&self, r: f32) -> (Vec3, Vec3) {
        let m = Mat3::from_quat(self.pose.rotation);
        let e = self.he + r;
        let e = m.x_axis.abs() * e.x + m.y_axis.abs() * e.y + m.z_axis.abs() * e.z + 1e-3;
        (self.pose.translation - e, self.pose.translation + e)
    }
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
impl Soft {
    /// 布多重（公斤），吸了水更重；烧掉撕掉的不算
    pub(crate) fn weight(&self, lib: &crate::content::matter::Matter) -> f32 {
        let left = self.gone.iter().filter(|g| !**g).count() as f32;
        left * self.du * self.dv * self.sheer(lib)
    }
    /// 每平方米多重（公斤），连吸的水
    fn sheer(&self, lib: &crate::content::matter::Matter) -> f32 {
        let m = lib.get(self.mat);
        m.density * self.r * 2.0 * (1.0 + m.absorb.max(0.05) * self.wet.iter().sum::<f32>() / self.wet.len() as f32)
    }
    /// 系得多松：只系一条边是 1，两头都绷住是 0
    fn loose(&self) -> f32 {
        let at = |p: &Pin| ((p.k % self.w) as f32, (p.k / self.w) as f32);
        let edge = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        let (a, b) = self.pins.iter().map(at).fold(edge, |s, p| ((s.0.0.min(p.0), s.0.1.min(p.1)), (s.1.0.max(p.0), s.1.1.max(p.1))));
        1.0 - ((b.0 - a.0) / (self.w - 1) as f32).min((b.1 - a.1) / (self.rows() - 1) as f32).clamp(0.0, 1.0)
    }
    /// 风吹在每一格上：点在 pts，近旁的相对风由 air 给出。flutter 是松开的边抖起来的系数。返回哪一格、受多大力
    fn catch(&self, pts: &[Vec3], flutter: f32, whole: Option<f32>, air: &dyn Fn(usize, Vec3) -> Vec3) -> Vec<(usize, Push)> {
        let n = pts.len();
        let mid = (pts[0] + pts[self.w - 1] + pts[n - self.w] + pts[n - 1]) / 4.0;
        let (u, v) = ((pts[self.w - 1] - pts[0]).normalize_or_zero(), (pts[n - self.w] - pts[0]).normalize_or_zero());
        let (a, b) = ((self.w - 1) as f32 * self.du * 0.5, (self.rows() - 1) as f32 * self.dv * 0.5);
        let skin = SKIN + (flutter - SKIN) * self.loose();
        let taut = 1.0 - self.loose();
        (0..self.gone.len()).filter(|c| !self.gone[*c]).map(|c| {
            let q = self.corners(c);
            let at = q.iter().map(|k| pts[*k]).sum::<Vec3>() / 4.0;
            let wide = (pts[q[3]] - pts[q[0]]).cross(pts[q[2]] - pts[q[1]]);
            let (norm, wind) = (wide.normalize_or_zero(), air(c, at));
            let sin = (wind.dot(norm).abs() / wind.length().max(1e-4)).min(1.0);
            let (x, y) = (wind.dot(u), wind.dot(v));
            // 皱起来的地方，迎风的面没有摊平时大
            let area = (wide.length() * 0.5).min(self.du * self.dv);
            // 整块布的压力中心靠前：迎风的格子分得多，背风的分得少，合起来不变
            let l = x.hypot(y).max(1e-4);
            let half = ((x / l * a).powi(2) + (y / l * b).powi(2)).sqrt();
            let lead = 1.0 - 6.0 * ahead(sin) * ((at - mid).dot((u * x + v * y) / l) / half.max(1e-3)).clamp(-1.0, 1.0);
            let k = whole.unwrap_or_else(|| slim(a, b, x, y));
            let f = sail(wind, norm, area, k, skin) + suction(wind, norm, area, k) * taut;
            (c, Push { at, f: f + norm * (f.dot(norm) * (lead.max(0.0) - 1.0)), area, sin })
        }).collect()
    }
}
impl Sim {
    /// 几块布边挨边绷在同一副架子上，就是一整面：返回整面的展弦比（横着风有多宽，平方除以面积）。只有一块时没有
    fn joined(&self, s: &Soft, h: RigidBodyHandle, air: Vec3, to: &Pose) -> Option<f32> {
        let one = |c: &Soft| c.pts[c.w - 1] - c.pts[0];
        let norm = |c: &Soft| one(c).cross(c.pts[c.pts.len() - c.w] - c.pts[0]).normalize_or_zero();
        let near = |c: &Soft| (c.lo - s.hi).max(s.lo - c.hi).max_element() < 0.1;
        let all: Vec<&Soft> = self.softs.iter().filter(|c| c.w > 1 && norm(c).dot(norm(s)).abs() > 0.94 && near(c) && self.canvas_share(c, h) == Some(1.0)).collect();
        if all.len() < 2 {
            return None;
        }
        let across = air.cross(to.rotation * norm(s)).try_normalize()?;
        let (lo, hi) = all.iter().flat_map(|c| &c.pts).map(|p| (to.rotation * *p).dot(across)).fold((f32::MAX, f32::MIN), |a, x| (a.0.min(x), a.1.max(x)));
        let area: f32 = all.iter().map(|c| c.gone.iter().filter(|g| !**g).count() as f32 * c.du * c.dv).sum();
        Some((hi - lo) * (hi - lo) / area.max(0.01))
    }
    /// 刚体 h 被哪边的绳子绷着：合起来朝哪个方向，那头多重（公斤，拴在不动的东西上是无穷大）。没有绷紧的绳子返回 None
    pub(crate) fn tether(&self, h: RigidBodyHandle) -> Option<(Vec3, f32)> {
        let (mut to, mut kg) = (Vec3::ZERO, 0.0f32);
        for l in self.softs.iter().filter(|s| s.w == 1).flat_map(|s| s.links.iter().flatten()) {
            let (mine, other, at) = if l.a == h { (l.pa, l.b, l.pb) } else if l.b == h { (l.pb, l.a, l.pa) } else { continue };
            let (Some(a), Some(b), Some(j)) = (self.phys.bodies.get(h), self.phys.bodies.get(other), self.phys.impulse_joints.get(l.joint)) else { continue };
            let d = b.position().transform_point(at) - a.position().transform_point(mine);
            if d.length() > j.data.limits[0].max * 0.995 {
                to += d.normalize_or_zero();
                kg = kg.max(if b.is_dynamic() { b.mass() } else { f32::MAX });
            }
        }
        Some((to.try_normalize()?, kg))
    }
    /// 这块布的系点有几成在刚体 h 上；没系着它返回 None
    pub(crate) fn canvas_share(&self, s: &Soft, h: RigidBodyHandle) -> Option<f32> {
        let n = s.pins.iter().filter(|p| p.part.is_some_and(|i| self.parts[i].body == h)).count();
        (n > 0).then(|| n as f32 / s.pins.len() as f32)
    }
    /// 系在刚体 h 上的布被风吹着，传给 h 的力。h 当它在 pose，各处的速度由 vel 给出
    pub(crate) fn canvas(&self, s: &Soft, h: RigidBodyHandle, pose: Pose, wind: Vec3, vel: &dyn Fn(Vec3) -> Vec3) -> Vec<Push> {
        let Some(share) = self.canvas_share(s, h) else { return vec![] };
        if share == 1.0 {
            // 整块布都在它身上：每一格的力直接算在它身上，和绷在上面一样
            let Some(b) = self.phys.bodies.get(h) else { return vec![] };
            let to = pose * b.position().inverse();
            let pts: Vec<Vec3> = s.pts.iter().map(|p| to.transform_point(*p)).collect();
            let whole = self.joined(s, h, wind - vel(to.transform_point((s.lo + s.hi) * 0.5)), &to);
            return s.catch(&pts, FLUTTER, whole, &|_, p| wind - vel(p)).into_iter().map(|x| x.1).collect();
        }
        // 分别系在几件东西上：合力和转矩按系点的位置分给它们
        let all = s.catch(&s.pts, FLUTTER, None, &|c, _| wind - s.vel[s.corners(c)[0]]);
        let (at, n) = (s.pins.iter().map(|p| s.pts[p.k]).collect::<Vec<_>>(), s.pins.len() as f32);
        let mid = at.iter().sum::<Vec3>() / n;
        let (f, m) = all.iter().fold((Vec3::ZERO, Vec3::ZERO), |a, x| (a.0 + x.1.f, a.1 + (x.1.at - mid).cross(x.1.f)));
        let round = at.iter().fold(Mat3::ZERO, |j, p| {
            let r = *p - mid;
            j + Mat3::from_diagonal(Vec3::splat(r.length_squared())) - Mat3::from_cols(r * r.x, r * r.y, r * r.z)
        });
        // 系点排成一条线时绕着线转不动它，留一点余量，免得除以零
        let turn = (round + Mat3::from_diagonal(Vec3::splat(round.x_axis.x.max(round.y_axis.y).max(round.z_axis.z) * 1e-3 + 1e-4))).inverse() * m;
        let (area, sin) = all.iter().fold((0.0, 0.0), |a, x| (a.0 + x.1.area, a.1 + x.1.sin * x.1.area));
        let mine = s.pins.iter().zip(&at).filter(|p| p.0.part.is_some_and(|i| self.parts[i].body == h));
        mine.map(|(_, p)| Push { at: *p, f: f / n + turn.cross(*p - mid), area: area / n, sin: sin / area.max(1e-6) }).collect()
    }
    /// 布整个绷在一件能动的东西上：先跟着它挪、跟着它转，剩下的才是自己飘
    fn follow_frame(&self, s: &mut Soft) {
        let own = s.pins.first().and_then(|p| p.part).map(|i| self.parts[i].body);
        let Some(h) = own.filter(|h| s.w > 1 && self.canvas_share(s, *h) == Some(1.0)) else {
            s.frame = None;
            return;
        };
        let Some(now) = self.phys.bodies.get(h).filter(|b| b.is_dynamic()).map(|b| *b.position()) else { return };
        if let Some((_, was)) = s.frame.filter(|f| f.0 == h && f.1 != now) {
            let by = now * was.inverse();
            s.pts.iter_mut().for_each(|p| *p = by.transform_point(*p));
            s.vel.iter_mut().for_each(|v| *v = by.rotation * *v);
            s.bound();
        }
        s.frame = Some((h, now));
    }
    /// 每步在物理之后走一次
    pub(crate) fn sway(&mut self) {
        if self.softs.is_empty() {
            return;
        }
        // 半秒没再说吊着，就是不吊了
        if self.hanger.is_some_and(|h| self.ticks > h.1 + 30) {
            self.let_down();
        }
        let mut own: Vec<usize> = self.softs.iter().filter_map(|s| s.ent).collect();
        own.dedup();
        for e in own {
            self.sag(e);
        }
        let shares = self.shares();
        let mut k = 0;
        while k < self.softs.len() {
            self.mind_lash(k);
            let mut s = std::mem::take(&mut self.softs[k]);
            self.regrip(&mut s);
            let broke = self.pull(&mut s, &shares);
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
    /// 吊着人的几根绳子各拉他多大劲（牛）。关节自己报的数在几根绳子互相较劲时差得很远，
    /// 所以倒过来算：人这一步的动量变了多少是准的，再按各根绷紧的绳子的方向分下去，只有拉、没有推
    fn shares(&self) -> Vec<(usize, f32)> {
        let Some((_, total)) = self.hung() else { return vec![] };
        let at = self.phys.bodies[self.hanger.unwrap().0].translation();
        let mut all: Vec<(usize, f32, Vec3)> = self.softs.iter().filter(|s| s.w == 1).filter_map(|s| {
            let k = s.pins.iter().position(|p| p.part.is_none() && p.hand.is_some())?;
            let next = s.pins.get(if k == 0 { 1 } else { k - 1 })?;
            let (d, len) = (self.pinned(next) - at, s.span(s.pins[k].k.min(next.k), s.pins[k].k.max(next.k)));
            (d.length() > len * TAUT).then(|| (s.id, 0.0, d.normalize_or_zero()))
        }).collect();
        for _ in 0..60 {
            for n in 0..all.len() {
                let rest = total - all.iter().enumerate().filter(|a| a.0 != n).map(|a| a.1.2 * a.1.1).sum::<Vec3>();
                all[n].1 = rest.dot(all[n].2).max(0.0);
            }
        }
        all.into_iter().map(|a| (a.0, a.1)).collect()
    }
    /// 绳子上相邻的系点之间拉一个“最长这么远”的关节；太重拉断了，返回断在哪个点
    fn pull(&mut self, s: &mut Soft, shares: &[(usize, f32)]) -> Option<usize> {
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
            let hanger = self.hanger.map(|h| h.0);
            if hanger.is_none() && ends.iter().any(|p| p.hand.is_some()) {
                if let Some(l) = s.links[n].take() {
                    self.phys.remove_impulse_joint(l.joint);
                }
                continue;
            }
            let [a, b] = ends.map(|p| match p.part {
                None if p.hand.is_some() => (hanger.unwrap(), Vec3::ZERO),
                Some(i) => (self.parts[i].body, self.parts[i].local.transform_point(p.at)),
                None => (self.peg(), p.at),
            });
            if let Some(l) = s.links[n] {
                // 放过线、收过线的，关节跟着改长短
                let len = s.span(s.pins[x].k, s.pins[y].k).max(0.02);
                if self.phys.impulse_joints.get(l.joint).is_some_and(|j| (j.data.limits[0].max - len).abs() > 1e-4) {
                    if let Some(j) = self.phys.impulse_joints.get_mut(l.joint, true) {
                        j.data.limits.iter_mut().take(3).for_each(|k| k.max = len);
                    }
                }
                let force = self.phys.impulse_joints.get(l.joint).map(|j| strain(j));
                match force {
                    Some(f) if (l.a, l.b, l.pa, l.pb) == (a.0, b.0, a.1, b.1) => {
                        let mine = hanger.is_some_and(|m| m == a.0 || m == b.0);
                        let f = if !mine { f } else if y == x + 1 { shares.iter().find(|h| h.0 == s.id).map_or(0.0, |h| h.1) } else { 0.0 };
                        // 吊着人的绳子：绳子会伸一点，胳膊会让一点，一下子的猛扯摊到一小会儿里
                        let felt = if mine { l.felt + (f - l.felt) * GIVE } else { f };
                        s.links[n] = Some(Link { felt, ..l });
                        let (from, to) = (s.pins[x].k, s.pins[y].k);
                        let weak = (from..=to).max_by(|a, b| s.char[*a].total_cmp(&s.char[*b])).unwrap();
                        if felt > self.strength(s, weak) {
                            return Some(if s.char[weak] > 0.0 { weak } else { (from + to) / 2 });
                        }
                        if let Some(m) = hanger.filter(|m| *m == a.0 || *m == b.0) {
                            let (mine, other) = if m == a.0 { (a, b) } else { (b, a) };
                            let at = |x: (RigidBodyHandle, Vec3)| self.phys.bodies.get(x.0).map_or(x.1, |b| b.position().transform_point(x.1));
                            s.tug += (at(other) - at(mine)).normalize_or_zero() * f;
                        }
                        // 晃着晃着会停
                        if f > 1.0 {
                            for h in [a.0, b.0] {
                                if let Some(r) = self.phys.bodies.get_mut(h).filter(|r| r.is_dynamic() && !r.is_sleeping()) {
                                    // 吊着人飞的一路往前走，不能白白拖慢
                                    let flying = hanger.is_some_and(|m| m == a.0 || m == b.0);
                                    let (v, w) = (r.linvel() * if flying { 1.0 } else { 0.997 }, r.angvel() * 0.99);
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
            s.links[n] = Some(Link { joint, a: a.0, b: b.0, pa: a.1, pb: b.1, felt: 0.0 });
        }
        None
    }
    /// 手里的绳头：绷紧以后按手劲往回拽，不用关节，再重的东西也不会被猛地一扯
    fn grasp(&mut self, s: &mut Soft) {
        s.tug = Vec3::ZERO;
        for n in 0..s.pins.len() {
            let Some(hand) = s.pins[n].hand else { continue };
            s.pins[n].at = hand;
            if let Some(b) = self.hanger.and_then(|h| self.phys.bodies.get(h.0)) {
                s.pins[n].at = b.translation();
                continue;
            }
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
            s.tug -= dir * (j / DT);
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
        self.follow_frame(s);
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
        let mid = (s.lo + s.hi) * 0.5;
        let wind = self.field.wind_on(vec2(mid.x, mid.z));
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
        let mut push = vec![Vec3::ZERO; s.pts.len()];
        if s.w > 1 && !self.sheltered(s) {
            let t = self.time as f32;
            // 一阵一阵的小旋涡，布面才会起波纹
            let eddy = |p: Vec3| 1.0 + 0.35 * (t * 2.7 + p.x * 1.3 + p.z * 0.9).sin() + 0.2 * (t * 6.1 - p.x * 2.1 + p.y * 1.7).sin();
            let on = s.frame.and_then(|f| self.phys.bodies.get(f.0));
            let air = self.wind_past(mid, s.lo.distance(s.hi) * 0.4, &|b| s.pins.iter().any(|p| p.part.is_some_and(|i| self.parts[i].body == b)));
            let flow = |c: usize, p: Vec3| {
                let k = s.corners(c)[0];
                air * eddy(s.pts[k]) - s.vel[k] - on.map_or(Vec3::ZERO, |b| b.velocity_at_point(p))
            };
            let kg = s.sheer(self.lib()) * s.du * s.dv;
            let most = NUDGE * s.du.min(s.dv) / (DT * DT);
            for (c, x) in s.catch(&s.pts, SHOW, None, &flow) {
                let f = (x.f / kg).clamp_length_max(most);
                s.corners(c).iter().for_each(|k| push[*k] += f * 0.25);
            }
        }
        let damp = if s.w > 1 { 0.985 } else { 0.99 };
        for k in 0..s.pts.len() {
            s.vel[k] = (s.vel[k] * damp + (push[k] - Vec3::Y * 9.81) * DT).clamp_length_max(20.0);
            s.pts[k] += s.vel[k] * DT;
        }
        let r = s.r.max(0.012);
        let hulls: Vec<(Vec3, Vec3)> = blocks.iter().map(|b| b.0.hull(r + 0.01)).collect();
        let mut packs: Vec<(Vec3, Vec3)> = vec![];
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
            if !blocks.is_empty() {
                packs.clear();
                packs.extend(s.pts.chunks(PACK).map(span_of));
            }
            for ((b, _), h) in blocks.iter().zip(&hulls) {
                for (n, q) in packs.iter_mut().enumerate() {
                    if q.0.cmpgt(h.1).any() || q.1.cmplt(h.0).any() {
                        continue;
                    }
                    for k in n * PACK..((n + 1) * PACK).min(s.pts.len()) {
                        if let Some((to, _)) = b.push(s.pts[k], s.old[k], r) {
                            s.pts[k] = to;
                            *q = (q.0.min(to), q.1.max(to));
                        }
                    }
                }
            }
        }
        for (k, p) in &pins {
            s.pts[*k] = *p;
        }
        // 整块绷在手里举着的架子上：碰地由架子去碰，布不跟着刮，免得走段坡路就磨破
        let borne = s.frame.is_some_and(|f| Some(f.0) == self.held);
        for p in &mut s.pts {
            if !borne && self.field.cell(p.x, p.z).is_some() {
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
            let inside = |h: &(Vec3, Vec3)| p.cmpge(h.0).all() && p.cmple(h.1).all();
            if blocks.iter().zip(&hulls).any(|(b, h)| inside(h) && b.0.push(p, p, r + 0.004).is_some()) || self.field.cell(p.x, p.z).is_some() && p.y < self.field.ground(p.x, p.z) + r + 0.004 {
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
    /// 布兜着的东西：布绷长了多少，就往回弹多少
    fn cradle(&mut self, s: &Soft, blocks: &[(Block, bool)], r: f32) {
        for (b, _) in blocks {
            let Some(h) = b.body else { continue };
            let q = b.hull(r + 0.01);
            if s.lo.cmpgt(q.1).any() || s.hi.cmplt(q.0).any() {
                continue;
            }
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
        // 一座房子几百块都在一件刚体上，每件只数一遍
        let mut firsts: Vec<(RigidBodyHandle, u128)> = vec![];
        // 举在手里的布，人就在它底下撑着，不拿身子去顶
        let borne = self.held.is_some() && s.pins.iter().any(|q| q.part.is_some_and(|q| Some(self.parts[q].body) == self.held));
        for (_, c) in self.phys.intersect_aabb_conservative(bb, QueryFilter::default()) {
            let u = c.user_data;
            if u == u128::MAX || u == NOT_PART {
                continue;
            }
            if u >= AGENT {
                if borne {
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
            let u = firsts.iter().find(|f| f.0 == p.body).map(|f| f.1).unwrap_or_else(|| {
                let u = kin.iter().min().map_or(u, |j| *j as u128);
                firsts.push((p.body, u));
                u
            });
            v.push((u, Block { pose, he, round: kin.len() == 1 && matches!(p.geo, Geo::Sph), vel, body: free.then_some(p.body) }, awake));
        }
        // 玩家自己：在 focus 站着
        let me = self.focus;
        if !borne && me.cmpgt(lo - 0.9).all() && me.cmplt(hi + 0.9).all() {
            v.push((u128::MAX, Block { pose: Pose::from_translation(me), he: vec3(0.26, 0.85, 0.26), round: false, vel: Vec3::ZERO, body: None }, true));
        }
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| (x.1, x.2)).collect()
    }
}
