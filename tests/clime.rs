//! 一个地方一个样：走到桦溪、白牙山、赤砂和雾沼，光线、飘的东西和音乐都换；站在边上来回走，音乐不来回换。
use engine::base::math::*;
use engine::view::audio::Tune;
use lulu::game::{Game, Input, Mode};

fn go(g: &mut Game, x: f32, z: f32) {
    g.sim.arrive(vec3(x, 0.0, z));
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.cam.pivot = g.me.pos.y;
    (0..3).for_each(|_| g.update(&Input::default(), 1.0 / 60.0));
}
#[test]
fn each_place_has_its_own_air() {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    g.sim.hour = 10.0;
    for (name, x, z, tune, want) in [("灰湾", 0.0, 0.0, Tune::Calm, [0.0; 4]), ("桦溪", 60.0, -384.0, Tune::Birch, [1.0, 0.0, 0.0, 0.0]), ("雪线营地", -20.0, -651.0, Tune::Peak, [0.0, 1.0, 0.0, 0.0]), ("赤砂驿", 560.0, -146.0, Tune::Sand, [0.0, 0.0, 1.0, 0.0]), ("雾沼", -500.0, -202.0, Tune::Marsh, [0.0, 0.0, 0.0, 1.0]), ("烬山", 520.0, 500.0, Tune::Calm, [0.0; 4])] {
        go(&mut g, x, z);
        let k = g.clime(g.me.pos);
        println!("{name} {k:.2?} {:?}", g.tune());
        assert!(k.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.1), "{name}");
        assert_eq!(g.tune(), tune, "{name}");
    }
}
#[test]
fn the_edge_does_not_flicker() {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    g.sim.hour = 10.0;
    let mut turns = 0;
    go(&mut g, 60.0, -384.0 + 160.0);
    let mut was = g.tune();
    for k in 0..12 {
        go(&mut g, 60.0, -384.0 + 185.0 + 6.0 * (k as f32 * 1.7).sin());
        turns += (g.tune() != was) as u32;
        was = g.tune();
    }
    assert!(turns <= 1, "在边上走走，曲子换了 {turns} 回");
}
/// 旱田浇透以后草木慢慢长回来，地干了也不变回去，走远再回来还是绿的；没旱过的地方不受影响
#[test]
fn a_parched_field_turns_green() {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    g.sim.hour = 10.0;
    g.sim.sky.hold = true;
    go(&mut g, 112.0, -404.0);
    let at = |g: &Game, x: f32, z: f32| g.sim.field.cell(x, z).unwrap();
    let (a, b, far) = (at(&g, 127.0, -403.0), at(&g, 131.0, -406.0), at(&g, 100.0, -404.0));
    assert!(g.sim.field.thirst(a) > 0.8 && g.sim.field.thirst(b) > 0.8, "田没有旱");
    assert_eq!(g.sim.field.thirst(far), 0.0);
    g.sim.field.wet(a, 1.0);
    let secs = |g: &mut Game, s: f32| (0..(s * 60.0) as usize).for_each(|_| g.sim.step());
    secs(&mut g, 15.0);
    let half = g.sim.field.thirst(a);
    assert!((0.3..0.95).contains(&half), "应该是慢慢转绿的：{half}");
    secs(&mut g, 100.0);
    assert!(g.sim.field.thirst(a) < 0.1 && g.sim.field.damp[a] < 0.2, "没有长回来 {}", g.sim.field.thirst(a));
    assert!(g.sim.field.thirst(b) > 0.8, "没浇的地方也绿了");
    go(&mut g, -20.0, -640.0);
    go(&mut g, 112.0, -404.0);
    let (a, b) = (at(&g, 127.0, -403.0), at(&g, 131.0, -406.0));
    assert!(g.sim.field.thirst(a) < 0.1 && g.sim.field.thirst(b) > 0.8);
}
