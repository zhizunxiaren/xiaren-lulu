//! 材料的样子：通电、受冻、烤热、湿着烤，各自冒出该冒的东西；最低画质冒得少；平常什么都不冒。
use engine::base::math::*;
use engine::view::fx::Effects;
use engine::world::sim::Sim;
use lulu::game::Game;
use std::sync::Arc;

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
/// 绑好的石锤画在手里：手在柄上，石头在柄的那一头、偏向前面，绳圈跟着走；世界里的那份不动
#[test]
fn own_tool_is_drawn_in_the_hand() {
    use engine::content::geom::Shape;
    use rapier3d::prelude::Pose;
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    let mut lump = |mat: &str, he: Vec3, at: Vec3| {
        let m = s.lib().find(mat).unwrap();
        s.spawn_piece(m, Shape::Box, he, Pose::from_translation(at), 2.0, Vec3::ZERO, 18.0)
    };
    let a = lump("wood", vec3(0.5, 0.022, 0.022), vec3(0.0, 1.0, 0.0));
    let b = lump("stone", vec3(0.07, 0.06, 0.09), vec3(-0.42, 1.102, 0.0));
    s.lash(a, b).unwrap();
    let was = (s.pos(a), s.pos(b));
    for i in [a, b] {
        let (hand, q) = (vec3(3.0, 1.2, 1.0), Quat::from_rotation_y(0.7));
        s.show = Some((s.parts[i].body, s.hilt(i, hand, q).unwrap()));
        let to = |i: usize| q.inverse() * (s.seen(i).translation - hand);
        assert!((to(a) - vec3(0.0, 0.3, 0.0)).length() < 1e-3, "{}", to(a));
        assert!(to(b).y > 0.6 && to(b).z < -0.05 && to(b).x.abs() < 0.01, "{}", to(b));
        let rope = &s.strands()[0].pts;
        assert!(rope.iter().all(|p| p.distance(s.seen(b).translation) < 0.25));
    }
    s.show = None;
    assert!((s.seen(a).translation, s.seen(b).translation) == was);
}
/// 炉料炼着会迸火星，凉的不会；地上的铁水凝住那一刻也迸几点，之后就安静了
#[test]
fn smelting_and_setting_show() {
    let pg = Game::lab(false).sim.pg.clone();
    let eye = vec3(0.0, 1.7, 3.0);
    let see = |s: &Sim, fx: &mut Effects, k: usize| {
        fx.update(s, DT, k as f32 * DT, eye);
        fx.instances(s, eye, (vec3(0.0, 0.4, 0.0) - eye).normalize()).iter().filter(|i| i.k[0] == 3.0).count()
    };
    // 不推进世界，只看锅里的样子
    let pot = |t: f32| {
        let mut s = Sim::empty(pg.clone());
        s.spawn_asset("cauldron", Vec3::ZERO, 0.0).unwrap();
        let (rust, iron) = (s.lib().find("rust").unwrap(), s.lib().find("iron").unwrap());
        let i = s.parts.iter().position(|p| p.mix.is_some()).unwrap();
        s.parts[i].mix.as_mut().unwrap().items = vec![(rust, 4.0), (iron, 2.0)];
        s.parts[i].t = t;
        let mut fx = Effects::new();
        (0..240).map(|k| see(&s, &mut fx, k)).sum::<usize>()
    };
    let (cold, hot) = (pot(200.0), pot(1300.0));
    assert!(cold == 0 && hot > 500, "{cold} {hot}");
    let mut s = Sim::empty(pg.clone());
    let m = s.lib().find("molten_iron").unwrap();
    s.emit(m, 60.0, vec3(0.0, s.ground(0.0, 0.0) + 0.05, 0.0), 1650.0);
    let mut fx = Effects::new();
    let mut run = |n: usize| (0..n).map(|k| { s.step(); see(&s, &mut fx, k) }).sum::<usize>();
    let (set, _, after) = (run(60), run(180), run(120));
    assert!(set > 60 && after == 0, "{set} {after}");
    assert!(s.parts.iter().any(|p| p.alive && s.lib().get(p.mat).name == "iron"), "没有凝成铁");
}

