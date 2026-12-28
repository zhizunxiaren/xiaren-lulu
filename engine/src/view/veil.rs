//! 一团团飘着的东西：扬在空中的粉、呛人的气、液里的一层絮。颜色和形状都由材料的特性来，每帧现算，没有就不花时间。
use super::fx::smooth;
use super::guise;
use super::render::FxInst;
use crate::base::math::*;
use crate::content::matter::Phase;
use crate::world::sim::{Cloud, Sim};
use std::collections::HashMap;

/// 一共最多画这么多团
const MOST: usize = 220;
/// 絮在液里悬多久才沉干净（秒）
const SETTLE: f32 = 25.0;
/// 空气每立方米多少公斤
const AIR: f32 = 1.2;

fn puff(p: Vec3, r: f32, c: Vec3, a: f32, s: f32, age: f32) -> FxInst {
    FxInst { ps: [p.x, p.y, p.z, r], c: [c.x, c.y, c.z, a], k: [1.0, s + age * 0.10, (s * 0.71).fract(), age * 0.8], vel: [0.0, 0.0, 0.0, 0.35] }
}
/// 扬着的粉和水里的沉淀。silt 是哪几堆粉落进液里多久了。一撮粉不是一粒，是一小团尘；化不开的沉到底以前，液里先浑一层
pub fn motes(sim: &Sim, eye: Vec3, silt: &HashMap<usize, f32>) -> Vec<FxInst> {
    let mut out = vec![];
    let (lib, now) = (sim.lib(), sim.time as f32 % 1000.0);
    for (i, p) in sim.parts.iter().enumerate() {
        if !p.alive || p.mix.is_some() || lib.get(p.mat).phase != Phase::Powder || out.len() > MOST {
            continue;
        }
        let at = sim.seen(i).translation;
        let far = at.distance(eye);
        if far > 60.0 {
            continue;
        }
        let c = Vec3::from_array(p.color.unwrap_or(lib.get(p.mat).color));
        let s = p.seed * 40.0 + i as f32 * 0.37;
        let few = if far > 25.0 { 1 } else { 3 };
        if let Some(h) = guise::aloft(sim, i) {
            let (r, a) = (0.26 + 0.55 * p.mass.cbrt(), 0.34 * smooth(0.1, 0.7, h) * (p.mass / 0.05).sqrt().min(1.2));
            for j in 0..few {
                let t = s + j as f32 * 2.1 + now * 0.5;
                let o = vec3(t.sin(), (t * 1.7).sin() * 0.5, (t * 2.3).cos()) * r * 0.55;
                out.push(puff(at + o, r * (0.8 + 0.3 * (s * 3.0 + j as f32).sin().abs()), c * (1.04 + 0.12 * t.cos()), a, t, now));
            }
        } else if let Some(age) = silt.get(&i).filter(|_| far < 18.0) {
            floc(sim, at, p.mass, c, s, *age, &mut out);
        }
    }
    for (k, (m, at, kg, _)) in sim.crumbs.iter().enumerate() {
        if at.distance(eye) < 18.0 {
            floc(sim, *at, *kg, Vec3::from_array(lib.get(*m).color), k as f32 * 1.3, 0.0, &mut out);
        }
    }
    out
}
/// 液里的一片絮：从液面看进去，慢慢打转，越来越淡。只在有液的地方，不漫到岸上
fn floc(sim: &Sim, at: Vec3, kg: f32, c: Vec3, s: f32, age: f32, out: &mut Vec<FxInst>) {
    let a = 0.62 * (kg / 0.05).sqrt().min(1.0) * (-age / SETTLE).exp();
    if a < 0.01 {
        return;
    }
    let wide = 0.16 + 0.02 * age.min(10.0);
    for j in 0..6 {
        let t = s + j as f32 * 2.4 + age * 0.12;
        let p = at + vec3(t.cos(), 0.0, t.sin()) * wide * (j as f32 / 5.0).sqrt();
        let r = 0.14 + 0.02 * (t * 3.0).sin();
        let wet = |x: f32, z: f32| sim.field.level(p.x + x, p.z + z).filter(|l| l.0 > sim.ground(p.x + x, p.z + z) + 0.02).map(|l| l.0);
        let Some(top) = wet(0.0, 0.0).filter(|_| [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].iter().all(|o| wet(o.0, o.1).is_some())) else { continue };
        let mut one = puff(p.with_y(top + 0.012), r * 1.5, c, a, t, age);
        one.vel[3] = 2.4;
        out.push(one);
    }
}
/// 呛人的气：颜色就是它自己的，提浓一些好认；没颜色的只有淡淡一层影。
/// 比空气重的贴着地淌，轻的往上翻
pub fn fume(c: &Cloud, i: usize, far: f32, color: [f32; 3], density: f32) -> Vec<FxInst> {
    let own = Vec3::from_array(color);
    let spread = own.max_element() - own.min_element();
    let plain = 1.0 - smooth(0.03, 0.15, spread);
    let a = (c.kg / (c.r * c.r) * 1.5).min(0.55) * (c.age * 2.0).min(1.0) * (1.15 - 0.60 * plain);
    if a < 0.010 {
        return vec![];
    }
    let grey = own.dot(vec3(0.30, 0.55, 0.15));
    let deep = (Vec3::splat(grey) + (own - grey) * 1.25).clamp(Vec3::splat(0.02), Vec3::ONE) * (0.55 + 0.42 * grey);
    let heavy = ((density - AIR) / AIR).clamp(-1.0, 1.0);
    let one = |j: usize| {
        let s = i as f32 * 0.37 + j as f32 * 1.257;
        let turn = s + c.age * 0.12;
        // 五团铺成主体，两团是卷起来的边
        let curl = j >= 5;
        let up = if curl { 0.10 + 0.18 * (s * 3.1 + c.age * 0.6).sin() - 0.25 * (heavy - 1.0) } else { -0.38 * heavy };
        let wide = 0.75 - 0.25 * (1.0 - heavy) * 0.5;
        let o = vec3(turn.cos() * wide, up, turn.sin() * wide) * c.r;
        let k = if curl { 0.6 } else { 1.0 };
        let col = deep * (0.72 + 0.28 * ((s * 1.9).sin() * 0.5 + 0.5));
        puff(c.p + o, c.r * if curl { 0.45 } else { 0.72 }, col, a * k, s, c.age)
    };
    (0..7).step_by(if far > 25.0 { 2 } else { 1 }).map(one).collect()
}
