//! 软的东西：绳子和布，以及用绳子把两样东西绑在一起。
//!
//! 每样软东西是一串点（布是一张网），自己算怎么垂、怎么飘（motion.rs），怎么着火、淋湿（burn.rs）。
//! 绳子的拉力交给物理引擎的“最长距离”关节，所以多重的东西都吊得住、拖得动，不会越拉越长。
mod burn;
pub mod lash;
mod motion;

use rapier3d::prelude::{ImpulseJointHandle, Pose, RigidBodyHandle};

use crate::base::math::*;
use crate::content::lang::{Built, SoftSpec};
use crate::content::matter::{Break, MatId, Phase};
use crate::world::sim::*;
use crate::world::stream::Ghost;
use crate::base::table::Set;

/// 绳子的一头：系在哪个部件上（None 是地面），世界坐标里的位置
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    pub part: Option<usize>,
    pub at: Vec3,
}
/// 一根绳子此刻的样子，已经按画面的时刻插好值
#[derive(Clone, Debug)]
pub struct Strand {
    pub id: usize,
    pub pts: Vec<Vec3>,
    /// 半径（米）
    pub r: f32,
    pub mat: MatId,
    pub color: [f32; 3],
    /// 每个点的温度 ℃ 和湿度 0..1
    pub t: Vec<f32>,
    pub wet: Vec<f32>,
    /// 每个点烧焦了几成，0..1
    pub char: Vec<f32>,
}
/// 一块布此刻的样子：w 列，按行排的点。gone 按格子记，长 (w-1)*(行数-1)，按行排，烧掉的为真
#[derive(Clone, Debug)]
pub struct Sheet {
    pub id: usize,
    pub w: usize,
    pub pts: Vec<Vec3>,
    pub mat: MatId,
    pub color: [f32; 3],
    pub t: Vec<f32>,
    pub wet: Vec<f32>,
    pub char: Vec<f32>,
    pub gone: Vec<bool>,
}
/// 系住的一处：哪个点，系在哪。部件毁掉时会试着抓住旁边的碎块，抓不住就松开
#[derive(Clone, Debug)]
pub(crate) struct Pin {
    pub k: usize,
    pub part: Option<usize>,
    /// 系在部件上时是部件自己的坐标，系在地上时是世界坐标
    pub at: Vec3,
    /// 拿在手里：手现在在哪
    pub hand: Option<Vec3>,
}
/// 绳子上相邻两处系点之间的拉力
#[derive(Clone, Copy)]
struct Link {
    joint: ImpulseJointHandle,
    a: RigidBodyHandle,
    b: RigidBodyHandle,
    pa: Vec3,
    pb: Vec3,
    /// 吊着人的时候抹平了的拉力（牛）
    felt: f32,
}
#[derive(Clone, Default)]
pub(crate) struct Soft {
    pub id: usize,
    /// 摆放出来时属于哪件东西
    pub ent: Option<usize>,
    pub mat: MatId,
    pub color: Option<[f32; 3]>,
    pub r: f32,
    /// 一行几个点；绳子是 1
    pub w: usize,
    /// 相邻两点的距离：同一行里，和行与行之间（绳子只用后者）
    pub du: f32,
    pub dv: f32,
    /// 绳子每一段的原长
    pub gaps: Vec<f32>,
    pub pts: Vec<Vec3>,
    /// 上一步在哪
    pub old: Vec<Vec3>,
    vel: Vec<Vec3>,
    pub t: Vec<f32>,
    pub wet: Vec<f32>,
    pub char: Vec<f32>,
    pub lit: Vec<bool>,
    pub gone: Vec<bool>,
    pub pins: Vec<Pin>,
    /// 从摆出来到现在没有断过、烧过、松过
    pub whole: bool,
    links: Vec<Option<Link>>,
    /// 拉着的线：哪两个点，原长
    edges: Vec<(u32, u32, f32)>,
    /// 连续几步没怎么动，停下来时风有多大
    still: u16,
    calm: Vec2,
    pub lo: Vec3,
    pub hi: Vec3,
    /// 布的系点全在同一件能动的东西上：哪件，上一步它在哪。点跟着它走，只算飘
    pub(crate) frame: Option<(RigidBodyHandle, Pose)>,
    /// 手里那头绷紧了，这一步拉手多大劲（牛）
    tug: Vec3,
}
/// 绳子、布的点隔多远
const SPAN: f32 = 0.12;
/// 系在部件上，最远离表面多少
const GRIP: f32 = 0.08;
/// 世界里最多留这么多没系住的断绳、破布
const LITTER: usize = 60;

