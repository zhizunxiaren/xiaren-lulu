//! 隔空手：远远地抓起东西，推远拉近、转动，靠到另一件上粘住，晃一晃拆开。
//! 照王国之泪的路数：按一下打开，对准的东西亮起来；抓着时离别的散件近了，两件都变绿，再按一下就粘上。
//! 东西一直在物理世界里：手只有这么大的力气，撞上墙会停，压着别的会顶开。胶怎么粘、怎么断在引擎的 glue.rs。
use engine::base::math::*;
use engine::view::render::Extra;
use engine::world::sim::glue::Meet;
use engine::world::sim::DT;

use super::cues::Cue;
use super::{Game, Input};

/// 能抓的、抓着的、能粘上的，各亮什么颜色
const LIT: [f32; 3] = [1.0, 0.62, 0.18];
const HELD: [f32; 3] = [1.0, 0.78, 0.30];
const JOIN: [f32; 3] = [0.25, 1.0, 0.55];
/// 人离它这么远（米）就断了
const LOSE: f32 = 20.0;
/// 晃几个来回算拆
const SWINGS: usize = 4;

#[derive(Debug, Clone, Copy)]
struct Grip {
    part: usize,
    /// 沿准星伸出去多远
    dist: f32,
    /// 该朝哪：刚体的朝向，跟着人转身
    turn: Quat,
    /// 被挡着跟不上多久了
    stuck: f32,
}
#[derive(Default)]
pub(super) struct Reach {
    pub on: bool,
    grip: Option<Grip>,
    /// 没抓东西时对准的，抓着时能粘上的
    lit: Option<usize>,
    meet: Option<Meet>,
    /// 上一帧往哪边按着，转动一下一下算
    was: (i32, i32),
    /// 正往一边甩了多少，最近几次掉头在什么时候
    sway: f32,
    flips: Vec<f32>,
}
/// 三根轴里最竖的那根，歪得不多就扶正；flat 时顺便把朝向对到整格
fn level(turn: Quat, own: Quat, step: Option<f32>) -> Quat {
    let axes = || Vec3::AXES.into_iter().flat_map(|a| [a, -a]).map(|a| turn * own * a);
    let Some(up) = axes().max_by(|a, b| a.y.total_cmp(&b.y)).filter(|a| a.y > 0.9) else { return turn };
    let t = Quat::from_rotation_arc(up, Vec3::Y) * turn;
    let Some(step) = step else { return t };
    let Some(f) = Vec3::AXES.into_iter().map(|a| t * own * a).find(|a| a.y.abs() < 0.1) else { return t };
    let a = (-f.z).atan2(f.x);
    Quat::from_rotation_y((a / step).round() * step - a) * t
}
impl Game {
    /// 隔空手正抓着的部件
    pub fn reached(&self) -> Option<usize> {
        self.reach.grip.map(|g| g.part)
    }
    /// 隔空手打开着
    pub fn reaching(&self) -> bool {
        self.reach.on
    }
    /// 现在按一下就能和哪个部件粘上
    pub fn joinable(&self) -> Option<usize> {
        self.reach.meet.map(|m| m.other)
    }
    pub(super) fn reach_off(&mut self) {
        if let Some(g) = self.reach.grip.take() {
            self.ease_off(g.part);
        }
        self.reach = Reach::default();
        self.me.far = None;
    }
    /// 松手：不把东西甩出去
    fn ease_off(&mut self, part: usize) {
        if let Some(b) = self.sim.phys.bodies.get_mut(self.sim.parts[part].body) {
            let (v, w) = (b.linvel(), b.angvel());
            b.set_linvel(v.clamp_length_max(1.0), true);
            b.set_angvel(w.clamp_length_max(0.6), true);
        }
    }
    /// 这一帧的操作。打开着的时候左右键、滚轮这些都归它，返回剩下给别处用的输入
    pub(super) fn reach_step(&mut self, i: Input, dt: f32) -> Input {
        let busy = self.me.climb || self.me.swim || self.me.aloft() || self.rope.holding() || self.me.line.is_some() || self.fainted();
        let swap = i.tool.is_some() || i.tab || i.tie;
        if self.reach.on && (i.reach || busy || swap) {
            self.reach_off();
            return i;
        }
        if !self.reach.on {
            if !i.reach {
                return i;
            }
            if busy {
                self.refuse();
                self.say("腾不出手");
                return i;
            }
            // 手里拿着的放下，正好接着隔空抓它
            let had = self.me.held.take().map(|h| h.part);
            self.reach = Reach { on: true, ..Default::default() };
            self.cue(Cue::Reach);
            if let Some(p) = had.or_else(|| self.reachable().ok().flatten()) {
                self.reach_grab(p);
            }
            return self.rest(i);
        }
        let Some(g) = self.reach.grip else {
            match self.reachable() {
                Ok(p) => {
                    self.reach.lit = p;
                    if let (true, Some(p)) = (i.lmb_down, p) {
                        self.reach_grab(p);
                    }
                }
                Err(e) => {
                    self.reach.lit = None;
                    if i.lmb_down {
                        self.refuse();
                        self.say(e);
                    }
                }
            }
            // 没抓着时按 E，把对准的那块拆下来
            if let (true, Some(p)) = (i.take, self.reach.lit) {
                self.reach_part(p);
            }
            return self.rest(i);
        };
        if !self.sim.parts[g.part].alive || self.sim.is_fixed(g.part) {
            (self.reach.grip, self.reach.meet) = (None, None);
            return self.rest(i);
        }
        let f = self.feel.hand.clone();
        let mut left = self.rest(i.clone());
        if i.wheel != 0.0 {
            let d = (g.dist + i.wheel * f.wheel).clamp(f.far[0], f.far[1]);
            self.reach.grip = Some(Grip { dist: d, ..g });
        }
        // 按住右键，方向键不走路，改成转东西
        let now = if i.rmb { (i.side.round() as i32, i.fwd.round() as i32) } else { (0, 0) };
        let was = std::mem::replace(&mut self.reach.was, now);
        if i.rmb {
            (left.fwd, left.side) = (0.0, 0.0);
            let tap = |a: i32, b: i32| if a != b { a as f32 } else { 0.0 };
            self.reach_turn(tap(now.0, was.0), tap(now.1, was.1));
        }
        if i.take || self.shaken(i.look.x, dt) {
            if self.sim.glued(g.part) {
                self.reach_part(g.part);
            } else if i.take {
                self.say("它没粘着别的");
            }
            return left;
        }
        self.reach.meet = self.sim.mate(g.part, f.near);
        if i.lmb_down {
            match self.reach.meet {
                Some(m) => self.reach_join(m),
                None => {
                    self.reach.grip = None;
                    self.ease_off(g.part);
                    self.cue(Cue::Let);
                }
            }
        }
        left
    }
    /// 隔空手用掉的键，别处不再当作按下
    fn rest(&mut self, i: Input) -> Input {
        let far = self.reach.grip.map(|g| self.sim.pos(g.part));
        self.me.far = far.or_else(|| Some(self.cam.origin(&self.me) + self.me.dir() * 6.0));
        Input { lmb: false, lmb_down: false, rmb: false, rmb_down: false, wheel: 0.0, take: false, stow: false, tie: false, reach: false, run: i.run && self.reach.grip.is_none(), ..i }
    }
    /// 对准的东西抓不抓得动
    fn reachable(&self) -> Result<Option<usize>, &'static str> {
        let f = &self.feel.hand;
        let Some(p) = self.pointed(f.reach).and_then(|a| a.part) else { return Ok(None) };
        if self.sim.is_fixed(p) {
            return Err("它是固定住的，抓不动");
        }
        if self.sim.body_mass(p) > f.heavy {
            return Err("太重了，抓不动");
        }
        Ok(Some(p))
    }
    fn reach_grab(&mut self, p: usize) {
        let f = &self.feel.hand;
        let b = &self.sim.phys.bodies[self.sim.parts[p].body];
        let d = (b.center_of_mass() - self.cam.origin(&self.me)).dot(self.me.dir());
        let turn = Quat::from_rotation_y(-self.me.yaw) * b.rotation();
        self.reach.grip = Some(Grip { part: p, dist: d.clamp(f.far[0], f.far[1]), turn: level(turn, self.sim.parts[p].local.rotation, None), stuck: 0.0 });
        (self.reach.lit, self.reach.meet) = (None, None);
        (self.reach.sway, self.reach.flips) = (0.0, vec![]);
        self.cue(Cue::Reach);
        self.sim.event("reach");
    }
    /// 往右 x 格，往前翻 y 格
    fn reach_turn(&mut self, x: f32, y: f32) {
        let Some(g) = &mut self.reach.grip else { return };
        if x == 0.0 && y == 0.0 {
            return;
        }
        let step = self.feel.hand.step.to_radians();
        let own = self.sim.parts[g.part].local.rotation;
        let flat = level(g.turn, own, Some(step));
        g.turn = (Quat::from_rotation_y(x * step) * Quat::from_rotation_x(-y * step) * flat).normalize();
        self.cue(Cue::Turn);
    }
    fn reach_join(&mut self, m: Meet) {
        match self.sim.glue(&m) {
            Ok(_) => {
                self.reach.grip = None;
                self.reach.meet = None;
                self.ease_off(m.mine);
                self.cue(Cue::Join);
                self.fx.dust(m.at, 5);
            }
            Err(e) => {
                self.refuse();
                self.say(e);
            }
        }
    }
    fn reach_part(&mut self, p: usize) {
        if self.sim.unglue(p) {
            self.reach.meet = None;
            self.cue(Cue::Snap);
            self.say("拆开了");
        } else {
            self.say("它没粘着别的");
        }
    }
    /// 镜头左右快速晃了几个来回
    fn shaken(&mut self, x: f32, dt: f32) -> bool {
        let [far, all] = self.feel.hand.shake;
        let r = &mut self.reach;
        r.flips.iter_mut().for_each(|t| *t += dt);
        r.flips.retain(|t| *t < all);
        if x * r.sway < 0.0 {
            if r.sway.abs() > far {
                r.flips.push(0.0);
            }
            r.sway = 0.0;
        }
        r.sway += x;
        let done = r.flips.len() >= SWINGS;
        if done {
            r.flips.clear();
        }
        done
    }
    /// 物理每走一步，把抓着的往准星那边送
    pub(super) fn reach_pull(&mut self) {
        let Some(g) = self.reach.grip else { return };
        if !self.sim.parts[g.part].alive || self.sim.is_fixed(g.part) {
            (self.reach.grip, self.reach.meet) = (None, None);
            return;
        }
        let f = self.feel.hand.clone();
        let (mid, half) = self.extent(g.part);
        let mut to = self.cam.origin(&self.me) + self.me.dir() * g.dist;
        // 不往地里按，也不塞进人身上
        to.y = to.y.max(self.sim.field.ground(to.x, to.z) + half.y + 0.05);
        let flat = vec2(to.x - self.me.pos.x, to.z - self.me.pos.z);
        let near = vec2(half.x, half.z).length() + 0.6;
        if flat.length() < near && (to.y - self.me.pos.y).abs() < half.y + 1.0 {
            let out = flat.normalize_or(vec2(-self.me.yaw.sin(), -self.me.yaw.cos())) * near;
            (to.x, to.z) = (self.me.pos.x + out.x, self.me.pos.z + out.y);
        }
        let d = to - mid;
        let away = mid.distance(self.me.pos);
        let stuck = if d.length() > 2.5 { g.stuck + DT } else { 0.0 };
        if away > LOSE || stuck > 2.5 {
            self.reach.grip = None;
            self.reach.meet = None;
            self.ease_off(g.part);
            self.cue(Cue::Snap);
            return self.say(if away > LOSE { "离得太远，够不着了" } else { "卡住了，松了手" });
        }
        self.reach.grip = Some(Grip { stuck, ..g });
        let kg = self.sim.body_mass(g.part);
        let room = self.brake(g.part, d);
        let want = (d * f.quick[0]).clamp_length_max(f.quick[1]);
        // 快贴上别的东西时收着点，不是撞上去
        let want = room.map_or(want, |(n, most)| want - n * (want.dot(n) - most).max(0.0));
        let b = &mut self.sim.phys.bodies[self.sim.parts[g.part].body];
        b.wake_up(true);
        let v = b.linvel();
        let turn = Quat::from_rotation_y(self.me.yaw) * g.turn * b.rotation().inverse();
        let turn = if turn.w < 0.0 { -turn } else { turn };
        let w = (turn.xyz() * 2.0 * f.spin[0]).clamp_length_max(f.spin[1]);
        let arm = mid - b.center_of_mass();
        let push = (f.force / kg.max(1.0)).min(90.0) * DT;
        b.set_linvel(v + (want - w.cross(arm) - v).clamp_length_max(push) + Vec3::Y * 9.81 * DT, true);
        let spin = b.angvel();
        b.set_angvel(spin + (w - spin).clamp_length_max(40.0 * DT), true);
    }
    /// 哪些部件亮起来，什么颜色、几成
    pub(super) fn reach_glow(&self) -> std::collections::HashMap<usize, ([f32; 3], f32)> {
        let mut out = std::collections::HashMap::new();
        if !self.reach.on {
            return out;
        }
        let beat = 0.5 + 0.10 * (self.time * 5.0).sin();
        let mut lay = |p: Option<usize>, c: [f32; 3], k: f32| {
            if let Some(p) = p.filter(|p| self.sim.parts[*p].alive) {
                out.extend(self.sim.siblings(p).iter().map(|i| (*i, (c, k))));
            }
        };
        let own = if self.reach.meet.is_some() { JOIN } else { HELD };
        lay(self.reach.lit, LIT, beat);
        lay(self.reached(), own, 0.35);
        lay(self.joinable(), JOIN, beat);
        out
    }
    /// 从手到抓着的东西之间一串流过去的光点
    pub(super) fn reach_beam(&self, out: &mut Vec<Extra>) {
        let Some(g) = self.reach.grip.filter(|g| self.sim.parts[g.part].alive) else { return };
        let (Some(from), color) = (self.me.far.map(|p| {
            let o = self.me.pos + Vec3::Y * 0.42;
            o + (p - o).normalize_or_zero() * 0.75
        }), if self.reach.meet.is_some() { JOIN } else { HELD }) else { return };
        let to = self.sim.seen(g.part).translation;
        let l = from.distance(to);
        let n = ((l / 0.22) as usize).clamp(6, 48);
        for k in 0..n {
            let t = ((k as f32 + (self.time * 5.0).fract()) / n as f32).min(1.0);
            // 中间往上拱一点，两股绞着走
            let a = t * l * 3.0 - self.time * 6.0 + (k % 2) as f32 * std::f32::consts::PI;
            let fat = (t * (1.0 - t) * 4.0).sqrt();
            let side = (to - from).normalize_or(Vec3::X).any_orthonormal_vector();
            let up = (to - from).normalize_or(Vec3::X).cross(side);
            let pos = from.lerp(to, t) + Vec3::Y * 0.10 * l * t * (1.0 - t) + (side * a.cos() + up * a.sin()) * 0.05 * fat;
            out.push(Extra { kind: 2, pos, rot: Quat::IDENTITY, size: Vec3::splat(0.012 + 0.012 * fat), color, look: 0, glow: 0.7, t: 20.0, wet: 0.0, char: 0.0, taper: 1.0 });
        }
    }
    /// 画面下方写的按键
    pub(super) fn reach_keys(&self) -> Option<String> {
        if !self.reach.on {
            return None;
        }
        let Some(p) = self.reached() else {
            let apart = if self.reach.lit.is_some_and(|p| self.sim.glued(p)) { "　E 拆开" } else { "" };
            return Some(format!("对准发亮的东西，左键 抓起来{apart}　X 收起隔空手"));
        };
        let join = if self.reach.meet.is_some() { "左键 粘上去" } else { "左键 松手" };
        let apart = if self.sim.glued(p) { "　E 拆开" } else { "" };
        Some(format!("{join}　滚轮 推远拉近　按住右键再按 W A S D 转动{apart}　X 收起"))
    }
}
