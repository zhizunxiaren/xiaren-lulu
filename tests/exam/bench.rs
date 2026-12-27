//! 试东西用的台子：一块平地，放上一份材料，对它做点什么，再称一称。anything.rs 和 exam.rs 合用。
#![allow(dead_code)]
pub use engine::base::math::*;
pub use engine::content::geom::Shape;
pub use engine::content::lang::Program;
pub use engine::content::matter::*;
pub use engine::world::sim::*;
pub use rapier3d::prelude::Pose;
pub use std::sync::Arc;

/// 游戏的全部内容，外加 text 里写的材料
pub fn compile(text: String) -> Arc<Program> {
    let mut f = lulu::content::builtin();
    f.push(("any.lulu".into(), text.clone()));
    Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}\n{text}", e[0])))
}
/// 平地，没风没草，天不变
pub fn world(pg: &Arc<Program>) -> Sim {
    let mut s = Sim::empty(pg.clone());
    s.field.grass.fill(0.0);
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    s.focus = vec3(3.0, 1.0, 3.0);
    s
}
/// 放一份：硬的一块，粉一堆，液体一滩，气一团。w 是边长
pub fn put(s: &mut Sim, id: MatId, w: f32, t: f32) -> Option<usize> {
    put_block(s, id, Vec3::splat(w), t)
}
/// 同上，固体可以是长宽高不一样的一块
pub fn put_block(s: &mut Sim, id: MatId, size: Vec3, t: f32) -> Option<usize> {
    let (m, g) = (s.lib().get(id).clone(), s.ground(0.0, 0.0));
    let kg = m.density * size.x * size.y * size.z;
    match m.phase {
        Phase::Liquid => {
            let pg = s.pg.clone();
            s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), id, kg * 3.0, t);
            None
        }
        Phase::Gas => {
            s.emit(id, kg * 20.0, vec3(0.0, g + 1.0, 0.0), t);
            None
        }
        Phase::Powder => Some(s.spawn_loose(id, kg, vec3(0.0, g + 0.02, 0.0), Vec3::ZERO, t)),
        Phase::Solid => Some(s.spawn_piece(id, Shape::Box, size / 2.0, Pose::from_translation(vec3(0.0, g + size.y / 2.0 + 0.005, 0.0)), kg, Vec3::ZERO, t)),
    }
}
/// 世界里每种材料有多少公斤：东西、地上的液体、结的冰、气团
pub fn stock(s: &Sim) -> Vec<f32> {
    let area = engine::world::field::CELL.powi(2);
    let mut v = vec![0.0f32; s.lib().mats.len()];
    s.parts.iter().filter(|p| p.alive).for_each(|p| v[p.mat.0 as usize] += p.mass);
    s.grit().for_each(|(m, kg)| v[m.0 as usize] += kg);
    for c in s.field.around(Vec2::ZERO, 8.0) {
        for (k, l) in s.field.kinds.iter().zip(&s.field.liq) {
            v[k.0 as usize] += l[c] * area * s.lib().get(*k).density;
        }
        if let Some(ice) = s.field.main_liquid(c).and_then(|m| s.lib().get(m).freezes) {
            // 结成冰的那部分还记在液体的深浅里，别数两遍
            let was = s.field.main_liquid(c).unwrap();
            let kg = s.field.ice[c] * area * s.lib().get(was).density;
            v[ice.0 as usize] += kg;
            v[was.0 as usize] -= kg;
        }
    }
    s.clouds.iter().for_each(|c| v[c.mat.0 as usize] += c.kg);
    v
}
/// 有没有算坏的数，东西是不是碎得没完
pub fn sane(s: &Sim) -> Option<String> {
    for (i, p) in s.parts.iter().enumerate().filter(|x| x.1.alive) {
        let q = s.pos(i);
        if !(p.mass.is_finite() && p.mass >= 0.0 && p.t.is_finite() && (-274.0..4000.0).contains(&p.t) && p.wet.is_finite() && p.char.is_finite() && q.is_finite()) {
            return Some(format!("部件坏了：{} 公斤 {} ℃ 湿 {} 焦 {} 在 {q}", p.mass, p.t, p.wet, p.char));
        }
    }
    for c in s.field.around(Vec2::ZERO, 8.0) {
        let (t, ice, h) = (s.field.t[c], s.field.ice[c], s.field.h[c]);
        if !(t.is_finite() && ice.is_finite() && ice >= 0.0 && h.is_finite()) || s.field.liq.iter().any(|l| !l[c].is_finite() || l[c] < 0.0) {
            return Some(format!("地面坏了：{t} ℃ 冰 {ice} 高 {h}"));
        }
    }
    if let Some(c) = s.clouds.iter().find(|c| !(c.kg.is_finite() && c.t.is_finite() && c.p.is_finite())) {
        return Some(format!("气团坏了：{} 公斤 {} ℃", c.kg, c.t));
    }
    let n = s.parts.iter().filter(|p| p.alive).count();
    (n > 200).then(|| format!("碎成了 {n} 块"))
}
/// 对着东西（或者它原来那处）做一件事，做几秒。每半秒查一回数
pub fn work(s: &mut Sim, i: Option<usize>, secs: f32, bad: &mut Vec<String>, mut f: impl FnMut(&mut Sim, Vec3)) {
    let mut at = i.map_or(vec3(0.0, s.ground(0.0, 0.0), 0.0), |i| s.pos(i));
    for k in 0..(secs / DT) as usize {
        if let Some(i) = i.filter(|i| s.parts[*i].alive) {
            at = s.pos(i);
        }
        f(s, at);
        s.step();
        if k % 30 == 29 {
            if let Some(e) = sane(s) {
                bad.push(e);
                return;
            }
        }
    }
}