/// 在 a、b 之间挂着的一串点，比直线长多少就垂多少
fn hang(a: Vec3, b: Vec3, len: f32) -> Vec<Vec3> {
    let n = ((len / SPAN).ceil() as usize).clamp(1, 260);
    let d = a.distance(b);
    let sag = (0.375 * d.max(len * 0.1) * (len - d).max(0.0)).sqrt();
    (0..=n)
        .map(|k| {
            let s = k as f32 / n as f32;
            a.lerp(b, s) - Vec3::Y * sag * 4.0 * s * (1.0 - s)
        })
        .collect()
}
impl Soft {
    fn new(mat: MatId, w: usize, pts: Vec<Vec3>, du: f32, dv: f32, r: f32, t: f32) -> Soft {
        let n = pts.len();
        let cells = (w - 1) * (n / w).saturating_sub(1);
        let mut s = Soft {
            id: 0, ent: None, mat, color: None, r, w, du, dv, gaps: if w == 1 { vec![dv; n - 1] } else { vec![] }, old: pts.clone(), pts, vel: vec![Vec3::ZERO; n],
            t: vec![t; n], wet: vec![0.0; n], char: vec![0.0; n], lit: vec![false; n], gone: vec![false; cells],
            pins: vec![], whole: true, links: vec![], edges: vec![], still: 0, calm: Vec2::ZERO, lo: Vec3::ZERO, hi: Vec3::ZERO, frame: None, tug: Vec3::ZERO,
        };
        s.weave();
        s.bound();
        s
    }
    /// 系好桥板以后按实际走的路重排各点，绳长不短于走的路
    fn slacken(&mut self, len: f32) {
        let mut path = 0.0;
        for p in 0..self.pins.len().saturating_sub(1) {
            let (a, b) = (self.pins[p].k, self.pins[p + 1].k);
            let (x, y) = (self.pts[a], self.pts[b]);
            path += x.distance(y);
            for k in a + 1..b {
                self.pts[k] = x.lerp(y, (k - a) as f32 / (b - a) as f32);
            }
            self.gaps[a..b].fill(x.distance(y) / (b - a) as f32);
        }
        // 余量摊到每一段上
        let more = (len / path.max(0.01)).max(1.002);
        self.gaps.iter_mut().for_each(|g| *g *= more);
        self.old.copy_from_slice(&self.pts);
        self.weave();
        self.bound();
    }
    /// 读回来以后把能重新得出的补齐
    pub(crate) fn revive(&mut self) {
        (self.old, self.vel) = (self.pts.clone(), vec![Vec3::ZERO; self.pts.len()]);
        self.whole = false;
        self.weave();
        self.bound();
    }
    /// 绳子从第 a 点到第 b 点多长
    pub fn span(&self, a: usize, b: usize) -> f32 {
        self.gaps[a..b].iter().sum()
    }
    pub fn rows(&self) -> usize {
        self.pts.len() / self.w
    }
    /// 一格的四个角
    fn corners(&self, c: usize) -> [usize; 4] {
        let k = c + c / (self.w - 1);
        [k, k + 1, k + self.w, k + self.w + 1]
    }
    /// 按还剩下的格子重新连线
    fn weave(&mut self) {
        self.edges.clear();
        if self.w == 1 {
            self.edges.extend(self.gaps.iter().enumerate().map(|(k, l)| (k as u32, k as u32 + 1, *l)));
            return;
        }
        let slant = self.du.hypot(self.dv);
        for c in (0..self.gone.len()).filter(|c| !self.gone[*c]) {
            let [a, b, d, e] = self.corners(c).map(|x| x as u32);
            self.edges.extend([(a, b, self.du), (d, e, self.du), (a, d, self.dv), (b, e, self.dv), (a, e, slant), (b, d, slant)]);
        }
        // 两格共用的边只留一条
        self.edges.sort_unstable_by_key(|e| (e.0, e.1));
        self.edges.dedup_by_key(|e| (e.0, e.1));
    }
    fn bound(&mut self) {
        let edge = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        (self.lo, self.hi) = self.pts.iter().fold(edge, |a, p| (a.0.min(*p), a.1.max(*p)));
    }
    /// 每个点管多大一片（平方米）
    fn patch(&self) -> f32 {
        if self.w == 1 { std::f32::consts::TAU * self.r * self.dv } else { self.du * self.dv }
    }
    /// 每个点多重（公斤）
    pub fn heft(&self, density: f32) -> f32 {
        density * if self.w == 1 { std::f32::consts::PI * self.r * self.r * self.dv } else { self.patch() * self.r * 2.0 }
    }
    fn stir(&mut self) {
        self.still = 0;
    }
    /// 离一处最近的点
    fn closest(&self, at: Vec3) -> usize {
        (0..self.pts.len()).min_by(|a, b| self.pts[*a].distance(at).total_cmp(&self.pts[*b].distance(at))).unwrap_or(0)
    }
    /// 布的每一格分成两个三角形
    fn faces(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        (0..self.gone.len()).filter(|c| !self.gone[*c]).flat_map(|c| {
            let [a, b, d, e] = self.corners(c).map(|k| self.pts[k]);
            [[a, b, d], [b, e, d]]
        })
    }
}
/// 射线多远处穿过三角形
fn pierce(o: Vec3, d: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (e, f) = (b - a, c - a);
    let p = d.cross(f);
    let det = e.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = o - a;
    let (u, q) = (s.dot(p) / det, s.cross(e));
    let (v, t) = (d.dot(q) / det, f.dot(q) / det);
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t >= 0.0).then_some(t)
}
impl Sim {
    /// 用一根长 len 的绳子把两头系起来，返回绳子的编号。太远、系不住时返回 None
    pub fn tie(&mut self, a: Knot, b: Knot, len: f32) -> Option<usize> {
        self.tie_with(self.lib().plain_cord()?, a, b, len)
    }
    /// 同上，指明用哪种绳子
    pub fn tie_with(&mut self, mat: MatId, a: Knot, b: Knot, len: f32) -> Option<usize> {
        if !(0.1..=30.0).contains(&len) || a.at.distance(b.at) > len * 1.02 || a.part.is_some() && a.part == b.part {
            return None;
        }
        let t = self.air(a.at);
        let pts = hang(a.at, b.at, len);
        let gap = len / (pts.len() - 1) as f32;
        let mut s = Soft::new(mat, 1, pts, gap, gap, 0.015, t);
        for (k, n) in [(0, a), (s.pts.len() - 1, b)] {
            let at = match n.part {
                None => n.at,
                Some(i) => {
                    let p = self.parts.get(i).filter(|p| p.alive && p.mix.is_none())?;
                    // 粉末和叶子系不住
                    let m = self.lib().get(p.mat);
                    if m.soft || m.phase != Phase::Solid || self.surface_dist(i, n.at) > 0.5 {
                        return None;
                    }
                    self.pose(i).inverse_transform_point(n.at)
                }
            };
            s.pins.push(Pin { k, part: n.part, at, hand: None });
        }
        Some(self.add_soft(s))
    }
    /// 两头都松开，绳子收走。绳子还在的话返回 true
    pub fn untie(&mut self, id: usize) -> bool {
        let Some(k) = self.softs.iter().position(|s| s.id == id) else { return false };
        self.loosen(k);
        let s = self.softs.remove(k);
        self.unlink(&s);
        self.rebuild();
        true
    }
    /// 把系在地上的一头（0 是开头，1 是末尾）挪到 at：绳头拿在手里走动时每步叫一次。
    /// 手的力气有限：东西太重时绳头会从手里滑出去一段，用 `taut` 看绷没绷紧。返回绳子还在不在
    pub fn haul(&mut self, id: usize, end: usize, at: Vec3) -> bool {
        let Some(s) = self.softs.iter_mut().find(|s| s.id == id && s.w == 1) else { return false };
        let k = if end == 0 { 0 } else { s.pts.len() - 1 };
        let Some(p) = s.pins.iter_mut().find(|p| p.k == k && p.part.is_none()) else { return false };
        p.hand = Some(at);
        if p.at != at {
            s.stir();
        }
        true
    }
    /// 绳子两头各系在哪个部件上（空的是系在地上、攥在手里），现在在什么地方
    pub fn ends(&self, id: usize) -> Option<[(Option<usize>, Vec3); 2]> {
        let s = self.softs.iter().find(|s| s.id == id && s.w == 1)?;
        let end = |k: usize| Some((s.pins.iter().find(|p| p.k == k)?.part, s.pts[k]));
        Some([end(0)?, end(s.pts.len() - 1)?])
    }
    /// 绳子现在放出多长（米）
    pub fn length(&self, id: usize) -> f32 {
        self.softs.iter().find(|s| s.id == id && s.w == 1).map_or(0.0, |s| s.gaps.iter().sum())
    }
    /// 放线、收线：把绳子改成 len 长（0.3 到 30 米）。收得比两头的距离还短，就把两头往一起拉，所以要一点点收。
    /// 中间还系着别的东西的绳子改不了。返回改没改成
    pub fn pay(&mut self, id: usize, len: f32) -> bool {
        let Some(s) = self.softs.iter_mut().find(|s| s.id == id && s.w == 1 && s.pins.len() == 2 && !s.wound()) else { return false };
        if !(0.3..=30.0).contains(&len) || s.pins[0].k != 0 || s.pins[1].k != s.pts.len() - 1 {
            return false;
        }
        let (was, n) = (s.pts.len(), ((len / SPAN).ceil() as usize).clamp(1, 260) + 1);
        // 长短差得多了才重新分点，免得每步都换
        if n > was + was / 8 + 1 || n + was / 8 + 1 < was {
            let near = |k: usize| (k as f32 / (n - 1) as f32 * (was - 1) as f32).round() as usize;
            let spread = |v: &[Vec3]| -> Vec<Vec3> {
                let at = |k: usize| k as f32 / (n - 1) as f32 * (was - 1) as f32;
                (0..n).map(|k| v[at(k) as usize].lerp(v[(at(k) as usize + 1).min(was - 1)], at(k).fract())).collect()
            };
            (s.pts, s.old, s.vel) = (spread(&s.pts), spread(&s.old), spread(&s.vel));
            for v in [&mut s.t, &mut s.wet, &mut s.char] {
                *v = (0..n).map(|k| v[near(k)]).collect();
            }
            s.lit = (0..n).map(|k| s.lit[near(k)]).collect();
            s.pins[1].k = n - 1;
        }
        let gap = len / (s.pts.len() - 1) as f32;
        (s.dv, s.du, s.gaps, s.whole) = (gap, gap, vec![gap; s.pts.len() - 1], false);
        s.weave();
        s.bound();
        s.stir();
        true
    }
    /// 一个 kg 公斤的人（连背包）吊在手里那些绳头上，人在 at、速度 vel。有 `haul` 过的绳头时每帧叫一次，
    /// 接着走 `step`，再用 `hung` 取新的速度：重力、风和所有绳子的拉力都算进去了，绳子另一头也被他拖着。
    /// 脚下的支撑和墙的阻挡由调用者管。手抓不抓得住也由调用者看拉力决定，绳子自己太重会断
    pub fn hang(&mut self, at: Vec3, vel: Vec3, kg: f32) {
        let ph = &mut self.phys;
        let h = match self.hanger.map(|h| h.0).filter(|h| ph.bodies.contains(*h)) {
            Some(h) => h,
            None => ph.insert_body(rapier3d::prelude::RigidBodyBuilder::dynamic().lock_rotations().can_sleep(false)),
        };
        let b = &mut ph.bodies[h];
        if (b.mass() - kg).abs() > 0.01 {
            b.set_additional_mass_properties(rapier3d::prelude::MassProperties::new(Vec3::ZERO, kg, Vec3::splat(kg * 0.1)), true);
            b.recompute_mass_properties_from_colliders(&ph.colliders);
        }
        b.set_translation(at, true);
        b.set_linvel(vel, true);
        self.hanger = Some((h, self.ticks, vel));
    }
    /// 吊在绳上的人这一步以后多快，所有绳子合起来拉他多大劲（牛）。没吊着返回 None
    pub fn hung(&self) -> Option<(Vec3, Vec3)> {
        let (h, _, free) = self.hanger?;
        let b = self.phys.bodies.get(h)?;
        Some((b.linvel(), (b.linvel() - free) * b.mass() / DT))
    }
    /// 松手，不吊了。绳头还拿在手里的话，照旧用手劲拉
    pub fn let_down(&mut self) {
        if let Some((h, ..)) = self.hanger.take() {
            self.phys.remove_body(h);
        }
    }
    /// 拿在手里的绳头这一步拉手多大劲（牛），没绷紧是零。最多就是手劲那么大，再大绳子从手里滑出去
    pub fn tug(&self, id: usize) -> Vec3 {
        self.softs.iter().find(|s| s.id == id).map_or(Vec3::ZERO, |s| s.tug)
    }
    /// 绳子现在绷得多紧：两处系点的直线距离占绳长的几成，取最紧的一段。1 是绷直了
    pub fn taut(&self, id: usize) -> f32 {
        let Some(s) = self.softs.iter().find(|s| s.id == id && s.w == 1) else { return 0.0 };
        s.pins.windows(2).map(|p| self.pinned(&p[0]).distance(self.pinned(&p[1])) / s.span(p[0].k, p[1].k).max(0.01)).fold(0.0, f32::max)
    }
    /// 砍断绳子，或者把布撕开一个口子。真的碰到了返回 true
    pub fn cut(&mut self, id: usize, at: Vec3) -> bool {
        let Some(k) = self.softs.iter().position(|s| s.id == id) else { return false };
        let s = &mut self.softs[k];
        if s.w == 1 {
            let n = s.closest(at);
            self.sever(k, n);
            self.rebuild();
            return true;
        }
        let mut hit = false;
        for c in 0..s.gone.len() {
            let mid = s.corners(c).iter().map(|k| s.pts[*k]).sum::<Vec3>() / 4.0;
            if !s.gone[c] && mid.distance(at) < 0.12 + 0.5 * s.du.max(s.dv) {
                s.gone[c] = true;
                hit = true;
            }
        }
        if hit {
            self.torn(k);
        }
        hit
    }
    /// 准星碰到的绳子：编号和碰到的位置
    pub fn strand_at(&self, o: Vec3, d: Vec3, max: f32) -> Option<(usize, Vec3)> {
        let mut best: Option<(f32, usize, Vec3)> = None;
        for s in self.softs.iter().filter(|s| s.w == 1 && self.aimed(s, o, d, max)) {
            for e in s.pts.windows(2) {
                // 两条线最近的地方
                let (u, w) = (e[1] - e[0], e[0] - o);
                let (a, b, c, p, q) = (u.dot(u), u.dot(d), d.dot(d), u.dot(w), d.dot(w));
                let det = a * c - b * b;
                let k = if det > 1e-6 { ((b * q - c * p) / det).clamp(0.0, 1.0) } else { 0.0 };
                let at = e[0] + u * k;
                let t = (at - o).dot(d) / c;
                // 远处的细绳也要瞄得到
                if (0.0..=max).contains(&t) && at.distance(o + d * t) < s.r + 0.04 + t * 0.008 && best.is_none_or(|b| t < b.0) {
                    best = Some((t, s.id, at));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
    /// 准星碰到的布：编号和碰到的位置
    pub fn sheet_at(&self, o: Vec3, d: Vec3, max: f32) -> Option<(usize, Vec3)> {
        let hits = self.softs.iter().filter(|s| s.w > 1 && self.aimed(s, o, d, max)).flat_map(|s| s.faces().filter_map(|f| pierce(o, d, f)).map(|t| (t, s.id)));
        hits.filter(|h| h.0 <= max).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(t, id)| (id, o + d * t))
    }
    pub fn strands(&self) -> Vec<Strand> {
        let v = self.softs.iter().filter(|s| s.w == 1);
        v.map(|s| Strand { id: s.id, pts: self.now(s), r: s.r, mat: s.mat, color: self.tint(s), t: s.t.clone(), wet: s.wet.clone(), char: s.char.clone() }).collect()
    }
    pub fn sheets(&self) -> Vec<Sheet> {
        let v = self.softs.iter().filter(|s| s.w > 1);
        v.map(|s| Sheet {
            id: s.id, w: s.w, pts: self.now(s), mat: s.mat, color: self.tint(s),
            t: s.t.clone(), wet: s.wet.clone(), char: s.char.clone(), gone: s.gone.clone(),
        })
        .collect()
    }
    /// 系在这件东西上的布，切成三角形，烧掉、撕破的不算
    pub fn sail(&self, part: usize) -> Vec<[Vec3; 3]> {
        self.softs_on(self.siblings(part)).into_iter().filter(|k| self.softs[*k].w > 1).flat_map(|k| self.softs[k].faces().collect::<Vec<_>>()).collect()
    }
    /// 从 o 朝 d 看过去，max 以内先碰到哪块布：它系在哪个部件上，碰着的地方多远
    pub fn cloth_at(&self, o: Vec3, d: Vec3, max: f32) -> Option<(usize, f32)> {
        let hit = |s: &Soft| {
            if s.w == 1 || s.lo.distance(o).min(s.hi.distance(o)) > max + s.lo.distance(s.hi) {
                return None;
            }
            let far = s.faces().filter_map(|f| pierce(o, d, f)).min_by(f32::total_cmp).filter(|t| *t < max)?;
            let at = o + d * far;
            let near = s.pins.iter().filter(|p| p.part.is_some()).min_by(|a, b| s.pts[a.k].distance(at).total_cmp(&s.pts[b.k].distance(at)))?;
            Some((near.part?, far))
        };
        self.softs.iter().filter_map(hit).min_by(|a, b| a.1.total_cmp(&b.1))
    }
    /// 头顶有没有布遮着
    pub(crate) fn canopy(&self, p: Vec3) -> bool {
        self.softs.iter().any(|s| {
            s.w > 1 && s.hi.y > p.y && p.x > s.lo.x && p.x < s.hi.x && p.z > s.lo.z && p.z < s.hi.z && s.faces().any(|f| pierce(p, Vec3::Y, f).is_some())
        })
    }

    // ───────────── 内部 ─────────────
    fn now(&self, s: &Soft) -> Vec<Vec3> {
        // 缠在手里那件工具上的绳圈跟着它画
        if s.wound() && self.show.is_some_and(|h| s.pins.iter().any(|p| p.part.is_some_and(|i| self.parts[i].body == h.0))) {
            return s.pins.iter().map(|p| self.seen(p.part.unwrap()).transform_point(p.at)).collect();
        }
        s.old.iter().zip(&s.pts).map(|(a, b)| a.lerp(*b, self.blend.clamp(0.0, 1.0))).collect()
    }
    fn tint(&self, s: &Soft) -> [f32; 3] {
        s.color.unwrap_or(self.lib().get(s.mat).color)
    }
    fn aimed(&self, s: &Soft, o: Vec3, d: Vec3, max: f32) -> bool {
        let (c, r) = ((s.lo + s.hi) / 2.0, (s.hi - s.lo).length() / 2.0 + 0.2);
        let t = (c - o).dot(d).clamp(0.0, max);
        (o + d * t).distance(c) < r
    }
    fn pinned(&self, p: &Pin) -> Vec3 {
        p.part.map_or(p.at, |i| self.pose(i).transform_point(p.at))
    }
    pub(crate) fn add_soft(&mut self, mut s: Soft) -> usize {
        s.id = self.soft_id;
        self.soft_id += 1;
        s.pins.sort_by_key(|p| p.k);
        let id = s.id;
        self.softs.push(s);
        // 没系住的碎片太多时，最早的先没
        let loose = |s: &Soft| s.pins.is_empty();
        if self.softs.iter().filter(|s| loose(s)).count() > LITTER {
            let k = self.softs.iter().position(loose).unwrap();
            self.softs.remove(k);
        }
        id
    }
    fn unlink(&mut self, s: &Soft) {
        for l in s.links.iter().flatten() {
            self.phys.remove_impulse_joint(l.joint);
        }
        for p in s.pins.iter().filter_map(|p| p.part) {
            let h = self.parts[p].body;
            if let Some(b) = self.phys.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }
    /// 绳子在第 n 个点断开，变成两截
    fn sever(&mut self, k: usize, n: usize) {
        self.loosen(k);
        let s = self.softs.remove(k);
        self.unlink(&s);
        let id = s.id;
        // 编号留给系着的那一截；两截都系着就留给长的
        let mut halves = vec![];
        for r in [0..n, n + 1..s.pts.len()] {
            if r.len() < 2 {
                continue;
            }
            let cut = |v: &[f32]| v[r.clone()].to_vec();
            let mut h = Soft {
                pts: s.pts[r.clone()].to_vec(), old: s.old[r.clone()].to_vec(), vel: s.vel[r.clone()].to_vec(), gaps: s.gaps[r.start..r.end - 1].to_vec(), t: cut(&s.t), wet: cut(&s.wet), char: cut(&s.char),
                lit: s.lit[r.clone()].to_vec(), links: vec![], whole: false,
                pins: s.pins.iter().filter(|p| r.contains(&p.k)).map(|p| Pin { k: p.k - r.start, ..p.clone() }).collect(),
                ..s.clone()
            };
            h.weave();
            h.stir();
            halves.push(h);
        }
        halves.sort_by_key(|h| std::cmp::Reverse((!h.pins.is_empty(), h.pts.len())));
        for (n, h) in halves.into_iter().enumerate() {
            let new = self.add_soft(h);
            if n == 0 {
                self.softs.iter_mut().find(|s| s.id == new).unwrap().id = id;
            }
        }
    }
    /// 布少了几格：重新连线，没有布连着的系点松开
    fn torn(&mut self, k: usize) {
        let s = &mut self.softs[k];
        s.whole = false;
        s.weave();
        s.stir();
        let mut has = vec![false; s.pts.len()];
        s.edges.iter().for_each(|e| (has[e.0 as usize], has[e.1 as usize]) = (true, true));
        s.pins.retain(|p| has[p.k]);
        if s.edges.is_empty() {
            self.softs.remove(k);
        }
    }
    /// 能系在这一点上的部件，按表面远近挑
    fn grip(&self, at: Vec3, among: Option<&[usize]>) -> Option<usize> {
        let near = match among {
            Some(v) => v.to_vec(),
            None => self.near(at - GRIP, at + GRIP),
        };
        let lib = self.lib();
        let ok = |i: &usize| {
            let p = &self.parts[*i];
            p.alive && p.mix.is_none() && !lib.get(p.mat).soft && lib.get(p.mat).phase == Phase::Solid
        };
        let v = near.into_iter().filter(ok).map(|i| (self.surface_dist(i, at), i)).filter(|x| x.0 < GRIP);
        v.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }
    /// 照内容里写的把绳和布挂好
    pub(crate) fn spawn_softs(&mut self, ent: usize, b: &Built, root: Pose) {
        if b.softs.is_empty() {
            return;
        }
        let parts = self.ents[ent].parts.clone();
        for p in &b.softs {
            let t = p.temp.unwrap_or(self.air(root.translation));
            let floor = |s: &Sim, q: Vec3| q.y - s.ground(q.x, q.z);
            let mut s = self.shape(p, root, t);
            (s.ent, s.color) = (Some(ent), p.color);
            s.wet.fill(p.wet);
            let (n, w, rows) = (s.pts.len(), s.w, s.rows());
            for k in 0..n {
                let end = k == 0 || k == n - 1;
                let edge = if w == 1 { end } else { k % w == 0 || k % w == w - 1 || k < w || k >= w * (rows - 1) };
                if !edge && !p.hold {
                    continue;
                }
                let mut at = s.pts[k];
                if !end && w == 1 {
                    // 吊桥的桥板：绳子从它上方或下方经过，就系到它的顶面上
                    let Some(up) = self.plank(at, &parts) else { continue };
                    at.y = up;
                }
                if let Some(i) = self.grip(at, Some(&parts)) {
                    // 一样东西沿着绳子系头尾两处，宽桥板才不会翻
                    let same = s.pins.iter().rev().take_while(|q: &&Pin| q.part == Some(i)).count();
                    if !end && w == 1 && same > 1 {
                        s.pins.pop();
                    }
                    s.pts[k] = at;
                    s.pins.push(Pin { k, part: Some(i), at: self.pose(i).inverse_transform_point(at), hand: None });
                } else if (p.peg || w == 1 && end) && floor(self, at) < 0.12 {
                    let at = vec3(at.x, self.ground(at.x, at.z) + 0.01, at.z);
                    s.pins.push(Pin { k, part: None, at, hand: None });
                }
            }
            if p.hold {
                s.slacken(p.len);
            }
            self.add_soft(s);
        }
    }
    /// 正上方或正下方六十厘米以内的部件，顶面在多高
    fn plank(&self, at: Vec3, parts: &[usize]) -> Option<f32> {
        let v = parts.iter().filter(|i| self.parts[**i].mix.is_none() && !self.parts[**i].anchor).map(|i| self.part_aabb(*i));
        let v = v.filter(|(lo, hi)| at.x > lo.x && at.x < hi.x && at.z > lo.z && at.z < hi.z).map(|b| b.1.y);
        v.filter(|y| (y - at.y).abs() < 0.6).min_by(|a, b| (a - at.y).abs().total_cmp(&(b - at.y).abs()))
    }
    fn shape(&self, p: &SoftSpec, root: Pose, t: f32) -> Soft {
        let o = root.transform_point(p.at);
        let (u, v) = (root.rotation * p.u, root.rotation * p.v);
        if p.step <= 0.0 {
            let pts = hang(o, o + v, p.len.max(v.length()));
            let gap = p.len.max(v.length()) / (pts.len() - 1) as f32;
            return Soft::new(p.mat, 1, pts, gap, gap, p.r, t);
        }
        let n = |l: f32| ((l / p.step).round() as usize).clamp(1, 40);
        let (a, b) = (n(u.length()), n(v.length()));
        let pts = (0..=b).flat_map(|j| (0..=a).map(move |i| (i, j))).map(|(i, j)| o + u * (i as f32 / a as f32) + v * (j as f32 / b as f32)).collect();
        Soft::new(p.mat, a + 1, pts, u.length() / a as f32, v.length() / b as f32, p.r, t)
    }
    /// 拴着这些部件的绳和布
    pub(crate) fn softs_on(&self, ids: &[usize]) -> Vec<usize> {
        (0..self.softs.len()).filter(|k| self.softs[*k].pins.iter().any(|p| p.part.is_some_and(|i| ids.contains(&i)))).collect()
    }
    /// 一根绳子能吃多大的力（牛）
    fn strength(&self, s: &Soft, k: usize) -> f32 {
        let m = self.lib().get(s.mat);
        let grain = if m.brk == Break::Ductile { 1.8e5 } else { 2.2e4 };
        m.tough * grain * std::f32::consts::PI * s.r * s.r * (1.0 - s.char[k]).powi(2)
    }
}
/// 远看的布：一块薄板
fn board(o: Vec3, u: Vec3, v: Vec3, r: f32, color: [f32; 3], look: u32, char: f32) -> Ghost {
    let (x, y) = (u.normalize_or(Vec3::X), u.cross(v).normalize_or(Vec3::Y));
    let rot = Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)));
    let size = vec3(u.length() / 2.0, r.max(0.01), v.length() / 2.0);
    Ghost { pos: o + (u + v) / 2.0, rot, size, kind: 0, taper: 2.0, color, look, char, soft: false }
}
pub(crate) fn far_sheet(s: &SoftSpec, root: Pose, lib: &crate::content::matter::Matter) -> Ghost {
    let m = lib.get(s.mat);
    board(root.transform_point(s.at), root.rotation * s.u, root.rotation * s.v, s.r, s.color.unwrap_or(m.color), m.look as u32, 0.0)
}
impl Soft {
    /// 绳子一段一段的外形，画图标用。最多四十来段
    pub(crate) fn cords(&self, lib: &crate::content::matter::Matter) -> Vec<Ghost> {
        if self.w != 1 {
            return vec![];
        }
        let m = lib.get(self.mat);
        let n = self.pts.len();
        let by = n.div_ceil(48).max(1);
        (0..n - 1).step_by(by).filter(|i| !self.gone.get(*i).is_some_and(|g| *g)).map(|i| {
            let (a, b) = (self.pts[i], self.pts[(i + by).min(n - 1)]);
            let rot = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
            Ghost { pos: (a + b) / 2.0, rot, size: vec3(self.r, a.distance(b) / 2.0, self.r), kind: 1, taper: 1.0, color: self.color.unwrap_or(m.color), look: m.look as u32, char: self.char[i], soft: false }
        }).collect()
    }
    pub(crate) fn ghost(&self, lib: &crate::content::matter::Matter) -> Option<Ghost> {
        if self.w == 1 || self.gone.iter().filter(|g| **g).count() * 2 > self.gone.len() {
            return None;
        }
        let (n, m) = (self.pts.len(), lib.get(self.mat));
        let (o, u, v) = (self.pts[0], self.pts[self.w - 1], self.pts[n - self.w]);
        let char = self.char.iter().sum::<f32>() / n as f32;
        Some(board(o, u - o, v - o, self.r, self.color.unwrap_or(m.color), m.look as u32, char))
    }
}
impl Sim {
    /// 这件东西带的绳和布都是原样，也没有别的绳子拴在它身上
    pub(crate) fn untouched_softs(&self, e: usize) -> bool {
        self.softs.iter().all(|s| {
            if s.ent == Some(e) {
                s.whole && s.t.iter().all(|t| *t < 100.0)
            } else {
                !s.pins.iter().any(|p| p.part.is_some_and(|i| self.parts[i].ent == e))
            }
        })
    }
    /// 脚下的地升降了：从编号 first 起的绳和布跟着走。up 说一个地方升了多少
    pub(crate) fn ride_softs(&mut self, first: usize, up: impl Fn(Vec3) -> f32) {
        for s in self.softs.iter_mut().filter(|s| s.id >= first) {
            let by: Vec<f32> = s.pts.iter().map(|p| up(*p)).collect();
            if by.iter().all(|y| y.abs() < 0.005) {
                continue;
            }
            for v in [&mut s.pts, &mut s.old] {
                v.iter_mut().zip(&by).for_each(|(p, y)| p.y += y);
            }
            s.pins.iter_mut().filter(|p| p.part.is_none()).for_each(|p| p.at.y += by[p.k]);
            s.bound();
            s.stir();
        }
    }
    /// 编号从 first 起的绳和布整个平移，不算甩动
    pub(crate) fn shift_softs(&mut self, first: usize, by: Vec3) {
        for s in self.softs.iter_mut().filter(|s| s.id >= first) {
            for v in [&mut s.pts, &mut s.old] {
                v.iter_mut().for_each(|p| *p += by);
            }
            s.vel.fill(Vec3::ZERO);
            s.pins.iter_mut().filter(|p| p.part.is_none()).for_each(|p| p.at += by);
            s.bound();
            s.stir();
        }
    }
    /// 没拴着部件、也不属于原样摆放的绳和布
    pub(crate) fn loose_softs(&self, fresh: &Set<usize>) -> Vec<usize> {
        let v = self.softs.iter().filter(|s| s.pins.iter().all(|p| p.part.is_none()) && !s.ent.is_some_and(|e| fresh.contains(&e)));
        v.map(|s| s.id).collect()
    }
}
