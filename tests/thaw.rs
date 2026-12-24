//! 冻住的水面在暖和的地方怎么化：从边上往里一圈圈缩小，几分钟看得出来，过桥的时间够。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const HOLD: f32 = 0.08;
fn sea() -> (Sim, Vec3) {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island");
    s.arrive(vec3(3.6, 0.0, 42.0));
    s.sky.hold = true;
    s.run(1.0);
    (s, vec3(3.6, 0.0, 38.0))
}
fn cold(s: &mut Sim, p: Vec3, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        s.tool_cold(p, DT);
        s.step();
    }
}
/// 离 p 多远以内：站得住的格子数、最厚、总共多少冰（立方米）
fn ice(s: &Sim, p: Vec3, r: f32) -> (usize, f32, f32) {
    let v: Vec<f32> = s.field.around(vec2(p.x, p.z), r).into_iter().map(|c| s.field.ice[c]).collect();
    (v.iter().filter(|x| **x >= HOLD).count(), v.iter().copied().fold(0.0, f32::max), v.iter().sum::<f32>() * 0.25)
}
#[test]
fn a_patch_shrinks_from_the_edge() {
    let (mut s, p) = sea();
    cold(&mut s, p, 4.0);
    let edge = |s: &Sim| {
        let v = s.field.around(vec2(p.x, p.z), 3.0);
        let far = v.iter().filter(|c| s.field.ice[**c] >= HOLD).map(|c| s.field.pos(*c).distance(vec2(p.x, p.z))).fold(0.0, f32::max);
        (ice(s, p, 3.0), far)
    };
    let mut line = vec![edge(&s)];
    for _ in 0..24 {
        s.run(30.0);
        line.push(edge(&s));
    }
    eprintln!("喷 4 秒的冰，每半分钟：{}", line.iter().map(|(i, r)| format!("{}格 半径{r:.1} 最厚{:.2}", i.0, i.1)).collect::<Vec<_>>().join("；"));
    let full = line[0].0 .0;
    assert!(line[2].0 .0 as f32 > full as f32 * 0.6, "一分钟就化掉一小半，来不及过河");
    let half = line.iter().position(|x| x.0 .0 * 2 <= full).unwrap();
    assert!((3..=12).contains(&half), "过了 {half} 个半分钟才缩掉一半");
    // 缩的是边：半径小了，中间还厚
    assert!(line[half].1 < line[0].1 && line[half].0 .1 > 0.12, "{:?}", line[half]);
    assert!(line[20].0 .2 < 1e-3, "十分钟还没化完");
}
/// 化掉多少冰，就要吸进多少热：放在冷热都不变的地方，冰一点不少
#[test]
fn ice_needs_heat_to_melt() {
    let (mut s, p) = sea();
    cold(&mut s, p, 4.0);
    s.field.air.iter_mut().for_each(|a| *a = 0.0);
    s.field.t.iter_mut().for_each(|t| *t = 0.0);
    let was = ice(&s, p, 3.0).2;
    s.run(120.0);
    let now = ice(&s, p, 3.0).2;
    assert!((was - now).abs() < was * 0.01, "零度的水里冰自己少了 {was} -> {now}");
}
/// 走开再回来，剩下的冰一样大、一样厚
#[test]
fn thaws_the_same_while_away() {
    for t in [90.0, 210.0] {
        let away = vec3(-300.0, 0.0, -400.0);
        let ((mut a, p), (mut b, _)) = (sea(), sea());
        cold(&mut a, p, 4.0);
        cold(&mut b, p, 4.0);
        let home = b.focus;
        a.run(t);
        b.journey(away, t);
        b.arrive(home);
        let (x, y) = (ice(&a, p, 3.0), ice(&b, p, 3.0));
        eprintln!("{t} 秒：守着 {x:?}，走开 {y:?}");
        assert!(x.0.abs_diff(y.0) <= 3 && (x.1 - y.1).abs() < 0.03 && (x.2 - y.2).abs() < 0.12);
    }
}
