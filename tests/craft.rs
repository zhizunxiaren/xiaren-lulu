//! 自己做工具：把两件东西绑成一件，握着挥动。结果只看绑出来的东西是什么样。
use engine::base::math::*;
use engine::world::heft::Heft;
use lulu::game::{Game, Input};

fn yard(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-craft-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    g.sim.arrive(vec3(4.0, 0.0, 56.0));
    g.me.pos = vec3(4.0, g.sim.ground(4.0, 56.0) + 0.95, 56.0);
    g.cam.third = false;
    tick(&mut g, &Input::default(), 0.5);
    g
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
fn press(g: &mut Game, i: Input) {
    g.update(&i, 1.0 / 60.0);
}
fn look(g: &mut Game, at: Vec3) {
    for _ in 0..4 {
        g.aim_camera();
        let d = (at - g.me.eye()).normalize();
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
    }
    g.aim_camera();
}
/// 放一件在身前，返回它的部件
fn lay(g: &mut Game, name: &str, x: f32, z: f32) -> usize {
    let p = g.me.pos + vec3(x, 0.0, z);
    let n = g.sim.parts.len();
    g.sim.spawn_asset(name, p.with_y(g.sim.ground(p.x, p.z) + 0.02), 0.0).unwrap();
    tick(g, &Input::default(), 0.4);
    n
}
fn grab(g: &mut Game, i: usize) {
    look(g, g.sim.pos(i));
    press(g, Input { lmb_down: true, ..Default::default() });
    tick(g, &Input::default(), 0.4);
}
/// 捡木棍，对准石头按 G，得到一把有柄的锤；先拿哪一件都行
#[test]
fn stick_and_stone_make_a_hammer() {
    for stick_first in [true, false] {
        let mut g = yard("make");
        let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, "cobble", 0.9, -1.3));
        let (a, b) = if stick_first { (a, b) } else { (b, a) };
        grab(&mut g, a);
        assert_eq!(g.held_part(), Some(a), "没拿起来 {:?}", g.target());
        let at = g.sim.pos(b);
        look(&mut g, at);
        press(&mut g, Input { tie: true, ..Default::default() });
        assert!(g.sim.parts[a].body == g.sim.parts[b].body, "没绑上 {stick_first} {:?}", g.target());
        tick(&mut g, &Input::default(), 1.0);
        let h = g.sim.heft(g.held_part().expect("绑好以后没拿在手里"));
        assert!(h.reach > 0.7 && h.hard > 0.5 && (2.0..8.0).contains(&h.kg), "{h:?}");
        // 握着的一端在手边，头朝上斜在身前
        let stone = if stick_first { b } else { a };
        let d = g.sim.pos(stone) - g.me.pos;
        assert!(d.length() < 1.6 && d.y > 0.3 && d.dot(g.me.dir().with_y(0.0)) > 0.1, "石头在 {d}");
    }
}
/// 抡到木箱上砸得坏，石头头敲不动铁；挥完手里的东西还在
#[test]
fn swing_what_you_made() {
    let mut g = yard("swing");
    let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, "cobble", 0.9, -1.3));
    grab(&mut g, a);
    let at = g.sim.pos(b);
    look(&mut g, at);
    press(&mut g, Input { tie: true, ..Default::default() });
    let hp = |g: &Game, r: std::ops::Range<usize>| r.map(|i| if g.sim.parts[i].alive { g.sim.parts[i].hp } else { 0.0 }).sum::<f32>();
    let from = g.sim.parts.len();
    lay(&mut g, "crate", 0.0, -2.0);
    let all = from..g.sim.parts.len();
    let was = hp(&g, all.clone());
    for _ in 0..6 {
        let at = g.me.pos + vec3(0.0, -0.4, -2.0);
        look(&mut g, at);
        press(&mut g, Input { lmb_down: true, ..Default::default() });
        tick(&mut g, &Input::default(), 0.6);
    }
    let now = hp(&g, all);
    assert!(g.held_part().is_some_and(|i| g.sim.heft(i).reach > 0.7), "挥着挥着没了");
    assert!(now < was * 0.8, "六下只从 {was} 砸到 {now}");
}
/// 石片绑成斧，劈木头比石块快；太重的抡不起来
#[test]
fn edge_and_weight_matter() {
    let make = |head: &str| {
        let mut g = yard(head);
        let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, head, 0.9, -1.3));
        grab(&mut g, a);
        let at = g.sim.pos(b);
        look(&mut g, at);
        press(&mut g, Input { tie: true, ..Default::default() });
        assert!(g.sim.parts[a].body == g.sim.parts[b].body, "{head} 没绑上 {:?}", g.target());
        g.sim.heft(a)
    };
    let (flake, cobble) = (make("flake"), make("cobble"));
    assert!(flake.edge > 0.4 && cobble.edge < 0.1, "{flake:?} {cobble:?}");
    assert!(cobble.blow() > flake.blow() && Heft::HAMMER.blow() > flake.blow());
}
