//! 通电发热：两极接通才烫；铁条慢慢烫、细铁丝烧红熔断、粗铜条没事；湿木头烤干就不通了；只点灯的线不烫。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

fn bench(name: &str, grass: bool) -> (Sim, usize) {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    if !grass {
        s.field.grass.fill(0.0);
    }
    let y = s.ground(0.0, 0.0);
    s.spawn_asset("battery_box", vec3(0.0, y, 0.0), 0.0).unwrap();
    s.run(1.0);
    // 横搭在两边贴地的铜板上，躲开中间的石座
    let e = s.spawn_asset(name, vec3(0.0, y + 0.07, if name == "plank" { 0.46 } else { 0.30 }), 0.0).unwrap();
    let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].ent == e).unwrap();
    (s, i)
}
fn curve(s: &mut Sim, i: usize, secs: &[usize]) -> Vec<f32> {
    let mut v = vec![];
    for t in 1..=*secs.last().unwrap() {
        s.run(1.0);
        if secs.contains(&t) {
            v.push(if s.parts[i].alive { s.parts[i].t } else { f32::NAN });
        }
    }
    v
}
/// 细的先烧红再断，断了电就停，断开的两截越来越凉；粗的不断。一两铁也没少
#[test]
fn thin_wire_glows_and_fuses() {
    for (name, thin) in [("iron_wire", true), ("copper_wire", true), ("iron_bar", false), ("copper_strap", false)] {
        let (mut s, i) = bench(name, false);
        let (e, mat) = (s.parts[i].ent, s.parts[i].mat);
        let all = move |s: &Sim| (0..s.parts.len()).filter(|k| s.parts[*k].alive && s.parts[*k].ent == e && s.parts[*k].mat == mat).collect::<Vec<_>>();
        let kg = |s: &Sim| all(s).iter().map(|k| s.parts[*k].mass).sum::<f32>();
        let was = kg(&s);
        let (mut red, mut gone) = (0, None);
        for k in 0..1800 {
            s.step();
            red += (s.parts[i].alive && s.parts[i].t > 600.0) as usize;
            if !s.parts[i].alive && gone.is_none() {
                gone = Some(k as f32 / 60.0);
            }
        }
        let (n, hot) = (all(&s).len(), all(&s).iter().map(|k| s.parts[*k].t).fold(0.0, f32::max));
        eprintln!("{name}：烧断 {gone:?} 秒，红了 {:.1} 秒，半分钟后 {n} 截、最热 {hot:.0} 度，{was:.2} 公斤", red as f32 / 60.0);
        assert!((kg(&s) - was).abs() < was * 0.01);
        assert!(gone.is_some() == thin && n == if thin { 2 } else { 1 });
        assert!(if thin { gone.unwrap() > 1.0 && gone.unwrap() < 12.0 && red > 20 && hot < 700.0 } else { hot < 200.0 });
    }
}
/// 粗铁条要一两分钟才烫到点得着草料，粗铜条一直只是温的
#[test]
fn thick_bars_warm_slowly() {
    let (mut s, i) = bench("iron_bar", false);
    let iron = curve(&mut s, i, &[10, 30, 60, 90, 120]);
    let (mut s, i) = bench("copper_strap", false);
    let copper = curve(&mut s, i, &[10, 30, 60, 90, 120]);
    eprintln!("10、30、60、90、120 秒：铁条 {iron:.0?}，铜条 {copper:.0?}");
    assert!(iron[0] < 100.0 && iron[4] > 220.0 && iron[4] < 500.0 && copper[4] < 110.0);
}
/// 湿木板搭在两极上：冒着汽慢慢烤干，不会着；干木板不通电
#[test]
fn wet_wood_steams_and_dries() {
    let (mut s, i) = bench("plank", false);
    s.run(5.0);
    assert!(s.parts[i].power == 0.0 && s.parts[i].t < 20.0);
    s.parts[i].wet = s.parts[i].mass * 0.25;
    let was = s.parts[i].wet;
    let t = curve(&mut s, i, &[10, 30, 60, 180]);
    let p = &s.parts[i];
    eprintln!("湿木板 10、30、60、180 秒 {t:.0?} 度，水 {was:.1} -> {:.1} 公斤", p.wet);
    assert!(p.alive && !p.burning && t[1] > 70.0 && t.iter().all(|t| *t < 130.0) && p.wet < was * 0.3);
}
/// 烧红的铁丝点着脚边的草；只点灯的铁条一点不烫
#[test]
fn hot_wire_lights_the_grass() {
    let (mut s, _) = bench("iron_wire", true);
    let fire = |s: &Sim| s.field.fire.iter().filter(|f| **f > 0.0).count();
    let mut t = 0.0;
    while fire(&s) == 0 && t < 10.0 {
        s.run(0.25);
        t += 0.25;
    }
    eprintln!("{t} 秒点着草");
    assert!(t < 10.0);
}
#[test]
fn lighting_a_lamp_does_not_heat_the_bar() {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    let y = s.ground(0.0, 0.0);
    s.spawn_asset("battery_box", vec3(0.0, y, 0.0), 0.0).unwrap();
    let l = s.spawn_asset("lamp_post", vec3(2.6, y, 0.0), 0.0).unwrap();
    s.run(1.0);
    let e = s.spawn_asset("iron_bar", vec3(1.35, y + 0.60, 0.0), 0.0).unwrap();
    s.run(60.0);
    let on = s.parts.iter().any(|p| p.alive && p.ent == l && p.lamp && p.power > 0.0);
    let t = s.parts.iter().find(|p| p.alive && p.ent == e).unwrap().t;
    eprintln!("灯亮 {on}，铁条 {t:.1} 度");
    assert!(on && t < 25.0);
}
