//! 步子：脚踩住世界里的一个点不动，身体从上面经过；该换脚时抬起来，落到身体将要到的地方。
//! 走、跑、横移、倒退、急停、原地转身用的是同一套规则，所以脚不会打滑。
use super::{ease, wrap, Beat, TAU};
use engine::base::math::*;

/// 前脚掌着地点比脚踝靠前多少
pub(super) const BALL: f32 = 0.10;
/// 腿伸到这么远就必须换脚
const REACH: f32 = 0.46;

#[derive(Clone, Copy)]
pub struct Foot {
    /// 前脚掌着地的位置；腾空和游水时是脚掌所在的位置
    pub at: Vec3,
    pub yaw: f32,
    /// 踩实了，不许动
    pub down: bool,
    /// 迈步时离地多高
    pub lift: f32,
    /// 脚掌俯仰，负数是脚尖朝下
    pub pitch: f32,
    /// at.y 是量出来的真实高度，不是按身体估的
    pub sure: bool,
    from: Vec3,
    from_yaw: f32,
    /// 这一步迈到哪了，还剩几秒
    u: f32,
    left: f32,
    /// 踩了多久
    held: f32,
}
/// 这一帧身体在做什么
pub(super) struct Move {
    pub feet: Vec3,
    /// 想要的速度；被墙挡住时大于实际速度
    pub vel: Vec3,
    pub ground: bool,
    pub swim: bool,
    pub climb: bool,
    pub glide: bool,
    /// 吊在一面布底下：两只脚伸到哪，脚尖抬多少
    pub hang: Option<[(Vec3, f32); 2]>,
    /// 胯的朝向
    pub yaw: f32,
    pub size: f32,
    /// 站稳用力：一前一后叉开脚
    pub brace: f32,
    /// 搬着重东西：步子变小
    pub load: f32,
    /// 使劲推却推不动：脚踩不住，一下下往后滑
    pub slip: f32,
    /// 推东西时两脚蹬在身子后面多远
    pub back: f32,
    /// 起跳多久了
    pub leap: f32,
    /// 正在刹住，还要滑这么远才停
    pub halt: Option<f32>,
    /// 左脚疼：踩下去就赶紧换到右脚
    pub limp: f32,
    /// 坐下的程度：脚往前伸，胯往后挪
    pub sit: f32,
}
pub struct Gait {
    pub feet: [Foot; 2],
    /// 步态相位，一圈两步；0 是右脚着地
    pub phase: f32,
    /// 真实移动速度
    pub real: Vec3,
    /// 脚踩在地上的时间占一圈的多少
    pub duty: f32,
    last: Option<Vec3>,
    going: bool,
    /// 刚起步，步子急
    rush: f32,
    air: f32,
    /// 腾空时在前面的那只脚
    lead: usize,
    jumped: bool,
}
fn side(k: usize) -> f32 {
    k as f32 * 2.0 - 1.0
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
impl Gait {
    pub fn new() -> Gait {
        let f = Foot {
            at: Vec3::ZERO,
            yaw: 0.0,
            down: true,
            lift: 0.0,
            pitch: 0.0,
            sure: false,
            from: Vec3::ZERO,
            from_yaw: 0.0,
            u: 0.0,
            left: 0.0,
            held: 1.0,
        };
        Gait { feet: [f; 2], phase: 0.0, real: Vec3::ZERO, duty: 0.6, last: None, going: false, rush: 0.0, air: 0.0, lead: 1, jumped: false }
    }
    /// 这只脚在一圈里的位置：0 着地，duty 离地
    pub fn at(&self, k: usize) -> f32 {
        (self.phase + if k == 0 { 0.5 } else { 0.0 }).rem_euclid(1.0)
    }
    /// 这条腿往前摆的程度：着地时 1，离地时 -1
    pub fn sweep(&self, k: usize) -> f32 {
        let p = self.at(k);
        let q = if p < self.duty { p / self.duty * 0.5 } else { 0.5 + (p - self.duty) / (1.0 - self.duty) * 0.5 };
        (q * TAU).cos()
    }
    /// 腾空时在前面的是哪只脚
    pub(super) fn lead(&self) -> usize {
        self.lead
    }
    /// 站定时这只脚该在哪
    fn rest(&self, k: usize, m: &Move) -> Vec3 {
        let s = side(k);
        // 用力时左脚在前
        let x = s * (0.112 + 0.045 * m.brace);
        let z = -BALL + s * (0.015 + 0.15 * m.brace) - 0.24 * m.sit + m.back;
        m.feet + Quat::from_rotation_y(m.yaw) * vec3(x, 0.0, z) * m.size
    }
    fn lift(&mut self, k: usize, dur: f32) {
        let f = &mut self.feet[k];
        f.sure = false;
        (f.from, f.from_yaw, f.u, f.left, f.down) = (f.at, f.yaw, 0.0, dur, false);
    }
    pub(super) fn update(&mut self, m: &Move, dt: f32, out: &mut Vec<Beat>) {
        let dt = dt.max(1e-4);
        let step = m.feet - self.last.unwrap_or(m.feet);
        if self.last.is_none() || step.length() > 1.2 {
            // 刚出现或被传送：直接站好
            for k in 0..2 {
                let at = self.rest(k, m);
                let f = &mut self.feet[k];
                (f.at, f.yaw, f.down, f.lift, f.pitch, f.held) = (at, m.yaw, true, 0.0, 0.0, 1.0);
                f.sure = false;
            }
            self.real = vec3(m.vel.x, 0.0, m.vel.z);
        } else {
            let raw = vec3(step.x, 0.0, step.z) / dt;
            self.real += (raw - self.real) * (1.0 - (-22.0 * dt).exp());
        }
        let moved = if self.last.is_some() && step.length() <= 1.2 { step } else { Vec3::ZERO };
        self.last = Some(m.feet);
        if m.swim || m.climb || m.glide || !m.ground {
            return self.float(m, moved, dt);
        }
        if self.air > 0.0 {
            self.touch(m);
        }
        let v = vec2(m.vel.x, m.vel.z).length();
        let halt = m.halt.filter(|_| v > 0.6);
        // 刹住时不再按节拍迈步
        let going = v > 0.35 && halt.is_none();
        // 跑得越快步子越大，搬重物时步子小；横着走时也小一些
        let head = Quat::from_rotation_y(-m.yaw) * vec3(m.vel.x, 0.0, m.vel.z);
        let cross = if going { (head.x / v).abs() } else { 0.0 };
        let long = (0.35 + 0.19 * v) * (1.0 - 0.28 * m.load) * (1.0 - 0.25 * cross) * m.size;
        let mut rate = v / (2.0 * long);
        if v > 1.5 {
            rate = rate.max(1.7);
        }
        if going {
            self.duty = (0.62 * m.size * rate / v).clamp(0.26, 0.62);
        }
        if going && !self.going {
            // 起步：先迈落在后面的那只脚
            let d = vec3(m.vel.x, 0.0, m.vel.z) / v;
            let k = match (self.feet[0].down, self.feet[1].down) {
                (false, true) => 0,
                (true, false) => 1,
                _ => (self.feet[1].at.dot(d) < self.feet[0].at.dot(d)) as usize,
            };
            self.phase = self.duty - if k == 0 { 0.5 } else { 0.0 } + 1e-3;
        }
        if going && !self.going {
            self.rush = 1.0;
        }
        self.going = going;
        ease(&mut self.rush, 0.0, 6.0, dt);
        rate *= 1.0 + 0.6 * self.rush;
        if going {
            // 只拨节拍，步子的长短不变
            let k = if self.at(0) < self.duty { 1.0 + 0.45 * m.limp } else { 1.0 - 0.14 * m.limp };
            self.phase += rate * k * dt;
        }
        let back = Quat::from_rotation_y(m.yaw) * Vec3::Z;
        for k in 0..2 {
            self.feet[k].held += dt;
            let p = self.at(k);
            let rest = self.rest(k, m);
            let off = self.feet[k].at - rest;
            let off = vec3(off.x, 0.0, off.z);
            if let (Some(_), true) = (halt, self.feet[k].down) {
                // 踩住了就不换脚，让身子从上面滑过去；实在够不着才跟上来
                let far = if self.feet[1 - k].down { 0.30 } else { REACH };
                if off.length() > far * m.size && off.dot(m.vel) < 0.0 {
                    self.lift(k, 0.12);
                }
            } else if self.feet[k].down {
                let other = self.feet[1 - k].down;
                if going {
                    let d = vec3(m.vel.x, 0.0, m.vel.z) / v;
                    let late = off.length() > REACH * m.size && off.dot(d) < 0.0;
                    let due = p >= self.duty && p < 0.80 && (other || v > 2.4);
                    if self.feet[k].held > 0.05 && (due || late) {
                        self.lift(k, (1.0 - self.duty) / rate);
                        if !due {
                            // 起步太猛，提前换脚，节奏跟着往前拨
                            self.phase += wrap((self.duty - p) * TAU) / TAU;
                        }
                    }
                } else if other {
                    // 站着：脚离身子太远、拧得太厉害就补一步
                    let bad = |f: &Foot, r: Vec3| (vec2(f.at.x - r.x, f.at.z - r.z).length() / m.size) / 0.060 + wrap(m.yaw - f.yaw).abs() / 0.55;
                    let mine = bad(&self.feet[k], rest);
                    if m.slip > 0.1 {
                        // 蹬着往后滑，滑远了再收回来重新踩住。两只脚轮着来
                        let turn = off.dot(back) >= (self.feet[1 - k].at - self.rest(1 - k, m)).dot(back);
                        if off.dot(back) > 0.17 * m.size && turn {
                            self.lift(k, 0.20);
                            out.push(Beat::Slip { foot: k });
                        }
                    } else if mine > 1.0 && mine >= bad(&self.feet[1 - k], self.rest(1 - k, m)) {
                        self.lift(k, 0.23);
                    }
                }
            }
            if self.feet[k].down {
                // 踩着的脚只能绕前脚掌拧，不能挪
                let f = &mut self.feet[k];
                if m.slip > 0.1 && !going && f.held > 0.10 {
                    // 踩住一小会儿，吃上劲就开始滑，越滑越快
                    f.at += back * m.slip * (0.25 + 1.1 * (f.held - 0.10)).min(0.8) * m.size * dt;
                }
                let twist = wrap(m.yaw - f.yaw);
                if twist.abs() > 0.75 {
                    f.yaw = wrap(f.yaw + (twist - 0.75 * twist.signum()));
                }
                ease(&mut f.pitch, 0.0, 34.0, dt);
                ease(&mut f.lift, 0.0, 40.0, dt);
                if !f.sure {
                    ease(&mut f.at.y, m.feet.y, 25.0, dt);
                }
                continue;
            }
            self.swing(k, m, rest, v, rate, dt, out);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn swing(&mut self, k: usize, m: &Move, rest: Vec3, v: f32, rate: f32, dt: f32, out: &mut Vec<Beat>) {
        let (duty, real, going, p) = (self.duty, self.real, self.going, self.at(k));
        let f = &mut self.feet[k];
        // 走动时按节拍落地，左右脚才错得开；停下来就把这一步赶紧落下
        let left = if going { if p >= duty - 0.02 { (1.0 - p) / rate } else { 0.0 } } else { match m.halt {
            // 滑得还远时脚先悬着往前伸，等够得着停下的地方再踩
            Some(d) if v > 0.6 => ((d - 0.24 * m.size) / v * 1.15).max(0.0),
            _ => f.left.min(0.2),
        } };
        // 再急也要迈完，不能一帧跳过去
        let most = dt / 0.10;
        f.u = if left <= dt { (f.u + most).min(1.0) } else { f.u + ((1.0 - f.u) * dt / left).min(most) };
        f.left = left - dt;
        let left = f.left.max(0.0);
        // 落点：身体到时候会在哪，再往前半个支撑距离
        let mut ahead = if going { real * (duty / rate.max(0.1) * 0.5) } else { Vec3::ZERO };
        ahead = ahead.clamp_length_max(0.35 * m.size) - ahead.normalize_or_zero() * 0.08 * smooth(2.0, 4.5, v) * m.size;
        let mut to = rest + real * left + ahead;
        if let Some(d) = m.halt.filter(|_| v > 0.6) {
            // 刹步：脚伸到身子前面去，停下时正好还顶在前头
            let dir = vec3(m.vel.x, 0.0, m.vel.z) / v;
            let front = self.feet[1 - k].at.dot(dir) < m.feet.dot(dir) + d + 0.12;
            let under = m.feet + Quat::from_rotation_y(m.yaw) * vec3(side(k) * 0.14, 0.0, 0.0) * m.size;
            to = under + dir * (d + if front { 0.25 } else { -0.18 } * m.size);
        }
        let f = &mut self.feet[k];
        // 往后退、往旁边挪时脚擦着地走，不高抬腿
        let fore = if going { (Quat::from_rotation_y(-m.yaw) * m.vel).z / -v } else { 0.0 };
        let run = smooth(2.2, 5.0, v) * smooth(-0.2, 0.8, fore);
        let e = f.u * f.u * (3.0 - 2.0 * f.u);
        f.at = f.from.lerp(to, e);
        f.at.y = f.from.y + (m.feet.y - f.from.y) * smooth(0.0, 0.7, f.u);
        f.yaw = wrap(f.from_yaw + wrap(m.yaw + side(k) * -0.10 * (1.0 - run) - f.from_yaw) * smooth(0.0, 0.8, f.u));
        // 走路擦着地过去，跑起来小腿往后收
        let span = vec2(f.from.x - to.x, f.from.z - to.z).length();
        let high = if going { 0.075 + 0.24 * run } else { (0.03 + span * 0.12).min(0.09) };
        f.lift = (std::f32::consts::PI * f.u.powf(0.8)).sin().max(0.0) * high * m.size;
        let kick = (std::f32::consts::PI * (f.u / 0.72).min(1.0)).sin() * (0.45 + 0.75 * run);
        let heel = smooth(0.66, 0.95, f.u) * 0.30 * (1.0 - 0.8 * run);
        let want = if going { heel - kick } else { -0.25 * (std::f32::consts::PI * f.u).sin() };
        ease(&mut f.pitch, want, 30.0, dt);
        if f.u >= 1.0 {
            (f.down, f.held) = (true, 0.0);
            f.at.y = m.feet.y;
            out.push(Beat::Step { foot: k, speed: v });
        }
    }
    /// 刚落地：脚就踩在碰到地的地方
    fn touch(&mut self, m: &Move) {
        self.air = 0.0;
        for k in 0..2 {
            // 收得太远的腿踩不住，拉回身下
            let rest = self.rest(k, m);
            let f = &mut self.feet[k];
            let off = vec3(f.at.x - rest.x, 0.0, f.at.z - rest.z).clamp_length_max(0.34 * m.size);
            f.at = vec3(rest.x + off.x, m.feet.y, rest.z + off.z);
            (f.down, f.held, f.lift, f.sure) = (true, 0.0, 0.0, false);
        }
        // 前脚先受力，后脚接着迈
        let d = Quat::from_rotation_y(m.yaw) * Vec3::NEG_Z;
        let front = (self.feet[1].at.dot(d) > self.feet[0].at.dot(d)) as usize;
        self.phase = if front == 1 { 0.0 } else { 0.5 };
        self.going = vec2(m.vel.x, m.vel.z).length() > 0.35;
    }
    /// 腾空、游水、攀爬：脚跟着身体走
    fn float(&mut self, m: &Move, moved: Vec3, dt: f32) {
        if self.air == 0.0 {
            let d = Quat::from_rotation_y(m.yaw) * Vec3::NEG_Z;
            self.lead = (self.feet[1].at.dot(d) > self.feet[0].at.dot(d)) as usize;
            self.jumped = m.vel.y > 2.0;
        }
        self.air += dt;
        self.going = false;
        let v = vec2(m.vel.x, m.vel.z).length();
        // 掉下来抓住崖壁往下蹭时，手脚是撑住不动的
        self.phase += dt * if m.swim { 0.5 + v * 0.3 } else if m.climb && m.vel.y > -3.5 { m.vel.length() * 0.6 } else { 0.0 };
        // 蹬地：身体先升起来，脚尖最后离开
        let free = if self.jumped && !m.swim && !m.climb { smooth(0.03, 0.11, m.leap) } else { 1.0 };
        // 三段：蹬直，最高点舒展，伸腿找地
        let rise = smooth(1.0, 4.4, m.vel.y);
        let fall = smooth(0.8, -4.0, m.vel.y);
        let fast = (v / 6.0).min(1.0);
        let q = Quat::from_rotation_y(m.yaw);
        for k in 0..2 {
            let s = side(k);
            let w = (self.phase + if k == 0 { 0.5 } else { 0.0 }) * TAU;
            let (l, pitch, rate) = if m.swim {
                (vec3(s * 0.12, 0.12 + 0.08 * w.sin(), 0.34 + 0.18 * w.cos()), -1.1, 10.0)
            } else if m.climb {
                (vec3(s * 0.13, 0.22 + 0.20 * w.sin(), -0.27), -0.1, 14.0)
            } else if let Some(h) = m.hang {
                (h[k].0, h[k].1, 13.0)
            } else if m.glide {
                (vec3(s * 0.09, 0.02 + 0.03 * w.sin(), 0.20 + 0.10 * s), -0.9, 6.0)
            } else {
                let front = (k == self.lead) as u32 as f32;
                // 原地跳：两腿蹬直拖在身下，最高点一腿微微提起，落下时并着伸向地面。
                // 跑着跳：前后劈开跨过去，后腿最后收回来
                let push = vec3(s * 0.10, -0.10, 0.05).lerp(vec3(s * 0.10, 0.02 + 0.16 * front, 0.42 - 0.74 * front), fast);
                let top = vec3(s * 0.13, -0.07 + 0.13 * front, 0.07 - 0.14 * front).lerp(vec3(s * 0.11, 0.10 + 0.06 * front, 0.46 - 0.90 * front), fast);
                let down = vec3(s * 0.14, -0.03, -0.10 - 0.06 * front).lerp(vec3(s * 0.12, 0.10 - 0.10 * front, 0.22 - 0.52 * front), fast);
                let tip = -0.95 * (1.0 - fall) * (1.0 - front * 0.75 * fast) + 0.12 * fall;
                (top.lerp(push, rise).lerp(down, fall), tip, 15.0)
            };
            let to = m.feet + q * l * m.size;
            let f = &mut self.feet[k];
            if f.down {
                f.at.y += f.lift;
            }
            (f.down, f.lift) = (false, 0.0);
            f.at += moved * free;
            f.at += (to - f.at) * (1.0 - (-rate * free * dt).exp());
            f.yaw = wrap(f.yaw + wrap(m.yaw - f.yaw) * (1.0 - (-12.0 * dt).exp()));
            ease(&mut f.pitch, if free < 1.0 { -0.9 } else { pitch }, 22.0, dt);
        }
    }
}
