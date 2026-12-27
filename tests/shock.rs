//! 同样烧热，慢慢凉、泼水、贴上热面，看里外来不来得及匀开。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const NEW: &str = r#"
material china "瓷" { density = 2400; cp = 0.85; k = 0.6; tough = 2; hard = 0.6; break = shatter; rock = 1; }
material granite "花岗岩" { density = 2700; cp = 0.82; k = 0.9; tough = 35; hard = 0.75; break = crumble; rock = 1; }
material pottery "粗陶" { density = 1900; cp = 0.84; k = 0.35; tough = 9; hard = 0.38; break = crumble; rock = 1; swell = 9; }
material cast_iron "铸铁" { density = 7200; tough = 25; hard = 0.9; break = ductile; metal = 1; }
material hardwood "硬木" { density = 850; tough = 90; hard = 0.5; break = splinter; fiber = 1; swell = 40; }
material latex "乳胶" { density = 950; tough = 700; hard = 0.04; resin = 1; }
"#;
const PLATE: Vec3 = vec3(0.15, 0.008, 0.15);

fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), NEW.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::empty(pg);
    s.field.grass.fill(0.0);
    s.sky.hold = true;
    s
}
fn piece(s: &mut Sim, name: &str, half: Vec3, bottom: f32, t: f32) -> usize {
    let m = s.lib().find(name).unwrap();
    let at = vec3(0.0, bottom + half.y, 0.0);
    let kg = s.lib().get(m).density * half.element_product() * 8.0;
    s.spawn_piece(m, Shape::Box, half, Pose::from_translation(at), kg, Vec3::ZERO, t)
}
fn put(name: &str, half: Vec3) -> (Sim, usize) {
    let mut s = world();
    let g = s.ground(0.0, 0.0);
    let i = piece(&mut s, name, half, g + 0.01, 20.0);
    s.run(0.5);
    (s, i)
}
/// 同一件东西留下几块、多少公斤、多少千焦
fn total(s: &Sim, i: usize) -> (usize, f32, f32) {
    let parts = s.parts.iter().filter(|p| p.alive && p.ent == s.parts[i].ent);
    parts.fold((0, 0.0, 0.0), |(n, kg, q), p| (n + 1, kg + p.mass, q + p.mass * s.lib().get(p.mat).cp * p.t))
}
fn water(name: &str, t: f32, cracks: bool) {
    let (mut s, i) = put(name, PLATE);
    // 先烧透，里外一样热
    s.parts[i].t = t;
    let limit = s.lib().get(s.parts[i].mat).shock();
    let (_, was, heat) = total(&s, i);
    s.tool_water(s.pos(i), -Vec3::Y, DT);
    let (n, kg, q) = total(&s, i);
    eprintln!("{name} 差 {limit:.1} 度裂，{t:.1} 度泼水剩 {n} 块，{was:.4} → {kg:.4} 公斤，{heat:.2} → {q:.2} 千焦");
    assert_eq!(!s.parts[i].alive, cracks, "{name} {t}");
    assert_eq!(s.happened.contains("crack"), cracks);
    assert_eq!(n > 1, cracks);
    assert!((kg - was).abs() < was * 1e-5 && q <= heat + heat.abs() * 1e-6);
}
#[test]
fn quick_and_slow() {
    for name in ["china", "granite", "pottery"] {
        let (mut s, i) = put(name, PLATE);
        let limit = s.lib().get(s.parts[i].mat).shock();
        let hot = 40.0 + limit * 1.1;
        water(name, 40.0 + limit * 0.9, false);
        water(name, hot, true);
        s.parts[i].t = hot;
        let mut most = 0.0f32;
        for _ in 0..240 {
            s.run(1.0);
            most = most.max(s.strained(i));
            if s.parts[i].t < 35.0 {
                break;
            }
        }
        eprintln!("{name} 薄片从 {hot:.1} 度敞着凉到 {:.1} 度，里外最多差 {most:.1} 度", s.parts[i].t);
        assert!(s.parts[i].alive && !s.happened.contains("crack") && s.parts[i].t < 35.0);
        assert_eq!(s.strained(i), 0.0);
    }
}
#[test]
fn only_brittle_solids() {
    for name in ["stone", "brick", "limestone", "alumina", "iron_ore", "niter"] {
        water(name, 800.0, true);
    }
    for name in ["iron", "fireclay", "cast_iron", "hardwood", "latex"] {
        water(name, 800.0, false);
    }
    water("glass", 251.0, true);
    for name in ["stone", "brick", "iron", "fireclay", "cast_iron", "hardwood", "latex", "glass", "china", "granite", "pottery"] {
        water(name, 20.0, false);
    }
}
#[test]
fn thick_pottery_away() {
    let pg = world().pg.clone();
    for gone in [false, true] {
        let mut s = Sim::vacant(pg.clone(), "island");
        let home = vec3(9.0, 0.0, -28.0);
        s.arrive(home);
        s.sky.hold = true;
        let m = s.lib().find("pottery").unwrap();
        let p = home.with_y(s.ground(home.x, home.z) + 0.16);
        let kg = s.lib().get(m).density * 0.027;
        let i = s.spawn_piece(m, Shape::Box, Vec3::splat(0.15), Pose::from_translation(p), kg, Vec3::ZERO, 20.0);
        s.run(1.0);
        s.parts[i].t = 750.0;
        if gone {
            s.journey(vec3(-300.0, 0.0, -400.0), 90.0);
            s.arrive(home);
        } else {
            s.run(90.0);
        }
        let pieces: Vec<_> = s.parts.iter().filter(|p| p.alive && p.mat == m).collect();
        let left = pieces.iter().map(|p| p.mass).sum::<f32>();
        eprintln!("厚陶烧到七百五十度，走开 {gone}，九十秒后 {} 块 {left:.3} 公斤", pieces.len());
        assert!(pieces.len() > 1 && s.happened.contains("crack") && (left - kg).abs() < 0.001);
    }
}
#[test]
fn hot_plate() {
    for name in ["china", "granite"] {
        let (mut s, iron) = put("iron", Vec3::splat(0.2));
        s.parts[iron].t = 1200.0;
        let top = s.part_aabb(iron).1.y;
        let i = piece(&mut s, name, PLATE, top, 20.0);
        let initial = total(&s, i).2 + total(&s, iron).2;
        s.run(0.25);
        let (n, kg, q) = total(&s, i);
        let end = q + total(&s, iron).2;
        eprintln!("{name} 贴上一千二百度铁块，剩 {n} 块，合计 {initial:.1} → {end:.1} 千焦");
        assert_eq!(s.happened.contains("crack"), name == "china");
        assert_eq!(n > 1, name == "china");
        assert!((kg - s.parts[i].mass0).abs() < 1e-4 && end <= initial);
    }
}
#[test]
fn heat_spreads_inward() {
    for name in ["glass", "china", "granite", "pottery"] {
        let (mut s, i) = put(name, PLATE);
        let m = s.lib().get(s.parts[i].mat);
        let relative = (m.k / (m.cp * m.density)) / (0.4 / (0.84 * 2500.0));
        let c = s.parts[i].mass * m.cp;
        s.parts[i].t = 200.0;
        s.heat_part(i, -80.0 * c);
        s.heat_part(i, 30.0 * c);
        assert!((s.strained(i) - 50.0).abs() < 0.001);
        s.run(4.0 * DT);
        let remaining = s.strained(i) / (200.0 - s.parts[i].t);
        let want = (-4.0 * DT * 5e-6 * 8.0 * relative / PLATE.y.powi(2)).exp();
        eprintln!("{name} 热扩散是玻璃的 {relative:.3} 倍，一轮后温差还剩 {:.2}%", remaining * 100.0);
        assert!((remaining - want).abs() < 1e-5);
    }
}
#[test]
fn soft_then_rigid() {
    let (mut s, i) = put("stone", PLATE);
    let c = s.parts[i].mass * s.lib().get(s.parts[i].mat).cp;
    s.heat_part(i, c * (800.0 - s.parts[i].t));
    assert_eq!(s.strained(i), 0.0);
    s.heat_part(i, -500.0 * c);
    eprintln!("石头从八百度降到三百度，里外差 {:.2} 度", s.strained(i));
    // 表面冷不过外头的十八度，平均三百度的里外最多差这么多
    assert!(s.parts[i].alive && (s.strained(i) - 1.5 * (300.0 - 18.0)).abs() < 1.0);
    s.heat_part(i, -100.0 * c);
    assert!(s.parts[i].alive, "平均两百度，里外差不出五百度");
    let (mut s, i) = put("china", PLATE);
    let c = s.parts[i].mass * s.lib().get(s.parts[i].mat).cp;
    s.parts[i].t = 800.0;
    s.heat_part(i, -500.0 * c);
    assert!(!s.parts[i].alive && s.happened.contains("crack"));
}
#[test]
fn sudden_heat() {
    for name in ["china", "granite"] {
        let (mut s, i) = put(name, PLATE);
        let p = &s.parts[i];
        let m = s.lib().get(p.mat);
        let limit = 6.0 * m.shock();
        let input = p.mass * m.cp * (1200.0 - p.t);
        let (_, was, heat) = total(&s, i);
        s.heat_part(i, input);
        let (n, kg, q) = total(&s, i);
        eprintln!("{name} 骤热到 1200 度，差 {limit:.1} 度才裂，剩 {n} 块，给了 {input:.2} 千焦，增加 {:.2} 千焦", q - heat);
        assert_eq!(s.happened.contains("crack"), name == "china");
        assert_eq!(n > 1, name == "china");
        assert!((kg - was).abs() < was * 1e-5 && q <= (heat + input) * 1.000001);
        if s.parts[i].alive {
            assert!(s.strained(i) < -1170.0);
        }
    }
}
#[test]
fn cold_and_immersion() {
    for cold in [false, true] {
        let (mut s, i) = put("stone", Vec3::splat(0.1));
        let at = s.pos(i);
        s.parts[i].t = 800.0;
        if cold {
            s.tool_cold(at, DT);
        } else {
            let w = s.field.slot(s.lib().find("water").unwrap()).unwrap();
            for c in s.field.around(vec2(at.x, at.z), 2.0) {
                s.field.liq[w][c] = 0.4;
                s.field.wake(c);
            }
            s.run(4.0 * DT);
        }
        eprintln!("八百度的石头，喷寒气 {cold}，剩 {} 块", total(&s, i).0);
        assert!(!s.parts[i].alive && s.happened.contains("crack"));
    }
}
#[test]
fn length_returns() {
    for (name, hot) in [("plastic", 125.0), ("plastic", -100.0), ("iron", 1000.0), ("pottery", 650.0)] {
        let (mut s, i) = put(name, PLATE);
        let kg = s.parts[i].mass;
        let m = s.lib().get(s.parts[i].mat);
        let (c, want) = (kg * m.cp, 1.0 + m.swell * 1e-6 * (hot - 20.0));
        s.heat_part(i, c * (hot - s.parts[i].t));
        let k = s.long(i);
        assert!((k - want).abs() < 1e-6);
        let shape = s.girth(i).x / PLATE.x;
        assert!((shape - if want >= 1.01 || want <= 0.99 { want } else { 1.0 }).abs() < 1e-6);
        s.heat_part(i, c * (20.0 - s.parts[i].t));
        eprintln!("{name} {hot} 度长度 {k:.6} 倍，碰撞体 {shape:.6} 倍，凉回二十度 {:.6} 倍", s.long(i));
        assert!((s.long(i) - 1.0).abs() < 1e-6 && s.girth(i) == PLATE && s.parts[i].mass == kg && s.parts[i].alive);
    }
}
#[test]
fn resize_only_when_needed() {
    let (mut s, i) = put("plastic", PLATE);
    let cap = s.parts[i].mass * s.lib().get(s.parts[i].mat).cp;
    for (t, rebuild, want) in [(110.0, false, 1.0), (120.0, true, 1.01), (80.0, false, 1.01), (60.0, true, 1.0)] {
        let was = s.parts[i].col;
        s.heat_part(i, cap * (t - s.parts[i].t));
        let c = s.parts[i].col.unwrap();
        let shape = s.phys.colliders[c].shape().as_cuboid().unwrap().half_extents.x / PLATE.x;
        eprintln!("塑料 {t} 度，长 {:.5} 倍，碰撞体 {shape:.5} 倍", s.long(i));
        assert_eq!(was != Some(c), rebuild);
        assert!((shape - want).abs() < 1e-6);
    }
}
#[test]
fn no_launch() {
    let (mut s, i) = put("plastic", Vec3::splat(0.1));
    let y = s.part_aabb(i).1.y;
    let j = piece(&mut s, "iron", Vec3::splat(0.05), y + 0.01, 20.0);
    s.run(1.0);
    let cap = s.parts[i].mass * s.lib().get(s.parts[i].mat).cp;
    s.heat_part(i, cap * (125.0 - s.parts[i].t));
    assert!(s.girth(i).y >= 0.101);
    let mut speed = 0.0f32;
    for _ in 0..60 {
        s.step();
        speed = speed.max(s.phys.bodies[s.parts[j].body].linvel().length());
    }
    eprintln!("塑料胀大，上面铁块最快 {speed:.4} 米/秒");
    assert!(s.parts[j].alive && speed < 0.5);
}
