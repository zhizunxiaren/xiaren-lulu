//! 装船的货：桦溪的一车干木料，白牙山雪橇上的旧灯轴，赤砂一箱垫着干草的透镜，雾沼的一桶灯油。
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
/// 透镜的半径和半厚
pub const LENS: (f32, f32) = (0.40, 0.085);
const STRAW: [f32; 3] = [0.86, 0.72, 0.36];
/// 赤砂烧出来的那块透镜：两面鼓，turn 的 y 轴是它的正面。big 是放大几倍，edge 是边的颜色
fn glass(b: &mut Body, c: Vec3, turn: Quat, big: f32, edge: [f32; 3]) {
    let (r, h) = (LENS.0 * big, LENS.1 * big);
    b.put(1, c, turn, vec3(r, h * 0.45, r), [0.72, 0.90, 0.88], GLASS, 1.0);
    for k in 0..20 {
        let t = turn * Quat::from_rotation_y(k as f32 * TAU / 20.0);
        b.block(c + t * vec3(0.0, 0.0, r), t, vec3(0.165 * r, h * 0.42, 0.012 * big), edge);
    }
    for s in [-1.0f32, 1.0] {
        b.put(1, c + turn * (Vec3::Y * s * h * 0.68), turn, vec3(r * 0.74, h * 0.26, r * 0.74), [0.80, 0.94, 0.92], GLASS, 1.0);
    }
}
/// 大灯的火在离地多高，透镜离火多远
pub const FLAME: f32 = 1.42;
pub const ORBIT: f32 = 0.82;
/// 烬山的大灯：三根桦溪的木料撑着白牙山的旧灯轴，轴上伸出一臂，挂着赤砂的透镜，绕着雾沼灯油的火转。
/// aim 是透镜朝哪（y 轴转角，0 朝 z），lit 是火着到几成
pub fn lantern(at: Vec3, aim: f32, lit: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let w = |x: f32, y: f32, z: f32| at + vec3(x, y, z);
    let iron = [0.34, 0.33, 0.35];
    let brass = [0.80, 0.60, 0.26];
    // 灯架：三根方木料，下面撑开，上面并拢，半腰拉三根横木
    let leg = |k: usize, y: f32| {
        let a = k as f32 * TAU / 3.0 + 1.57;
        vec3(a.sin(), 0.0, a.cos()) * (1.42 - 0.36 * y) + Vec3::Y * y
    };
    for k in 0..3 {
        let (a, c) = (at + leg(k, -0.12), at + leg(k, 3.35));
        b.put(0, (a + c) / 2.0, frame(c - a, Vec3::Y.cross(leg(k, 0.0)).normalize()), vec3(0.105, a.distance(c) / 2.0, 0.105), PALE.map(|c| c * [1.0, 0.93, 1.05][k]), WOOD, 2.0);
        let (a, c) = (at + leg(k, 0.62), at + leg((k + 1) % 3, 0.62));
        b.limb(a, c, 0.045, 0.045, OAK, PLASTIC);
        for y in [0.62, 3.05] {
            b.drum(at + leg(k, y), Quat::IDENTITY, 0.15, 0.05, ROPE, 1.0);
        }
    }
    // 灯轴：竖着从顶上的铁箍里穿下来，中间一段粗，和雪橇上那根是同一根
    b.put(1, w(0.0, 3.12, 0.0), Quat::IDENTITY, vec3(0.34, 0.05, 0.34), iron, IRON, 1.0);
    b.put(1, w(0.0, 2.96, 0.0), Quat::IDENTITY, vec3(0.075, 0.66, 0.075), iron, IRON, 1.0);
    b.put(1, w(0.0, 2.80, 0.0), Quat::IDENTITY, vec3(0.13, 0.17, 0.13), iron, IRON, 1.0);
    // 臂：一头挂透镜，一头是配重
    let q = Quat::from_rotation_y(aim);
    b.put(0, at + Vec3::Y * 2.36 + q * vec3(0.0, 0.0, 0.10), q, vec3(0.040, 0.040, ORBIT - 0.02), brass, IRON, 2.0);
    b.put(1, at + Vec3::Y * 2.36 - q * vec3(0.0, 0.0, 0.62), Quat::IDENTITY, vec3(0.13, 0.12, 0.13), iron, IRON, 1.0);
    let lens = at + Vec3::Y * FLAME + q * vec3(0.0, 0.0, ORBIT);
    for s in [-1.0f32, 1.0] {
        let top = at + Vec3::Y * 2.36 + q * vec3(s * 0.10, 0.0, ORBIT);
        b.limb(top, lens + q * vec3(s * 0.36, 0.38, 0.0), 0.026, 0.026, brass, IRON);
    }
    glass(&mut b, lens, q * Quat::from_rotation_x(TAU / 4.0), 1.28, brass);
    // 石墩上的油盆
    for (y, r, c) in [(0.22, 0.46, 0.92), (0.62, 0.40, 1.0)] {
        b.put(1, w(0.0, y, 0.0), Quat::IDENTITY, vec3(r, 0.20, r), [0.52, 0.49, 0.46].map(|v| v * c), STONE, 1.0);
    }
    b.put(1, w(0.0, 0.92, 0.0), Quat::IDENTITY, vec3(0.50, 0.10, 0.50), iron, IRON, 1.0);
    let oil = [0.16, 0.10, 0.04];
    let shine = [0, 1, 2].map(|k| oil[k] + ([1.0, 0.62, 0.20][k] - oil[k]) * lit);
    b.out.push(Extra { kind: 1, pos: w(0.0, 1.015, 0.0), rot: Quat::IDENTITY, size: vec3(0.44, 0.012, 0.44), color: shine, look: 11, glow: 0.35 * lit, t: 20.0, wet: 0.0, char: 0.0, taper: 1.0 });
    b.out
}
const STONE: u32 = 2;
/// 垫着干草的木箱。lens 是透镜中心（箱子的坐标）和朝向，盖上以后不画；lid 是盖子合上了几成
pub fn chest(at: Vec3, yaw: f32, lens: Option<(Vec3, Quat)>, lid: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw);
    let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
    let (r, h) = (0.56, 0.24);
    b.put(0, w(0.0, 0.05, 0.0), q, vec3(r, 0.03, r), OAK, WOOD, 2.0);
    for s in [-1.0f32, 1.0] {
        for k in 0..2 {
            let y = 0.17 + k as f32 * 0.21;
            b.put(0, w(s * r, y, 0.0), q, vec3(0.028, 0.098, r + 0.028), PALE.map(|c| c * (0.96 + 0.06 * k as f32)), WOOD, 2.0);
            b.put(0, w(0.0, y, s * r), q, vec3(r, 0.098, 0.028), PALE.map(|c| c * (1.02 - 0.06 * k as f32)), WOOD, 2.0);
        }
        for t in [-1.0f32, 1.0] {
            b.put(0, w(s * (r + 0.04), h + 0.02, t * (r - 0.06)), q, vec3(0.022, h, 0.05), OAK, WOOD, 2.0);
        }
    }
    if lid < 1.0 {
        // 干草：一根根横七竖八，中间留个窝
        for k in 0..64 {
            let a = k as f32 * 2.399;
            let far = 0.46 * ((k as f32 + 0.5) / 64.0).sqrt();
            let turn = q * Quat::from_rotation_y(a * 1.7) * Quat::from_rotation_z((k as f32 * 1.3).sin() * 0.35);
            b.put(0, w(a.cos() * far, 0.16 + 0.42 * far * far + 0.02 * (k as f32 * 2.1).sin(), a.sin() * far), turn, vec3(0.13, 0.012, 0.014), STRAW.map(|c| c * (0.85 + 0.25 * (k as f32 * 0.7).sin().abs())), PLASTIC, 2.0);
        }
    }
    if let Some((p, turn)) = lens.filter(|_| lid < 1.0) {
        glass(&mut b, at + q * p, turn, 1.0, [0.56, 0.74, 0.68]);
    }
    if lid > 0.0 {
        // 盖子从旁边抬过来放平
        let up = 1.0 - lid;
        let turn = q * Quat::from_rotation_z(-up * 1.2);
        for k in 0..4 {
            let x = (k as f32 - 1.5) * 0.29;
            b.put(0, w(0.95 * up, 0.51 + 0.35 * up, 0.0) + turn * vec3(x, 0.0, 0.0), turn, vec3(0.140, 0.022, r + 0.03), PALE.map(|c| c * [1.0, 0.94, 1.04, 0.97][k]), WOOD, 2.0);
        }
        for z in [-0.36, 0.36] {
            b.put(0, w(0.95 * up, 0.51 + 0.35 * up, 0.0) + turn * vec3(0.0, 0.035, z), turn, vec3(r + 0.02, 0.018, 0.045), OAK, WOOD, 2.0);
        }
    }
    b.out
}
const GLASS: u32 = 4;
/// 油桶放稳后中心在车上的哪里
pub const KEG: Vec3 = vec3(0.0, 1.04, 0.0);
/// 一只竖着的油桶：木板箍着两道铁圈，塞子打紧了没有，绳子捆了没有
pub fn keg(at: Vec3, q: Quat, plugged: bool, tied: bool) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let n = 12;
    for k in 0..n {
        let a = k as f32 * TAU / n as f32;
        let t = q * Quat::from_rotation_y(a);
        for s in [-1.0f32, 1.0] {
            // 中间鼓、两头收
            let lean = t * Quat::from_rotation_x(-s * 0.13);
            b.put(0, at + t * vec3(0.0, s * 0.20, 0.272), lean, vec3(0.078, 0.215, 0.022), OAK.map(|c| c * (0.86 + 0.24 * ((k * 5 % 7) as f32 / 6.0))), WOOD, 2.0);
        }
    }
    b.drum(at + q * Vec3::Y * 0.385, q, 0.235, 0.012, OAK, 1.0);
    for y in [-0.20f32, 0.20] {
        for k in 0..n {
            let t = q * Quat::from_rotation_y((k as f32 + 0.5) * TAU / n as f32);
            b.put(0, at + t * vec3(0.0, y, 0.298), t, vec3(0.082, 0.026, 0.010), [0.25, 0.25, 0.27], IRON, 2.0);
        }
    }
    b.drum(at + q * vec3(0.0, if plugged { 0.405 } else { 0.455 }, 0.0), q, 0.050, 0.045, PALE, 1.0);
    if tied {
        for z in [-0.12, 0.12] {
            for s in [-1.0f32, 1.0] {
                b.limb(at + q * vec3(s * 0.45, -0.44, z), at + q * vec3(s * 0.20, 0.42, z), 0.016, 0.016, ROPE, PLASTIC);
            }
            b.limb(at + q * vec3(-0.20, 0.42, z), at + q * vec3(0.20, 0.42, z), 0.016, 0.016, ROPE, PLASTIC);
        }
    }
    b.out
}
