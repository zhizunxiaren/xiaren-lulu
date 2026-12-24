//! 玩家的身体：位置、移动、手里的东西和正在用的工具。不管镜头、声音和界面。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::view::render::Extra;
use engine::world::field::ICE_HOLD;
use engine::world::heft::Heft;
use engine::world::sim::*;
use engine::world::touch::Touch;
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::parry::shape::Capsule;
use rapier3d::prelude::{Pose, QueryFilter, RigidBodyHandle};

use super::life::Life;
use super::Input;
use crate::bag::{Bag, Left};
use crate::body::{Body, Pang};
use crate::hero::{Act, Deed, Hero, Plight, Push};
use crate::people::People;
use crate::story::GLIDE;

const EYE: f32 = 0.72;
/// 走、跑和跑开以后再加的速度（米每秒）
const WALK: f32 = 4.2;
const RUN: f32 = 7.0;
const SPRINT: f32 = 1.4;
/// 比这快时往回跑，要先刹住再转身；刹步每秒减多少速度
const RUSH: f32 = 5.0;
const BRAKE: f32 = 45.0;

/// 推东西使得出的最大力气（牛）
const SHOVE: f32 = 1500.0;
/// 圆的不用抬也不用蹭着地，弯腰拿全身去顶，使得上的劲更大
const ROLL: f32 = 2.2;
/// 比这轻的不算推，走过去一碰就让开；公斤
const SLIGHT: f32 = 25.0;
/// 正对着顶住这么久才算推，蹭一下不算；秒
const LEAN: f32 = 0.3;
/// 顶着东西时的样子
#[derive(Default)]
struct Lean {
    /// 顶着哪个刚体，顶了多久
    body: Option<RigidBodyHandle>,
    age: f32,
    /// 手上现在使的力气（牛），慢慢加上去，慢慢收
    force: f32,
    /// 使足了劲还是没动，有多久了
    stall: f32,
}

