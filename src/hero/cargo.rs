//! 装船的货：桦溪的一车干木料，白牙山雪橇上的旧灯轴。
use super::brick::frame;
use super::{Body, PLASTIC, TAU};
use engine::base::math::*;
use engine::view::render::Extra;

const WOOD: u32 = 1;
const IRON: u32 = 3;
const OAK: [f32; 3] = [0.50, 0.34, 0.20];
const PALE: [f32; 3] = [0.80, 0.62, 0.40];
const ROPE: [f32; 3] = [0.74, 0.62, 0.42];
/// 木料的半长
pub const LOG: f32 = 1.45;

/// 第 n 根木料放稳后在车上的哪里（车的坐标，车头朝 -z）
pub fn rest(n: usize) -> Vec3 {
    [vec3(-0.19, 0.79, 0.0), vec3(0.19, 0.79, 0.0), vec3(0.0, 1.10, 0.0)][n]
}
/// 一根方木料；strap 是捆上了没有
fn timber(b: &mut Body, p: Vec3, q: Quat, n: usize) {
    b.put(0, p, q, vec3(0.155, 0.15, LOG), PALE.map(|c| c * [1.0, 0.93, 1.05][n]), WOOD, 2.0);
}
/// 两轮车和车上的木料。logs 是每根离放稳的地方还差多高，没有的不画；tied 是捆好了没有
pub fn cart(at: Vec3, yaw: f32, logs: &[f32], tied: bool) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw);
    let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
    b.put(0, w(0.0, 0.58, 0.0), q, vec3(0.46, 0.045, 1.05), OAK, WOOD, 2.0);
    for s in [-1.0f32, 1.0] {
        // 车把一直伸到前面，搁在地上的支脚
        b.put(0, w(s * 0.40, 0.50, -0.55), q, vec3(0.045, 0.045, 1.65), OAK, WOOD, 2.0);
        b.put(0, w(s * 0.40, 0.24, -0.95), q, vec3(0.040, 0.24, 0.040), OAK, WOOD, 2.0);
        b.put(0, w(s * 0.44, 0.76, 0.85), q, vec3(0.035, 0.20, 0.045), OAK, WOOD, 2.0);
        b.put(0, w(s * 0.44, 0.76, -0.75), q, vec3(0.035, 0.20, 0.045), OAK, WOOD, 2.0);
        // 轮子：一圈木头，四根辐条
        let hub = q * Quat::from_rotation_z(TAU / 4.0);
        b.drum(w(s * 0.60, 0.44, 0.15), hub, 0.09, 0.075, [0.24, 0.24, 0.26], 1.0);
        for k in 0..10 {
            let a = k as f32 * TAU / 10.0;
            let t = q * Quat::from_rotation_x(a);
            b.block(w(s * 0.60, 0.44, 0.15) + t * vec3(0.0, 0.39, 0.0), t, vec3(0.045, 0.045, 0.134), OAK);
        }
        for k in 0..4 {
            b.block(w(s * 0.60, 0.44, 0.15), q * Quat::from_rotation_x(k as f32 * TAU / 8.0), vec3(0.022, 0.37, 0.026), OAK);
        }
    }
    b.limb(w(-0.66, 0.44, 0.15), w(0.66, 0.44, 0.15), 0.035, 0.035, [0.24, 0.24, 0.26], PLASTIC);
    for (n, up) in logs.iter().enumerate().take(3) {
        timber(&mut b, at + q * (rest(n) + Vec3::Y * *up), q, n);
    }
    if tied {
        for z in [-0.65, 0.65] {
            for (a, c) in [(vec3(-0.45, 0.60, z), vec3(-0.37, 0.95, z)), (vec3(-0.37, 0.95, z), vec3(-0.17, 1.27, z)), (vec3(-0.17, 1.27, z), vec3(0.17, 1.27, z)), (vec3(0.17, 1.27, z), vec3(0.37, 0.95, z)), (vec3(0.37, 0.95, z), vec3(0.45, 0.60, z))] {
                b.limb(at + q * a, at + q * c, 0.022, 0.022, ROPE, PLASTIC);
            }
        }
    }
    b.out
}
/// 雪橇上捆着的旧灯轴
pub fn sled(at: Vec3, yaw: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw);
    let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
    for s in [-1.0f32, 1.0] {
        b.put(0, w(s * 0.34, 0.06, 0.05), q, vec3(0.035, 0.05, 0.95), OAK, WOOD, 2.0);
        // 前面翘起来
        let (a, c) = (w(s * 0.34, 0.06, -0.88), w(s * 0.34, 0.36, -1.22));
        b.put(0, (a + c) / 2.0, frame(c - a, q * Vec3::X), vec3(0.035, a.distance(c) / 2.0 + 0.03, 0.05), OAK, WOOD, 2.0);
        for z in [-0.6, 0.0, 0.6] {
            b.put(0, w(s * 0.34, 0.17, z), q, vec3(0.03, 0.09, 0.04), OAK, WOOD, 2.0);
        }
    }
    b.limb(w(-0.36, 0.36, -1.22), w(0.36, 0.36, -1.22), 0.03, 0.03, OAK, PLASTIC);
    for k in 0..6 {
        b.put(0, w(0.0, 0.28, -0.75 + k as f32 * 0.30), q, vec3(0.42, 0.025, 0.11), PALE, WOOD, 2.0);
    }
    // 轴：一根粗铁，中间一段粗，两头磨细，一侧带键
    let iron = [0.34, 0.33, 0.35];
    let lie = q * Quat::from_rotation_x(TAU / 4.0);
    b.put(1, w(0.0, 0.42, 0.0), lie, vec3(0.085, 0.92, 0.085), iron, IRON, 1.0);
    b.put(1, w(0.0, 0.42, 0.05), lie, vec3(0.135, 0.20, 0.135), iron, IRON, 1.0);
    for z in [-0.62, 0.66] {
        b.put(1, w(0.0, 0.42, z), lie, vec3(0.115, 0.055, 0.115), iron, IRON, 1.0);
        for (a, c) in [(vec3(-0.40, 0.30, z + 0.12), vec3(-0.09, 0.52, z + 0.12)), (vec3(-0.09, 0.52, z + 0.12), vec3(0.09, 0.52, z + 0.12)), (vec3(0.09, 0.52, z + 0.12), vec3(0.40, 0.30, z + 0.12))] {
            b.limb(at + q * a, at + q * c, 0.018, 0.018, ROPE, PLASTIC);
        }
    }
    b.out
}
