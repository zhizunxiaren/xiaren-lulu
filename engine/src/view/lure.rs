//! 看得见的磁力：磁铁和通电线圈边上的铁屑顺着磁力线一串串排开，磁流体的面上立起一片尖刺。
//! 只看材料吸不吸磁，没有磁极或者近处没有这种东西就不花时间。
use super::fx::smooth;
use super::guise;
use super::render::Extra;
use crate::base::math::*;
use crate::content::matter::Phase;
use crate::world::field::CELL;
use crate::world::sim::Sim;

/// 离镜头这么远以内才画；一共最多多少根、多少个刺
const NEAR: f32 = 14.0;
const NEEDLES: usize = 480;
const SPIKES: usize = 200;
/// 多强的磁场排得动铁屑（特斯拉）
const STIR: f32 = 0.0012;
/// 一串几根，每根多长（米）
const CHAIN: usize = 6;
const LONG: f32 = 0.017;
/// 刺和刺隔多远（米），再高也就这么高
const APART: f32 = 0.030;
const TALL: f32 = 0.055;

/// 各极合起来在 p 处的磁场（特斯拉）
pub fn field_at(poles: &[(Vec3, f32)], p: Vec3) -> Vec3 {
    poles.iter().map(|(at, q)| {
        let d = p - *at;
        let s = d.length_squared() + 4e-4;
        d * (1e-7 * q / (s * s.sqrt()))
    }).sum()
}
/// 朝 way 立着的一根，粗细 r，半长 l
fn pin(pos: Vec3, way: Vec3, r: f32, l: f32, kind: usize, color: [f32; 3], look: u32, t: f32) -> Extra {
    Extra { kind, pos, rot: Quat::from_rotation_arc(Vec3::Y, way), size: vec3(r, l, r), color, look, glow: 0.0, t, wet: 0.0, char: 0.0, taper: if kind == 1 { 0.05 } else { 1.0 } }
}
pub fn shown(sim: &Sim, eye: Vec3) -> Vec<Extra> {
    let lib = sim.lib();
    let mut out = vec![];
    let wet = sim.field.kinds.iter().any(|k| lib.get(*k).magnetic > 0.0);
    let heaps: Vec<usize> = (0..sim.parts.len()).filter(|i| {
        let p = &sim.parts[*i];
        p.alive && p.mix.is_none() && lib.get(p.mat).magnetic > 0.0 && lib.get(p.mat).phase == Phase::Powder && sim.pos(*i).distance(eye) < NEAR
    }).collect();
    if !wet && heaps.is_empty() {
        return out;
    }
    let poles = sim.poles();
    if poles.is_empty() {
        return out;
    }
    for i in heaps {
        if out.len() < NEEDLES && guise::aloft(sim, i).is_none() {
            comb(sim, i, &poles, &mut out);
        }
    }
    if wet {
        let most = out.len() + SPIKES;
        bristle(sim, &poles, eye, most, &mut out);
    }
    out
}
/// 一堆铁屑铺开，从里到外每处起一串，头接着尾顺着磁力线走
fn comb(sim: &Sim, i: usize, poles: &[(Vec3, f32)], out: &mut Vec<Extra>) {
    let (p, at, h) = (&sim.parts[i], sim.seen(i).translation, sim.girth(i));
    let m = sim.lib().get(p.mat);
    let wide = h.x.max(h.z) * 2.2 + 0.05;
    if field_at(poles, at).length() * m.magnetic < STIR {
        return;
    }
    let low = at.y - h.y + 0.004;
    let color = (Vec3::from_array(p.color.unwrap_or(m.color)) * 0.6).to_array();
    let n = (p.mass * 160.0).clamp(14.0, 64.0) as usize;
    for k in 0..n {
        let (a, r) = (k as f32 * 2.4 + p.seed * 6.0, ((k as f32 + 0.5) / n as f32).sqrt() * wide);
        let mut q = vec3(at.x + a.cos() * r, low, at.z + a.sin() * r);
        for _ in 0..CHAIN {
            let b = field_at(poles, q);
            let s = b.length() * m.magnetic;
            // 贴着磁极的早被吸过去了；太弱的地方推不动
            if s < STIR || poles.iter().any(|x| x.0.distance_squared(q) < 1e-3) || out.len() >= NEEDLES {
                break;
            }
            let way = b.normalize();
            // 顺着地面躺，磁力线往上去的地方翘起来
            let way = way * if way.y < 0.0 { -1.0 } else { 1.0 };
            let lift = way.y * smooth(0.004, 0.06, s);
            let flat = vec3(way.x, 0.0, way.z).normalize_or(Vec3::X);
            let way = (flat * (1.0 - lift * lift).sqrt() + Vec3::Y * lift).normalize();
            let c = q + way * LONG * 0.5;
            out.push(pin(c, way, 0.0022, LONG * 0.62, 0, color, guise::Guise::of(m, p.t, 0.0).code(), p.t));
            q += flat * LONG * (1.0 - lift * lift).sqrt().max(0.35);
        }
    }
}
/// 磁流体：磁压顶着自重，能拱多高就立多高的刺，六角排开
fn bristle(sim: &Sim, poles: &[(Vec3, f32)], eye: Vec3, most: usize, out: &mut Vec<Extra>) {
    let (lib, f) = (sim.lib(), &sim.field);
    for i in f.live() {
        let q = f.pos(i);
        let top = vec3(q.x, f.h[i] + f.depth(i), q.y);
        if f.depth(i) < 0.01 || top.distance(eye) > NEAR || !poles.iter().any(|p| p.0.distance_squared(top) < 1.0) {
            continue;
        }
        let Some(id) = f.main_liquid(i) else { continue };
        let m = lib.get(id);
        if m.magnetic <= 0.0 {
            continue;
        }
        // 刺按整个世界的格子排，换一格接得上
        let row = APART * 0.866;
        let (z0, z1) = (((q.y - CELL / 2.0) / row).ceil() as i32, ((q.y + CELL / 2.0) / row).ceil() as i32);
        for a in z0..z1 {
            let shift = if a & 1 == 0 { 0.0 } else { APART / 2.0 };
            let (x0, x1) = (((q.x - CELL / 2.0 - shift) / APART).ceil() as i32, ((q.x + CELL / 2.0 - shift) / APART).ceil() as i32);
            for b in x0..x1 {
                let (x, z) = (b as f32 * APART + shift, a as f32 * row);
                let Some((y, _)) = f.level(x, z) else { continue };
                let p = vec3(x, y, z);
                let b = field_at(poles, p);
                let tall = (m.magnetic * b.length_squared() / (2.0 * 1.2566e-6 * m.density * 9.81)).min(TALL);
                // 磁铁露出来的地方没有液面
                let held = poles.chunks(2).any(|n| {
                    let c = (n[0].0 + n[n.len() - 1].0) / 2.0;
                    let r = n[0].0.distance(c).max(0.02);
                    vec2(p.x - c.x, p.z - c.z).length() < r * 1.25 && c.y + r > y
                });
                if tall < 0.006 || held || out.len() >= most {
                    continue;
                }
                let way = b.normalize() * if b.y < 0.0 { -1.0 } else { 1.0 };
                let way = (way + Vec3::Y * 1.2).normalize();
                out.push(pin(p + way * tall * 0.42, way, APART * (0.32 + 0.16 * tall / TALL), tall * 0.58, 1, m.color, guise::Guise::broth(m).code(), f.t[i]));
            }
        }
    }
}
