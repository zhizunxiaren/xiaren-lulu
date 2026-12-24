//! 船长的帆船，近看也经得住：船身、甲板、桅杆、能收起来的帆、船尾的舱和灯，靠岸后搭一块跳板。
//! 自己的坐标：x 朝右舷，y 朝上，水线是 0，船头朝 -z。`decks` 是人能踩、能撞上的那几块。
use super::brick::frame;
use super::{Body, PLASTIC, TAU};
use engine::base::math::*;
use engine::view::render::Extra;

/// 木头在 scene.wgsl 里的编号
const WOOD: u32 = 1;
const HULL: [f32; 3] = [0.26, 0.42, 0.44];
const RAIL: [f32; 3] = [0.62, 0.42, 0.24];
const DECK: [f32; 3] = [0.66, 0.48, 0.30];
const GOLD: [f32; 3] = [0.84, 0.64, 0.26];
const ROPE: [f32; 3] = [0.74, 0.62, 0.42];
/// 甲板离水面多高
pub const FLOOR: f32 = 2.0;
/// 跳板搭在左舷的哪里
pub const GATE: Vec3 = vec3(-1.55, FLOOR + 0.06, 0.2);
/// 桅杆立在哪
const MAST: f32 = -1.1;

/// 能踩、能撞上的方块：中心、绕竖轴转多少、半长
pub fn decks() -> Vec<(Vec3, f32, Vec3)> {
    let mut v = vec![
        (vec3(0.0, 0.55, 0.7), 0.0, vec3(1.55, 1.45, 3.9)),
        (vec3(0.0, 0.55, -4.0), 0.0, vec3(0.95, 1.45, 0.85)),
        (vec3(1.55, 2.35, 0.7), 0.0, vec3(0.06, 0.40, 3.9)),
        // 左舷留了口子
        (vec3(-1.55, 2.35, -1.85), 0.0, vec3(0.06, 0.40, 1.35)),
        (vec3(-1.55, 2.35, 2.75), 0.0, vec3(0.06, 0.40, 1.85)),
        (vec3(0.0, 2.75, 3.65), 0.0, vec3(1.35, 0.80, 0.95)),
        (vec3(0.0, 5.0, MAST), 0.0, vec3(0.12, 3.2, 0.12)),
    ];
    for s in [-1.0f32, 1.0] {
        v.push((vec3(s * 0.80, 1.7, -4.55), -s * 0.52, vec3(0.08, 1.15, 1.62)));
    }
    v
}
/// 船这一刻的样子
#[derive(Clone, Copy, Debug)]
pub struct Boat {
    pub at: Vec3,
    pub yaw: f32,
    pub time: f32,
    /// 帆收起来几成
    pub furl: f32,
    /// 天黑到几成，灯和窗就亮几成
    pub lit: f32,
    /// 晃得多厉害，靠稳了是 0
    pub rock: f32,
    /// 跳板搭出去几成，那一头搁在哪
    pub plank: Option<(f32, Vec3)>,
}
impl Boat {
    pub fn pose(&self) -> (Vec3, Quat) {
        let t = self.time;
        let q = Quat::from_rotation_y(self.yaw) * Quat::from_rotation_z((t * 0.7).sin() * 0.05 * self.rock) * Quat::from_rotation_x((t * 0.9).sin() * 0.03 * self.rock);
        (self.at + Vec3::Y * (t * 0.8).sin() * 0.12 * self.rock, q)
    }
    /// 船上的一点在哪
    pub fn spot(&self, l: Vec3) -> Vec3 {
        let (p, q) = self.pose();
        p + q * l
    }
    /// 船尾的灯
    pub fn lamp(&self) -> Vec3 {
        self.spot(vec3(0.0, 4.45, 4.45))
    }
    pub fn build(&self) -> Vec<Extra> {
        let mut b = Body { out: vec![] };
        let (at, q) = self.pose();
        let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
        let dark = HULL.map(|c| c * 0.62);
        // ── 船身：越往下越窄，一层层叠上去 ──
        for (y, half, wide, c) in [(-0.42, 0.42, 1.26, dark), (0.42, 0.44, 1.42, HULL), (1.28, 0.44, 1.52, HULL), (1.78, 0.07, 1.62, GOLD), (2.30, 0.45, 1.60, HULL)] {
            if y > 2.0 {
                // 船舷，左边留个口子给跳板
                b.put(0, w(wide - 0.05, y, 0.7), q, vec3(0.05, half, 3.9), c, WOOD, 2.0);
                b.put(0, w(0.05 - wide, y, -1.85), q, vec3(0.05, half, 1.35), c, WOOD, 2.0);
                b.put(0, w(0.05 - wide, y, 2.75), q, vec3(0.05, half, 1.85), c, WOOD, 2.0);
            } else {
                b.put(0, w(0.0, y, 0.7), q, vec3(wide, half, 3.9), c, WOOD, 2.0);
            }
            // 船头两块侧板在前面碰到一起
            for s in [-1.0f32, 1.0] {
                let (a, tip) = (vec3(s * (wide - 0.06), y, -3.15), vec3(s * 0.05, y, -5.85 - 0.18 * y));
                let turn = Quat::from_rotation_arc(Vec3::Z, (a - tip).normalize());
                b.put(0, at + q * ((a + tip) / 2.0), q * turn, vec3(0.06, half, a.distance(tip) / 2.0 + 0.03), c, WOOD, 2.0);
            }
        }
        b.put(0, w(0.0, 0.35, -3.9), q, vec3(0.85, 1.17, 0.8), dark, WOOD, 2.0);
        // 船头柱、斜桅
        b.limb(w(0.0, -0.7, -5.55), w(0.0, 3.15, -6.45), 0.11, 0.10, RAIL, PLASTIC);
        b.limb(w(0.0, 2.6, -5.1), w(0.0, 3.75, -8.1), 0.085, 0.05, RAIL, PLASTIC);
        // 栏杆顶
        b.put(0, w(1.55, 2.79, 0.7), q, vec3(0.10, 0.045, 3.95), RAIL, WOOD, 2.0);
        b.put(0, w(-1.55, 2.79, -1.85), q, vec3(0.10, 0.045, 1.38), RAIL, WOOD, 2.0);
        b.put(0, w(-1.55, 2.79, 2.75), q, vec3(0.10, 0.045, 1.88), RAIL, WOOD, 2.0);
        for s in [-1.0f32, 1.0] {
            let (a, tip) = (vec3(s * 1.55, 2.79, -3.15), vec3(0.0, 3.0, -6.3));
            b.put(0, at + q * ((a + tip) / 2.0), q * Quat::from_rotation_arc(Vec3::Z, (a - tip).normalize()), vec3(0.09, 0.045, a.distance(tip) / 2.0), RAIL, WOOD, 2.0);
        }
        // ── 甲板 ──
        b.put(0, w(0.0, FLOOR - 0.07, 0.7), q, vec3(1.50, 0.07, 3.85), DECK, WOOD, 2.0);
        for (z, x) in [(-3.6, 1.18), (-4.2, 0.82), (-4.8, 0.46)] {
            b.put(0, w(0.0, FLOOR - 0.07, z), q, vec3(x, 0.07, 0.32), DECK, WOOD, 2.0);
        }
        // 舱口、缆绳、木桶、货箱
        b.put(0, w(0.55, FLOOR + 0.13, -2.35), q, vec3(0.55, 0.13, 0.5), RAIL, WOOD, 2.0);
        for (k, r) in [(0.0, 0.26), (1.0, 0.23), (2.0, 0.19)] {
            b.drum(w(-0.75, FLOOR + 0.05 + k * 0.08, -2.9), q, r, 0.045, ROPE, 1.0);
        }
        b.put(1, w(1.10, FLOOR + 0.36, 1.05), q, vec3(0.27, 0.36, 0.27), [0.50, 0.34, 0.20], WOOD, 0.9);
        b.drum(w(1.10, FLOOR + 0.20, 1.05), q, 0.285, 0.03, [0.24, 0.24, 0.26], 1.0);
        b.drum(w(1.10, FLOOR + 0.52, 1.05), q, 0.270, 0.03, [0.24, 0.24, 0.26], 1.0);
        b.put(0, w(1.02, FLOOR + 0.30, 1.85), q * Quat::from_rotation_y(0.2), vec3(0.32, 0.30, 0.32), [0.70, 0.52, 0.32], WOOD, 2.0);
        // ── 船尾的舱 ──
        b.put(0, w(0.0, 2.72, 3.65), q, vec3(1.30, 0.74, 0.90), [0.56, 0.40, 0.26], WOOD, 2.0);
        b.put(0, w(0.0, 3.52, 3.62), q, vec3(1.42, 0.07, 1.05), HULL, WOOD, 2.0);
        b.put(0, w(-0.35, 2.60, 2.735), q, vec3(0.34, 0.60, 0.03), HULL, WOOD, 2.0);
        b.ball(w(-0.12, 2.58, 2.69), 0.035, GOLD, PLASTIC);
        let glass = [1.0, 0.78, 0.42].map(|c: f32| c * (0.45 + 0.5 * self.lit));
        for (x, z, side) in [(0.62, 2.72, false), (1.31, 3.35, true), (1.31, 4.0, true), (-1.31, 3.35, true), (-1.31, 4.0, true)] {
            let turn = q * if side { Quat::from_rotation_z(TAU / 4.0) } else { Quat::from_rotation_x(TAU / 4.0) };
            b.drum(w(x, 2.95, z), turn, 0.20, 0.035, GOLD, 1.0);
            b.drum(w(x, 2.95, z), turn, 0.145, 0.05, glass, 1.0);
            b.out.last_mut().unwrap().glow = 0.8 * self.lit;
        }
        // 舵轮
        b.limb(w(0.62, FLOOR, 2.25), w(0.62, FLOOR + 0.80, 2.25), 0.05, 0.05, RAIL, PLASTIC);
        for k in 0..4 {
            let a = Quat::from_rotation_z(k as f32 * TAU / 8.0 + 0.2);
            b.block(w(0.62, FLOOR + 0.92, 2.17), q * a, vec3(0.40, 0.020, 0.018), RAIL);
        }
        b.drum(w(0.62, FLOOR + 0.92, 2.17), q * Quat::from_rotation_x(TAU / 4.0), 0.09, 0.035, GOLD, 1.0);
        for k in 0..8 {
            let a = Quat::from_rotation_z(k as f32 * TAU / 8.0);
            b.block(at + q * (vec3(0.62, FLOOR + 0.92, 2.17) + a * vec3(0.0, 0.29, 0.0)), q * a, vec3(0.125, 0.022, 0.022), RAIL);
        }
        // 船尾灯
        b.limb(w(0.0, 3.5, 4.45), w(0.0, 4.25, 4.45), 0.035, 0.03, [0.20, 0.19, 0.20], PLASTIC);
        b.block(w(0.0, 4.30, 4.45), q, vec3(0.12, 0.025, 0.12), GOLD);
        b.block(w(0.0, 4.45, 4.45), q, vec3(0.085, 0.13, 0.085), [1.0, 0.78, 0.40]);
        b.out.last_mut().unwrap().glow = 0.35 + 0.6 * self.lit;
        b.put(1, w(0.0, 4.64, 4.45), q, vec3(0.14, 0.06, 0.14), GOLD, PLASTIC, 0.3);
        // ── 桅杆、横桁、帆 ──
        let top = 9.6;
        b.limb(w(0.0, FLOOR, MAST), w(0.0, top, MAST), 0.13, 0.075, RAIL, PLASTIC);
        b.limb(w(-2.15, 8.35, MAST - 0.16), w(2.15, 8.35, MAST - 0.16), 0.07, 0.07, RAIL, PLASTIC);
        self.sail(&mut b, &w, q);
        // 拉桅杆的绳子，和上面的横绳
        for s in [-1.0f32, 1.0] {
            for z in [-1.9, -0.4] {
                b.limb(w(s * 1.55, 2.8, z), w(s * 0.08, 8.0, MAST), 0.018, 0.018, ROPE, PLASTIC);
            }
            for k in 1..6 {
                let (a, c) = (vec3(s * 1.55, 2.8, -1.9), vec3(s * 1.55, 2.8, -0.4));
                let m = vec3(s * 0.08, 8.0, MAST);
                let t = k as f32 * 0.14;
                b.limb(at + q * a.lerp(m, t), at + q * c.lerp(m, t), 0.012, 0.012, ROPE, PLASTIC);
            }
        }
        b.limb(w(0.0, 3.75, -8.1), w(0.0, 9.0, MAST), 0.018, 0.018, ROPE, PLASTIC);
        b.limb(w(0.0, 4.2, 4.5), w(0.0, 9.0, MAST), 0.018, 0.018, ROPE, PLASTIC);
        // 桅顶一面长旗
        for k in 0..5 {
            let z = 0.16 + k as f32 * 0.24;
            let sway = (self.time * 3.1 - k as f32 * 0.9).sin() * 0.05 * k as f32;
            b.block(w(sway, top - 0.12, MAST + z), q * Quat::from_rotation_y((self.time * 3.1 - k as f32 * 0.9).cos() * 0.20), vec3(0.012, 0.15 - 0.024 * k as f32, 0.125), [0.86, 0.36, 0.20]);
        }
        // 锚和护舷
        b.limb(w(1.70, 1.05, -2.9), w(1.70, 2.25, -2.9), 0.04, 0.04, [0.22, 0.22, 0.24], PLASTIC);
        b.block(w(1.72, 1.02, -2.9), q, vec3(0.05, 0.05, 0.34), [0.22, 0.22, 0.24]);
        for z in [-2.4, 1.7, 3.6] {
            b.drum(w(-1.72, 1.25, z), q, 0.13, 0.26, ROPE, 1.0);
        }
        if let Some((k, far)) = self.plank.filter(|p| p.0 > 0.01) {
            // 从船舷推出去，搁到栈桥上
            let from = w(GATE.x + 0.12, GATE.y, GATE.z);
            let to = from.lerp(far, k) + Vec3::Y * (0.5 * (1.0 - k) * k * 2.0);
            let turn = frame(to - from, q * Vec3::Z);
            b.put(0, (from + to) / 2.0, turn, vec3(0.40, from.distance(to) / 2.0, 0.035), [0.60, 0.42, 0.26], WOOD, 2.0);
            let n = (from.distance(to) / 0.42) as usize;
            for i in 1..n {
                b.put(0, from.lerp(to, i as f32 / n as f32) + Vec3::Y * 0.045, turn, vec3(0.38, 0.025, 0.018), RAIL, PLASTIC, 2.0);
            }
        }
        b.out
    }
    /// 横帆：一条条布拼起来，中间鼓出去；收帆时卷到横桁上
    fn sail(&self, b: &mut Body, w: &dyn Fn(f32, f32, f32) -> Vec3, q: Quat) {
        const N: usize = 7;
        let (hi, z) = (8.25, MAST - 0.26);
        let long = 4.6 * (1.0 - self.furl);
        let breath = 1.0 + 0.08 * (self.time * 1.3).sin();
        if long > 0.25 {
            let row = |k: f32| (hi - long * k, z - 0.75 * breath * (k * TAU * 0.42).sin() * (long / 4.6));
            for n in 0..N {
                let (a, c) = (row(n as f32 / N as f32), row((n + 1) as f32 / N as f32));
                let tilt = (c.1 - a.1).atan2(a.0 - c.0);
                let half = vec2(a.0 - c.0, a.1 - c.1).length() / 2.0 + 0.01;
                let wide = 1.85 + 0.22 * n as f32 / N as f32;
                // 中间两条染成橙色，远远就认得出
                let c1 = if n == 2 || n == 3 { [0.86, 0.42, 0.22] } else { [0.88, 0.83, 0.70] };
                b.put(0, w(0.0, (a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0), q * Quat::from_rotation_x(tilt), vec3(wide, half, 0.022), c1, PLASTIC, 2.0);
            }
        }
        let roll = 0.05 + 0.17 * self.furl.sqrt();
        b.pin(w(0.0, hi - 0.05, z), q, roll, 1.9, [0.88, 0.83, 0.70]);
        for x in [-1.4, -0.5, 0.5, 1.4] {
            b.pin(w(x, hi - 0.05, z), q, roll + 0.012, 0.03, ROPE);
        }
    }
}
