//! 冰：看得见地化。火烧几秒就小一圈，火堆边、暖和的地方、水里都会化，冷的地方不化；化出来的水一点不少。
use engine::{base::math::*, world::{field::*, sim::*}};
use engine::world::store::{world as store, Bin};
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
fn block(s: &mut Sim, size: f32) -> usize {
    let m = s.lib().find("ice").unwrap();
    let y = s.ground(0.0, 0.0);
    let i = s.spawn_loose(m, 917.0 * size.powi(3) * 0.96, vec3(0.0, y + size * 0.42, 0.0), Vec3::ZERO, -2.0);
    s.run(0.5);
    i
}
fn ice(s: &Sim) -> f32 {
    let m = s.lib().find("ice").unwrap();
    s.parts.iter().filter(|p| p.alive && p.mat == m).map(|p| p.mass).sum()
}
/// 从玩家的方向照着准星烧：每步都打在当时的表面上
fn aim(s: &mut Sim) {
    let g = s.ground(0.0, 0.0);
    let from = vec3(2.5, g + 0.9, 0.0);
    let to = (vec3(0.0, g + 0.35, 0.0) - from).normalize();
    if let Some((Some(_), at, _)) = s.ray(from, to, 5.0) {
        s.tool_fire(at, DT);
    }
}
/// 火烧到的一面先化出坑，背面还好好的；化出来的水一点不少
#[test]
fn fire_digs_where_it_touches() {
    let mut s = world();
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    s.run(0.5);
    let (kg, old) = (s.parts[i].mass, water(&s));
    let hit = |s: &Sim, side: f32| {
        let y = s.ground(0.0, 0.0) + 0.35;
        s.ray(vec3(side * 2.0, y, 0.0), vec3(-side, 0.0, 0.0), 4.0).filter(|h| h.0.is_some()).map(|h| h.1.x * side)
    };
    let (front, back) = (hit(&s, 1.0).unwrap(), hit(&s, -1.0).unwrap());
    (0..60).for_each(|_| (aim(&mut s), s.step()).0);
    let (f, b) = (hit(&s, 1.0).unwrap_or(-1.0), hit(&s, -1.0).unwrap_or(-1.0));
    eprintln!("烧一秒，正面退 {:.2} 米，背面退 {:.2} 米，还剩 {:.0}%", front - f, back - b, ice(&s) / kg * 100.0);
    assert!(front - f > 0.12 && back - b < 0.03 && ice(&s) > kg * 0.85);
    assert!(((water(&s) - old + ice(&s)) / kg - 1.0).abs() < 0.02, "水 {} 冰 {}", water(&s) - old, ice(&s));
}
/// 每公斤要的热一样多：大一倍的冰块重八倍，对着烧也要八倍的时间
#[test]
fn bigger_blocks_take_longer() {
    let burn = |size: f32| {
        let mut s = world();
        let i = block(&mut s, size);
        let kg = s.parts[i].mass;
        let mut t = 0.0;
        while ice(&s) > kg * 0.1 && t < 200.0 {
            let k = (0..s.parts.len()).filter(|k| s.parts[*k].alive).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass)).unwrap();
            let p = s.pos(k);
            s.tool_fire(p, DT);
            s.step();
            t += DT;
        }
        (kg, t)
    };
    let (a, b) = (burn(0.45), burn(0.9));
    eprintln!("对着烧到剩一成：{:.0} 公斤 {:.1} 秒，{:.0} 公斤 {:.1} 秒", a.0, a.1, b.0, b.1);
    assert!((5.0..11.0).contains(&(b.1 / a.1)));
    // 热量对得上：火力 16000 千瓦，每公斤 334 千焦
    assert!((b.1 * 16000.0 / (b.0 * 0.9 * 338.0) - 1.0).abs() < 0.3);

    let air = |size: f32| {
        let mut s = world();
        let i = block(&mut s, size);
        let kg = s.parts[i].mass;
        s.run(60.0);
        let one = ice(&s) / kg;
        let mut t = 60.0;
        while ice(&s) > kg * 0.02 && t < 3000.0 {
            s.run(1.0);
            t += 1.0;
        }
        (kg, one, t)
    };
    let (a, b) = (air(0.25), air(0.9));
    for (kg, one, t) in [a, b] {
        eprintln!("放在 18 度里：{kg:.0} 公斤，一分钟剩 {:.0}%，{:.1} 分钟化完", one * 100.0, t / 60.0);
    }
    assert!(a.1 < b.1 && b.1 < 0.97 && b.2 > a.2 * 2.5 && b.2 < 1800.0);

    let mut s = world();
    s.field.air.fill(-5.0);
    // 冰底下那片地还是暖的，远处的早就凉透了：十几万格地一起慢慢凉，要算很久，和冰没有关系
    for i in 0..s.field.t.len() {
        if s.field.pos(i).length() > 6.0 {
            s.field.t[i] = -5.0;
        }
    }
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    s.run(120.0);
    assert_eq!(left(&s, i), 1.0, "零下不该化");
}
/// 漂着的冰从水下化起，火堆边的冰从挨着火的一面化起
#[test]
fn water_and_campfire_melt_their_own_side() {
    let sea = vec3(0.0, 0.3, 95.0);
    let mut s = island(sea);
    let i = s.parts.len();
    s.spawn_asset("ice_block", sea, 0.0).unwrap();
    let t = until(&mut s, i, 0.5, 400.0, |_| ());
    eprintln!("漂在海里，{t:.0} 秒化掉一半");
    assert!((20.0..300.0).contains(&t));

    let mut s = world();
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    put(&mut s, "crate", 1.1, 0.0);
    for _ in 0..240 {
        let g = s.ground(1.1, 0.0);
        s.tool_fire(vec3(1.1, g + 0.3, 0.0), DT);
        s.step();
    }
    s.run(10.0);
    let l = s.parts[i].lump.as_ref().expect("火堆边的冰没有化");
    let heart = s.pose(i).transform_point(l.heart()).x;
    eprintln!("旁边烧着木箱，十四秒剩 {:.0}%，重心离开火 {:.3} 米", left(&s, i) * 100.0, -heart);
    assert!(left(&s, i) < 0.97 && heart < -0.004);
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
    while s.field.ice[c] > 0.0 && t < 60.0 {
        s.tool_fire(sea, DT);
        s.step();
        t += DT;
    }
    eprintln!("{:.0} 厘米厚的冰面，{t:.1} 秒烧穿", thick * 100.0);
    assert!(thick > 0.05 && (1.0..20.0).contains(&t));
}
/// 冰化成的水在地上接着受热：先热，再冒汽，烧干以后地也烤干了
#[test]
fn fire_boils_away_the_puddle() {
    let mut s = world();
    let g = s.ground(0.0, 0.0);
    let c = s.field.cell(0.0, 0.0).unwrap();
    let id = s.lib().find("water").unwrap();
    let lib = s.pg.clone();
    s.field.add_liquid(&lib.lib, vec3(0.0, g, 0.0), id, 30.0, 0.5);
    s.run(1.0);
    let (old, depth) = (water(&s), s.field.depth(c));
    let (mut hot, mut dry, mut baked) = (f32::MIN, 0.0, 0.0);
    for k in 0..1800 {
        s.tool_fire(vec3(0.0, g, 0.0), DT);
        s.step();
        let t = k as f32 * DT;
        if s.field.depth(c) > 0.0 {
            hot = hot.max(s.field.t[c]);
        } else if dry == 0.0 {
            dry = t;
        }
        if dry > 0.0 && baked == 0.0 && s.field.damp[c] == 0.0 {
            baked = t;
        }
    }
    eprintln!("{:.1} 厘米深的积水：最热 {hot:.0} 度，{dry:.1} 秒见底，{baked:.1} 秒地面烤干，少了 {:.1} 公斤水，地面 {:.0} 度", depth * 100.0, old - water(&s), s.field.t[c]);
    assert!(depth > 0.001 && hot > 95.0 && dry > 0.0 && baked > dry && s.field.t[c] > 150.0);
}
/// 存档再读，坑还在
#[test]
fn half_melted_ice_survives_a_save() {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "");
    s.arrive(Vec3::ZERO);
    let i = put(&mut s, "ice_block", 0.0, 0.0);
    s.run(0.5);
    (0..60).for_each(|_| (aim(&mut s), s.step()).0);
    let kg = ice(&s);
    let hollow = |s: &Sim, i: usize| s.parts[i].lump.as_ref().unwrap().cells();
    let was = hollow(&s, i);
    let mut out = Bin::writer();
    store(&mut out, &mut s, true);
    let mut t = Sim::vacant(s.pg.clone(), "");
    let mut back = Bin::reader(out.d);
    store(&mut back, &mut t, true);
    t.arrive(Vec3::ZERO);
    let j = (0..t.parts.len()).find(|k| t.parts[*k].alive).unwrap();
    assert!((hollow(&t, j) - was).abs() < 2.0 && (ice(&t) - kg).abs() < 0.01);
    t.run(1.0);
}
/// 走开再回来，和守在旁边化得一样多
#[test]
fn melts_the_same_while_away() {
    let at = vec3(0.0, 0.0, 0.0);
    let make = || {
        let mut s = island(at);
        s.spawn_asset("ice_block", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        s
    };
    let kg = |s: &Sim| {
        let m = s.lib().find("ice").unwrap();
        s.parts.iter().enumerate().filter(|(i, p)| p.alive && p.mat == m && s.pos(*i).distance(at) < 6.0).map(|(_, p)| p.mass / 594.0).sum::<f32>()
    };
    let (mut stay, mut gone) = (make(), make());
    stay.run(200.0);
    gone.journey(vec3(300.0, 0.0, 0.0), 200.0);
    gone.arrive(at);
    eprintln!("两百秒后守着剩 {:.3}，走开剩 {:.3}", kg(&stay), kg(&gone));
    assert!((kg(&stay) - kg(&gone)).abs() < 0.12 && kg(&gone) < 0.9);
}
