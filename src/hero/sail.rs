//! 双手举着一面大布时的样子：身子吊在布底下荡，腿跟着风拖在后面。
//! 玩法每帧写进 `Hero::sail`，松手就是 None；这里只管看起来怎么样，不管飞不飞得起来。
use super::{mix, smooth, wrap, Act, Spring, TAU};
use engine::base::math::*;
use engine::world::soft::Sheet;

#[derive(Clone, Copy, Debug)]
pub struct Sail {
    /// 左手、右手握在哪里（世界坐标）
    pub hold: [Vec3; 2],
    /// 布的朝向：x 右、y 上、负 z 前
    pub turn: Quat,
    /// 相对风：风减去自己的速度（米/秒）
    pub air: Vec3,
    /// 托起的力是人和布总重的几倍。站在地上时 0 到 1，飞稳了约 1
    pub lift: f32,
    /// 0 没事，0.6 以上快失速，1 已经失速
    pub stall: f32,
    /// 脚底离下面的地或水有多高
    pub high: f32,
}
impl Sail {
    /// 前沿朝着哪边
    pub fn yaw(&self) -> f32 {
        let f = self.turn * Vec3::NEG_Z;
        (-f.x).atan2(-f.z)
    }
    pub fn grip(&self) -> Vec3 {
        (self.hold[0] + self.hold[1]) / 2.0
    }
}
const G: f32 = 9.81;
/// 迎面的风把吊着的人往后吹开多少：风速平方乘上它，是体重的几倍
const DRAG: f32 = 0.0028;
/// 吊着的身子荡一个来回有多快，和多久停下来
const SWAY: (f32, f32) = (3.0, 0.24);

