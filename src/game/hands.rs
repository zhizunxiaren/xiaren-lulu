//! 手和工具：抓起、端着、扔出、锤砸、放电、放置、从锅里舀。
//! 只通过引擎公开的操作改变世界，结果由物理和化学决定。
use engine::base::math::*;
use engine::content::matter::{Break, Phase};
use engine::world::sim::{groups, DT, G_SOLID, G_TERRAIN};
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::prelude::QueryFilter;

use super::camera::Aim;
use super::cues::Cue;
use super::fly::Sail;
use super::player::Held;
use super::{Game, Input};
use crate::hero::Deed;

/// 一把粉有多少公斤
const HANDFUL: f32 = 1.5;
/// 比这轻的端得起来（公斤），再重只能拖。木箱约 115
pub(super) const LIGHT: f32 = 130.0;
/// 一顿吃下多少千卡，吃饱了顶多少秒
const MEAL: f32 = 800.0;
const FULL: f32 = 240.0;
/// 扶着易碎的东西往下送，一秒最多几米
const SETTLE: f32 = 0.7;
/// 平常的东西往下送得快些
const LOWER: f32 = 2.2;
/// 端着锅倒一次要多久（秒），前七成翻过去，后面端正
const POUR: f32 = 1.4;
/// 端着东西时，东西表面和身体中轴之间留多少：身体半径加一点空
const GAP: f32 = 0.42;

/// 端着东西时手上有多大的力气（牛）
const ARM: f32 = 2500.0;
/// 双手举着大布时的力气（牛）
const HOIST: f32 = 700.0;
/// 快碰到别的东西时收多快（米/秒²），贴上去时还剩多快（米/秒）
const BRAKE: f32 = 12.0;
const GENTLE: f32 = 0.3;

