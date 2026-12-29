//! 耳朵：屋里、山口、空地听起来不同；大海有浪，溪水没有；火有大小远近；脚下的声音跟着地面走。
use engine::base::math::*;
use engine::view::audio::Ambient;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;

fn wait(g: &mut Game, s: f32) {
    (0..(s / DT) as usize).for_each(|_| g.update(&Input::default(), DT));
}
/// 站到这里（向东、向北），听半秒
fn at(g: &mut Game, x: f32, y: f32) -> Ambient {
    let z = -y;
    g.sim.arrive(vec3(x, 0.0, z));
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.me.vel = Vec3::ZERO;
    wait(g, 0.5);
    g.audio.heard()
}
fn island() -> Game {
    let mut g = Game::new(false);
    g.start_new();
    g.sim.hour = 11.0;
    g
}
#[test]
fn places_answer_in_their_own_way() {
    let mut g = island();
    let (lawn, cut, home) = (at(&mut g, 9.0, 28.0), at(&mut g, -20.0, 690.0), at(&mut g, 73.0, 397.0));
    println!("草坡 屋 {:.2} 谷 {:.2}；山口 屋 {:.2} 谷 {:.2} 隔 {:.2} 秒；桦娘家 屋 {:.2} 谷 {:.2}", lawn.room, lawn.vale, cut.room, cut.vale, cut.gap, home.room, home.vale);
    assert!(lawn.room == 0.0 && lawn.vale < 0.05, "空地上不该有回声");
    assert!(cut.vale > 0.6 && cut.room < 0.1 && cut.gap > 0.05);
    assert!(home.room > 0.6 && home.vale < 0.1);
}
#[test]
fn sea_has_waves_and_a_pond_does_not() {
    let mut g = island();
    let (bar, lake) = (at(&mut g, 106.0, 150.0), at(&mut g, -96.0, 640.0));
    println!("沙堤 浪 {:.2} 溪 {:.2}；山湖 浪 {:.2} 溪 {:.2}", bar.sea.gain, bar.brook.gain, lake.sea.gain, lake.brook.gain);
    assert!(bar.sea.gain > 0.6 && lake.sea.gain < 0.02);
}
#[test]
fn a_field_on_fire_sounds_bigger_than_a_torch() {
    let mut g = island();
    at(&mut g, 9.0, 28.0);
    let me = vec2(g.me.pos.x, g.me.pos.z);
    let mut burn = |r: f32| {
        let cells: Vec<_> = g.sim.field.around(me + vec2(6.0, 0.0), r);
        for i in cells {
            (g.sim.field.grass[i], g.sim.field.damp[i]) = (1.0, 0.0);
            g.sim.field.ignite(i);
        }
        g.update(&Input::default(), DT);
        g.audio.heard()
    };
    let (small, big) = (burn(0.4), burn(4.0));
    println!("一小簇：大小 {:.2}，响 {:.2}；一大片：大小 {:.2}，响 {:.2}，隔 {:.0} 米", small.blaze, small.fire.gain, big.blaze, big.fire.gain, big.blaze_far);
    assert!(small.blaze < 0.3 && big.blaze > 0.6 && big.fire.gain > small.fire.gain && (2.0..10.0).contains(&big.blaze_far));
}
#[test]
fn each_ground_has_its_own_step() {
    let mut g = island();
    // 附近十来米里最多的是哪种
    let mut most = |x: f32, y: f32| {
        at(&mut g, x, y);
        let mut n = std::collections::HashMap::<String, usize>::new();
        for k in 0..60 {
            let p = g.me.pos + vec3((k % 10) as f32 - 4.5, 3.0, (k / 10) as f32 - 2.5);
            *n.entry(g.underfoot(p)).or_default() += 1;
        }
        n.into_iter().max_by_key(|e| e.1).unwrap().0
    };
    let seen = [("草坡", 9.0, 28.0, "Grass"), ("桦林", 52.0, 360.0, "Leaves"), ("雪原", -20.0, 640.0, "Snow"), ("沙漠", 570.0, 130.0, "Sand"), ("雾沼", -500.0, 190.0, "Mud"), ("烬山", 500.0, -470.0, "Ash")];
    for (name, x, y, want) in seen {
        let got = most(x, y);
        println!("{name}：{got}");
        assert_eq!(got, want, "{name}");
    }
}
#[test]
fn a_pier_sounds_hollow_and_a_board_on_the_grass_does_not() {
    let mut g = island();
    at(&mut g, -24.0, -20.0);
    let planks: Vec<_> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "pier").map(|i| g.sim.pose(i).translation).collect();
    let kinds: Vec<_> = planks.iter().map(|p| g.underfoot(*p + Vec3::Y * 1.0)).collect();
    let deck = kinds.iter().filter(|k| *k == "Deck").count();
    println!("栈桥 {} 块，{deck} 块架空：{kinds:?}", planks.len());
    assert!(deck * 2 > planks.len());
    at(&mut g, 9.0, 28.0);
    let to = vec3(12.0, g.sim.ground(12.0, -28.0), -28.0);
    g.sim.spawn_asset("plank", to, 0.0).unwrap();
    wait(&mut g, 1.5);
    let on = g.underfoot(to + Vec3::Y * 3.0);
    println!("草地上的木板：{on}");
    assert_eq!(on, "On(Wood)");
}
/// 闲着的人知道眼前是什么天气、什么地方，小动作才挑得对
#[test]
fn idlers_know_the_weather() {
    let mut g = island();
    at(&mut g, 9.0, 28.0);
    let sees = |g: &mut Game| {
        g.update(&Input::default(), DT);
        g.me.hero.around
    };
    let noon = sees(&mut g);
    assert!(!noon.rain && !noon.night && !noon.snow, "{noon:?}");
    (g.sim.sky.cloud, g.sim.field.rain) = (1.0, 0.9);
    wait(&mut g, 0.3);
    let wet = sees(&mut g);
    assert!(wet.rain && !wet.sun, "{wet:?}");
    // 躲进屋里就淋不着了
    at(&mut g, 73.0, 397.0);
    g.sim.field.rain = 0.9;
    wait(&mut g, 0.3);
    let home = sees(&mut g);
    assert!(!home.rain, "{home:?}");
    g.sim.field.rain = 0.0;
    g.sim.hour = 22.0;
    at(&mut g, -20.0, 651.0);
    let peak = sees(&mut g);
    assert!(peak.night && peak.snow && !peak.sun, "{peak:?}");
}
