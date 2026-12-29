//! 玩家的身体：位置、移动、手里的东西和正在用的工具。不管镜头、声音和界面。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::view::render::Extra;
use engine::world::heft::Heft;
use engine::world::legs::{self, FEET, HERO};
use engine::world::sim::*;
use engine::world::touch::Touch;
use rapier3d::prelude::{QueryFilter, RigidBodyHandle};

use super::life::Life;
use super::feel::Feel;
use super::Input;
use crate::bag::{Bag, Left};
use crate::body::{Body, Pang};
use crate::hero::{Act, Deed, Hero, Plight, Push};
use crate::people::People;

const EYE: f32 = 0.72;

/// 推东西使得出的最大力气（牛）
const SHOVE: f32 = 1500.0;
/// 圆的不用抬也不用蹭着地，弯腰拿全身去顶，使得上的劲更大
const ROLL: f32 = 2.2;
/// 比这轻的不算推，走过去一碰就让开；公斤
const SLIGHT: f32 = 25.0;
/// 正对着顶住这么久才算推，蹭一下不算；秒
const LEAN: f32 = 0.3;
/// 朝向没转过这么多（余弦，三度左右）就算在直着推
const STRAIGHT: f32 = 0.9985;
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
    /// 正朝哪边推，推起来的时候它偏在人的右手边多少米
    line: Option<(Vec3, f32)>,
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
    /// 正端着锅往外倒，倒了多久
    pub tip: Option<f32>,
    /// 是一面大布：双手举过头顶，风大了会把人带起来
    pub sail: Option<super::fly::Sail>,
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
    pub(super) coyote: f32,
    jump: f32,
    /// 上一帧空格按着没有
    press: bool,
    /// 体力，1 为满。攀爬时消耗，站稳后恢复
    pub breath: f32,
    /// 攀爬多费力，1 为平常。随难度变
    pub tire: f32,
    /// 吃饱了，这么多秒内体力用得慢
    pub fed: f32,
    /// 累垮了：要等体力全满才能再冲刺、攀爬
    pub spent: bool,
    pub climb: bool,
    /// 贴着的墙；顶着墙走了多久；松手以后还要多久才会再贴上去
    pub(crate) cling: Option<super::climb::Cling>,
    pub(super) lean_on: f32,
    pub(super) off: f32,
    pub glide: bool,
    pub(crate) flight: super::fly::Flight,
    /// 张开着的滑翔布
    pub(crate) cloth: Option<super::fly::Sail>,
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
    /// 上一下还没收回来就又按了，先记着，收回来马上抡：还记多久，是不是刨地
    pub again: Option<(f32, bool)>,
    /// 这一串是按住左键或右键连着抡的，松开就停
    pub on: bool,
    /// 砸实了顿一下，还要顿多久（秒）
    pub jolt: f32,
    /// 放电的冷却
    pub zap: f32,
    pub(crate) held: Option<Held>,
    /// 隔空手伸向哪里
    pub(super) far: Option<Vec3>,
    /// 刚放下的东西，手还扶着往下送：哪一件、扶了多久
    pub(crate) ease: Option<(usize, f32)>,
    /// 手里攥着绳子：另一头在哪，绳子多长，拴着的东西多重。绷紧以后往外走不动
    pub(crate) leash: Option<(Vec3, f32, f32)>,
    /// 手里攥着的风筝线
    pub(crate) line: Option<super::line::Line>,
    /// 正推着哪个部件，使几成劲
    pub push: Option<(usize, Push)>,
    lean: Lean,
    /// 想走却一点没动，有多久了
    jam: f32,
    pub hero: Hero,
    /// 这一帧画出来的身体
    pub body: Vec<Extra>,
}
/// 躺着的圆柱：滚筒、带轮的轴
fn lies(sim: &Sim, i: usize) -> bool {
    matches!(sim.parts[i].geo, Shape::Cyl(_)) && sim.pose(i).rotation.mul_vec3(Vec3::Y).y.abs() < 0.5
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
            press: false,
            breath: 1.0,
            tire: 1.0,
            fed: 0.0,
            spent: false,
            climb: false,
            cling: None,
            lean_on: 0.0,
            off: 0.0,
            glide: false,
            flight: Default::default(),
            cloth: None,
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
            again: None,
            on: false,
            jolt: 0.0,
            swing: 1.0,
            strike: false,
            dig: false,
            zap: 0.0,
            held: None,
            far: None,
            ease: None,
            leash: None,
            line: None,
            push: None,
            lean: Lean::default(),
            jam: 0.0,
            hero: Hero::new(),
            body: vec![],
        }
    }
    /// 身子朝着哪边（弧度）：爬墙时对着墙，飞着时顺着布，平常是人脸朝的方向
    pub(super) fn front(&self) -> f32 {
        match (&self.cling, self.wing().filter(|w| w.aloft > 0.0)) {
            (Some(c), _) => c.out.x.atan2(c.out.z),
            (_, Some(w)) => w.yaw,
            _ => self.hero.yaw,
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
    /// 身边的水冻住了，或者游到、蹚到冰边还往前：撑着冰面爬上来，不会被冻在里面动不了
    fn out_of_ice(&mut self, sim: &Sim, want: Vec3, swim: bool, dt: f32) -> bool {
        let f = &sim.field;
        let top = |o: Vec3| {
            let p = self.pos + o;
            let c = f.cell(p.x, p.z).filter(|c| f.holds(*c))?;
            let y = f.h[c] + f.depth(c);
            (self.pos.y - FEET < y - 0.03 && self.pos.y + 0.85 > y - f.ice[c].max(f.crust(c))).then_some(y)
        };
        let here = top(Vec3::ZERO);
        // 站在齐腰的水里，冰面高过一步也迈不上去。冰缘被身子顶着，要探到半米多
        let go = want.normalize_or_zero();
        let floor = f.ground(self.pos.x, self.pos.z);
        let edge = [0.4, 0.75].into_iter().any(|r| top(go * r).is_some_and(|y| swim || y - floor > 0.4));
        let to = match here {
            Some(_) => Vec3::ZERO,
            None if edge => go * 1.6,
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
                let free = |o: &Vec3| legs::fits(sim, up + *o, q);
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
        let mut t = sim.touch(self.pos - Vec3::Y * FEET, 1.7);
        if let Some(h) = self.held.as_ref().filter(|h| sim.parts[h.part].alive) {
            t.shock = t.shock.max(sim.live_hand(h.part, self.pos - Vec3::Y * FEET));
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
    /// 走一帧：移动、跳、游泳、推东西。落地的那一帧返回 true。shove 是爆炸之类推来的速度
    pub fn walk(&mut self, sim: &mut Sim, people: &People, i: &Input, feel: &Feel, shove: Vec3, dt: f32) -> bool {
        let w = &feel.walk;
        let f = vec3(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let want = (f * i.fwd + self.right() * i.side).clamp_length_max(1.0) * if self.state.stiff() { 0.0 } else { 1.0 };
        let (deep, swim) = legs::depth(sim, self.pos);
        self.fed -= dt;
        if self.out_of_ice(sim, want, swim, dt) {
            return false;
        }
        let mut tap = i.jump && !self.press;
        self.press = i.jump;
        let hang = self.scale(sim, i, want, &mut tap, swim, &feel.climb, dt);
        self.climb = hang.is_some();
        // 爬到没力气的那一刻就算累垮，不能身子蹭着崖壁又缓过来
        self.spent |= self.breath <= 0.0;
        self.unfurl(sim, i, tap, swim);
        // 冲刺、在水里猛划都费体力；站稳或漂着不使劲就慢慢缓过来
        let hard = i.run && !self.spent && want.length() > 0.5 && (self.grounded || swim) && self.push.is_none() && self.held.is_none();
        if hard && (swim || self.pace > w.speed) {
            let long = if self.fed > 0.0 { 2.0 } else { 1.0 };
            self.breath -= self.tire * dt / (if swim { w.stroke } else { w.wind } * long);
        } else if (self.grounded && !self.slides(sim) || swim) && !self.climb && self.push.is_none() {
            self.breath = (self.breath + dt / w.rest * self.state.wind()).min(1.0);
        }
        // 用光了就累垮，全缓过来才能再使劲
        self.breath = self.breath.max(0.0);
        self.spent = self.breath <= 0.0 || self.spent && self.breath < 1.0;
        let running = i.run && !self.spent;
        // 站稳了一直跑，两三秒后放开步子；停下、拐急弯就从头来
        let steady = running && want.length() > 0.5 && self.pace > w.run * 0.55 && want.dot(self.vel) > -0.1;
        if self.grounded || !steady {
            self.stride = (self.stride + if steady { dt / 2.5 } else { -dt * 3.0 }).clamp(0.0, 1.0);
        }
        // 被布带在半空时脚使不上劲，怎么走由风力算。攥着风筝线也一样：重量、风和绳子的拉力由世界每步算好了
        let sail = !swim && self.wing().is_some_and(|s| s.open);
        let line = !swim && self.line.is_some();
        let aloft = (sail || line) && !self.grounded;
        let sp = if swim { if running { w.dash } else { w.swim } } else if running { w.run + w.sprint * self.stride } else { w.speed * if self.spent { w.spent } else { 1.0 } } * (1.0 - (deep * 0.4).clamp(0.0, 0.4)) * self.state.pace() * self.bag.pace();
        self.swim = swim;
        // 起步快、收步更快，空中只能微调
        let k = if !self.grounded && !swim { if want.length() > 0.1 { w.air } else { 1.5 } } else if want.length() > 0.1 { w.start } else { w.stop };
        let k = if aloft { 1e-3 } else { k };
        let (rate, k) = (k, 1.0 - (-dt * k).exp());
        let was = self.vel;
        // 刚离开边缘还能跳；落地前一瞬按跳也算数
        self.coyote = if self.grounded { w.late } else { self.coyote - dt };
        self.jump = if i.jump { if self.jump > -1.0 { self.jump - dt } else { self.jump } } else { w.early };
        let run = vec3(was.x, 0.0, was.z);
        let speed = run.length();
        self.rush = if speed.min(self.pace) > w.rush { 0.0 } else { self.rush + dt };
        // 高速掉头：脚先蹬住，沿原方向匀减速滑一小步，刹停了才朝新方向加速。慢走和拐弯不受影响
        let hold = self.grounded && !swim && !self.climb && !self.glide && !i.jump && want.length() > 0.5;
        let back = want.dot(run) < -0.5 * want.length() * speed;
        if !hold || want.dot(run) > 0.0 {
            self.brake = 0.0;
        } else if self.brake == 0.0 && back && self.rush < 0.1 && speed > 2.0 {
            // 滑出去会踩空就记成负数，这次掉头从头到尾都不滑
            self.brake = if self.firm(sim, run / speed, speed * speed / (2.0 * w.brake)) { speed } else { -1.0 };
        }
        let stop = if self.brake > 0.0 { (speed / w.brake).min(dt) } else { 0.0 };
        let slow = run * (1.0 - w.brake * stop / speed.max(1e-3));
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
        // 架子挂住了：站在地上就走不开，退回来绕过去
        let snag = self.sail().filter(|_| self.grounded).and_then(|s| Some((s.snag?, 0.5, 0.0)));
        if let Some((from, len, _)) = self.leash.or(snag) {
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
            let up = if i.jump { 2.0 } else { legs::float(deep) };
            self.vel.y += (up - self.vel.y) * (1.0 - (-dt * 5.0).exp());
        } else if self.coyote > 0.0 && !self.climb && i.jump && self.jump > 0.0 {
            self.vel.y = w.jump;
            self.jump = -2.0;
            self.coyote = 0.0;
        } else if self.grounded {
            self.vel.y = self.vel.y.max(-1.0);
        }
        if sail && aloft {
            self.fly(sim, want, &feel.fly, dt);
        } else if line {
            if self.grounded {
                self.vel.y = self.vel.y.max(0.0);
            }
        } else if !swim && !self.climb {
            // 下落比上升快，松开跳跃键就跳得矮
            let g = if self.vel.y < 0.0 { w.gravity[2] } else if i.jump { w.gravity[0] } else { w.gravity[1] };
            self.vel.y -= g * dt;
            slip.y = if self.grounded && self.vel.y < 0.0 { 0.0 } else { g * dt * dt * 0.5 };
        }
        if !aloft {
            self.bear(sim, want, dt);
        }
        if let Some(h) = &hang {
            slip = Vec3::ZERO;
            self.vel = self.vel.lerp(h.vel, 1.0 - (-dt * 18.0).exp());
        }
        self.vel += shove;
        // 手里的东西不挡自己
        let mut q = legs::solid();
        if let Some(h) = &self.held {
            q = q.exclude_rigid_body(sim.parts[h.part].body);
        }
        let drag = self.line.as_ref().map_or(Vec3::ZERO, |l| l.slide);
        let mv = HERO.step(sim, self.pos, (self.vel + drag) * dt + slip, self.vel.y <= 0.0 && !swim && !self.glide && !aloft && !self.climb, dt, q);
        // 正在推的那件有自己的推法，不再吃碰撞这一下
        legs::shove(sim, &mv.hits, self.pos, self.vel, dt, self.lean.body.filter(|_| self.push.is_some()));
        if mv.by.y.abs() < (self.vel.y * dt).abs() * 0.5 && self.vel.y > 0.0 {
            self.vel.y = 0.0;
        }
        if aloft && dt > 0.0 {
            // 飞着撞上墙、树、陡坡：撞掉多少速度，身上就挨多重，和摔下来一样算
            let left = mv.by / dt;
            let lost = vec2(self.vel.x - left.x, self.vel.z - left.z).length();
            if lost > 1.0 {
                self.fall = self.fall.max(if lost > 10.0 { lost } else { 0.0 });
                (self.vel.x, self.vel.z) = (left.x, left.z);
            }
        }
        // 贴着陡壁往下蹭，身子碰着崖面不算摔到地上
        let ground = mv.grounded && !(self.climb && self.vel.y < -4.0 && !sim.ray(self.pos, -Vec3::Y, 1.6).is_some_and(|h| h.2.y > 0.62));
        let landed = ground && !self.grounded && self.vel.y < -4.0;
        if landed {
            self.fall = self.fall.max(-self.vel.y);
        }
        self.pos += mv.by;
        // 一步迈上台阶时身体慢慢跟上去；走斜坡和腾空时身体就在脚上面
        let (up, along) = (mv.by.y, vec2(mv.by.x, mv.by.z).length());
        let stair = self.grounded && mv.grounded && up.abs() > along * 1.2 + 0.02;
        self.bob = ((self.bob - if stair { up } else { 0.0 }) * (-14.0 * dt).exp()).clamp(-0.3, 0.3);
        let real = vec2(mv.by.x, mv.by.z).length() / dt.max(1e-4);
        self.pace += (real - self.pace) * (1.0 - (-14.0 * dt).exp());
        // 张着布正往上走时蹭到树枝、屋檐，不算落了地
        self.grounded = ground && !(self.vel.y > 0.8 && self.wing().is_some_and(|s| s.open));
        self.jam = if want.length() > 0.1 && !self.climb && mv.by.length() < 0.1 * dt { self.jam + dt } else { 0.0 };
        if self.jam > 0.25 {
            self.pos += legs::squeeze(sim, self.pos, want, dt, q).unwrap_or(Vec3::ZERO);
        }
        if self.jam > 1.0 {
            // 使了一秒的劲还在原地：真卡死了就钻出来
            self.pos += legs::wriggle(sim, self.pos, q).unwrap_or(Vec3::ZERO);
            self.jam = 0.5;
        }
        // 和人贴得太近时互相让开，但不能被挤进墙和桥板里
        for n in &people.npcs {
            let d = self.pos - n.pos;
            let l = vec2(d.x, d.z).length();
            if l < 0.58 && d.y.abs() < 1.4 {
                let out = vec3(d.x, 0.0, d.z).normalize_or(Vec3::X) * (0.58 - l) * 0.35;
                let q = q.groups(groups(G_PLAYER, G_SOLID));
                if legs::fits(sim, self.pos + out, q) {
                    self.pos += out;
                }
            }
        }
        // 掉出地形时送回地面
        if let Some(y) = legs::sunk(self.pos.y, sim.ground(self.pos.x, self.pos.z)) {
            self.pos.y = y;
            self.vel.y = self.vel.y.max(0.0);
            self.grounded = true;
        }
        self.log_flight(sim, dt);
        landed
    }
    /// 使足了劲顶了一秒还是推不动，只在满一秒的那一帧是真
    pub(super) fn beaten(&self, dt: f32) -> bool {
        self.lean.stall >= 1.0 && self.lean.stall - dt < 1.0
    }
    /// 正对着沉东西往前走就是推。推着的时候把人的速度改成跟着它走，返回 true
    fn lean(&mut self, sim: &mut Sim, want: Vec3, swim: bool, dt: f32) -> bool {
        let able = self.grounded && !swim && !self.climb && self.held.is_none() && self.leash.is_none() && self.line.is_none() && want.length() > 0.5 && self.jump > 0.0;
        let to = want.normalize_or_zero();
        let Some((part, at, out, gap)) = able.then(|| self.facing(sim, to)).flatten() else {
            // 松开以后劲慢慢收，画面上不会一帧有一帧无
            self.lean.force *= (-12.0 * dt).exp();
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
        self.steer(sim, part, to, dt);
        if self.lean.age < LEAN {
            return false;
        }
        sim.shed(part);
        let kg = sim.body_mass(part);
        let round = self.rolls(sim, part);
        let barrel = lies(sim, part);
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
        // 手扶着两边，不让它原地打转
        let spin = b.angvel();
        // 躺着滚的轴，两只手扶着推，慢慢把它带正，朝人使劲的方向滚
        let aim = if barrel { (-out).cross(to).y.asin().clamp(-0.35, 0.35) * 2.0 } else { 0.0 };
        let firm = if barrel { 40.0 } else { 5.0 };
        b.set_angvel(vec3(spin.x, aim + (spin.y - aim) * (-firm * dt).exp(), spin.z), true);
        let hard = (l.force.max(f * 0.5) / most).min(1.0);
        l.stall = if hard > 0.95 && v.abs() < 0.05 { l.stall + dt } else { 0.0 };
        // 推着走的时候，每四分之一秒把垫在前面的碎冰压碎一回
        let grind = (l.age * 4.0) as u32 > ((l.age - dt) * 4.0) as u32;
        let was = self.push.map_or(0.0, |p| p.1.hard);
        self.push = Some((part, Push { hard: was + (hard - was) * (1.0 - (-10.0 * dt).exp()), at, out }));
        self.breath = (self.breath - self.tire * hard * hard * dt / if self.fed > 0.0 { 24.0 } else { 12.0 }).max(0.0);
        // 人离它一臂以内跟着走；圆的容易偏，脚下慢慢挪到正后面
        let follow = v.clamp(0.0, pace * 1.2) + ((gap - 0.03) * 6.0).clamp(0.0, 1.0);
        let off = vec3(mid.x - self.pos.x, 0.0, mid.z - self.pos.z);
        let off = if round {
            off - to * off.dot(to)
        } else if barrel {
            // 手扶在轴的正中，不顺着轴滑到一头去
            let along = Vec3::Y.cross(out);
            along * off.dot(along)
        } else {
            Vec3::ZERO
        };
        let go = to * follow + (off * 4.0).clamp_length_max(0.8);
        (self.vel.x, self.vel.z) = (go.x, go.z);
        if grind {
            sim.grind(part);
        }
        true
    }
    /// 两手扶着，不让它往旁边溜：刚推起来时在哪条线上，直着推就一直在那条线上
    fn steer(&mut self, sim: &mut Sim, part: usize, to: Vec3, dt: f32) {
        let kg = sim.body_mass(part);
        let (round, barrel) = (self.rolls(sim, part), lies(sim, part));
        let plump = !barrel && matches!(sim.parts[part].geo, Shape::Cyl(_));
        let b = &mut sim.phys.bodies[sim.parts[part].body];
        let right = vec3(-to.z, 0.0, to.x);
        let off = (b.center_of_mass() - self.pos).dot(right);
        let (dir, line) = match self.lean.line {
            // 立着的圆桶圆罐顶偏了会越来越偏，慢慢扶到正前面
            Some((d, x)) if d.dot(to) > STRAIGHT => (d, if plump { x - x.clamp(-0.3 * dt, 0.3 * dt) } else { x }),
            _ => (to, off),
        };
        self.lean.line = Some((dir, line));
        // 滚着的由脚下去跟
        let back = if round || barrel { 0.0 } else { ((line - off) * 5.0).clamp(-0.4, 0.4) };
        // 刚撞上的那一下是连人带身子顶过去的，最容易把它顶歪，扶得要紧
        let (firm, most) = if self.lean.age < LEAN { (20.0, 800.0) } else { (6.0, 250.0) };
        let slip = back - b.linvel().dot(right);
        b.apply_impulse(right * (slip * kg * (1.0 - (-firm * dt).exp())).clamp(-most * dt, most * dt), true);
    }
    /// 正前方一步以内顶着的沉东西：部件、手该放的地方、那一面朝人的方向、还差多远贴上
    fn facing(&self, sim: &Sim, to: Vec3) -> Option<(usize, Vec3, Vec3, f32)> {
        // 已经在推的，离开一点也还算
        let on = self.push.is_some();
        // 被脚边的零碎挡住、走不到跟前，就伸手去够
        let reach = if on { 0.45 } else if self.pace < 0.3 { 0.35 } else { 0.12 };
        let side = vec3(-to.z, 0.0, to.x);
        let mut best: Option<(usize, Vec3, Vec3, f32)> = None;
        let mut met = 0;
        for x in [0.0, -0.16, 0.16] {
            for y in [0.25, -0.1, -0.4] {
                let Some((Some(i), at, n)) = sim.ray(self.pos + side * x + Vec3::Y * y, to, 0.32 + reach) else { continue };
                // 脚边的零碎不算，看它后面那件沉的
                if !sim.parts[i].alive || sim.is_fixed(i) || sim.body_mass(i) < SLIGHT || best.is_some_and(|b| sim.parts[b.0].body != sim.parts[i].body) {
                    continue;
                }
                let out = vec3(n.x, 0.0, n.z).normalize_or_zero();
                // 只有正对着才算，斜着蹭过去不算。正中间那条已经正对着了，两边的宽一点：圆罐子两侧本来就斜着
                if out.dot(-to) < if on || lies(sim, i) || x != 0.0 && best.is_some() { 0.55 } else { 0.8 } {
                    continue;
                }
                met += 1;
                let gap = (at - self.pos).dot(to) - 0.32;
                if best.is_none_or(|b| gap < b.3 - 0.02) {
                    best = Some((i, at, out, gap));
                }
            }
        }
        // 矮的圆球只有正中那一条够得着，两边都擦着它的肩过去
        let b = best.filter(|b| met >= 2 || met == 1 && self.rolls(sim, b.0))?;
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
        let feet = self.pos.y - FEET;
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
        // 举着大布时两只手握在哪，由 Hero::sail 说
        let one = self.held.as_ref().filter(|h| h.sail.is_none());
        let held = one.map(|h| sim.seen(h.part).transform_point(h.local));
        // 攥着绳子：手朝绳子那头伸，绷得越紧越吃力
        let rope = self.leash.map(|(from, len, kg)| {
            let d = from - self.pos;
            let tight = ((d.length() - len) / 0.2).clamp(0.0, 1.0);
            (self.pos + d.normalize_or_zero() * 0.55 - Vec3::Y * 0.05, kg.max(40.0) * tight)
        });
        // 隔空抓着东西：两手朝它伸出去
        let far = self.far.map(|p| self.pos + Vec3::Y * 0.42 + (p - self.pos - Vec3::Y * 0.42).normalize_or_zero() * 0.62);
        let held = held.or(rope.map(|r| r.0)).or(far);
        // 顶着墙时腿只小步挪，身体仍然转向要去的方向
        let v = vec2(self.vel.x, self.vel.z).length();
        let slip = if v > 0.7 && self.pace < v * 0.75 { (self.pace / v).max(0.7 / v) } else { 1.0 };
        Act {
            feet: vec3(self.pos.x, self.pos.y + self.bob - FEET, self.pos.z),
            vel: self.vel * vec3(slip, 1.0, slip),
            grounded: self.coyote > 0.04,
            swim: self.swim,
            look_yaw: self.yaw,
            pitch: self.pitch,
            tool: self.tool,
            using: self.using > 0.0,
            swing: self.swing.min(1.0),
            held,
            grip: one.map(|h| girth(sim, h.part)),
            // 有柄、单手拿得动的
            wield: self.held.as_ref().is_some_and(|h| h.wield.is_some()),
            load: one.map_or(rope.map_or(0.0, |r| r.1), |h| sim.body_mass(h.part)),
            target,
            glide: self.glide,
            climb: self.climb,
            wall: self.cling.map(|c| c.out),
            brake: (self.brake > 0.0).then(|| (1.0 - v / self.brake).clamp(0.0, 1.0)),
            push: self.push.map(|p| p.1),
            plight: plight(&self.state),
            deed: self.deed.map(|(d, t, all)| (d, (t / all).min(1.0))),
        }
    }
}
/// 手里这件东西整个有多大：中心、朝向、半边长。箱子由几块板拼成，要按整只箱子算
pub(super) fn girth(sim: &Sim, part: usize) -> (Vec3, Quat, Vec3) {
    let own = sim.seen(part);
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for i in sim.siblings(part) {
        let (p, q) = (own.inverse() * sim.seen(*i), &sim.parts[*i]);
        let e = engine::content::geom::half_extents(&q.geo, q.size * q.scale);
        let r = Mat3::from_quat(p.rotation);
        let e = r.x_axis.abs() * e.x + r.y_axis.abs() * e.y + r.z_axis.abs() * e.z;
        (lo, hi) = (lo.min(p.translation - e), hi.max(p.translation + e));
    }
    (own.transform_point((lo + hi) / 2.0), own.rotation, (hi - lo) / 2.0)
}
/// 身体状况交给动作和外观
pub(super) fn plight(b: &Body) -> Plight {
    Plight { burn: b.burn, wet: b.wet, cold: b.cold, hot: b.hot, shock: b.shock, choke: b.choke, hurt: b.hurt }
}