impl Held {
    /// 最近能收到哪（沿准星方向的距离）
    fn near(&self) -> f32 {
        match self.bulk {
            Some(b) => (GAP + b.x - 0.25).clamp(0.3, 4.0),
            None if self.long.is_some() => 0.6,
            None => 1.1,
        }
    }
}
impl Game {
    /// 手里的东西烧没了、碎了或进了锅，就当作已经松手
    pub(super) fn check_held(&mut self) {
        if self.me.held.as_ref().is_some_and(|h| !self.sim.parts[h.part].alive) {
            self.me.held = None;
            self.sim.held = None;
        }
    }
    /// 松手放下。端得动的由手送下去，太沉的本来就没离地
    fn let_down(&mut self) {
        let Some(p) = self.me.held.take().map(|h| h.part) else { return };
        self.me.ease = (self.sim.body_mass(p) < LIGHT).then_some((p, 0.0));
    }
    /// 放下的东西，手扶着送到地上才松开，不是从腰那么高撒手。玻璃这类一摔就碎的送得更慢
    fn set_down(&mut self) {
        let Some((i, t)) = self.me.ease else { return };
        // 手够不着了就只好让它掉下去
        let far = self.sim.pos(i) - self.me.pos;
        let gone = !self.sim.parts[i].alive || self.me.held.is_some() || far.y < -1.6 || vec2(far.x, far.z).length() > 4.0;
        // 落稳了，或者掉下去够不着了，才撒手；举得高也一路扶到底
        let slow = !gone && t > 0.2 && self.sim.phys.bodies[self.sim.parts[i].body].linvel().length() < 0.05;
        self.me.ease = (!gone && !slow && t < 5.0).then_some((i, t + DT));
        if !gone {
            // 快挨着地时更慢，是搁上去，不是磕上去
            let room = self.brake(i, Vec3::NEG_Y * 1.2).map_or(1.2, |(_, most)| (most - GENTLE).powi(2) / (2.0 * BRAKE));
            let frail = |j: &usize| self.sim.lib().get(self.sim.parts[*j].mat).brk == Break::Shatter;
            let most = if self.sim.siblings(i).iter().any(frail) { (0.12 + 2.0 * room).min(SETTLE) } else { (0.5 + 5.0 * room).min(LOWER) };
            let b = &mut self.sim.phys.bodies[self.sim.parts[i].body];
            let v = b.linvel();
            b.set_linvel(vec3(v.x * 0.9, v.y.max(-most), v.z * 0.9), true);
            b.set_angvel(b.angvel() * 0.9, true);
        }
    }
    pub(super) fn carry(&mut self) {
        self.set_down();
        self.fit_hand();
        let Some(h) = &self.me.held else { return };
        let i = h.part;
        if !self.sim.parts[i].alive || self.sim.is_fixed(i) {
            self.me.held = None;
            return;
        }
        if h.sail.is_some() {
            return self.raise();
        }
        let m = self.sim.body_mass(i);
        let at = self.sim.pose(i).transform_point(h.local);
        let mut to = self.cam.origin(&self.me) + self.me.dir() * h.dist;
        let mut low = 0.3f32;
        if let Some(b) = h.bulk {
            // 收在手边时正对身体、整个低于准星；推出去以后慢慢对上准星
            let k = (1.0 - (h.dist - h.near()) / 1.2).clamp(0.0, 1.0);
            let (f, r) = (vec3(-self.me.yaw.sin(), 0.0, -self.me.yaw.cos()), self.me.right());
            to -= r * ((to - self.me.pos).dot(r) * 0.7 * k);
            to.y -= 0.22f32.max((b.y + 0.10) * k);
            // 低头抬头都不穿进身体
            to += f * (GAP + b.x - (to - self.me.pos).dot(f)).max(0.0);
            low = low.max((b.y + 0.05) * k);
        } else if h.wield.is_some() {
            // 握在右手边
            let f = vec3(-self.me.yaw.sin(), 0.0, -self.me.yaw.cos());
            to = self.me.pos + f * 0.42 + self.me.right() * 0.30 + Vec3::Y * 0.12;
        } else if self.cam.third {
            // 稍低于准星，不挡视线
            to.y -= 0.22;
        }
        // 往外倒的时候举高一点，锅沿不压着倒出来的东西
        if h.tip.is_some() {
            low += 0.45;
        }
        // 低头时也不往地里按
        to.y = to.y.max(self.sim.field.ground(to.x, to.z) + low);
        // 对着一口锅、一只桶，锅沿或里头的东西顶着放不进去：抬到上面，松手正好落在里头
        if h.bulk.is_some() && m < LIGHT && self.over_pot(to) && !self.fits(i, to - at) {
            to.y += (1..=6).map(|n| n as f32 * 0.15).find(|up| self.fits(i, to - at + Vec3::Y * *up)).unwrap_or(0.0);
        }
        let d = to - at;
        // 被门框、树枝挂住了：手边有空位就直接拿过来
        let stuck = if d.length() > if m < LIGHT { 1.2 } else { 0.7 } { h.stuck + DT } else { 0.0 };
        if stuck > 0.35 && m < LIGHT && self.clear(to) && self.fits(i, d) {
            let b = &mut self.sim.phys.bodies[self.sim.parts[i].body];
            let p = b.translation() + d;
            b.set_translation(p, true);
            b.set_linvel(self.me.vel, true);
            if let Some(h) = &mut self.me.held {
                h.stuck = 0.0;
            }
            return;
        }
        if let Some(h) = &mut self.me.held {
            h.stuck = stuck;
            h.age += DT;
        }
        let Some(h) = &self.me.held else { return };
        // 猛一转身时东西跟得慢，等一会儿再算脱手
        if h.stuck > 0.8 && d.length() > if h.long.is_some() { 4.5 } else { 3.2 } {
            self.me.held = None;
            return;
        }
        // 使足了劲也不动，就松手说一声
        if m >= LIGHT && h.stuck > 1.5 && self.sim.phys.bodies[self.sim.parts[i].body].linvel().length() < 0.05 {
            self.me.held = None;
            self.say("太沉了，拖不动");
            return;
        }
        let poise = self.poise();
        let steady = self.steady(i);
        // 端着东西的人看见前面有墙会收着点；长条那一头伸得远，顾不过来
        let room = if m < LIGHT && h.wield.is_none() && h.long.is_none() { self.brake(i, d) } else { None };
        let part = &self.sim.parts[i];
        let b = &mut self.sim.phys.bodies[part.body];
        b.wake_up(true);
        if m < LIGHT {
            // 轻的东西跟着手走，手只有这么大的力气
            // 越轻收得越利落，沉的慢慢上手
            let deft = 1.0 - (m / 60.0).min(1.0);
            let want = (d * (11.0 + 5.0 * deft)).clamp_length_max((2.5 + 1.5 * deft + h.age * (16.0 + 14.0 * deft)).min(9.0 + 2.0 * deft));
            // 只收朝着墙去的那一份，贴着边滑过去不受影响
            let want = room.map_or(want, |(n, most)| want - n * (want.dot(n) - most).max(0.0));
            let v = b.linvel();
            b.set_linvel(v + (want - v).clamp_length_max(ARM / m * DT), true);
            let w = match h.long {
                // 长条顺着视线端平，一头伸向前方，方便搭桥和进门
                Some((l, _)) if h.wield.is_some() => {
                    let a = b.rotation() * part.local.rotation * l;
                    let w = a.any_orthonormal_vector();
                    let turn = a.cross(poise);
                    // 正好反着时随便挑一边转过来
                    let turn = if a.dot(poise) < -0.95 { w } else { turn.normalize_or_zero() * a.angle_between(poise) };
                    let quick = if self.me.swing < 1.0 { (26.0, 24.0) } else { (12.0, 9.0) };
                    (turn * quick.0).clamp_length_max(quick.1)
                }
                Some((l, t)) => {
                    let f = vec3(-self.me.yaw.sin(), (self.me.pitch * 0.35).clamp(-0.3, 0.3), -self.me.yaw.cos()).normalize();
                    let r = b.rotation() * part.local.rotation;
                    let (a, c) = (r * l, r * t);
                    let up = (Vec3::Y - f * f.y).normalize();
                    let c = if c.dot(up) < 0.0 { -c } else { c };
                    ((a.cross(f) + if a.dot(f) < -0.9 { Vec3::Y * 0.5 } else { Vec3::ZERO }) * 7.0 + f * c.cross(up).dot(f) * 7.0).clamp_length_max(6.0)
                }
                None => steady.unwrap_or(b.angvel() * 0.86),
            };
            b.set_angvel(w, true);
        } else {
            // 重的东西只能拖
            let f = (d * 900.0 - b.linvel() * 160.0).clamp_length_max(700.0);
            b.apply_impulse_at_point(f * DT, at, true);
        }
    }
    /// 松开举着的大布：站着时扶它落地，半空里直接撒手
    fn let_go(&mut self) {
        if self.me.aloft() {
            self.me.held = None;
            return;
        }
        self.let_down();
    }
    /// 双手举着一面大布：架子跟着手走、跟着手转。它自己撞上东西时把人也带住
    fn raise(&mut self) {
        if self.me.swim {
            self.me.held = None;
            return self.say("掉进水里，松开了架子");
        }
        let Some(h) = &mut self.me.held else { return };
        let Some(s) = &mut h.sail else { return };
        h.age += DT;
        let b = &mut self.sim.phys.bodies[self.sim.parts[h.part].body];
        let at = b.position().transform_point(s.grip);
        let d = s.hands(self.me.pos) - at;
        s.snag = (d.length() > 0.5).then_some(at - (s.hands(self.me.pos) - self.me.pos));
        h.stuck = if d.length() > 1.6 && h.age > 2.5 { h.stuck + DT } else { 0.0 };
        if h.stuck > 0.6 {
            self.me.held = None;
            return self.say("架子卡住了，脱了手");
        }
        // 刚拿起来时慢慢举过头顶
        let ease = (h.age / 0.5).min(1.0);
        let turn = s.turn() * b.rotation().inverse();
        let turn = if turn.w < 0.0 { -turn } else { turn };
        // 转得太急，翼尖甩出去的风会把布扯破
        let fast = if h.age < 3.0 { 1.6 } else { 3.2 };
        let arm = at - b.center_of_mass();
        // 先往上提，离了地再挪过来，不贴着地拖
        let lift = (1.0 - (d.y - 0.3).max(0.0) / 0.6).clamp(0.0, 1.0);
        // 也是离了地再转身，翼尖不在地上扫
        let w = (turn.xyz() * 2.0 * 18.0).clamp_length_max(fast * if h.age < 1.0 { lift } else { 1.0 });
        let d = if h.age < 1.0 { vec3(d.x * lift, d.y, d.z * lift) } else { d };
        let mut to = (d * 18.0).clamp_length_max(3.0 + 9.0 * ease);
        if h.age < 2.5 {
            // 挪过来也不能猛拽，迎面的风会把布扯破
            let flat = vec2(to.x, to.z).clamp_length_max(3.0);
            to = vec3(flat.x, to.y, flat.y);
        }
        let v = self.me.vel + to;
        // 绕着手转，不是绕着自己的重心转
        b.wake_up(true);
        // 手只有这么大的力气：撞上杆子、树枝时架子会让开，不会硬顶到折断
        let (was, spin) = (b.linvel(), b.angvel());
        b.set_linvel(was + (v - w.cross(arm) - was).clamp_length_max(HOIST / b.mass() * DT), true);
        b.set_angvel(spin + (w - spin).clamp_length_max(1.5), true);
        if self.me.aloft() && d.length() > 0.35 {
            // 翼尖挂住了：人吊在架子上，被它拽住
            self.me.vel += (-d * 6.0 - self.me.vel * 1.5) * DT;
        }
    }
    /// 手里端着的敞口锅：装东西的那一件
    pub(super) fn pan(&self, i: usize) -> Option<usize> {
        self.sim.siblings(i).iter().copied().find(|j| self.sim.parts[*j].mix.as_ref().is_some_and(|x| x.open))
    }
    /// 端着敞口的锅，口一直朝上，免得走两步就洒了；倒的时候往前翻过去。返回该怎么转
    fn steady(&self, i: usize) -> Option<Vec3> {
        let h = self.me.held.as_ref().filter(|_| self.sim.body_mass(i) < LIGHT)?;
        let up = self.sim.pose(self.pan(i)?).rotation * Vec3::Y;
        let f = vec3(-self.me.yaw.sin(), 0.0, -self.me.yaw.cos());
        let to = if h.tip.is_some_and(|t| t < POUR * 0.7) { (f - Vec3::Y * 0.5).normalize() } else { Vec3::Y };
        let turn = if up.dot(to) < -0.95 { f.cross(Vec3::Y) } else { up.cross(to).normalize_or_zero() * up.angle_between(to) };
        Some((turn * 8.0).clamp_length_max(5.0))
    }
    /// 往 d 的方向送，前面有东西挡着时朝哪边、最多走多快：留得出刹住的距离，贴上去时是轻轻放
    pub(super) fn brake(&self, i: usize, d: Vec3) -> Option<(Vec3, f32)> {
        let phys = &self.sim.phys;
        let body = self.sim.parts[i].body;
        let dir = d.try_normalize()?;
        let f = QueryFilter::default().groups(groups(u32::MAX, G_TERRAIN | G_SOLID)).exclude_rigid_body(body);
        let o = ShapeCastOptions { max_time_of_impact: 1.2, stop_at_penetration: false, ..Default::default() };
        let hits = phys.bodies[body].colliders().iter().filter_map(|c| {
            let c = &phys.colliders[*c];
            let hit = phys.cast_shape(c.position(), dir, c.shape(), o, f)?.1;
            let n = c.rotation() * hit.normal2;
            let toward = n.dot(dir);
            (toward.abs() > 0.05).then(|| (n * toward.signum(), hit.time_of_impact * toward.abs()))
        });
        hits.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, x)| (n, GENTLE + (2.0 * BRAKE * x).sqrt()))
    }
    /// 从眼睛到那儿有没有墙隔着：隔着墙的空位拿不过去
    fn clear(&self, to: Vec3) -> bool {
        let eye = self.me.eye();
        let d = to - eye;
        d.length() < 0.1 || self.sim.ray_past(self.sim.held, eye, d.normalize(), d.length()).is_none()
    }
    /// 这个位置正下方是不是一件盛得了东西的家伙
    fn over_pot(&self, at: Vec3) -> bool {
        let hit = self.sim.ray_past(self.sim.held, at + Vec3::Y * 0.9, Vec3::NEG_Y, 1.8).and_then(|h| h.0);
        hit.is_some_and(|i| self.sim.parts[i].mix.is_some())
    }
    /// 整个物体平移 d 之后会不会撞到别的东西
    fn fits(&self, i: usize, d: Vec3) -> bool {
        let phys = &self.sim.phys;
        let body = self.sim.parts[i].body;
        let f = QueryFilter::default().groups(groups(u32::MAX, G_TERRAIN | G_SOLID)).exclude_rigid_body(body);
        phys.bodies[body].colliders().iter().all(|c| {
            let c = &phys.colliders[*c];
            let mut p = *c.position();
            p.translation += d;
            phys.intersect_shape(p, c.shape(), f).next().is_none()
        })
    }
    /// 传送玩家时把手里的东西一起带走（检查脚本用）
    pub fn bring(&mut self) {
        let to = self.cam.origin(&self.me) + self.me.dir() * 1.6;
        if let Some(h) = &self.me.held {
            let b = &mut self.sim.phys.bodies[self.sim.parts[h.part].body];
            b.set_translation(to, true);
            b.set_linvel(Vec3::ZERO, true);
        }
    }
    /// 抱着一堆粉：抓一把往前撒，剩下的还抱着
    fn sprinkle(&mut self, i: usize, dir: Vec3) {
        let at = self.sim.pos(i) + dir * 0.5;
        self.sim.fling(i, HANDFUL, at, dir * 6.0 + Vec3::Y * 1.5);
        if !self.sim.parts[i].alive {
            self.me.held = None;
        }
        self.me.hero.throw();
    }
    pub(super) fn use_tool(&mut self, i: &Input) {
        let (eye, dir) = (self.cam.origin(&self.me), self.me.dir());
        if self.me.sail().is_some() {
            // 两只手都占着；在半空只有按 E 才松手，免得误点
            if i.take && self.me.aloft() {
                self.me.fold();
            } else if i.take || i.lmb_down && !self.me.aloft() {
                self.let_go();
            }
            return;
        }
        match self.me.tool {
            0 => {
                if i.wheel != 0.0 {
                    if let Some(h) = &mut self.me.held {
                        h.dist = (h.dist + i.wheel * 0.3).clamp(h.near(), 4.0);
                    }
                }
                if let Some(h) = &mut self.me.held {
                    h.tip = h.tip.map(|t| t + DT).filter(|t| *t < POUR);
                }
                if let Some(h) = &self.me.held {
                    if i.rmb_down && h.tip.is_none() && self.pan(h.part).is_some_and(|j| self.sim.parts[j].mix.as_ref().is_some_and(|x| x.mass() > 0.05)) {
                        if let Some(h) = &mut self.me.held {
                            h.tip = Some(0.0);
                        }
                    } else if h.tip.is_some() {
                    } else if i.rmb_down {
                        let p = h.part;
                        if self.sim.powdery(p) {
                            return self.sprinkle(p, dir);
                        }
                        let m = self.sim.body_mass(p);
                        let v = (13.0 * (14.0 / m.max(1.0)).sqrt()).clamp(2.5, 13.0);
                        // 东西端在准星下面，出手时抬高一点，让它落在准星指着的地方；太远的就扔到哪算哪
                        let to = self.aim(14.0).map_or(eye + dir * 14.0, |a| a.at) - self.sim.pos(p);
                        let near = to.length() < 0.8 || to.dot(dir) < 0.0;
                        let (dir, rise) = if near { (dir, 1.2) } else { (to.normalize(), 4.9 * (to.length() / v).min(0.9)) };
                        let b = &mut self.sim.phys.bodies[self.sim.parts[p].body];
                        b.set_linvel(dir * v + Vec3::Y * rise, true);
                        self.me.held = None;
                        self.me.hero.throw();
                        // 越沉的甩出去身子晃得越厉害
                        self.fx.shake = self.fx.shake.max(0.04 + 0.10 * (m / 80.0).min(1.0));
                    } else if h.wield.is_some() {
                        self.wield(i);
                    } else if i.lmb_down {
                        self.let_down();
                    }
                } else if i.lmb_down {
                    self.grab();
                }
            }
            1 if !self.me.strike => {
                if let Some(dig) = self.again(i, 0.8) {
                    (self.me.swing, self.me.strike, self.me.dig) = (0.0, true, dig);
                }
            }
            1 if self.me.dig && self.me.swing > 0.48 => {
                (self.me.strike, self.me.dig) = (false, false);
                self.dig(self.shift);
            }
            1 if self.me.swing > 0.48 => {
                // 锤头落到身前的那一刻才算砸中
                self.me.strike = false;
                let front = self.me.pos + dir * 1.3;
                if self.wild.hurt(front, 1.5, 75.0) {
                    self.fx.shake = self.fx.shake.max(0.12);
                }
                if self.sever(3.4) {
                    self.cue(Cue::Snap);
                    return;
                }
                match self.aim(3.4) {
                    Some(Aim { part: Some(p), at, .. }) => {
                        let mat = self.sim.parts[p].mat;
                        let set = self.set_in(p);
                        let hit = self.sim.tool_hit(p, at, dir);
                        self.after_blow(mat, set, hit);
                        self.thump(1.0);
                    }
                    _ => self.cue(Cue::Miss),
                }
            }
            5 if i.lmb_down && self.me.zap <= 0.0 => {
                self.me.zap = 0.35;
                let a = self.aim(26.0);
                let at = a.as_ref().map_or(eye + dir * 14.0, |a| a.at);
                self.sim.tool_zap(self.muzzle(), at, a.and_then(|a| a.part));
                self.wild.hurt(at, 1.6, 140.0);
                self.wild.scare(at, 22.0);
            }
            6 => {
                if i.wheel != 0.0 {
                    let n = self.front.placeable.len() as i32;
                    self.front.place = (self.front.place as i32 - i.wheel.signum() as i32).rem_euclid(n) as usize;
                }
                if i.lmb_down {
                    if let Some(a) = self.aim(9.0) {
                        let n = self.front.placeable[self.front.place].0.clone();
                        // 对着墙放时往外让开，免得嵌进墙里
                        let mut p = a.at + Vec3::Y * 0.03;
                        if a.n.y < 0.6 {
                            let away = vec3(a.n.x, 0.0, a.n.z).normalize_or(-dir);
                            p += away * 0.6;
                            p.y = p.y.min(self.sim.field.ground(p.x, p.z) + 1.2);
                        }
                        match self.sim.spawn_asset(&n, p, self.me.yaw) {
                            Ok(_) => self.cue(Cue::Place),
                            Err(e) => self.say(e),
                        }
                    }
                }
                if i.rmb_down {
                    if let Some(p) = self.aim(9.0).and_then(|a| a.part) {
                        // 固定物整件移走，散件只移走眼前这一块
                        for j in self.sim.siblings(p).to_vec() {
                            self.sim.remove(j);
                        }
                        self.sim.rebuild();
                    }
                }
            }
            _ => {}
        }
        if i.stow {
            self.stow();
        }
        if i.take && self.facing().is_none() {
            if let Some(k) = self.left_near() {
                self.regain(k);
            } else if self.eat() {
            } else if self.me.held.is_some() {
                self.let_down();
            } else if self.take_line() {
            } else if !self.take_out() && !self.drink() {
                self.grab();
            }
        }
    }
    /// 锤子的另一头：刨开地面、砸开冰；fill 时把背着的土填回去
    fn dig(&mut self, fill: bool) {
        let Some(mut a) = self.aim(3.6) else { return };
        // 填土时对着躺在地上的东西，就填在它那儿，把它埋起来；冒气的泥也盖得住
        let floor = self.sim.ground(a.at.x, a.at.z);
        if fill && a.at.y - floor < 0.6 && a.part.is_some_and(|i| !self.sim.is_fixed(i) || self.sim.lib().get(self.sim.parts[i].mat).seeps.is_some()) {
            a = Aim { part: None, at: a.at.with_y(floor), ..a };
        }
        if a.part.is_some() {
            self.refuse();
            return self.say("这不是地面，刨不动");
        }
        self.fx.shake = self.fx.shake.max(0.10);
        if self.sim.crack(a.at, 1.0) {
            self.cue(Cue::Ice);
            return;
        }
        if fill {
            if self.me.soil < 0.4 {
                return self.say("没有土可填，先挖一些");
            }
            self.me.soil += self.sim.reshape(a.at, 1.3, 0.5);
        } else {
            self.me.soil = (self.me.soil + self.sim.reshape(a.at, 1.3, -0.65)).min(12.0);
        }
        self.me.soil = self.me.soil.max(0.0);
        self.fx.dust(a.at, 9);
        self.cue(Cue::Dig);
    }
    /// 对着水面喝几口：喘匀了气，嗓子里的烟也压下去
    fn drink(&mut self) -> bool {
        let Some(a) = self.aim(2.6).filter(|a| a.part.is_none()) else { return false };
        let f = &self.sim.field;
        let Some((_, c)) = f.level(a.at.x, a.at.z).filter(|l| (l.0 - a.at.y).abs() < 0.1) else { return false };
        let Some(m) = f.main_liquid(c).filter(|m| self.sim.lib().get(*m).name == "water") else { return false };
        if f.t[c] > 55.0 {
            self.say(format!("{}还烫嘴", self.sim.lib().get(m).title));
            return true;
        }
        self.me.breath = 1.0;
        self.me.state.choke *= 0.4;
        self.do_now(Deed::Drink, 1.4);
        self.say("喝了几口水，喘匀了气");
        true
    }
    /// 吃手里的东西。能不能吃、顶不顶饱都看它由什么做成，一顿吃不完的剩在手里
    fn eat(&mut self) -> bool {
        let Some(p) = self.me.held.as_ref().map(|h| h.part) else { return false };
        let m = self.sim.lib().get(self.sim.parts[p].mat).clone();
        // 刚吃饱就不再吃了，按 E 是放下
        if m.food() <= 0.0 || m.phase != Phase::Solid || self.sim.siblings(p).len() > 1 || self.me.fed > FULL - 5.0 {
            return false;
        }
        if m.raw() {
            self.say("还是生的，找火烤一烤");
            return false;
        }
        let k = (self.sim.take_off(p, MEAL / m.food()) * m.food() / MEAL).min(1.0);
        if !self.sim.parts[p].alive {
            self.me.held = None;
            self.sim.held = None;
        }
        self.sim.rebuild();
        self.me.breath = 1.0;
        self.me.fed = (self.me.fed + FULL * k).min(FULL);
        self.me.state.mend(0.35 * k);
        self.me.hero.food = m.color;
        self.do_now(Deed::Eat, 1.6);
        self.sim.event("ate");
        if k > 0.7 {
            self.say("吃饱了，伤也好了些，四分钟内攀爬更省力");
        } else {
            self.say(format!("吃了点{}，垫了垫肚子", m.title));
        }
        true
    }
    /// 准星指着什么。指在小东西旁边的地面上，也算指着它：薄石片、细木棍不用瞄得很准
    pub(super) fn pointed(&self, max: f32) -> Option<Aim> {
        // 指着绷在架子上的布，就是指着那件东西。布后面的地面可以够不着，布够得着就行
        let (o, d) = (self.cam.origin(&self.me), self.me.dir());
        let back = self.aim(max + 4.0);
        let far = back.as_ref().map_or(max + o.distance(self.me.eye()), |a| a.dist);
        if let Some((i, far)) = self.sim.cloth_at(o, d, far).filter(|c| !self.sim.is_fixed(c.0) && (o + d * c.1).distance(self.me.eye()) < max + 0.2) {
            return Some(Aim { part: Some(i), at: o + d * far, n: back.map_or(-d, |a| a.n), dist: far });
        }
        let a = self.aim(max)?;
        if a.part.is_some() {
            return Some(a);
        }
        let small = |i: &usize| {
            let p = &self.sim.parts[*i];
            p.alive && Some(p.body) != self.sim.held && self.sim.surface_dist(*i, a.at) < 0.22 && !self.sim.is_fixed(*i) && (self.sim.body_mass(*i) < 12.0 || self.long_axis(*i).is_some())
        };
        let near = (0..self.sim.parts.len()).filter(small).min_by(|x, y| self.sim.surface_dist(*x, a.at).total_cmp(&self.sim.surface_dist(*y, a.at)));
        Some(Aim { part: near, ..a })
    }
    fn grab(&mut self) {
        let Some(Aim { part: Some(p), at, dist, .. }) = self.pointed(4.2) else { return };
        if self.sim.is_fixed(p) {
            self.refuse();
            self.say("它是固定住的，砸断或烧断才拿得走");
            return;
        }
        if self.sim.body_mass(p) > 900.0 {
            self.refuse();
            self.say("太重了，搬不动。按 X 用隔空手试试");
            return;
        }
        self.take_hold(p, at, dist);
        self.do_now(Deed::Pick, 0.5);
    }
    /// 握住 p，手抓在 at，离身体 dist 米
    pub fn take_hold(&mut self, p: usize, at: Vec3, dist: f32) {
        let mut local = self.sim.pose(p).inverse_transform_point(at);
        let long = self.long_axis(p).map(|(l, t, half)| {
            // 握住靠近自己的一头，另一头朝前
            let r = self.sim.pose(p).rotation;
            let l = if (r * l).dot(self.me.dir()) < 0.0 { -l } else { l };
            local = -l * (half - 0.35).max(0.0);
            (l, t)
        });
        // 搬得动的端在手边，拖不动的保持原来的距离
        let mut held = Held { part: p, local, dist: dist.clamp(1.3, 3.0), long, bulk: None, wield: None, stuck: 0.0, age: 0.0, tip: None, sail: None };
        if held.long.is_none() && self.sim.body_mass(p) < LIGHT {
            let (mid, half) = self.extent(p);
            held.local = self.sim.pose(p).inverse_transform_point(mid);
            held.bulk = Some(self.thick(half));
        }
        if let Some((h, grip, long, thin)) = self.graspable(p) {
            // 有柄的握着柄，头朝外
            held = Held { local: grip, long: Some((long, thin)), bulk: None, wield: Some(h), dist: 0.55, ..held };
        } else if held.bulk.is_some() {
            held.dist = held.near();
        } else if held.long.is_some() {
            // 长条要伸得出去才能搭桥、接线
            held.dist = 1.5;
        }
        if let Some(s) = Sail::find(&self.sim, p, self.me.dir()) {
            held = Held { sail: Some(s), long: None, bulk: None, wield: None, ..held };
        }
        self.me.held = Some(held);
        self.me.tool = 0;
        (self.me.strike, self.me.on, self.me.again) = (false, false, None);
        self.cue(Cue::Grab);
    }
    /// 从身体这边看过去，物体的半厚和半高
    fn thick(&self, half: Vec3) -> Vec2 {
        vec2(self.me.yaw.sin().abs() * half.x + self.me.yaw.cos().abs() * half.z, half.y)
    }
    /// 转身或物体翻了面，厚薄会变，跟着调整距离
    fn fit_hand(&mut self) {
        let Some(h) = self.me.held.as_ref().filter(|h| h.bulk.is_some() && self.sim.parts[h.part].alive) else { return };
        let b = self.thick(self.extent(h.part).1);
        if let Some(h) = &mut self.me.held {
            let old = h.near();
            h.bulk = Some(b);
            h.dist = (h.dist + h.near() - old).min(4.0);
        }
    }
    /// 整个物体此刻的中心和半边长
    pub(super) fn extent(&self, i: usize) -> (Vec3, Vec3) {
        let phys = &self.sim.phys;
        let all = phys.bodies[self.sim.parts[i].body].colliders().iter().map(|c| phys.colliders[*c].compute_aabb());
        let (a, b) = all.fold((Vec3::MAX, Vec3::MIN), |s, b| (s.0.min(b.mins), s.1.max(b.maxs)));
        if a.x > b.x { (self.sim.pos(i), Vec3::splat(0.2)) } else { ((a + b) / 2.0, (b - a) / 2.0) }
    }
    /// 单独一根的长条：长轴、薄轴和半长
    fn long_axis(&self, i: usize) -> Option<(Vec3, Vec3, f32)> {
        if self.sim.siblings(i).len() != 1 || self.sim.body_mass(i) >= LIGHT {
            return None;
        }
        let p = &self.sim.parts[i];
        let s = engine::content::geom::half_extents(&p.geo, p.size * p.scale);
        let a = (0..3).max_by(|a, b| s[*a].total_cmp(&s[*b]))?;
        let c = (0..3).min_by(|a, b| s[*a].total_cmp(&s[*b]))?;
        let mid = s.x + s.y + s.z - s[a] - s[c];
        (s[a] > 0.7 && s[a] > mid * 2.5).then(|| (Vec3::AXES[a], Vec3::AXES[c], s[a]))
    }
    /// 从眼前的敞口容器里舀出最多的一种固体
    fn take_out(&mut self) -> bool {
        let Some(Aim { part: Some(p), at, .. }) = self.aim(3.2) else { return false };
        let pg = self.sim.pg.clone();
        let pot = self.sim.siblings(p).iter().copied().find(|j| {
            self.sim.parts[*j].mix.as_ref().is_some_and(|x| x.open && !x.items.is_empty()) && self.sim.pos(*j).distance(at) < 1.0
        });
        let Some(j) = pot else { return false };
        let t = self.sim.parts[j].t;
        let x = self.sim.parts[j].mix.as_mut().unwrap();
        let best = (0..x.items.len())
            .filter(|k| !matches!(pg.lib.get(x.items[*k].0).phase, Phase::Liquid | Phase::Gas))
            .max_by(|a, b| x.items[*a].1.total_cmp(&x.items[*b].1));
        let Some(k) = best else {
            self.say("里面只有液体，舀不出来");
            return true;
        };
        let (m, all) = x.items[k];
        let kg = all.min(12.0);
        if all - kg < 0.05 {
            x.items.remove(k);
        } else {
            x.items[k].1 -= kg;
        }
        let at = self.cam.origin(&self.me) + self.me.dir() * 0.9;
        let id = self.sim.spawn_loose(m, kg, at, Vec3::ZERO, t);
        self.me.held = Some(Held { part: id, local: Vec3::ZERO, dist: 0.4, long: None, bulk: Some(vec2(0.2, 0.2)), wield: None, stuck: 0.0, age: 0.0, tip: None, sail: None });
        self.sim.held = Some(self.sim.parts[id].body);
        self.me.tool = 0;
        self.say(format!("取出{} {:.1} kg", pg.lib.get(m).title, kg));
        true
    }
    pub(super) fn muzzle(&self) -> Vec3 {
        self.me.hero.tip
    }
}
