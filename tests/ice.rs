//! 冰：看得见地化。火烧几秒就小一圈，火堆边、暖和的地方、水里都会化，冷的地方不化；化出来的水一点不少。
use engine::{base::math::*, world::{field::*, sim::*}};
use std::sync::Arc;

fn world() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.field.grass.fill(0.0);
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    s
}
fn put(s: &mut Sim, name: &str, x: f32, z: f32) -> usize {
    let n = s.parts.len();
    let y = s.ground(x, z);
    s.spawn_asset(name, vec3(x, y, z), 0.0).unwrap();
    n
}
fn left(s: &Sim, i: usize) -> f32 {
    if s.parts[i].alive { s.parts[i].mass / s.parts[i].mass0 } else { 0.0 }
}
/// 过多少秒只剩这么多；最多等 most 秒
fn until(s: &mut Sim, i: usize, rest: f32, most: f32, each: impl Fn(&mut Sim)) -> f32 {
    let mut t = 0.0;
    while left(s, i) > rest && t < most {
        each(s);
        s.step();
        t += DT;
    }
    t
}
fn island(at: Vec3) -> Sim {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island");
    s.arrive(at);
    s.sky.hold = true;
    s
}
fn water(s: &Sim) -> f32 {
    let k = s.field.slot(s.lib().find("water").unwrap()).unwrap();
    s.field.liq[k].iter().sum::<f32>() * AREA * 1000.0
}
#[test]
fn staff_fire_melts_a_block_in_seconds() {
    let mut s = world();
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    let (kg, old) = (s.parts[i].mass0, water(&s));
    let burn = |s: &mut Sim| {
        if s.parts[i].alive {
            s.tool_fire(s.pos(i), DT)
        }
    };
    // 三秒就该看出变小
    let scale = |s: &Sim| s.parts[i].scale;
    s.run(0.5);
    (0..180).for_each(|_| (burn(&mut s), s.step()).0);
    eprintln!("烧 3 秒，长宽是原来的 {:.3}", scale(&s));
    assert!(scale(&s) < 0.95);
    let t = until(&mut s, i, 0.0, 60.0, burn);
    eprintln!("再烧 {t:.1} 秒化完，{kg:.0} 公斤冰化出 {:.0} 公斤水", water(&s) - old);
    assert!((2.0..15.0).contains(&t));
    // 最后剩的一小点（6%）直接收走
    assert!(((water(&s) - old) / kg - 1.0).abs() < 0.08);
}
#[test]
fn melts_beside_a_fire_in_water_and_in_mild_air() {
    let mut s = world();
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    for x in [-1.1f32, 1.1] {
        put(&mut s, "crate", x, 0.0);
    }
    for _ in 0..240 {
        for x in [-1.1f32, 1.1] {
            let g = s.ground(x, 0.0);
            s.tool_fire(vec3(x, g + 0.3, 0.0), DT);
        }
        s.step();
    }
    let t = until(&mut s, i, 0.5, 120.0, |_| ());
    eprintln!("两只木箱在旁边烧，{t:.0} 秒化掉一半");
    assert!(t < 40.0);

    let sea = vec3(0.0, 0.3, 95.0);
    let mut s = island(sea);
    let i = s.parts.len();
    s.spawn_asset("ice_block", sea, 0.0).unwrap();
    let t = until(&mut s, i, 0.5, 300.0, |_| ());
    eprintln!("漂在海里，{t:.0} 秒化掉一半");
    assert!((15.0..150.0).contains(&t));

    let mut s = world();
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    s.run(60.0);
    let one = left(&s, i);
    let t = 60.0 + until(&mut s, i, 0.0, 900.0, |_| ());
    eprintln!("放在 18 度里，一分钟剩 {one:.3}，{t:.0} 秒化完");
    assert!(one < 0.97 && one > 0.7 && (240.0..720.0).contains(&t));

    let mut s = world();
    s.field.air.fill(-5.0);
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    s.run(120.0);
    assert_eq!(left(&s, i), 1.0, "零下不该化");
}
/// 冻住的水面，对着烧一会儿就开一个洞
#[test]
fn staff_fire_opens_frozen_water() {
    let sea = vec3(0.0, 0.0, 95.0);
    let mut s = island(sea);
    let c = s.field.cell(sea.x, sea.z).unwrap();
    (0..90).for_each(|_| (s.tool_cold(sea, DT), s.step()).0);
    let thick = s.field.ice[c];
    let mut t = 0.0;
    while s.field.ice[c] > 0.0 && t < 30.0 {
        s.tool_fire(sea, DT);
        s.step();
        t += DT;
    }
    eprintln!("{:.0} 厘米厚的冰面，{t:.1} 秒烧穿", thick * 100.0);
    assert!(thick > 0.05 && t < 6.0);
}
/// 走开再回来，和守在旁边化得一样多
#[test]
fn melts_the_same_while_away() {
    let at = vec3(0.0, 0.0, 0.0);
    let make = || {
        let mut s = island(at);
        let i = s.parts.len();
        s.spawn_asset("ice_block", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        (s, i)
    };
    let ice = |s: &Sim| {
        let m = s.lib().find("ice").unwrap();
        s.parts.iter().enumerate().filter(|(i, p)| p.alive && p.mat == m && s.pos(*i).distance(at) < 6.0).map(|(_, p)| p.mass / 594.0).sum::<f32>()
    };
    let ((mut stay, _), (mut gone, _)) = (make(), make());
    stay.run(150.0);
    gone.journey(vec3(300.0, 0.0, 0.0), 150.0);
    gone.arrive(at);
    eprintln!("两分半后守着剩 {:.3}，走开剩 {:.3}", ice(&stay), ice(&gone));
    assert!((ice(&stay) - ice(&gone)).abs() < 0.12 && ice(&gone) < 0.9);
}
