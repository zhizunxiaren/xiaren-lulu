//! 双手举着一面大布时的样子：身子吊在布底下荡，腿跟着风拖在后面。
//! 玩法每帧写进 `Hero::sail`，松手就是 None；这里只管看起来怎么样，不管飞不飞得起来。
use super::{smooth, Act, Spring, TAU};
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
    /// 背上那块布张开了几成
    pub open: f32,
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
        let up = sail.filter(|_| !a.grounded && !a.swim);
        ease(&mut self.on, sail.is_some() as u32 as f32, 14.0, dt);
        ease(&mut self.fly, up.is_some() as u32 as f32, if up.is_some() { 5.0 } else { 11.0 }, dt);
        ease(&mut self.open, (sail.is_some() && a.glide) as u32 as f32, 9.0, dt);
        let Some(s) = up else {
            self.left = 0.0;
            (self.kick, self.land) = (0.0, 0.0);
            for p in [&mut self.fore, &mut self.side].into_iter().chain(&mut self.lag) {
                p.go(0.0, 9.0, 1.0, dt);
            }
            return;
        };
        self.left += dt;
        // 身子朝着“重力加上往后甩的劲加上迎面风”合起来的方向吊着，和一个真的摆一样
        let inv = Quat::from_rotation_y(-yaw);
        let to = inv * (s.air * s.air.length() * DRAG * vec3(1.0, 0.0, 1.0) - self.pull / G);
        let down = (1.0 - to.y).clamp(0.5, 2.0);
        let near = smooth(3.2, 0.8, s.high) * smooth(0.5, 1.0, self.left) * smooth(0.8, -0.4, a.vel.y);
        ease(&mut self.land, near, 7.0, dt);
        ease(&mut self.kick, smooth(0.72, 1.0, s.stall), 6.0, dt);
        let fore = to.z.atan2(down).clamp(-0.5, 0.62) * (1.0 - self.land) - 0.16 * self.land;
        let side = to.x.atan2(down).clamp(-0.6, 0.6) * (1.0 - 0.7 * self.land);
        self.fore.go(fore, SWAY.0 + 4.0 * self.land, SWAY.1 + 0.6 * self.land, dt);
        self.side.go(side, SWAY.0 + 4.0 * self.land, SWAY.1 + 0.6 * self.land, dt);
        // 身子荡过去时小腿被拖着，荡到头再甩过去
        self.lag[0].go(-self.fore.v * 0.16, 7.0, 0.35, dt);
        self.lag[1].go(-self.side.v * 0.12, 7.0, 0.35, dt);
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
                // 刚离地：腿还在跑，越跑越慢
                let run = smooth(1.1, 0.1, self.left);
                let w = t * TAU * 1.5 + if s > 0.0 { 0.0 } else { TAU / 2.0 };
                // 快失速：两腿在空中乱蹬
                let mad = t * TAU * 2.6 + if s > 0.0 { 0.0 } else { TAU * 0.45 };
                let l = idle + vec3(0.0, 0.10 * run * (1.0 + w.sin()), -0.26 * run * w.cos()) + vec3(0.03 * s, 0.16 * (1.0 + mad.sin()), -0.26 * mad.cos() - 0.10) * self.kick * (1.0 - self.land);
                // 快着地：两腿往前伸，膝盖弯着等
                let l = l.lerp(vec3(s * 0.12, 0.13 + 0.03 * s, -0.24 - 0.07 * s), self.land);
                (l, -0.75 * (1.0 - self.land) * (1.0 - 0.5 * run) + 0.22 * self.land)
            })
        })
    }
}
/// 背上那块布张开的样子：翼展、前后宽，布比手高多少
const SIZE: Vec2 = Vec2::new(6.0, 3.0);
const ABOVE: f32 = 0.42;
/// 布上的一点。x 从左 -1 到右 1，y 从前沿 0 到后沿 1；open 是张开了几成
fn skin(s: &Sail, x: f32, y: f32, open: f32, time: f32) -> Vec3 {
    let e = x.abs();
    // 翼尖往后掠、收窄，往下弯；肋条之间被风鼓起来
    let chord = SIZE.y * (1.0 - 0.42 * e * e);
    let z = SIZE.y * (0.30 * e * e - 0.42) + y * chord;
    let push = (s.air.dot(s.turn * Vec3::Y) * 0.16 + 0.35 * s.lift).clamp(-0.6, 1.0);
    let rib = (x * 3.0 * TAU / 2.0).sin().abs().powf(0.7);
    let belly = push * (0.10 * rib + 0.30) * (y * (1.0 - y) * 4.0) * (1.0 - 0.35 * y) * (1.0 - 0.5 * e);
    // 后沿一直在抖，快失速时抖得厉害
    let shake = (0.012 + 0.075 * smooth(0.6, 1.0, s.stall)) * y * y * (time * (21.0 + 14.0 * s.stall) - y * 5.0 + x * 7.0).sin();
    let span = 0.25 + 0.75 * open;
    let at = vec3(x * SIZE.x / 2.0 * span, ABOVE - 0.50 * e * e - 0.55 * (1.0 - open) * e + belly + shake, z * (0.6 + 0.4 * open));
    s.grip() + s.turn * at
}
/// 翼展的几段，每段一种颜色
const PANELS: [(f32, f32, [f32; 3]); 3] = [(-1.0, -0.334, CREAM), (-0.334, 0.334, super::SCARF), (0.334, 1.0, CREAM)];
const CREAM: [f32; 3] = [0.88, 0.80, 0.62];
/// 张开的滑翔布，交给画布的那一套去画，和世界里别的布一样有正反面、有影子
pub(super) fn canopy(s: &Sail, open: f32, time: f32) -> Vec<Sheet> {
    const W: usize = 9;
    const H: usize = 9;
    PANELS.iter().enumerate().map(|(k, (a, b, color))| {
        let pts = (0..W * H).map(|i| skin(s, a + (b - a) * (i % W) as f32 / (W - 1) as f32, (i / W) as f32 / (H - 1) as f32, open, time)).collect();
        let n = W * H;
        Sheet { id: usize::MAX - 8 - k, w: W, pts, mat: Default::default(), color: *color, t: vec![20.0; n], wet: vec![0.0; n], char: vec![0.0; n], gone: vec![] }
    }).collect()
}
/// 撑着布的几根细杆：两头是世界坐标，后面是粗细
pub(super) fn struts(s: &Sail, open: f32, time: f32) -> Vec<(Vec3, Vec3, f32)> {
    let at = |x: f32, y: f32| skin(s, x, y, open, time) - s.turn * Vec3::Y * 0.012;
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
    out.push((s.hold[0] - side * 0.12, s.hold[1] + side * 0.12, 0.018));
    for (h, k) in s.hold.iter().zip([-1.0f32, 1.0]) {
        out.push((*h, at(k * 0.16, 0.30), 0.010));
        out.push((*h, at(k * 0.16, 0.62), 0.010));
    }
    out
}