/// 吊着的身子，一帧一帧往下算
#[derive(Clone, Default)]
pub(super) struct Rig {
    /// 举着的程度，和离了地的程度
    pub on: f32,
    pub fly: f32,
    /// 脚往后、往右荡开多少（弧度）
    fore: Spring,
    side: Spring,
    /// 小腿比身子慢半拍
    lag: [Spring; 2],
    /// 快失速时乱蹬，快着地时伸腿去够
    kick: f32,
    pub land: f32,
    /// 离地多久了
    left: f32,
    time: f32,
    vel: Vec3,
    pull: Vec3,
    /// 背上那块布张开了几成。一下一下匀着走，SPREAD 秒走完；快慢由 `pop` 定
    pub open: f32,
    /// 刚收起来的那块布最后的样子，握把相对脚底；还没收完时照它画
    ghost: Option<Sail>,
    feet: Vec3,
    /// 布卷在背上哪里（相对脚底），甩开和收回都从这里
    pub back: (Vec3, Quat),
    /// 顺风飞得多快，和被往上的风托着的程度
    swift: f32,
    rise: f32,
    /// 转弯的快慢（弧度每秒）
    spin: f32,
    yaw: f32,
    /// 布猛地吃住劲那一下，身子往下一坠：1 是坠到底
    sag: Spring,
    /// 这一趟已经坠过了，只响一声
    caught: bool,
    /// 腿自己也是一根摆，挂在胯上：往后、往右，和拧着的那一点
    trail: [Spring; 3],
}
/// 布从背上甩开、收回，各用多少秒
const SPREAD: f32 = 0.3;
/// 甩出去：越窜越快，冲过头一点再回来
fn pop(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0).powf(1.5) - 1.0;
    1.0 + u * u * (2.0 * u + 1.0)
}
/// 画布要知道的：张开几成、从哪里甩出来、鼓得多满、飞得多快
#[derive(Clone, Copy)]
pub(super) struct Cloth {
    pub open: f32,
    time: f32,
    back: (Vec3, Quat),
    full: f32,
    swift: f32,
    /// 急转弯时吃劲大，翼尖往上弹起来
    flex: f32,
}
fn ease(v: &mut f32, to: f32, k: f32, dt: f32) {
    *v += (to - *v) * (1.0 - (-k * dt).exp());
}
impl Rig {
    pub fn update(&mut self, sail: Option<&Sail>, a: &Act, yaw: f32, dt: f32) {
        self.time += dt;
        let acc = ((a.vel - self.vel) / dt.max(1e-3)).clamp_length_max(25.0);
        self.vel = a.vel;
        self.pull += (acc - self.pull) * (1.0 - (-7.0 * dt).exp());
        let spin = wrap(yaw - self.yaw) / dt.max(1e-3);
        self.yaw = yaw;
        ease(&mut self.spin, spin.clamp(-6.0, 6.0), 9.0, dt);
        self.feet = a.feet;
        let worn = sail.is_some() && a.glide;
        self.open = (self.open + (if worn { dt } else { -dt }) / SPREAD).clamp(0.0, 1.0);
        self.ghost = match sail {
            Some(s) => worn.then(|| Sail { hold: s.hold.map(|h| h - a.feet), ..*s }),
            None => self.ghost.filter(|_| self.open > 0.0),
        };
        let up = sail.filter(|_| !a.grounded && !a.swim);
        ease(&mut self.on, sail.is_some() as u32 as f32, 14.0, dt);
        ease(&mut self.fly, up.is_some() as u32 as f32, if up.is_some() { 5.0 } else { 11.0 }, dt);
        let Some(s) = up else {
            self.left = 0.0;
            self.caught = false;
            self.sag.go(0.0, 9.0, 1.0, dt);
            (self.kick, self.land) = (0.0, 0.0);
            ease(&mut self.swift, 0.0, 6.0, dt);
            ease(&mut self.rise, 0.0, 6.0, dt);
            for p in [&mut self.fore, &mut self.side].into_iter().chain(&mut self.lag).chain(&mut self.trail) {
                p.go(0.0, 9.0, 1.0, dt);
            }
            return;
        };
        self.left += dt;
        // 从高处掉下来才张开，布绷直那一下比寻常重得多
        let heavy = smooth(1.6, 5.0, s.lift);
        self.sag.go(heavy, if heavy > self.sag.x { 22.0 } else { 7.0 }, 0.45, dt);
        // 身子朝着“重力加上往后甩的劲加上迎面风”合起来的方向吊着，和一个真的摆一样
        let inv = Quat::from_rotation_y(-yaw);
        let to = inv * (s.air * s.air.length() * DRAG * vec3(1.0, 0.0, 1.0) - self.pull / G);
        let down = (1.0 - to.y).clamp(0.5, 2.0);
        let near = smooth(2.2, 0.7, s.high) * smooth(0.5, 1.0, self.left) * smooth(0.8, -0.4, a.vel.y);
        ease(&mut self.land, near, 7.0, dt);
        ease(&mut self.kick, smooth(0.72, 1.0, s.stall), 6.0, dt);
        // 飞快了把身子放平；被往上的风托着时直起来
        ease(&mut self.swift, smooth(7.5, 13.0, a.vel.with_y(0.0).length()), 2.5, dt);
        ease(&mut self.rise, smooth(0.4, 2.0, (s.air + a.vel).y).max(smooth(1.5, 4.0, a.vel.y)), 2.5, dt);
        let flat = (to.z.atan2(down) * (1.0 - 0.6 * self.rise) + 0.50 * self.swift * (1.0 - self.rise)).clamp(-0.5, 0.62 + 0.38 * self.swift);
        // 布刚绷开那一下劲很大，身子不跟着整个翻平
        let flat = flat * mix(0.35, 1.0, smooth(0.1, 0.9, self.left));
        let fore = flat * (1.0 - self.land) - 0.24 * self.land;
        let side = to.x.atan2(down).clamp(-0.45, 0.45) * (1.0 - 0.7 * self.land);
        self.fore.go(fore, SWAY.0 + 4.0 * self.land, SWAY.1 + 0.6 * self.land, dt);
        self.side.go(side, SWAY.0 + 4.0 * self.land, SWAY.1 + 0.6 * self.land, dt);
        // 身子荡过去时小腿被拖着，荡到头再甩过去
        self.lag[0].go(-self.fore.v * 0.16, 7.0, 0.35, dt);
        self.lag[1].go(-self.side.v * 0.12, 7.0, 0.35, dt);
        // 腿甩得比身子开，跟得比身子慢；转弯时肩先过去，腿还朝着原来那边
        let loose = 1.0 - self.land;
        self.trail[0].go(fore * 1.15 * loose, 2.3 + 6.0 * self.land, 0.32 + 0.5 * self.land, dt);
        self.trail[1].go(side * 1.40 * loose, 2.3 + 6.0 * self.land, 0.32 + 0.5 * self.land, dt);
        self.trail[2].go((-self.spin * 0.16).clamp(-0.55, 0.55) * loose, 5.0, 0.45, dt);
    }
    /// 正在往背上收，或者刚收完
    pub fn folding(&self) -> bool {
        self.ghost.is_some() && self.open < 1.0
    }
    /// 刚收起来、还在往背上卷的那块布
    pub fn ghost(&self) -> Option<Sail> {
        self.ghost.map(|s| Sail { hold: s.hold.map(|h| h + self.feet), ..s })
    }
    pub fn cloth(&self, time: f32) -> Cloth {
        Cloth { open: self.open, time, back: (self.feet + self.back.0, self.back.1), full: self.rise, swift: self.swift, flex: smooth(0.5, 2.2, self.spin.abs()) }
    }
    /// 胯以下比身子多荡开多少。k 从胯 0 到脚 1，越往下越多，整条腿是弯过去的
    pub fn bend(&self, yaw: f32, k: f32) -> Quat {
        let base = Quat::from_rotation_y(yaw);
        let k = k * self.fly * (1.0 - self.land);
        let (back, out) = ((self.trail[0].x - self.fore.x).clamp(-0.35, 0.35) * k, (self.trail[1].x - self.side.x).clamp(-0.5, 0.5) * k);
        base * Quat::from_rotation_y(self.trail[2].x * k) * Quat::from_rotation_z(out) * Quat::from_rotation_x(-back) * base.inverse()
    }
    /// 这一帧布猛地拽住了人：有多狠，0 到 1。一趟只算一次
    pub fn caught(&mut self) -> Option<f32> {
        let hard = (self.sag.x > 0.3 && self.left > 0.0 && self.sag.v <= 0.0).then_some(self.sag.x.min(1.0))?;
        (!std::mem::replace(&mut self.caught, true)).then_some(hard)
    }
    /// 身子坠下去多少
    pub fn sag(&self) -> f32 {
        self.sag.x.clamp(-0.3, 1.2) * self.fly
    }
    /// 肩和头往要去的那边先转过去多少
    pub fn lead(&self) -> f32 {
        (self.spin * 0.11).clamp(-0.35, 0.35) * self.fly
    }
    /// 整个身子绕着握把转多少
    pub fn tilt(&self, yaw: f32) -> Quat {
        let base = Quat::from_rotation_y(yaw);
        base * Quat::from_rotation_z(self.side.x * self.fly) * Quat::from_rotation_x(-self.fore.x * self.fly) * base.inverse()
    }
    /// 脚往后荡开多少，头和胸要抬回来一点
    pub fn fore(&self) -> f32 {
        self.fore.x * self.fly
    }
    /// 两只脚在身子坐标里伸到哪（离站着时的脚底），脚尖抬多少。没离地时是 None
    pub fn legs(&self) -> Option<[(Vec3, f32); 2]> {
        (self.left > 0.0).then(|| {
            [0, 1].map(|k| {
                let s = k as f32 * 2.0 - 1.0;
                let t = self.time;
                // 自然垂着：两条腿并着往后拖一点，各晃各的
                let idle = vec3(s * 0.075 + self.lag[1].x + 0.012 * (t * 1.3 + s).sin(), 0.045 + 0.02 * s, 0.13 + 0.05 * s + self.lag[0].x + 0.030 * (t * 1.7 + s * 1.9).sin());
                // 飞得快：两腿并拢伸直。被托着：膝盖松松地弯起来，两脚分开慢慢踩
                let idle = idle.lerp(vec3(s * 0.058 + self.lag[1].x * 0.5, 0.0, 0.05), self.swift * (1.0 - self.rise));
                let idle = idle.lerp(vec3(s * 0.17 + self.lag[1].x, 0.27 + 0.05 * (t * 2.1 + s * 1.6).sin(), 0.03 - 0.05 * s), self.rise);
                // 猛地一坠：两腿一起往下甩直，又收上来
                let idle = idle + vec3(0.03 * s, -0.05, -0.12) * self.sag.x.max(0.0) + Vec3::Y * 0.30 * (-self.sag.x).clamp(0.0, 0.4);
                // 刚离地：腿还在跑，越跑越慢
                let run = smooth(1.1, 0.1, self.left);
                let w = t * TAU * 1.5 + if s > 0.0 { 0.0 } else { TAU / 2.0 };
                // 快失速：两腿在空中乱蹬
                let mad = t * TAU * 2.6 + if s > 0.0 { 0.0 } else { TAU * 0.45 };
                let l = idle + vec3(0.0, 0.10 * run * (1.0 + w.sin()), -0.26 * run * w.cos()) + vec3(0.03 * s, 0.16 * (1.0 + mad.sin()), -0.26 * mad.cos() - 0.10) * self.kick * (1.0 - self.land);
                // 快着地：两腿往前伸，膝盖弯着等
                let l = l.lerp(vec3(s * 0.12, 0.11 + 0.03 * s, -0.36 - 0.08 * s), self.land);
                let toe = -0.75 - 0.45 * self.swift * (1.0 - self.rise) + 0.45 * self.rise;
                (l, toe * (1.0 - self.land) * (1.0 - 0.5 * run) + 0.22 * self.land)
            })
        })
    }
}
/// 背上那块布张开的样子：翼展、前后宽，布比手高多少
const SIZE: Vec2 = Vec2::new(6.0, 3.0);
const ABOVE: f32 = 0.42;
/// 布上的一点。x 从左 -1 到右 1，y 从前沿 0 到后沿 1
fn skin(s: &Sail, c: &Cloth, x: f32, y: f32) -> Vec3 {
    let e = x.abs();
    // 翼尖往后掠、收窄，往下弯；肋条之间被风鼓起来
    let chord = SIZE.y * (1.0 - 0.42 * e * e);
    let z = SIZE.y * (0.30 * e * e - 0.42) + y * chord;
    let push = (s.air.dot(s.turn * Vec3::Y) * 0.16 + 0.35 * s.lift).clamp(-0.6, 1.0) + 0.35 * c.full;
    let rib = (x * 3.0 * TAU / 2.0).sin().abs().powf(0.7);
    let belly = push * (0.10 * rib + 0.30) * (y * (1.0 - y) * 4.0) * (1.0 - 0.35 * y) * (1.0 - 0.5 * e);
    // 后沿一直在抖，飞得快时抖得又细又急，快失速时抖得厉害
    let shake = (0.012 + 0.018 * c.swift + 0.075 * smooth(0.6, 1.0, s.stall)) * y * y * (c.time * (21.0 + 14.0 * s.stall.max(c.swift)) - y * 5.0 + x * 7.0).sin();
    let at = s.grip() + s.turn * vec3(x * SIZE.x / 2.0, ABOVE - (0.50 - 0.42 * c.flex) * e * e + belly + shake, z);
    if c.open >= 1.0 {
        return at;
    }
    // 从背上甩出来：中间先走，翼尖和后沿跟在后面，绕过头顶。收的时候倒过来，翼尖先回
    let k = pop(c.open * 1.45 - 0.33 * e - 0.12 * y);
    let a = y * TAU * 2.0;
    let roll = c.back.0 + c.back.1 * vec3(x * 0.17, a.sin() * 0.045, a.cos() * 0.045);
    let round = s.turn * vec3(0.0, 0.50, 0.35) * (k.clamp(0.0, 1.0) * TAU / 2.0).sin();
    roll.lerp(at, k) + round
}
/// 翼展的几段，每段一种颜色
const PANELS: [(f32, f32, [f32; 3]); 3] = [(-1.0, -0.334, CREAM), (-0.334, 0.334, super::SCARF), (0.334, 1.0, CREAM)];
const CREAM: [f32; 3] = [0.72, 0.64, 0.48];
/// 张开的滑翔布，交给画布的那一套去画，和世界里别的布一样有正反面、有影子
pub(super) fn canopy(s: &Sail, c: &Cloth) -> Vec<Sheet> {
    const W: usize = 9;
    const H: usize = 9;
    PANELS.iter().enumerate().map(|(k, (a, b, color))| {
        let pts = (0..W * H).map(|i| skin(s, c, a + (b - a) * (i % W) as f32 / (W - 1) as f32, (i / W) as f32 / (H - 1) as f32)).collect();
        let n = W * H;
        Sheet { id: usize::MAX - 8 - k, w: W, pts, mat: Default::default(), color: *color, t: vec![20.0; n], wet: vec![0.0; n], char: vec![0.0; n], gone: vec![] }
    }).collect()
}
/// 撑着布的几根细杆：两头是世界坐标，后面是粗细
pub(super) fn struts(s: &Sail, c: &Cloth) -> Vec<(Vec3, Vec3, f32)> {
    let at = |x: f32, y: f32| skin(s, c, x, y) - s.turn * Vec3::Y * 0.012;
    let mut out = vec![];
    for k in 0..12 {
        let x = |k: usize| k as f32 / 6.0 - 1.0;
        out.push((at(x(k), 0.004), at(x(k + 1), 0.004), 0.014));
    }
    // 肋条贴着布，和握把之间几根短杆
    for x in [-0.667f32, -0.334, 0.0, 0.334, 0.667] {
        for j in 0..4 {
            out.push((at(x, j as f32 * 0.24), at(x, (j + 1) as f32 * 0.24), 0.009));
        }
    }
    let side = s.turn * Vec3::X;
    // 握把跟着布的中间一起过来
    let k = pop(c.open * 1.45);
    let hold = [0, 1].map(|i| (c.back.0 + c.back.1 * vec3(i as f32 * 0.3 - 0.15, 0.0, 0.0)).lerp(s.hold[i], k));
    out.push((hold[0] - side * 0.12 * k, hold[1] + side * 0.12 * k, 0.018));
    for (h, k) in hold.iter().zip([-1.0f32, 1.0]) {
        out.push((*h, at(k * 0.16, 0.30), 0.010));
        out.push((*h, at(k * 0.16, 0.62), 0.010));
    }
    out
}
