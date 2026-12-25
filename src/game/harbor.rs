//! 船长的船：在海上找不着方向，看见灯转过来，绕到岛西边等着；o1 做完时靠上栈桥，搭好跳板，船长走下来。
//! 靠稳以后船身是实心的，人能走上甲板。船走到哪全由剧情和时间算出，存档里不用另记。
use engine::base::math::*;
use engine::view::render::{Extra, Light};
use engine::world::sim::{groups, G_TERRAIN};
use rapier3d::prelude::{ColliderBuilder, ColliderHandle};

use super::cues::{Cue, Ear};
use super::{Game, Mode};
use crate::hero::boat::{self, Boat, FLOOR, GATE};
use crate::hero::{smooth, Act, Hero, Look};

/// 栈桥靠水那一头的正中间，和桥板朝水里伸的方向
pub(super) const HEAD: Vec3 = vec3(-27.05, 2.43, 30.25);
const OUT: Vec3 = vec3(-0.208, 0.0, 0.978);
/// 跳板多长
const PLANK: f32 = 3.0;
/// 从峰顶望见它时放大几倍
pub(super) const FAR: f32 = 2.2;
/// 从点亮灯塔后停的地方，绕过岛的西边，到栈桥外面等着
const ROUTE: [Vec2; 8] = [vec2(2.0, -112.0), vec2(-22.0, -114.0), vec2(-62.0, -108.0), vec2(-100.0, -76.0), vec2(-112.0, -20.0), vec2(-104.0, 24.0), vec2(-80.0, 40.0), vec2(-52.0, 39.6)];
const KNOTS: f32 = 5.2;
/// 靠岸各到第几秒：船停稳，跳板搭好，船长走到桥上，结束
pub(super) const MOOR: f32 = 5.4;
const BRIDGE: f32 = 6.3;
const ASHORE: f32 = 8.9;
pub(super) const END: f32 = 9.8;

#[derive(Default)]
pub(super) struct Harbor {
    /// 靠岸走到第几秒；None 是还没开始
    t: Option<f32>,
    solid: Vec<ColliderHandle>,
    captain: Option<Hero>,
    mate: Option<Hero>,
    /// 船这一帧的样子
    boat: Option<Boat>,
}
impl Harbor {
    /// 只摆一条船看着，不管靠岸那些事
    pub fn adrift(&mut self, b: Option<Boat>) {
        self.boat = b;
    }
}
fn yaw(d: Vec2) -> f32 {
    (-d.x).atan2(-d.y)
}
/// 沿着几个点走 s 米：在哪、朝哪；走完了停在最后
fn along(s: f32) -> (Vec2, Vec2) {
    let mut left = s;
    let n = ROUTE.len();
    for i in 0..n - 1 {
        let (a, b) = (ROUTE[i], ROUTE[i + 1]);
        let l = a.distance(b);
        if left < l || i == n - 2 {
            let k = (left / l).min(1.0);
            let slope = |j: usize| (ROUTE[(j + 1).min(n - 1)] - ROUTE[j.max(1) - 1]) * if j == 0 || j == n - 1 { 1.0 } else { 0.5 };
            return curve(a, slope(i), b, slope(i + 1), k);
        }
        left -= l;
    }
    unreachable!()
}
/// 两点之间的弯道：在哪、往哪走
fn curve(a: Vec2, u: Vec2, b: Vec2, v: Vec2, k: f32) -> (Vec2, Vec2) {
    let (k2, k3) = (k * k, k * k * k);
    let p = a * (2.0 * k3 - 3.0 * k2 + 1.0) + u * (k3 - 2.0 * k2 + k) + b * (3.0 * k2 - 2.0 * k3) + v * (k3 - k2);
    let d = (a - b) * (6.0 * k2 - 6.0 * k) + u * (3.0 * k2 - 4.0 * k + 1.0) + v * (3.0 * k2 - 2.0 * k);
    (p, d.normalize_or(Vec2::X))
}
/// 靠稳以后停在哪
fn berth() -> (Vec3, f32) {
    // 左舷对着栈桥，跳板正好从船舷的口子搭到桥头
    let ahead = vec3(OUT.z, 0.0, -OUT.x);
    let y = yaw(vec2(ahead.x, ahead.z));
    let gate = vec3(HEAD.x, 0.0, HEAD.z) + OUT * PLANK;
    (gate - Quat::from_rotation_y(y) * GATE.with_y(0.0), y)
}