/// 灭了火的木头：里头还烫的冒烟带火星，凉下来的、泼湿了的干干净净；越接近着火点越明显
#[test]
fn smouldering_shows_until_it_is_out() {
    let burnt = |t: f32, wet: f32| watch("crate", 2, move |p| (p.t, p.char, p.wet, p.burning) = (t, 0.5, wet, false)).0;
    let (hot, warm, out) = (burnt(270.0, 0.0), burnt(200.0, 0.0), burnt(140.0, 0.0));
    let fresh = watch("crate", 2, |p| p.t = 270.0).0;
    println!("快复燃 {hot:.1}，闷着 {warm:.1}，灭透 {out:.1}；没烧过的同样热 {fresh:.1}");
    assert!(hot > warm && warm > 0.5 && out == 0.0 && hot > fresh * 1.3);
}
/// 圆的滚着响，方的蹭着响，停着的不响
#[test]
fn moving_heavy_things_are_heard() {
    let run = |name: &str, spin: bool, v: f32| {
        let pg = Game::lab(false).sim.pg.clone();
        let mut s = Sim::empty(pg);
        let e = s.spawn_asset(name, vec3(0.0, s.ground(0.0, 0.0) + 0.02, 0.0), 0.0).unwrap();
        let body = s.parts.iter().find(|p| p.ent == e).unwrap().body;
        let (mut fx, eye) = (Effects::new(), vec3(0.0, 1.7, 3.0));
        (0..60).for_each(|_| s.step());
        let (mut drag, mut roll) = (0.0f32, 0.0f32);
        for k in 0..60 {
            let r = 0.32;
            let b = &mut s.phys.bodies[body];
            if v > 0.0 {
                let y = b.linvel().y;
                b.set_linvel(vec3(v, y, 0.0), true);
                b.set_angvel(if spin { vec3(0.0, 0.0, -v / r) } else { Vec3::ZERO }, true);
            }
            s.step();
            fx.update(&s, DT, k as f32 * DT, eye);
            (drag, roll) = (drag.max(fx.drag.0), roll.max(fx.roll.0));
        }
        println!("{name} 每秒 {v} 米：蹭 {drag:.2} 滚 {roll:.2}");
        (drag, roll)
    };
    let (still, ball, box_) = (run("crate", false, 0.0), run("iron_ball", true, 1.5), run("crate", false, 1.2));
    assert!(still == (0.0, 0.0) && ball.1 > 0.1 && box_.0 > 0.1);
    assert!(box_.0 > box_.1 * 2.0 && ball.1 > ball.0);
}
/// 一大片沼气连着烧过去：看得见火，没有炸药那样的白光；画的东西和每帧的时间都有个数
#[test]
fn a_field_of_marsh_gas_burns_cheaply() {
    use engine::view::audio::Audio;
    let mut s = Sim::empty(Game::lab(false).sim.pg.clone());
    let gas = s.lib().find("marsh_gas").unwrap();
    for n in 0..110 {
        let (x, z) = ((n % 11) as f32 * 0.9 - 4.5, (n / 11) as f32 * 0.9 - 4.5);
        s.clouds.push(engine::world::sim::Cloud { p: vec3(x, s.ground(x, z) + 0.5, z), v: Vec3::ZERO, r: 0.8, mat: gas, kg: 0.12, t: 20.0, age: 1.0 });
    }
    let (mut fx, au, eye) = (Effects::new(), Audio::new(false), vec3(0.0, 1.7, 9.0));
    s.clouds[0].t = 900.0;
    let (mut most, mut ms, mut fire, mut white) = (0, 0.0f32, false, false);
    for k in 0..300 {
        s.field.wind = Vec2::ZERO;
        s.step();
        let t = std::time::Instant::now();
        fx.consume(&mut s, &au, eye, Vec3::X);
        fx.update(&s, DT, k as f32 * DT, eye);
        let v = fx.instances(&s, eye, (vec3(0.0, 0.4, 0.0) - eye).normalize());
        ms = ms.max(t.elapsed().as_secs_f32() * 1000.0);
        most = most.max(v.len());
        fire |= v.iter().any(|i| i.k[0] == -1.0);
        white |= v.iter().any(|i| i.k[0] == 2.0 && i.c[0] > 10.0);
    }
    println!("一百一十团沼气：最多画 {most} 个，最长 {ms:.2} 毫秒，还剩 {} 团", s.clouds.iter().filter(|c| c.mat == gas).count());
    assert!(fire && !white, "火 {fire} 白光 {white}");
    assert!(most < 3000 && ms < 8.0, "{most} 个，{ms:.2} 毫秒");
}
/// 画水面的程序靠颜色认水：蓝远多于红的才画浅滩、白沫和水底的光网。
/// 从前改过一次水的颜色，这些就悄悄没了，好久没人发现。
#[test]
fn only_water_is_drawn_as_water() {
    let g = Game::new(false);
    let lib = g.sim.lib();
    let blue = |n: &str| {
        let c = lib.get(lib.find(n).unwrap()).color.map(|v| v.powf(1.9));
        c[2] / (c[0] + 0.002)
    };
    println!("水 {:.1}，油 {:.1}，酸 {:.1}，铁水 {:.1}，熔岩 {:.1}", blue("water"), blue("oil"), blue("acid"), blue("molten_iron"), blue("lava"));
    assert!(blue("water") > 2.5);
    ["oil", "acid", "molten_iron", "lava"].iter().for_each(|n| assert!(blue(n) < 1.2, "{n} 会被当成水来画"));
}
