//! 规则测试：不开画面，直接验证“结果符合常识”。
use engine::{base::math::*, content::matter::*, world::sim::*};
use std::rc::Rc;

fn world() -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Rc::new(pg));
    s.field.grass.iter_mut().for_each(|g| *g = 0.0);
    s
}
fn put(s: &mut Sim, n: &str, x: f32, y: f32, z: f32) -> Vec<usize> {
    let g = s.field.ground(x, z);
    let e = s.spawn_asset(n, vec3(x, g + y, z), 0.0).unwrap();
    (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect()
}
fn mat(s: &Sim, n: &str) -> MatId {
    s.lib().find(n).unwrap()
}
fn kg(s: &Sim, n: &str) -> f32 {
    let m = mat(s, n);
    let a: f32 = s.parts.iter().filter(|p| p.alive && p.mix.is_none() && p.mat == m).map(|p| p.mass).sum();
    let b: f32 =
        s.parts.iter().filter(|p| p.alive).filter_map(|p| p.mix.as_ref()).flat_map(|x| &x.items).filter(|i| i.0 == m).map(|i| i.1).sum();
    a + b
}
fn alive(s: &Sim, v: &[usize]) -> usize {
    v.iter().filter(|i| s.parts[**i].alive).count()
}

#[test]
fn compile_and_errors() {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    for n in &pg.order {
        let b = pg.build(n, 3).unwrap();
        assert!(!b.parts.is_empty(), "{n}");
        assert!(b.warnings.is_empty(), "{n}: {:?}", b.warnings);
    }
    let mut src = lulu::content::builtin();
    src.push(("bad.lulu".into(), "reaction x \"坏反应\" { wood*1 -> ash*2; }".into()));
    let e = lulu::content::compile(&src).err().unwrap();
    assert!(e[0].msg.contains("质量不守恒"), "{}", e[0]);
    src.last_mut().unwrap().1 = "asset y() {\n  wood() cube(sise = 2);\n}".into();
    let e = lulu::content::compile(&src).err().unwrap();
    assert_eq!(e[0].line, 2);
}
#[test]
fn lab_is_stable() {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::world(Rc::new(pg), "lab");
    let n = s.parts.iter().filter(|p| p.alive).count();
    let t = std::time::Instant::now();
    s.run(6.0);
    let m = s.parts.iter().filter(|p| p.alive).count();
    eprintln!("部件 {n} -> {m}，6 秒模拟用时 {:?}，事件 {:?}", t.elapsed(), s.happened);
    assert_eq!(n, m, "没人碰的时候不应该有东西坏掉");
    assert!(s.happened.is_empty(), "{:?}", s.happened);
}
#[test]
fn wood_floats_iron_sinks() {
    let mut s = world();
    let (a, b) = (put(&mut s, "crate", -21.0, 2.5, -4.5), put(&mut s, "iron_ball", -21.0, 2.5, -0.5));
    let c = put(&mut s, "empty_barrel", -23.0, 2.5, -3.0);
    s.run(8.0);
    assert!(s.pos(a[0]).y > -1.0, "木箱 {}", s.pos(a[0]));
    assert!(s.pos(c[0]).y > -1.0, "木桶 {}", s.pos(c[0]));
    assert!(s.pos(b[0]).y < -1.2, "铁球 {}", s.pos(b[0]));
    assert!(s.happened.contains("float"));
}
#[test]
fn wet_wood_resists_fire() {
    let time = |wet: bool| {
        let mut s = world();
        let v = put(&mut s, "plank", 0.0, 0.0, 0.0);
        if wet {
            s.parts[v[0]].wet = 5.0;
        }
        for k in 0..60 * 60 {
            let p = s.pos(v[0]);
            s.tool_fire(p, DT);
            s.step();
            if s.parts[v[0]].burning {
                return k as f32 * DT;
            }
        }
        999.0
    };
    let (dry, wet) = (time(false), time(true));
    eprintln!("点燃用时：干 {dry:.1}s 湿 {wet:.1}s");
    assert!(dry < 4.0 && wet > dry * 2.0 && wet < 60.0);
}
#[test]
fn fire_spreads_and_burns_out() {
    let mut s = world();
    let v = put(&mut s, "crate", 0.0, 0.0, 0.0);
    let n = v.len();
    let p = s.pos(v[3]);
    for _ in 0..180 {
        s.tool_fire(p, DT);
        s.step();
    }
    s.run(12.0);
    let b = v.iter().filter(|i| s.parts[**i].burning).count();
    eprintln!("12 秒后燃烧 {b}/{n}，剩 {}", alive(&s, &v));
    assert!(b + n - alive(&s, &v) > n / 3);
    s.run(100.0);
    eprintln!("92 秒后剩 {}，木炭 {:.2}kg", alive(&s, &v), kg(&s, "charcoal"));
    assert!(alive(&s, &v) <= n / 3);
}
#[test]
fn hut_collapses_without_posts() {
    let mut s = world();
    let v = put(&mut s, "hut", 0.0, 0.0, 0.0);
    s.run(2.0);
    assert!(s.is_fixed(v[0]));
    let top = |s: &Sim| v.iter().filter(|i| s.parts[**i].alive).map(|i| s.pos(*i).y).fold(0.0, f32::max);
    let h0 = top(&s);
    for i in &v[0..2] {
        let p = s.pos(*i);
        s.fracture(*i, p);
    }
    s.rebuild();
    s.run(4.0);
    eprintln!("屋顶 {h0:.2} -> {:.2}", top(&s));
    assert!(top(&s) < h0 - 0.5);
    assert!(s.happened.contains("collapse"));
}
#[test]
fn tree_falls_when_cut() {
    let mut s = world();
    let v = put(&mut s, "pine", 0.0, 0.0, 0.0);
    let mut n = 0;
    while s.is_fixed(v[2]) && n < 12 {
        s.tool_hit(v[0], vec3(0.17, 0.8, 0.0), vec3(-1.0, 0.0, 0.0));
        n += 1;
        if !s.parts[v[0]].alive {
            break;
        }
    }
    s.run(6.0);
    eprintln!("砍了 {n} 下，树梢高度 {:.2}", s.pos(v[3]).y);
    assert!((2..=6).contains(&n));
    assert!(s.pos(v[3]).y < 2.0);
}
#[test]
fn gunpowder_mixes_and_explodes() {
    let mut s = world();
    put(&mut s, "cauldron", 0.0, 0.0, 0.0);
    s.run(1.0);
    for (k, n) in ["saltpeter_pile", "charcoal_pile", "sulfur_pile"].iter().enumerate() {
        put(&mut s, n, 0.0, 1.3 + k as f32 * 0.5, 0.0);
        s.run(1.0);
    }
    s.run(8.0);
    let g = kg(&s, "gunpowder");
    eprintln!("火药 {g:.1} kg，剩硝石 {:.1} 木炭 {:.1} 硫磺 {:.1}", kg(&s, "saltpeter"), kg(&s, "charcoal"), kg(&s, "sulfur"));
    assert!(g > 20.0);
    for _ in 0..600 {
        s.tool_fire(vec3(0.0, 0.75, 0.0), DT);
        s.step();
        if s.happened.contains("explode_gunpowder") {
            break;
        }
    }
    assert!(s.happened.contains("explode_gunpowder"));
}
#[test]
fn keg_explodes_from_outside_fire() {
    let mut s = world();
    put(&mut s, "powder_keg", 0.0, 0.0, 0.0);
    let w = put(&mut s, "brick_wall", 0.0, 0.0, -2.0);
    let n = alive(&s, &w);
    let mut t = 0.0;
    while !s.happened.contains("explode_gunpowder") && t < 40.0 {
        s.tool_fire(vec3(0.0, 0.4, 0.34), DT);
        s.step();
        t += DT;
    }
    s.run(3.0);
    let moved = w.iter().filter(|i| !s.parts[**i].alive || s.pos(**i).z < -2.5).count();
    eprintln!("{t:.1}s 后爆炸，{n} 块砖里 {moved} 块飞散");
    assert!(t < 40.0 && moved > n / 4);
}
#[test]
fn thermite_melts_through() {
    let mut s = world();
    put(&mut s, "cauldron", 0.0, 0.0, 0.0);
    s.run(0.5);
    for (k, n) in ["rust_pile", "aluminum_pile"].iter().enumerate() {
        put(&mut s, n, 0.0, 1.3 + k as f32 * 0.5, 0.0);
        s.run(1.0);
    }
    let mut hot: f32 = 0.0;
    for _ in 0..60 * 40 {
        if !s.happened.contains("thermite") {
            s.tool_fire(vec3(0.0, 0.75, 0.0), DT);
        }
        s.step();
        hot = hot.max(s.parts.iter().filter(|p| p.alive).map(|p| p.t).fold(0.0, f32::max));
    }
    eprintln!("最高温度 {hot:.0}，铁 {:.1} kg", kg(&s, "iron"));
    assert!(s.happened.contains("thermite") && hot > 1800.0 && kg(&s, "alumina") > 20.0);
}
#[test]
fn quicklime_and_water_light_hay() {
    let mut s = world();
    let h = put(&mut s, "hay", 0.0, 0.0, 0.0);
    put(&mut s, "quicklime_pile", 0.72, 0.0, 0.0);
    s.run(0.5);
    for k in 0..60 * 30 {
        if k < 90 {
            s.tool_water(vec3(1.1, 0.05, 0.0), Vec3::ZERO, DT);
        }
        s.step();
        if s.parts[h[0]].burning {
            break;
        }
    }
    eprintln!("草垛 {:.0}℃", s.parts[h[0]].t);
    assert!(s.happened.contains("slake"));
    assert!(s.parts[h[0]].burning);
}
#[test]
fn sodium_in_pond_explodes() {
    let mut s = world();
    put(&mut s, "sodium_block", -21.0, 2.5, -3.0);
    s.run(12.0);
    assert!(s.happened.contains("sodium_water"));
    assert!(s.happened.contains("burn_hydrogen"));
}
#[test]
fn acid_eats_limestone_and_iron() {
    let mut s = world();
    let j = put(&mut s, "acid_jar", 0.0, 0.0, 0.0);
    let b = put(&mut s, "lime_block", 0.75, 0.0, 0.0);
    s.run(0.5);
    let m = s.parts[b[0]].mass;
    s.fracture(j[0], vec3(0.24, 0.3, 0.0));
    s.run(15.0);
    eprintln!("石灰石 {m:.0} -> {:.0} kg", s.parts[b[0]].mass);
    assert!(s.parts[b[0]].mass < m - 5.0);
    assert!(s.happened.contains("acid_lime"));
}
#[test]
fn pond_freezes_and_holds() {
    let mut s = world();
    let mut t = 0.0;
    while !s.happened.contains("freeze") && t < 10.0 {
        s.tool_cold(vec3(-21.0, -0.28, -3.0), DT);
        s.step();
        t += DT;
    }
    eprintln!("冻住用时 {t:.1}s");
    assert!(t < 6.0);
    for _ in 0..60 {
        s.tool_cold(vec3(-21.0, -0.28, -3.0), DT);
        s.step();
    }
    let b = put(&mut s, "iron_ball", -21.0, 3.0, -3.0);
    s.run(3.0);
    assert!(s.pos(b[0]).y > -0.3, "{}", s.pos(b[0]));
}
#[test]
fn circuit_needs_a_conductor() {
    let mut s = world();
    put(&mut s, "battery_box", 0.0, 0.0, 0.0);
    let l = put(&mut s, "lamp_post", 2.6, 0.0, 0.0);
    s.run(1.0);
    let lamp = *l.iter().find(|i| s.parts[**i].lamp).unwrap();
    assert_eq!(s.parts[lamp].power, 0.0);
    // 铁条搭在电极和灯柱之间
    let e = s.spawn_asset("iron_bar", vec3(1.35, 0.60, 0.0), 0.0).unwrap();
    let _ = e;
    s.run(1.5);
    assert!(s.parts[lamp].power > 0.0);
}
#[test]
fn power_opens_door() {
    let mut s = world();
    let v = put(&mut s, "power_door", 0.0, 0.0, 0.0);
    let leaf = *v.iter().find(|i| !s.is_fixed(**i)).unwrap();
    s.run(1.0);
    let q0 = s.pose(leaf).rotation;
    s.electrify(&[leaf], 5.0);
    s.run(4.0);
    let a = q0.angle_between(s.pose(leaf).rotation).to_degrees();
    eprintln!("门转了 {a:.0}°");
    assert!(a > 60.0);
}
#[test]
fn two_hundred_bodies_budget() {
    let mut s = world();
    for k in 0..200 {
        let (x, y, z) = ((k % 6) as f32 * 0.9 - 2.0, 1.0 + (k / 36) as f32 * 1.1, (k / 6 % 6) as f32 * 0.9 - 2.0);
        put(&mut s, ["boulder", "iron_ball", "lime_block", "ice_block"][k % 4], x * 1.8, y * 1.6, z * 1.8);
    }
    let t = std::time::Instant::now();
    let mut worst: f32 = 0.0;
    for _ in 0..240 {
        let t = std::time::Instant::now();
        s.step();
        worst = worst.max(t.elapsed().as_secs_f32() * 1000.0);
    }
    eprintln!("200 个物体：平均每步 {:.2} ms，最慢 {worst:.1} ms", t.elapsed().as_secs_f32() * 1000.0 / 240.0);
}