pub(crate) struct Held {
    pub part: usize,
    pub local: Vec3,
    pub dist: f32,
    /// 长条物体的长轴和薄轴方向
    pub long: Option<(Vec3, Vec3)>,
    /// 端在手边时的大小：朝前的半厚和半高。拖重物、端长条时没有
    pub bulk: Option<Vec2>,
    /// 当工具握着：握的是哪一端由 local 决定，这里是多重多长多硬
    pub wield: Option<Heft>,
    /// 被卡住多久了
    pub stuck: f32,
    /// 拿起来多久了：刚拿起时慢慢收到手边，坛子不会一拽就碎
    pub age: f32,
}
pub struct Player {
    pub pos: Vec3,
    /// 视线方向
    pub yaw: f32,
    pub pitch: f32,
    pub vel: Vec3,
    pub grounded: bool,
    pub swim: bool,
    /// 实际走动的水平速度，被墙挡住时小于 vel
    pub pace: f32,
    /// 一直往前跑了多久，越跑越快，1 为最快
    stride: f32,
    /// 掉头起刹时的速度，没在刹步是 0，前面没地面、这次不滑是 -1
    brake: f32,
    /// 上次跑得快是多久以前：松开前进再按后退，中间隔一两帧也算掉头
    rush: f32,
    /// 身体比脚下高出多少：上台阶那一下平滑过去，腾空时不管
    bob: f32,
    coyote: f32,
    jump: f32,
    /// 体力，1 为满。攀爬时消耗，站稳后恢复
    pub breath: f32,
    /// 攀爬多费力，1 为平常。随难度变
    pub tire: f32,
    /// 吃饱了，这么多秒内体力用得慢
    pub fed: f32,
    pub climb: bool,
    pub glide: bool,
    /// 着火、湿透、发冷这些
    pub state: Body,
    /// 这一步身上受到了什么
    pub felt: Touch,
    /// 刚落地时有多快，算完摔伤就清掉
    pub(crate) fall: f32,
    /// 多怕伤，1 为平常。随难度变
    pub harm: f32,
    pub life: Life,
    pub bag: Bag,
    /// 倒下时留在各处的背包
    pub left: Vec<Left>,
    /// 手上正做的事：什么事、做了多久、一共要多久（秒）
    pub deed: Option<(Deed, f32, f32)>,
    /// 背着多少土（立方米）
    pub soil: f32,
    /// 当前工具
    pub tool: usize,
    /// 正在用工具，剩余秒数
    pub using: f32,
    /// 锤子挥到哪了，1 为收回
    pub swing: f32,
    /// 锤子已经抡起、还没砸下
    pub strike: bool,
    /// 这一下是刨地
    pub dig: bool,
    /// 放电的冷却
    pub zap: f32,
    pub(crate) held: Option<Held>,
    /// 手里攥着绳子：另一头在哪，绳子多长，拴着的东西多重。绷紧以后往外走不动
    pub(crate) leash: Option<(Vec3, f32, f32)>,
    /// 正推着哪个部件，使几成劲
    pub push: Option<(usize, Push)>,
    lean: Lean,
    /// 想走却一点没动，有多久了
    jam: f32,
    pub hero: Hero,
    /// 这一帧画出来的身体
    pub body: Vec<Extra>,
}
impl Player {
    pub fn new(pos: Vec3) -> Player {
        Player {
            pos,
            yaw: 0.0,
            pitch: super::camera::REST,
            vel: Vec3::ZERO,
            grounded: false,
            swim: false,
            pace: 0.0,
            stride: 0.0,
            brake: 0.0,
            rush: 9.0,
            bob: 0.0,
            coyote: 0.0,
            jump: 0.0,
            breath: 1.0,
            tire: 1.0,
            fed: 0.0,
            climb: false,
            glide: false,
            state: Body::default(),
            felt: Touch::default(),
            fall: 0.0,
            harm: 1.0,
            life: Life::default(),
            bag: Bag::default(),
            left: vec![],
            deed: None,
            soil: 0.0,
            tool: 0,
            using: 0.0,
            swing: 1.0,
            strike: false,
            dig: false,
            zap: 0.0,
            held: None,
            leash: None,
            push: None,
            lean: Lean::default(),
            jam: 0.0,
            hero: Hero::new(),
            body: vec![],
        }
    }
    pub fn dir(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        vec3(-s * self.pitch.cos(), self.pitch.sin(), -c * self.pitch.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Y * EYE
    }
    pub fn right(&self) -> Vec3 {
        vec3(self.yaw.cos(), 0.0, -self.yaw.sin())
    }
    /// 身边的水冻住了，或者游到冰边还往前：撑着冰面爬上来，不会被冻在里面动不了
    fn out_of_ice(&mut self, sim: &Sim, want: Vec3, swim: bool, dt: f32) -> bool {
        let f = &sim.field;
        let top = |o: Vec3| {
            let p = self.pos + o;
            let c = f.cell(p.x, p.z).filter(|c| f.ice[*c] >= ICE_HOLD)?;
            let y = f.h[c] + f.depth(c);
            (self.pos.y - 0.87 < y - 0.03 && self.pos.y + 0.85 > y - f.ice[c]).then_some(y)
        };
        let here = top(Vec3::ZERO);
        let ahead = want.normalize_or_zero() * 0.4;
        let to = match here {
            Some(_) => Vec3::ZERO,
            None if swim && top(ahead).is_some() => ahead * 4.0,
            None => return false,
        };
        // 头顶有东西压着就上不去
        if sim.ray(self.pos + Vec3::Y * 0.86, Vec3::Y, 0.15).is_some_and(|h| h.0.is_some()) {
            return false;
        }
        // 旁边有桥板、木桩，直着上去会嵌进去：先往最近的空当挪
        let aside = match here {
            Some(y) => {
                let up = vec3(self.pos.x, y + 0.9, self.pos.z);
                let q = QueryFilter { exclude_rigid_body: sim.held, ..QueryFilter::default().groups(groups(G_PLAYER, G_SOLID)) };
                let free = |o: &Vec3| sim.phys.intersect_shape(Pose::from_translation(up + *o), &Capsule::new_y(0.54, 0.28), q).next().is_none();
                let ring = (0..16).map(|k| Quat::from_rotation_y(k as f32 * 0.7854) * Vec3::X * if k < 8 { 0.3 } else { 0.6 });
                let Some(o) = std::iter::once(Vec3::ZERO).chain(ring).find(free) else { return false };
                o
            }
            None => Vec3::ZERO,
        };
        self.pos += if aside == Vec3::ZERO { to + Vec3::Y * 2.2 } else { aside.normalize() * 1.5 } * dt;
        self.vel = Vec3::ZERO;
        (self.swim, self.grounded, self.climb, self.glide) = (swim, false, false, false);
        true
    }
    /// 身上过了一步：着火、着凉、触电。电着了手里的东西会脱手
    pub fn suffer(&mut self, sim: &Sim) -> Option<Pang> {
        let mut t = sim.touch(self.pos - Vec3::Y * 0.87, 1.7);
        if let Some(h) = self.held.as_ref().filter(|h| sim.parts[h.part].alive) {
            t.shock = t.shock.max(sim.live_hand(h.part, self.pos - Vec3::Y * 0.87));
        }
        self.bag.guard.shield(&mut t);
        let pang = self.state.step(&t, sim.lib(), 1.7, DT);
        if self.life.down <= 0.0 {
            self.state.wound(&t, sim.lib(), 1.7, DT, self.harm);
            if pang == Some(Pang::Jolt) {
                self.state.blow(0.16 * self.harm);
            }
        }
        self.felt = t;
        if self.state.stiff() {
            self.held = None;
        }
        pang
    }
    /// 头顶着桥板、脚踩着斜坡，两头一夹哪边都挪不动：只要那边真有空当，就放人挪出来
    fn squeeze(&mut self, sim: &Sim, want: Vec3, q: QueryFilter, dt: f32) {
        let to = want.normalize_or_zero();
        let thin = Capsule::new_y(0.54, 0.28);
        let free = |o: Vec3| sim.phys.intersect_shape(Pose::from_translation(self.pos + o), &thin, q).next().is_none();
        if let Some(y) = [0.0, -0.03, 0.03].into_iter().find(|y| free(to * 0.05 + Vec3::Y * *y)) {
            self.pos += (to * 1.5 * dt).clamp_length_max(0.05) + Vec3::Y * y;
        }
    }
    /// 走一帧：移动、跳、游泳、推东西。落地的那一帧返回 true。shove 是爆炸之类推来的速度
    pub fn walk(&mut self, sim: &mut Sim, people: &People, i: &Input, shove: Vec3, dt: f32) -> bool {
        let f = vec3(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let want = (f * i.fwd + self.right() * i.side).clamp_length_max(1.0) * if self.state.stiff() { 0.0 } else { 1.0 };
        let feet = self.pos - Vec3::Y * 0.87;
        let deep = sim.field.level(self.pos.x, self.pos.z).map_or(0.0, |l| l.0 - feet.y);
        let swim = deep > 0.95;
        self.fed -= dt;
        if self.out_of_ice(sim, want, swim, dt) {
            return false;
        }
        // 面朝陡壁按住空格：往上爬
        let to = want.normalize_or_zero();
        let wall = |h: f32| {
            let hit = sim.ray(self.pos + Vec3::Y * h, to, 0.85)?;
            let still = hit.0.is_none_or(|p| sim.is_fixed(p));
            (still && hit.2.y < 0.62 && hit.2.dot(to) < -0.3).then_some(hit.2)
        };
        let tired = self.breath < if self.climb { 0.0 } else { 0.12 };
        let free = i.jump && !tired && !swim && self.held.is_none() && to != Vec3::ZERO && self.vel.y < 3.4;
        let (low, high) = if free { (wall(-0.45), wall(0.45)) } else { (None, None) };
        self.climb = high.is_some() || low.is_some() && (self.climb || self.pace < 0.6);
        // 在空中往下掉时按住空格：张开滑翔布
        let drop = self.pos.y - sim.ground(self.pos.x, self.pos.z).max(0.0);
        let can = i.jump && !self.grounded && !swim && !self.climb && self.held.is_none() && sim.happened.contains(GLIDE);
        self.glide = can && (self.glide && drop > 1.3 || self.vel.y < -1.5 && drop > 2.2);
        if self.climb {
            self.breath -= self.tire * (1.0 - self.bag.guard.climb) * dt / if self.fed > 0.0 { 16.0 } else { 8.0 };
        } else if (self.grounded || swim) && self.push.is_none() {
            self.breath = (self.breath + dt / 2.5 * self.state.wind()).min(1.0);
        }
        // 站稳了一直跑，两三秒后放开步子；停下、拐急弯就从头来
        let steady = i.run && want.length() > 0.5 && self.pace > RUN * 0.55 && want.dot(self.vel) > -0.1;
        if self.grounded || !steady {
            self.stride = (self.stride + if steady { dt / 2.5 } else { -dt * 3.0 }).clamp(0.0, 1.0);
        }
        let sp = if self.glide { 8.0 } else if swim { 2.0 } else if i.run { RUN + SPRINT * self.stride } else { WALK } * (1.0 - (deep * 0.4).clamp(0.0, 0.4)) * self.state.pace() * self.bag.pace();
        self.swim = swim;
        // 起步快、收步更快，空中只能微调
        let k = if !self.grounded && !swim { if want.length() > 0.1 { 4.5 } else { 1.5 } } else if want.length() > 0.1 { 11.0 } else { 16.0 };
        let (rate, k) = (k, 1.0 - (-dt * k).exp());
        let was = self.vel;
        // 刚离开边缘还能跳；落地前一瞬按跳也算数
        self.coyote = if self.grounded { 0.12 } else { self.coyote - dt };
        self.jump = if i.jump { if self.jump > -1.0 { self.jump - dt } else { self.jump } } else { 0.13 };
        let run = vec3(was.x, 0.0, was.z);
        let speed = run.length();
        self.rush = if speed.min(self.pace) > RUSH { 0.0 } else { self.rush + dt };
        // 高速掉头：脚先蹬住，沿原方向匀减速滑一小步，刹停了才朝新方向加速。慢走和拐弯不受影响
        let hold = self.grounded && !swim && !self.climb && !self.glide && !i.jump && want.length() > 0.5;
        let back = want.dot(run) < -0.5 * want.length() * speed;
        if !hold || want.dot(run) > 0.0 {
            self.brake = 0.0;
        } else if self.brake == 0.0 && back && self.rush < 0.1 && speed > 2.0 {
            // 滑出去会踩空就记成负数，这次掉头从头到尾都不滑
            self.brake = if self.firm(sim, run / speed, speed * speed / (2.0 * BRAKE)) { speed } else { -1.0 };
        }
        let stop = if self.brake > 0.0 { (speed / BRAKE).min(dt) } else { 0.0 };
        let slow = run * (1.0 - BRAKE * stop / speed.max(1e-3));
        let slid = (run + slow) * 0.5 * stop;
        // 刹停后这一帧剩下的时间照常加速
        let (rest, k) = if stop > 0.0 { (dt - stop, 1.0 - (-(dt - stop) * rate).exp()) } else { (dt, k) };
        let go = slow + (want * sp - slow) * k;
        (self.vel.x, self.vel.z) = (go.x, go.z);
        if stop < dt && self.brake > 0.0 {
            self.brake = 0.0;
        }
        // 这一帧实际走过的路按速度变化的过程算，不按最后的速度算，所以每秒多少帧走出来都一样
        let mut slip = slid + want * sp * rest + (slow - want * sp) * (k / rate) - go * dt;
        slip.y = 0.0;
        if let Some((from, len, _)) = self.leash {
            let out = self.pos - from;
            let u = vec3(out.x, 0.0, out.z).normalize_or_zero();
            let tight = ((out.length() - len) / 0.4).clamp(0.0, 1.0);
            self.vel -= u * self.vel.dot(u).max(0.0) * tight;
            slip -= u * slip.dot(u).max(0.0) * tight;
        }
        if let Some((out, over, v)) = self.tow(sim) {
            // 拖着重东西走不快：手抓着它，离远了就只能跟着它的速度
            let tight = (over / 0.4).clamp(0.0, 1.0);
            self.vel -= out * (self.vel.dot(out) - v.max(0.0)).max(0.0) * tight;
            slip -= out * slip.dot(out).max(0.0) * tight;
        }
        if self.lean(sim, want, swim, dt) {
            // 推着东西走：跟在它后头，不从旁边滑过去
            slip = Vec3::ZERO;
        }
        if swim {
            let up = if i.jump { 2.0 } else { (deep - 1.15) * 2.5 };
            self.vel.y += (up - self.vel.y) * (1.0 - (-dt * 5.0).exp());
        } else if self.coyote > 0.0 && i.jump && self.jump > 0.0 {
            self.vel.y = 5.2;
            self.jump = -2.0;
            self.coyote = 0.0;
        } else if self.grounded {
            self.vel.y = self.vel.y.max(-1.0);
        }
        if !swim && !self.climb && !self.glide {
            // 下落比上升快，松开跳跃键就跳得矮
            let g = if self.vel.y < 0.0 { 18.0 } else if i.jump { 13.0 } else { 24.0 };
            self.vel.y -= g * dt;
            slip.y = if self.grounded && self.vel.y < 0.0 { 0.0 } else { g * dt * dt * 0.5 };
        }
        if self.climb {
            slip = Vec3::ZERO;
            let k = 1.0 - (-dt * 12.0).exp();
            // 快到顶时多给一把劲，翻上去
            let up = if high.is_some() { 2.1 } else { 2.9 };
            self.vel.y += (up - self.vel.y) * k;
            let v = to * if high.is_some() { 0.8 } else { 1.8 };
            self.vel.x += (v.x - self.vel.x) * k;
            self.vel.z += (v.z - self.vel.z) * k;
        } else if self.glide {
            // 火上方的热气会把人托起来
            let lift = sim.nav.fires.iter().filter(|f| f.y < self.pos.y && self.pos.y - f.y < 26.0 && vec2(f.x - self.pos.x, f.z - self.pos.z).length() < 3.5).count();
            let v = if lift > 0 { (1.5 + lift as f32).min(6.0) } else { -1.7 };
            self.vel.y += (v - self.vel.y) * (1.0 - (-dt * if lift > 0 { 2.5 } else { 6.0 }).exp());
        }
        self.vel += shove;
        let cc = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.02),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(0.38),
                min_width: CharacterLength::Absolute(0.15),
                include_dynamic_bodies: true,
            }),
            snap_to_ground: (self.vel.y <= 0.0 && !swim && !self.glide).then_some(CharacterLength::Absolute(0.25)),
            max_slope_climb_angle: 0.95,
            ..Default::default()
        };
        // 角色只和地形、硬物体碰撞；手里的东西不挡自己
        let g = groups(G_PLAYER, G_TERRAIN | G_SOLID);
        let mut q = QueryFilter::default().groups(g);
        if let Some(h) = &self.held {
            q = q.exclude_rigid_body(sim.parts[h.part].body);
        }
        let shape = Capsule::new_y(0.55, 0.30);
        let ph = &mut sim.phys;
        let mut hits = vec![];
        let mv = {
            let qp = ph.broad_phase.as_query_pipeline(ph.narrow_phase.query_dispatcher(), &ph.bodies, &ph.colliders, q);
            cc.move_shape(dt, &qp, &shape, &Pose::from_translation(self.pos), self.vel * dt + slip, |c| hits.push(c))
        };
        // 人推东西的力气有上限：轻的推得动，重的推不动，也不会一碰就碎
        let mut done = vec![];
        for c in &hits {
            let Some(h) = ph.colliders.get(c.handle).and_then(|k| k.parent()) else { continue };
            let n = c.hit.normal1 * c.translation_remaining.dot(c.hit.normal1).signum();
            let stand = n.y < -0.5;
            let b = &mut ph.bodies[h];
            if !b.is_dynamic() || done.contains(&(h, stand)) {
                continue;
            }
            done.push((h, stand));
            if !stand && self.push.is_some() && self.lean.body == Some(h) {
                continue;
            }
            if stand {
                // 站在上面就是压上体重
                b.apply_impulse_at_point(Vec3::NEG_Y * 420.0 * dt, self.pos - Vec3::Y * 0.85, true);
                continue;
            }
            let to = vec3(n.x, 0.0, n.z).normalize_or_zero();
            // 跑得再快，碰到东西也只按小跑的劲推，坛子罐子不会一撞就碎
            let gap = self.vel.dot(to).min(5.0) * 0.9 - b.linvel().dot(to);
            if gap > 0.0 {
                let mut at = self.pos + to * 0.3;
                at.y = at.y.min(b.center_of_mass().y - 0.15);
                b.apply_impulse_at_point(to * (gap * b.mass()).min(850.0 * dt), at, true);
            }
        }
        if mv.translation.y.abs() < (self.vel.y * dt).abs() * 0.5 && self.vel.y > 0.0 {
            self.vel.y = 0.0;
        }
        let landed = mv.grounded && !self.grounded && self.vel.y < -4.0;
        if landed {
            self.fall = -self.vel.y;
        }
        self.pos += mv.translation;
        // 一步迈上台阶时身体慢慢跟上去；走斜坡和腾空时身体就在脚上面
        let (up, along) = (mv.translation.y, vec2(mv.translation.x, mv.translation.z).length());
        let stair = self.grounded && mv.grounded && up.abs() > along * 1.2 + 0.02;
        self.bob = ((self.bob - if stair { up } else { 0.0 }) * (-14.0 * dt).exp()).clamp(-0.3, 0.3);
        let real = vec2(mv.translation.x, mv.translation.z).length() / dt.max(1e-4);
        self.pace += (real - self.pace) * (1.0 - (-14.0 * dt).exp());
        self.grounded = mv.grounded;
        self.jam = if want.length() > 0.1 && mv.translation.length() < 0.1 * dt { self.jam + dt } else { 0.0 };
        if self.jam > 0.25 {
            self.squeeze(sim, want, q, dt);
        }
        // 和人贴得太近时互相让开，但不能被挤进墙和桥板里
        for n in &people.npcs {
            let d = self.pos - n.pos;
            let l = vec2(d.x, d.z).length();
            if l < 0.58 && d.y.abs() < 1.4 {
                let out = vec3(d.x, 0.0, d.z).normalize_or(Vec3::X) * (0.58 - l) * 0.35;
                let q = q.groups(groups(G_PLAYER, G_SOLID));
                let shut = sim.phys.intersect_shape(Pose::from_translation(self.pos + out), &Capsule::new_y(0.54, 0.28), q).next().is_some();
                if !shut {
                    self.pos += out;
                }
            }
        }
        // 掉出地形时送回地面
        let floor = sim.ground(self.pos.x, self.pos.z) + 0.85;
        if self.pos.y < floor {
            self.pos.y = floor;
            self.vel.y = self.vel.y.max(0.0);
            self.grounded = true;
        }
        landed
    }
    /// 使足了劲顶了一秒还是推不动，只在满一秒的那一帧是真
    pub(super) fn beaten(&self, dt: f32) -> bool {
        self.lean.stall >= 1.0 && self.lean.stall - dt < 1.0
    }
    /// 正对着沉东西往前走就是推。推着的时候把人的速度改成跟着它走，返回 true
    fn lean(&mut self, sim: &mut Sim, want: Vec3, swim: bool, dt: f32) -> bool {
        let able = self.grounded && !swim && !self.climb && self.held.is_none() && self.leash.is_none() && want.length() > 0.5 && self.jump > 0.0;
        let to = want.normalize_or_zero();
        let Some((part, at, out, gap)) = able.then(|| self.facing(sim, to)).flatten() else {
            // 松开以后劲慢慢收，画面上不会一帧有一帧无
            self.lean.force *= (-12.0 * dt).exp();
            self.lean.age = 0.0;
            match &mut self.push {
                Some((_, p)) if self.lean.force > 60.0 => p.hard = (self.lean.force / SHOVE).min(1.0),
                _ => (self.push, self.lean) = (None, Lean::default()),
            }
            return false;
        };
        let h = sim.parts[part].body;
        if self.lean.body != Some(h) {
            self.lean = Lean { body: Some(h), ..Default::default() };
            self.push = None;
        }
        self.lean.age += dt;
        if self.lean.age < LEAN {
            return false;
        }
        let kg = sim.body_mass(part);
        let round = self.rolls(sim, part);
        let (lo, hi) = sim.siblings(part).iter().map(|i| sim.part_aabb(*i)).fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let b = &mut sim.phys.bodies[h];
        // 越重越慢；推着推着没力气了，也慢下来
        let pace = (1.9 * (110.0 / kg).powf(0.35)).clamp(0.45, 2.2) * want.length();
        let v = b.linvel().dot(to);
        let all = SHOVE * if round { ROLL } else { 1.0 };
        let most = all * if self.breath < 0.08 { 0.45 } else { 1.0 };
        let short = pace - v;
        // 一点点加劲，直到它动起来；它自己滚快了就不推
        let l = &mut self.lean;
        l.force = (l.force + (short * kg * 5.0).clamp(-all * 6.0, all * 2.5) * dt).clamp(0.0, most);
        let f = (l.force + short * kg * 4.0).clamp(0.0, most);
        // 圆的往高处推，一推就滚；方的压低了推，不会翻
        let mid = b.center_of_mass();
        let y = if round { (hi.y - 0.1).min(self.pos.y + 0.35).max(mid.y) } else { (mid.y - 0.12).max(lo.y + 0.05).min(self.pos.y + 0.3) };
        b.apply_impulse_at_point(to * f * dt, vec3(mid.x, y, mid.z), true);
        // 手扶着两边：不让它往旁边溜、原地打转
        let side = b.linvel() - to * v;
        let grip = (1.0 - (-6.0 * dt).exp()) * kg;
        b.apply_impulse((-vec3(side.x, 0.0, side.z) * grip).clamp_length_max(250.0 * dt), true);
        let spin = b.angvel();
        b.set_angvel(vec3(spin.x, spin.y * (-5.0 * dt).exp(), spin.z), true);
        let hard = (l.force.max(f * 0.5) / most).min(1.0);
        l.stall = if hard > 0.95 && v.abs() < 0.05 { l.stall + dt } else { 0.0 };
        let was = self.push.map_or(0.0, |p| p.1.hard);
        self.push = Some((part, Push { hard: was + (hard - was) * (1.0 - (-10.0 * dt).exp()), at, out }));
        self.breath = (self.breath - self.tire * hard * hard * dt / if self.fed > 0.0 { 24.0 } else { 12.0 }).max(0.0);
        // 人离它一臂以内跟着走；圆的容易偏，脚下慢慢挪到正后面
        let follow = v.clamp(0.0, pace * 1.2) + ((gap - 0.03) * 6.0).clamp(0.0, 1.0);
        let off = vec3(mid.x - self.pos.x, 0.0, mid.z - self.pos.z);
        let off = if round { off - to * off.dot(to) } else { Vec3::ZERO };
        let go = to * follow + (off * 4.0).clamp_length_max(0.8);
        (self.vel.x, self.vel.z) = (go.x, go.z);
        true
    }
    /// 正前方一步以内顶着的沉东西：部件、手该放的地方、那一面朝人的方向、还差多远贴上
    fn facing(&self, sim: &Sim, to: Vec3) -> Option<(usize, Vec3, Vec3, f32)> {
        // 已经在推的，离开一点也还算
        let on = self.push.is_some();
        let reach = if on { 0.45 } else { 0.12 };
        let side = vec3(-to.z, 0.0, to.x);
        let mut best: Option<(usize, Vec3, Vec3, f32)> = None;
        let mut met = 0;
        for x in [0.0, -0.16, 0.16] {
            for y in [0.25, -0.1, -0.4] {
                let Some((Some(i), at, n)) = sim.ray(self.pos + side * x + Vec3::Y * y, to, 0.32 + reach) else { continue };
                if !sim.parts[i].alive || sim.is_fixed(i) || best.is_some_and(|b| sim.parts[b.0].body != sim.parts[i].body) {
                    continue;
                }
                let out = vec3(n.x, 0.0, n.z).normalize_or_zero();
                // 只有正对着才算，斜着蹭过去不算
                if out.dot(-to) < if on { 0.55 } else { 0.8 } {
                    continue;
                }
                met += 1;
                let gap = (at - self.pos).dot(to) - 0.32;
                if best.is_none_or(|b| gap < b.3 - 0.02) {
                    best = Some((i, at, out, gap));
                }
            }
        }
        let b = best.filter(|_| met >= 2)?;
        let h = sim.parts[b.0].body;
        // 门这类装在轴上的照旧一碰就开
        let loose = sim.phys.impulse_joints.attached_joints(h).next().is_none();
        (loose && sim.body_mass(b.0) >= SLIGHT).then_some(b)
    }
    /// 圆的，能滚：球，或者躺倒的桶
    fn rolls(&self, sim: &Sim, part: usize) -> bool {
        let all = sim.siblings(part);
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for i in all {
            let (a, b) = sim.part_aabb(*i);
            (lo, hi) = (lo.min(a), hi.max(b));
        }
        let ball = all.iter().any(|i| matches!(sim.parts[*i].geo, Shape::Sph));
        ball && all.len() == 1
    }
    /// 正拖着重东西：从它指向人的方向、手臂多伸出去了多少、它朝人这边走得多快
    fn tow(&self, sim: &Sim) -> Option<(Vec3, f32, f32)> {
        let h = self.held.as_ref().filter(|h| sim.parts[h.part].alive && sim.body_mass(h.part) >= super::hands::LIGHT)?;
        let d = self.pos - sim.pose(h.part).transform_point(h.local);
        let out = vec3(d.x, 0.0, d.z);
        let u = out.normalize_or_zero();
        let v = sim.phys.bodies.get(sim.parts[h.part].body)?.linvel().dot(u);
        Some((u, out.length() - h.dist - 0.6, v))
    }
    /// 沿 d 滑出 far 米，一路上脚下都有地面，也不是深水。崖边、板头、屋顶边掉头不能滑
    fn firm(&self, sim: &Sim, d: Vec3, far: f32) -> bool {
        let feet = self.pos.y - 0.87;
        let mut y = feet;
        let n = ((far + 0.25) / 0.12).ceil();
        (1..=n as usize).all(|k| {
            // 板子之间的细缝不算空
            [0.0, 0.07, -0.07].iter().any(|o| {
                let go = (far + 0.25) * k as f32 / n + o;
                let p = self.pos + d * go;
                let Some((_, at, _)) = sim.ray(vec3(p.x, y + 0.45, p.z), Vec3::NEG_Y, 0.85) else { return false };
                let wet = sim.field.level(p.x, p.z).map_or(0.0, |l| l.0 - at.y);
                y = at.y;
                // 缓坡和台阶可以，陡坡不行
                wet < 0.6 && feet - at.y < 0.1 + 0.45 * go
            })
        })
    }
    /// 交给身体动画的姿态。target 是准星指着的点
    pub fn act(&self, sim: &Sim, target: Vec3) -> Act {
        let held = self.held.as_ref().map(|h| sim.seen(h.part).transform_point(h.local));
        // 攥着绳子：手朝绳子那头伸，绷得越紧越吃力
        let rope = self.leash.map(|(from, len, kg)| {
            let d = from - self.pos;
            let tight = ((d.length() - len) / 0.2).clamp(0.0, 1.0);
            (self.pos + d.normalize_or_zero() * 0.55 - Vec3::Y * 0.05, kg.max(40.0) * tight)
        });
        let held = held.or(rope.map(|r| r.0));
        // 顶着墙时腿只小步挪，身体仍然转向要去的方向
        let v = vec2(self.vel.x, self.vel.z).length();
        let slip = if v > 0.7 && self.pace < v * 0.75 { (self.pace / v).max(0.7 / v) } else { 1.0 };
        Act {
            feet: vec3(self.pos.x, self.pos.y + self.bob - 0.87, self.pos.z),
            vel: self.vel * vec3(slip, 1.0, slip),
            grounded: self.coyote > 0.04,
            swim: self.swim,
            look_yaw: self.yaw,
            pitch: self.pitch,
            tool: self.tool,
            using: self.using > 0.0,
            swing: self.swing.min(1.0),
            held,
            grip: self.held.as_ref().map(|h| {
                let (p, q) = (sim.seen(h.part), &sim.parts[h.part]);
                (p.translation, p.rotation, engine::content::geom::half_extents(&q.geo, q.size * q.scale))
            }),
            // 有柄、单手拿得动的
            wield: self.held.as_ref().is_some_and(|h| h.wield.is_some()),
            load: self.held.as_ref().map_or(rope.map_or(0.0, |r| r.1), |h| sim.body_mass(h.part)),
            target,
            glide: self.glide,
            climb: self.climb,
            brake: (self.brake > 0.0).then(|| (1.0 - v / self.brake).clamp(0.0, 1.0)),
            push: self.push.map(|p| p.1),
            plight: plight(&self.state),
            deed: self.deed.map(|(d, t, all)| (d, (t / all).min(1.0))),
        }
    }
}
/// 身体状况交给动作和外观
pub(super) fn plight(b: &Body) -> Plight {
    Plight { burn: b.burn, wet: b.wet, cold: b.cold, hot: b.hot, shock: b.shock, choke: b.choke, hurt: b.hurt }
}
