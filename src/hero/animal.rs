//! 积木动物：和小人一样的光面塑料、方块身体、销子关节，背上露出一排凸点。
//! 长相由内容里的 animal 决定（颜色、大小、腿长、脖子、耳朵、角、驼峰、尾巴），这里只管怎么拼。
//! 看效果：shot "island; at 0 58; zoo 图.png 25"
use super::brick::{frame, tone, INK};
use super::clip::Pose;
use super::{joint, mix, smooth, Body, Hero};
use engine::base::math::*;
use engine::view::render::Extra;
use std::f32::consts::TAU;

/// 野兽的长相
pub struct Shape {
    pub coat: [f32; 3],
    pub pale: [f32; 3],
    pub size: f32,
    pub legs: f32,
    pub neck: f32,
    pub horn: bool,
    /// 角往后弯成一圈，不分杈
    pub curl: bool,
    pub hump: bool,
    /// 猛兽：长嘴、厚鬃、压低的眉毛
    pub fierce: bool,
    pub ear: f32,
    pub tail: f32,
}
/// 羊腿多长
pub(super) const SHEEP: f32 = 0.36;
const HORN: [f32; 3] = [0.80, 0.70, 0.52];

/// 四条腿此刻的步子
#[derive(Clone, Copy)]
pub struct Steps {
    /// 小跑、飞奔的程度，都是 0 就是走
    trot: f32,
    run: f32,
    /// 脚踩在地上的时间占一圈的多少
    pub duty: f32,
    /// 走一圈前进多少（米）
    pub stride: f32,
    /// 迈开的程度，站定是 0
    go: f32,
}
impl Steps {
    /// v 是速度，legs 是腿长（米）。腿越长步子越大；走是一只一只脚，小跑是对角两只，飞奔前后腿各一对
    pub fn of(v: f32, legs: f32) -> Steps {
        let u = v / (9.8 * legs).sqrt();
        let (trot, run) = (smooth(0.42, 0.62, u), smooth(1.05, 1.45, u));
        // 脚踩住的那一段扫过的长度，不能超过腿够得着的
        let reach = legs * mix(mix(0.62 + 0.70 * u.min(0.6), 1.05, trot), 1.18, run);
        let duty = mix(mix(0.64, 0.46, trot), 0.30, run);
        Steps { trot, run, duty, stride: reach / duty, go: smooth(0.0, 0.10, v) }
    }
    /// 第 n 条腿（左前、右前、左后、右后）的脚在身子前后多远（往前是负的），抬多高（按腿长算）。踩实的时候高度是 0
    pub fn foot(&self, n: usize, phase: f32) -> (f32, f32) {
        // 走：左后、左前、右后、右前，一只接一只
        let (walk, trot, run) = ([0.75, 0.25, 0.0, 0.5][n], [0.5, 0.0, 0.0, 0.5][n], [0.42, 0.54, 0.0, 0.12][n]);
        // 换步子时绕近的一边
        let near = |a: f32, b: f32, k: f32| a + ((b - a + 0.5).rem_euclid(1.0) - 0.5) * k;
        let p = (phase - near(near(walk, trot, self.trot), run, self.run)).rem_euclid(1.0);
        let half = self.stride * self.duty * 0.5 * self.go;
        if p < self.duty {
            // 身子匀速从脚上面过去，脚在地上不动
            return (mix(-half, half, p / self.duty), 0.0);
        }
        let k = (p - self.duty) / (1.0 - self.duty);
        (mix(half, -half, smooth(0.0, 0.94, k)), (k * TAU / 2.0).sin().max(0.0).powf(0.8) * mix(0.16, 0.30, self.run) * self.go)
    }
}
impl Shape {
    /// 走这么快时的步子
    pub fn steps(&self, speed: f32) -> Steps {
        Steps::of(speed, self.legs * self.size)
    }
}
impl Body {
    /// 一排排凸点。at 是凸点底面的中心，y 朝外
    fn studs(&mut self, at: Vec3, q: Quat, (nx, nz): (usize, usize), step: Vec2, r: f32, c: [f32; 3]) {
        for i in 0..nx {
            for j in 0..nz {
                let o = vec3((i as f32 - (nx - 1) as f32 / 2.0) * step.x, 0.0, (j as f32 - (nz - 1) as f32 / 2.0) * step.y);
                self.drum(at + q * o, q, r, r * 0.42, c, 1.0);
            }
        }
    }
    /// 一条腿：两段方块、两根销子和一只蹄子。r 是大腿的半宽
    fn paw(&mut self, top: Vec3, foot: Vec3, bend: Vec3, q: Quat, len: f32, r: f32, c: [f32; 3], hoof: [f32; 3]) {
        let mut f = foot;
        let knee = joint(top, &mut f, len * 0.52, len * 0.56, bend);
        let side = q * Vec3::X;
        let (a, b) = (frame(knee - top, side), frame(f - knee, side));
        self.pin(top, a, r * 1.25, r * 0.98, c);
        self.block((top + knee) / 2.0, a, vec3(r, top.distance(knee) / 2.0, r * 1.15), c);
        self.pin(knee, b, r * 0.92, r * 0.86, c);
        self.block((knee + f) / 2.0, b, vec3(r * 0.76, knee.distance(f) / 2.0, r * 0.80), c);
        self.block(f, q, vec3(r * 0.95, r * 0.62, r * 1.20), hoof);
    }
    /// 一对眼睛，和小人一样是黑眼珠加一点高光
    fn eyes(&mut self, h: &dyn Fn(f32, f32, f32) -> Vec3, q: Quat, x: f32, y: f32, z: f32, r: f32) {
        for s in [-1.0f32, 1.0] {
            let t = q * Quat::from_rotation_z(-s * TAU / 4.0);
            self.drum(h(s * x, y, z), t, r, r * 0.30, INK, 1.0);
            self.drum(h(s * (x + r / 3.0), y + r * 0.35, z - r * 0.35), t, r * 0.30, r * 0.30, [0.95; 3], 1.0);
        }
    }
}
impl Hero {
    /// 羊：一大块带凸点的白毛，黑脸黑腿
    pub fn sheep(&self, feet: Vec3, yaw: f32, alert: bool) -> Vec<Extra> {
        let mut b = Body { out: vec![] };
        let q = Quat::from_rotation_y(yaw);
        let w = |x: f32, y: f32, z: f32| feet + q * vec3(x, y, z);
        let (wool, face) = ([0.90, 0.87, 0.78], [0.17, 0.14, 0.13]);
        let shade = tone(wool, 0.90, 0.0);
        let gait = Steps::of(self.speed, SHEEP);
        let go = gait.go;
        let ph = self.phase * TAU;
        let hop = gait.run.max(gait.trot * 0.4);
        let clip = self.clips.pose(false);
        let set = clip.hips * SHEEP;
        let tip = (-clip.chest.x).tan();
        let bob = ((ph * 2.0).cos() * 0.008 * (1.0 - gait.run) + ph.sin() * 0.040 * hop) * go;
        for (k, (x, z)) in [(-0.135, -0.23), (0.135, -0.23), (-0.135, 0.25), (0.135, 0.25)].into_iter().enumerate() {
            let (at, up) = gait.foot(k, self.phase);
            let foot = w(x, 0.035 + up * SHEEP, z + at);
            let top = w(x + set.x, 0.38 + bob + set.y - z * tip, z - set.z);
            let foot = clip.fore(k, foot, go, top, q, SHEEP);
            b.paw(top, foot, q * vec3(0.0, 0.0, if k < 2 { -1.0 } else { 1.0 }), q, 0.36, 0.046, face, [0.08, 0.07, 0.07]);
        }
        // 腿以上跟着片段挪、前后翘
        let lean = q * Quat::from_rotation_x(-clip.chest.x) * Quat::from_rotation_z(-clip.chest.z);
        let w = |x: f32, y: f32, z: f32| w(x + set.x, y + set.y - z * tip, z - set.z);
        let y = 0.56 + bob;
        b.block(w(0.0, y, 0.02), lean, vec3(0.225, 0.185, 0.36), wool);
        b.block(w(0.0, y, 0.02), lean, vec3(0.245, 0.135, 0.31), shade);
        b.block(w(0.0, y + 0.195, 0.02), lean, vec3(0.180, 0.025, 0.30), wool);
        b.studs(w(0.0, y + 0.230, 0.02), lean, (3, 5), vec2(0.115, 0.115), 0.040, wool);
        for s in [-1.0f32, 1.0] {
            b.studs(w(s * 0.252, y + 0.005, 0.02), lean * Quat::from_rotation_z(-s * TAU / 4.0), (2, 4), vec2(0.125, 0.140), 0.044, wool);
        }
        b.block(w(0.0, y + 0.06, 0.41), lean, vec3(0.055, 0.070, 0.040), wool);
        // 平时低头吃草，警觉时抬头
        let graze = if alert || go > 0.3 { 0.0 } else { (self.time * 0.35 + yaw).sin().max(0.0).sqrt() };
        // 走一步点一下头
        let hy = 0.76 - 0.46 * graze + bob + 0.012 * (ph * 2.0 + 1.0).sin() * go;
        let hz = -0.50 - 0.05 * graze;
        let hq = q * Quat::from_rotation_y(clip.head.y) * Quat::from_rotation_z(-clip.head.z) * Quat::from_rotation_x(-0.10 - 0.85 * graze - clip.head.x);
        let (from, to) = (w(0.0, 0.64 + bob, -0.28), w(0.0, hy, hz + 0.05));
        b.block((from + to) / 2.0, frame(to - from, q * Vec3::X), vec3(0.090, from.distance(to) / 2.0 + 0.03, 0.095), shade);
        let at = w(0.0, hy, hz - 0.03);
        let h = |x: f32, y: f32, z: f32| at + hq * vec3(x, y, z);
        b.block(h(0.0, 0.0, 0.0), hq, vec3(0.088, 0.092, 0.105), face);
        b.block(h(0.0, -0.030, -0.130), hq, vec3(0.062, 0.052, 0.045), tone(face, 1.3, 0.03));
        b.block(h(0.0, 0.098, 0.040), hq, vec3(0.100, 0.034, 0.082), wool);
        b.studs(h(0.0, 0.140, 0.040), hq, (2, 2), vec2(0.090, 0.075), 0.030, wool);
        for s in [-1.0f32, 1.0] {
            b.block(h(s * 0.135, 0.030, 0.035), hq * Quat::from_rotation_z(-s * 0.35), vec3(0.055, 0.014, 0.034), face);
            // 脸是黑的，眼睛要有一圈白
            let t = hq * Quat::from_rotation_z(-s * TAU / 4.0);
            b.drum(h(s * 0.088, 0.026, -0.062), t, 0.027, 0.006, [0.95; 3], 1.0);
            b.drum(h(s * 0.092, 0.024, -0.068), t, 0.016, 0.006, INK, 1.0);
        }
        b.out
    }
}
/// 四条腿的野兽。head 为 1 时抬头，0 时低头贴地；far 时省掉细节
#[allow(clippy::too_many_arguments)]
pub fn beast(k: &Shape, feet: Vec3, yaw: f32, phase: f32, speed: f32, head: f32, tilt: f32, far: bool, out: &mut Vec<Extra>) {
    posed(k, feet, yaw, phase, speed, head, tilt, far, &Pose::default(), out);
}
/// 同上，再叠上动作片段
#[allow(clippy::too_many_arguments)]
pub fn posed(k: &Shape, feet: Vec3, yaw: f32, phase: f32, speed: f32, head: f32, tilt: f32, far: bool, clip: &Pose, out: &mut Vec<Extra>) {
    let mut b = Body { out: std::mem::take(out) };
    let q = Quat::from_rotation_y(yaw);
    let z = k.size;
    let w = |x: f32, y: f32, d: f32| feet + q * (vec3(x, y + d * -tilt, d) * z);
    let gait = k.steps(speed);
    let (go, run) = (gait.go, gait.run);
    let ph = phase * TAU;
    // 走和小跑一圈颠两下；飞奔一圈一个大起伏，身子前后翘着
    let bob = ((ph * 2.0).cos() * mix(0.008, 0.022, gait.trot) * (1.0 - run) + (ph + 0.6).sin() * 0.055 * run) * go;
    let rock = (ph - 0.5).sin() * 0.11 * run * go - clip.chest.x;
    let set = clip.hips * k.legs;
    let back = k.legs + 0.16 + bob;
    let dark = tone(k.coat, 0.55, 0.0);
    for (n, (x, d)) in [(-0.125, -0.30), (0.125, -0.30), (-0.125, 0.32), (0.125, 0.32)].into_iter().enumerate() {
        let (at, up) = gait.foot(n, phase);
        let foot = w(x, 0.035 + up * k.legs, d + at / z);
        let top = w(x + set.x, k.legs + 0.06 + bob + set.y - d * rock.tan(), d - set.z);
        let foot = clip.fore(n, foot, go, top, q, k.legs * z);
        if far {
            b.block((top + foot) / 2.0, frame(foot - top, q * Vec3::X), vec3(0.045 * z, (foot - top).length() / 2.0, 0.045 * z), dark);
            continue;
        }
        b.paw(top, foot, q * vec3(0.0, 0.0, if n < 2 { -1.0 } else { 1.0 }), q, (k.legs + 0.03) * z, 0.052 * z, k.coat, dark);
    }
    // 身体：胸和臀两块大的，中间收一点，肚皮一块浅色的板
    let lean = q * Quat::from_rotation_x(tilt.atan() + rock) * Quat::from_rotation_z(-clip.chest.z);
    let w = |x: f32, y: f32, d: f32| w(x + set.x, y + set.y - d * rock.tan(), d - set.z);
    // 走的时候肩和臀轮着起落
    let roll = (ph + 0.8).sin() * 0.035 * go * (1.0 - run);
    let turn = |s: f32| lean * Quat::from_rotation_z(roll * s);
    b.block(w(0.0, back + 0.010, -0.25), turn(1.0), vec3(0.180, 0.180, 0.175) * z, k.coat);
    b.block(w(0.0, back, 0.29), turn(-1.0), vec3(0.175, 0.170, 0.165) * z, k.coat);
    b.block(w(0.0, back + 0.010, 0.04), lean, vec3(0.160, 0.145, 0.20) * z, k.coat);
    b.block(w(0.0, back - 0.150, 0.02), lean, vec3(0.145, 0.032, 0.35) * z, k.pale);
    let up = |y: f32, d: f32| w(0.0, back + y, d);
    if k.hump {
        // 两座驼峰，一层比一层小
        for d in [-0.20, 0.22] {
            for (i, r) in [0.135, 0.105, 0.070].into_iter().enumerate() {
                b.block(up(0.215 + 0.062 * i as f32, d), lean, vec3(r, 0.034, r * 1.05) * z, if i == 2 { dark } else { k.coat });
            }
            if !far {
                b.studs(up(0.383, d), lean, (1, 1), Vec2::ZERO, 0.038 * z, dark);
            }
        }
    } else if !far {
        b.studs(up(0.205, -0.25), lean, (2, 2), vec2(0.165, 0.165) * z, 0.044 * z, k.coat);
        b.studs(up(0.185, 0.29), lean, (2, 2), vec2(0.165, 0.150) * z, 0.044 * z, k.coat);
        b.studs(up(0.170, 0.04), lean, (2, 1), vec2(0.165, 0.150) * z, 0.044 * z, k.coat);
    }
    // 脖子和头
    let base = w(0.0, back + 0.05, -0.34);
    let low = (0.12 - back).max(-k.neck - 0.3);
    let rise = low + (k.neck - low) * head;
    let out_z = -0.44 - (k.neck * 0.45 + 0.10 * (1.0 - head));
    // 走一步点一下头；飞奔时脖子跟着一伸一收
    let nod = 0.018 * (ph * 2.0 + 1.0).sin() * go * (1.0 - run);
    let skull = w(0.0, back + 0.06 + rise + nod, out_z - 0.05 * (ph + 1.2).sin() * run * go);
    let nq = frame(skull - base, q * Vec3::X);
    b.block((base + skull) / 2.0, nq, vec3(0.080 * z, base.distance(skull) / 2.0 + 0.03 * z, 0.098 * z), k.coat);
    let hq = lean * Quat::from_rotation_y(clip.head.y) * Quat::from_rotation_z(-clip.head.z) * Quat::from_rotation_x(-0.18 - 0.95 * (1.0 - head) - clip.head.x);
    let h = |x: f32, y: f32, d: f32| skull + hq * (vec3(x, y, d) * z);
    b.block(h(0.0, 0.015, -0.03), hq, vec3(0.098, 0.090, 0.120) * z, k.coat);
    let snout = if k.fierce { 0.095 } else { 0.062 };
    b.block(h(0.0, -0.022, -0.130 - snout), hq, vec3(0.058, 0.048, snout) * z, k.pale);
    b.block(h(0.0, 0.012, -0.124 - snout * 2.0), hq, vec3(0.034, 0.020, 0.012) * z, INK);
    if k.fierce {
        // 一圈厚鬃毛，颜色比身上浅
        b.block(base.lerp(skull, 0.30), nq, vec3(0.140, 0.085, 0.145) * z, tone(k.coat, 0.75, 0.14));
        b.block(h(0.0, 0.030, -0.140), hq, vec3(0.040, 0.034, 0.020) * z, k.coat);
        for s in [-1.0f32, 1.0] {
            b.block(h(s * 0.066, 0.075, -0.140), hq * Quat::from_rotation_z(s * 0.42), vec3(0.040, 0.012, 0.020) * z, dark);
        }
    }
    for s in [-1.0f32, 1.0] {
        let e = if k.fierce { 0.050 } else { 0.070 } * k.ear;
        // 飞奔时耳朵往后贴
        let eq = hq * Quat::from_rotation_x(0.75 * run) * Quat::from_rotation_z(-s * 0.30);
        let at = h(s * (0.066 + e * 0.28), 0.095 + e * 0.75, 0.035);
        b.block(at, eq, vec3(if k.fierce { 0.040 } else { 0.032 }, e, 0.016) * z, k.coat);
        if far {
            continue;
        }
        b.block(at + eq * (vec3(0.0, -e * 0.10, -0.016) * z), eq, vec3(0.017, e * 0.66, 0.006) * z, k.pale);
        if k.horn && k.curl {
            let p = [(0.050, 0.10, 0.02), (0.085, 0.20, 0.06), (0.125, 0.22, 0.16), (0.155, 0.13, 0.22), (0.175, 0.04, 0.17)].map(|(x, y, d)| h(s * x, y, d));
            for (i, v) in p.windows(2).enumerate() {
                let r = 0.034 - 0.006 * i as f32;
                b.block((v[0] + v[1]) / 2.0, frame(v[1] - v[0], hq * Vec3::X), vec3(r * z, v[0].distance(v[1]) / 2.0 + r * 0.5 * z, r * z), if i % 2 == 0 { HORN } else { tone(HORN, 0.8, 0.0) });
            }
        } else if k.horn {
            // 方方正正的角：先往外，再往上，中间分一个杈
            let (r, m, t) = (h(s * 0.045, 0.10, 0.02), h(s * 0.150, 0.225, 0.05), h(s * 0.185, 0.430, -0.02));
            for (a, c, r) in [(r, m, 0.021), (m, t, 0.018), (m.lerp(t, 0.35), h(s * 0.145, 0.360, -0.110), 0.014)] {
                b.block((a + c) / 2.0, frame(c - a, hq * Vec3::X), vec3(r * z, a.distance(c) / 2.0 + r * 0.6 * z, r * z), HORN);
            }
        }
    }
    if !far {
        b.eyes(&h, hq, 0.100, 0.035, -0.080, 0.024 * z);
    }
    // 尾巴
    let root = w(0.0, back + 0.07, 0.44);
    if k.tail > 0.2 {
        let wag = clip.tail * k.legs;
        let tip = w(0.05 * (ph + 2.0).sin() * go - wag.x, back - 0.10 + wag.y + (0.14 + 0.06 * (ph + 2.6).sin()) * run, 0.46 + k.tail * 0.9 + wag.z);
        let mid = root.lerp(tip, 0.62);
        let tq = frame(tip - root, q * Vec3::X);
        b.block((root + mid) / 2.0, tq, vec3(0.048 * z, root.distance(mid) / 2.0 + 0.012 * z, 0.048 * z), k.coat);
        b.block((mid + tip) / 2.0, tq, vec3(0.036 * z, mid.distance(tip) / 2.0, 0.036 * z), k.pale);
    } else {
        let r = k.tail.max(0.045);
        b.block(root + lean * vec3(0.0, 0.0, r * 0.7 * z), lean, vec3(r * 0.8, r, r * 0.7) * z, k.pale);
    }
    *out = b.out;
}
