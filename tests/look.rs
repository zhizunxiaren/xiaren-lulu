//! 材料的样子：通电、受冻、烤热、湿着烤，各自冒出该冒的东西；最低画质冒得少；平常什么都不冒。
use engine::base::math::*;
use engine::view::fx::Effects;
use engine::world::sim::Sim;
use lulu::game::Game;

const DT: f32 = 1.0 / 60.0;

/// 空地上摆一件东西，把它设成这样，看两秒。返回平均每帧画多少粒子、嗡嗡声、滋滋声最响有多响
fn watch(name: &str, tier: u8, set: impl Fn(&mut engine::world::sim::Part)) -> (f32, f32, f32) {
    let pg = Game::lab(false).sim.pg.clone();
    let mut s = Sim::empty(pg);
    let first = s.parts.len();
    s.spawn_asset(name, vec3(0.0, s.ground(0.0, 0.0) + 0.02, 0.0), 0.0).unwrap();
    let (mut fx, eye) = (Effects::new(), vec3(0.0, 1.7, 3.0));
    fx.tier = tier;
    let (mut sum, mut hum, mut fizz) = (0, 0.0f32, 0.0f32);
    for k in 0..120 {
        // 只看样子，不推进世界，状态一直保持
        s.parts[first..].iter_mut().filter(|p| p.alive).for_each(&set);
        fx.update(&s, DT, k as f32 * DT, eye);
        sum += fx.instances(&s, eye, (vec3(0.0, 0.4, 0.0) - eye).normalize()).len();
        (hum, fizz) = (hum.max(fx.hum.0), fizz.max(fx.fizz.0));
    }
    (sum as f32 / 120.0, hum, fizz)
}
#[test]
fn materials_tell_their_state() {
    let (calm, hum, fizz) = watch("iron_ball", 2, |_| {});
    assert!(calm == 0.0 && hum == 0.0 && fizz == 0.0, "好好的铁球也冒东西：{calm} {hum} {fizz}");
    let zap = watch("iron_ball", 2, |p| p.power = 1.5);
    let weak = watch("iron_ball", 2, |p| p.power = 0.6);
    println!("法杖电 {zap:?}，电池电 {weak:?}");
    assert!(zap.0 > 1.0 && zap.1 > 0.1, "通了电看不出、听不见");
    assert!(weak.0 == 0.0 && weak.1 > 0.0 && weak.1 < zap.1 * 0.3, "电池那点弱电不该打火花，也不该吵");
    let cold = watch("iron_ball", 2, |p| p.t = -45.0);
    let warm = watch("crate", 2, |p| p.t = 285.0);
    let mild = watch("crate", 2, |p| p.t = 90.0);
    let steam = watch("crate", 2, |p| (p.t, p.wet) = (99.0, 0.5));
    println!("冻透 {cold:?}，快着火 {warm:?}，微热 {mild:?}，湿着烤 {steam:?}");
    assert!(cold.0 > 0.5, "冻透的铁球没有寒气");
    assert!(warm.0 > 1.0 && mild.0 < 0.1, "快着火的木箱该冒青烟，微热的不该");
    assert!(steam.0 > 1.0 && steam.2 > 0.1, "湿木头烤着该冒白汽、滋滋响");
}
/// 最低画质里这些小效果明显少，但不是没有
#[test]
fn low_tier_draws_less() {
    for (name, set) in [("通电", (|p: &mut engine::world::sim::Part| p.power = 1.5) as fn(&mut _)), ("快着火", |p| p.t = 285.0)] {
        let (high, low) = (watch("crate", 2, set).0, watch("crate", 0, set).0);
        println!("{name}：全开 {high:.1}，最低 {low:.1}");
        assert!(low > 0.0 && low < high * 0.65);
    }
}
/// 一大片东西同时出状况，一帧添的粒子有上限
#[test]
fn many_things_stay_cheap() {
    let pg = Game::lab(false).sim.pg.clone();
    let mut s = Sim::empty(pg);
    for k in 0..60 {
        let (x, z) = ((k % 10) as f32 - 5.0, (k / 10) as f32 - 3.0);
        s.spawn_asset("crate", vec3(x, s.ground(x, z) + 0.02, z), 0.0).unwrap();
    }
    s.parts.iter_mut().for_each(|p| (p.t, p.power) = (285.0, 1.5));
    let (mut fx, eye) = (Effects::new(), vec3(0.0, 1.7, 5.0));
    let mut most = 0;
    for k in 0..300 {
        fx.update(&s, DT, k as f32 * DT, eye);
        most = most.max(fx.instances(&s, eye, Vec3::NEG_Z).len());
    }
    println!("{} 个部件一起冒烟带电，最多 {most} 个粒子", s.parts.len());
    assert!(most < 3200);
}
/// 绳子和布：好好挂着什么都不冒；点着了有火苗、有火声；火再多，一帧里添的火苗也有数
#[test]
fn burning_cloth_shows_flames() {
    let mut files = lulu::content::builtin();
    let kit = "asset t_flag \"旗\" () {\n  iron() anchor() translate([-0.05, -0.05, 0]) cube([0.1, 0.1, 3]);\n  cloth() translate([0, 0, 2]) drape(u = [0, 0, 0.9], v = [1.4, 0, 0]);\n}\n";
    files.push(("测试.lulu".into(), kit.into()));
    let pg = std::sync::Arc::new(lulu::content::compile(&files).unwrap_or_else(|e| panic!("{}", e[0])));
    let go = |flags: usize, light: bool| {
        let mut s = Sim::empty(pg.clone());
        s.field.grass.fill(0.0);
        for k in 0..flags {
            let x = k as f32 * 0.5;
            s.spawn_asset("t_flag", vec3(x, s.ground(x, 0.0), 0.0), 0.0).unwrap();
        }
        s.run(0.5);
        let mut fx = Effects::new();
        let eye = vec3(1.0, 1.7, 6.0);
        let (mut most, mut loud) = (0, 0.0f32);
        for k in 0..90 {
            if light && k < 40 {
                for i in 0..flags {
                    let p = s.sheets().get(i).map(|c| c.pts[c.pts.len() / 2]);
                    p.into_iter().for_each(|p| s.tool_fire(p, DT));
                }
            }
            s.step();
            s.fx.clear();
            loud = loud.max(fx.update(&s, DT, k as f32 * DT, eye).1);
            most = most.max(fx.instances(&s, eye, -Vec3::Z).len());
        }
        (most, loud)
    };
    let (calm, one, many) = (go(1, false), go(1, true), go(16, true));
    println!("平常 {calm:?}，一面旗着火 {one:?}，十六面 {many:?}");
    assert!(calm == (0, 0.0), "好好的旗子也冒东西");
    assert!(one.0 > 8 && one.1 > 0.02, "旗子着火了看不见、听不见");
    assert!(many.0 > one.0 && many.0 < 420, "火苗没有封顶");
}