impl Game {
    fn beached(&self) -> bool {
        self.story.done.iter().any(|q| q == "o1")
    }
    /// 船靠稳了，跳板也搭好了
    pub fn berthed(&self) -> bool {
        self.harbor.t.is_some_and(|t| t > BRIDGE)
    }
    /// o1 刚做完：开始靠岸。不管镜头切不切过去，船都照样靠过来
    pub fn moor(&mut self) {
        self.harbor.t = Some(0.0);
    }
    /// 跳过靠岸，直接停好
    pub(super) fn moored(&mut self) {
        self.harbor.t = self.harbor.t.map(|_| END);
    }
    /// 船这一刻在哪、什么样子
    pub fn boat(&self) -> Option<Boat> {
        if let Some(b) = self.answering() {
            return Some(b);
        }
        if self.mode == Mode::Title {
            // 主菜单背后：一条船在灯塔外面慢慢来回
            let a = self.time * 0.012;
            let at = vec3(-14.0 + a.sin() * 26.0, 0.0, -150.0 - a.cos() * 8.0);
            let go = vec2(a.cos() * 26.0, a.sin() * 8.0);
            return Some(Boat { at, yaw: yaw(go), time: self.time, furl: 0.0, lit: self.dusk(), rock: 1.0, plank: None });
        }
        let lost = self.story.active.contains_key("q6");
        if self.mode != Mode::Island || !lost && self.story.ending.is_none() && self.harbor.t.is_none() {
            return None;
        }
        let sea = Boat { at: Vec3::ZERO, yaw: 0.0, time: self.time, furl: 0.0, lit: self.dusk(), rock: 1.0, plank: None };
        if let Some(t) = self.harbor.t {
            let (to, face) = berth();
            let (from, u) = along(1e6);
            let k = 1.0 - (1.0 - (t / MOOR).min(1.0)).powf(2.2);
            let v = Quat::from_rotation_y(face) * -Vec3::Z;
            let (p, d) = curve(from, u * 26.0, vec2(to.x, to.z), vec2(v.x, v.z) * 26.0, k);
            let still = smooth(MOOR - 1.5, MOOR + 0.6, t);
            // 碰上栈桥时轻轻一顿
            let nudge = if t > MOOR { (-(t - MOOR) * 3.0).exp() * ((t - MOOR) * 7.0).sin() * 0.10 } else { 0.0 };
            let at = vec3(p.x, 0.0, p.y) + OUT * nudge;
            let plank = (t > MOOR).then(|| (smooth(MOOR + 0.1, BRIDGE, t), HEAD - OUT * 0.25 + Vec3::Y * 0.02));
            return Some(Boat { at, yaw: yaw(d), furl: smooth(0.8, MOOR - 0.6, t), rock: 1.0 - still, plank, ..sea });
        }
        let far = vec3(-6.0, 0.0, -178.0);
        let Some(t) = self.story.ending else {
            let a = self.time * 0.05;
            return Some(Boat { at: far + vec3(a.sin() * 9.0, 0.0, a.cos() * 4.0), yaw: a, ..sea });
        };
        // 看见光以后转向，慢慢驶近
        let k = (t / 40.0).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let to = vec3(ROUTE[0].x, 0.0, ROUTE[0].y);
        let d = to - far;
        let near = Boat { at: far.lerp(to, k), yaw: yaw(vec2(d.x, d.z)), ..sea };
        if t < 1000.0 {
            return Some(near);
        }
        // 看完结局，它绕到西边去找码头
        let s = (t - 1000.0) * KNOTS;
        let (p, d) = along(s);
        let turn = (yaw(d) - near.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let waiting = smooth(300.0, 340.0, s);
        Some(Boat { at: vec3(p.x, 0.0, p.y), yaw: near.yaw + turn * smooth(0.0, 24.0, s), furl: 0.75 * waiting, rock: 1.0 - 0.5 * waiting, ..sea })
    }
    /// 每帧推进：靠岸、出声、靠稳以后把船身变成实心的
    pub(super) fn sail(&mut self, dt: f32) {
        if self.mode != Mode::Island {
            return;
        }
        if self.harbor.t.is_none() && self.beached() {
            self.harbor.t = Some(END);
        }
        self.harbor.boat = self.boat();
        let Some(was) = self.harbor.t else { return };
        let now = (was + dt).min(END);
        self.harbor.t = Some(now);
        for (at, cue) in [(0.5, Cue::Bell), (1.3, Cue::Bell), (MOOR, Cue::Moor), (BRIDGE, Cue::Plank)] {
            if was < at && now >= at {
                self.cue(cue);
            }
        }
        if now > BRIDGE && self.harbor.solid.is_empty() {
            self.harden();
        }
    }
    fn harden(&mut self) {
        let Some(b) = self.boat() else { return };
        // 人正泡在船要停的地方，等他让开
        let l = Quat::from_rotation_y(-b.yaw) * (self.me.pos - b.at);
        if l.x.abs() < 2.2 && l.z.abs() < 7.0 && l.y < FLOOR + 0.6 {
            return;
        }
        let mut lay = |at: Vec3, q: Quat, half: Vec3| {
            let c = ColliderBuilder::cuboid(half.x, half.y, half.z)
                .position(rapier3d::prelude::Pose::from_parts(at, q))
                .friction(0.8)
                .collision_groups(groups(G_TERRAIN, u32::MAX))
                .user_data(u128::MAX);
            self.sim.phys.insert_collider(c, None)
        };
        let q = Quat::from_rotation_y(b.yaw);
        let mut all: Vec<_> = boat::decks().into_iter().map(|(p, a, half)| lay(b.at + q * p, q * Quat::from_rotation_y(a), half)).collect();
        // 跳板：两头都多伸一点，踩上去没有坎
        let (from, to) = (b.spot(GATE + vec3(0.35, 0.0, 0.0)), HEAD - OUT * 0.3);
        let turn = Quat::from_mat3(&{
            let z = (to - from).normalize();
            let x = Vec3::Y.cross(z).normalize();
            Mat3::from_cols(x, z.cross(x), z)
        });
        all.push(lay((from + to) / 2.0 - Vec3::Y * 0.03, turn, vec3(0.42, 0.04, from.distance(to) / 2.0)));
        self.harbor.solid = all;
    }
    /// 靠岸那几秒船长走到哪了：脚、速度、朝哪；走完就交给平常的村民
    fn descent(&self, b: &Boat) -> (Vec3, Vec3, f32) {
        let t = self.harbor.t.unwrap_or(0.0);
        let stops = [b.spot(vec3(-0.95, FLOOR, 0.2)), b.spot(GATE), HEAD - OUT * 0.3, HEAD - OUT * 1.5];
        let long: f32 = stops.windows(2).map(|w| w[0].distance(w[1])).sum();
        let mut left = long * smooth(BRIDGE + 0.1, ASHORE, t);
        let going = (BRIDGE + 0.1..ASHORE).contains(&t);
        let face = yaw(vec2(-OUT.x, -OUT.z));
        for w in stops.windows(2) {
            let l = w[0].distance(w[1]);
            if left <= l {
                let v = (w[1] - w[0]) / l * long / (ASHORE - BRIDGE);
                return (w[0].lerp(w[1], left / l), if going { v.with_y(0.0) } else { Vec3::ZERO }, face);
            }
            left -= l;
        }
        (stops[3], Vec3::ZERO, face)
    }
    /// 靠岸时船长归这里画，村民里的那个先不画
    pub(super) fn aboard(&self, name: &str) -> bool {
        name == "captain" && self.harbor.t.is_some_and(|t| t < END)
    }
    /// 船和船上的人
    pub(super) fn fleet(&mut self, dt: f32, out: &mut Vec<Extra>) {
        let Some(b) = self.harbor.boat else { return };
        let from = out.len();
        out.extend(b.build());
        if self.answering().is_some() {
            // 隔着四百米的海雾，照原样画只剩一个点：放大一些，认得出是它
            // 远处的水面盖不住水下的船身，水线以下就不画
            for e in &mut out[from..] {
                let (low, top) = (e.pos.y - e.size.y, e.pos.y + e.size.y);
                if e.kind == 0 && low < 0.0 {
                    (e.pos.y, e.size.y) = (top.max(0.0) / 2.0, top.max(0.0) / 2.0);
                }
                (e.pos, e.size) = (b.at + (e.pos - b.at) * FAR, e.size * FAR);
            }
            // 船身两侧和船尾翻起的白浪，让它坐在水面上
            let rot = Quat::from_rotation_y(b.yaw);
            for (l, half) in [(vec3(0.0, 0.0, -0.2), vec3(1.75, 0.05, 3.9)), (vec3(0.3, 0.0, 5.2), vec3(1.2, 0.03, 1.8)), (vec3(-0.5, 0.0, 8.2), vec3(0.7, 0.02, 1.5))] {
                out.push(Extra { kind: 0, pos: b.at + rot * l * FAR + Vec3::Y * 0.1, rot, size: half * FAR, color: [0.80, 0.86, 0.88], look: out[from].look, glow: 0.0, t: 0.0, wet: 0.0, char: 0.0, taper: 1.0 });
            }
            return;
        }
        if b.at.distance(self.view().eye) > 90.0 {
            return;
        }
        let pg = self.sim.pg.clone();
        let look = || pg.def("npc", "captain").map_or_else(captain, Look::of);
        if self.harbor.t.is_none_or(|t| t < END) {
            let (feet, vel, face) = if self.harbor.t.is_some_and(|t| t > MOOR - 1.0) { self.descent(&b) } else { (b.spot(vec3(0.62, FLOOR, 1.65)), Vec3::ZERO, b.yaw) };
            let h = self.harbor.captain.get_or_insert_with(Hero::new);
            h.look = look();
            crew(h, feet, vel, face, dt, out);
        }
        // 船上的水手一直留在甲板上
        let (feet, face) = (b.spot(vec3(-0.55, FLOOR, -2.1)), b.yaw + 1.2);
        let h = self.harbor.mate.get_or_insert_with(Hero::new);
        h.look = Look { coat: [0.62, 0.30, 0.22], hair: [0.14, 0.10, 0.08], hat: "band".into(), wear: "short stripe tan".into(), pack: false, scarf: None, ..Look::hero() };
        crew(h, feet, Vec3::ZERO, face, dt, out);
    }
    /// 船上的灯照着甲板
    pub(super) fn ship_light(&self) -> Option<Light> {
        let b = self.harbor.boat.filter(|b| b.lit > 0.1 && b.at.distance(self.cam.at) < 60.0)?;
        Some(Light { p: b.lamp() + Vec3::Y * 0.2, r: 13.0, c: vec3(1.7, 0.95, 0.42) * 4.0 * b.lit })
    }
    /// 船边的声音：木头碰一下、铜钟响，按离船多远来听
    pub(super) fn dockside(&self) -> Ear {
        let v = self.view();
        Ear::of(berth().0, v.eye, v.dir.cross(Vec3::Y).normalize_or(Vec3::X))
    }
}
fn crew(h: &mut Hero, feet: Vec3, vel: Vec3, face: f32, dt: f32, out: &mut Vec<Extra>) {
    let act = Act::plain(feet, vel, face);
    h.update(&act, dt);
    if vel == Vec3::ZERO {
        h.yaw = face;
    }
    h.beats.clear();
    let y = feet.y;
    out.extend(h.build(&act, |_, _| y, false));
}
/// 船长长什么样；内容里写了就用内容里的
pub fn captain() -> Look {
    Look { coat: [0.40, 0.12, 0.14], hair: [0.52, 0.50, 0.48], trouser: [0.22, 0.20, 0.22], hat: "tricorn".into(), wear: "whisker greatcoat tan".into(), size: 1.06, pack: false, scarf: None, skin: [0.66, 0.44, 0.30], ..Look::hero() }
}
