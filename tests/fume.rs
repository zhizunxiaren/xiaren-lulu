//! 烧出来的烟有没有毒，看它是什么做的：塑料、橡胶烧不干净，带硫的冒二氧化硫，缺氧闷着的冒一氧化碳。
//! 站得近、浓了才呛人；敞着的地方走开几步就没事，头上有顶才积得起来。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;

const STUFF: &str = r#"
material crate_plastic "塑料箱" { density = 950; tough = 600; hard = 0.15; resin = 1; }
material clean_coal "无烟煤" { density = 1400; tough = 60; hard = 0.3; carbon = 0.9; }
material brown_coal "带硫的煤" { density = 1400; tough = 60; hard = 0.3; carbon = 0.9; sulfide = 0.04; }
"#;
/// 一块东西，点着（或只剩暗火），头上有没有顶。返回站在 far 米外吸到的烟、东西的编号和世界
fn fire(pg: &Arc<Program>, name: &str, w: f32, roof: bool, lit: bool) -> (Sim, usize) {
    let mut s = world(pg);
    if roof {
        let stone = pg.lib.find("stone").unwrap();
        let y = s.ground(0.0, 0.0) + 2.6;
        let i = s.spawn_piece(stone, Shape::Box, vec3(4.0, 0.1, 4.0), Pose::from_translation(vec3(0.0, y, 0.0)), 8000.0, Vec3::ZERO, 18.0);
        let b = s.parts[i].body;
        s.phys.bodies[b].set_body_type(rapier3d::prelude::RigidBodyType::Fixed, true);
    }
    let i = put(&mut s, pg.lib.find(name).unwrap(), w, 18.0).unwrap();
    let at = pg.lib.burns(s.parts[i].mat).unwrap().at;
    s.parts[i].t = at + 60.0;
    s.parts[i].burning = lit;
    if !lit {
        s.parts[i].char = 0.4;
        s.parts[i].t = at * 0.8;
    }
    s.run(0.5);
    assert!(s.parts[i].alive && s.parts[i].burning == lit, "{name} 没烧成想要的样子");
    (s, i)
}
fn breathe(s: &Sim, far: f32) -> f32 {
    s.touch(vec3(far, s.ground(far, 0.0), 0.0), 1.7).smoke
}
#[test]
fn what_burns_decides_the_smoke() {
    let pg = compile(STUFF.into());
    let at = |n: &str, far: f32| breathe(&fire(&pg, n, 0.4, false, true).0, far);
    let near: Vec<(&str, f32, f32)> = ["wood", "clean_coal", "crate_plastic", "brown_coal"].map(|n| (n, at(n, 1.2), at(n, 3.8))).to_vec();
    eprintln!("站在一米二外、三米八外：{near:?}");
    let v = |n: &str| near.iter().find(|x| x.0 == n).unwrap().1;
    assert!(v("crate_plastic") > v("wood") + 0.1 && v("brown_coal") > v("clean_coal") + 0.1);
    assert!((v("wood") - v("clean_coal")).abs() < 0.1, "干净的火不该更呛");
    assert!(near.iter().all(|x| x.2 < 0.05), "敞着的地方走开几步就没事");
}
#[test]
fn a_small_piece_is_not_deadly() {
    let pg = compile(STUFF.into());
    let v = [0.1, 0.4, 1.0].map(|w| breathe(&fire(&pg, "crate_plastic", w, false, true).0, 1.2 + w / 2.0));
    eprintln!("塑料块边长 0.1、0.4、1 米：{v:?}");
    assert!(v[0] < 0.1 && v[0] < v[1] && v[1] < v[2]);
}
#[test]
fn a_roof_keeps_it_in() {
    let pg = compile(STUFF.into());
    for (n, lit) in [("crate_plastic", true), ("wood", false)] {
        let (open, _) = fire(&pg, n, 0.6, false, lit);
        let (mut shut, i) = fire(&pg, n, 0.6, true, lit);
        let (a, b) = (breathe(&open, 2.5), breathe(&shut, 2.5));
        eprintln!("{n} {}：露天 {a:.2}，有顶 {b:.2}", if lit { "烧着" } else { "暗火" });
        assert!(b > a + 0.1);
        assert!(lit || a == 0.0, "露天的暗火不呛人");
        // 灭透了，烟就散了
        (shut.parts[i].t, shut.parts[i].burning) = (18.0, false);
        shut.run(1.0);
        assert_eq!(breathe(&shut, 2.5), 0.0);
    }
}
