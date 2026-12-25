//! 规则测试：不开画面，直接验证“结果符合常识”。
use engine::{base::math::*, content::matter::*, world::field::ICE_HOLD, world::sim::*};
use std::sync::Arc;

fn world() -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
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
    let mut s = Sim::world(Arc::new(pg), "lab");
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
    // 看整座屋子平均塌下去多少：最高的那一块常常碰巧搭在还立着的柱子上
    let high = |s: &Sim| {
        let y: Vec<f32> = v.iter().filter(|i| s.parts[**i].alive).map(|i| s.pos(*i).y).collect();
        y.iter().sum::<f32>() / y.len() as f32
    };
    let h0 = high(&s);
    for i in &v[0..2] {
        let p = s.pos(*i);
        s.fracture(*i, p);
    }
    s.rebuild();
    s.run(4.0);
    eprintln!("平均多高 {h0:.2} -> {:.2}", high(&s));
    assert!(high(&s) < h0 - 0.8);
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

// ───────────── 离开以后世界继续变化 ─────────────
/// 沙漠边的一块地，和远处的另一头
const HERE: Vec3 = vec3(560.0, 0.0, -142.0);
const AWAY: Vec3 = vec3(-300.0, 0.0, -400.0);

fn island(at: Vec3) -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(at);
    s.sky.hold = true;
    s
}
/// 某处一圈里某种材料还有多少，有几块在烧
fn left(s: &Sim, m: &str, at: Vec3, r: f32) -> (f32, usize) {
    let m = mat(s, m);
    let v = s.parts.iter().enumerate().filter(|(i, p)| p.alive && p.mat == m && vec2(s.pos(*i).x - at.x, s.pos(*i).z - at.z).length() < r);
    v.fold((0.0, 0), |a, (_, p)| (a.0 + p.mass, a.1 + p.burning as usize))
}
/// 五个挨着的木箱跨过区块边界，点着一头
fn lit_crates() -> Sim {
    let mut s = island(HERE);
    for i in s.field.around(vec2(HERE.x, HERE.z), 20.0) {
        s.field.grass[i] = 0.0;
    }
    for k in 0..5 {
        put(&mut s, "crate", HERE.x + k as f32 - 2.0, 0.0, HERE.z);
    }
    let p = vec3(HERE.x - 2.0, s.ground(HERE.x - 2.0, HERE.z) + 0.4, HERE.z);
    for _ in 0..180 {
        s.tool_fire(p, DT);
        s.step();
    }
    s
}
/// 走开再回来，和一直站在旁边看，烧掉的差不多
#[test]
fn fire_burns_on_while_away() {
    let old = left(&island(HERE), "wood", HERE, 8.0).0;
    for t in [40.0, 90.0, 200.0] {
        let (mut stay, mut gone) = (lit_crates(), lit_crates());
        let full = left(&stay, "wood", HERE, 8.0).0 - old;
        stay.run(t);
        gone.journey(AWAY, t);
        gone.arrive(HERE);
        let (a, b) = (left(&stay, "wood", HERE, 8.0), left(&gone, "wood", HERE, 8.0));
        eprintln!("{t} 秒：原有 {full:.0}，看着烧剩 {:.0}（{} 块在烧），走开剩 {:.0}（{} 块）", a.0 - old, a.1, b.0 - old, b.1);
        assert!((a.0 - b.0).abs() < full * 0.12, "{t} 秒后差太多");
        assert_eq!(a.1 > 0, b.1 > 0);
    }
}
/// 冰和湿东西：离开越久化得越多、干得越多，和守在旁边一样
#[test]
fn ice_melts_and_wet_dries_while_away() {
    // 离岸不远的海面
    let sea = vec3(0.0, 0.0, 95.0);
    let make = || {
        let mut s = island(sea);
        assert!(s.field.depth(s.field.cell(sea.x, sea.z).unwrap()) > 0.6, "这里应该是水");
        for _ in 0..60 {
            s.tool_cold(sea, DT);
            s.step();
        }
        s
    };
    let thick = |s: &Sim| s.field.ice[s.field.cell(sea.x, sea.z).unwrap()];
    let (mut stay, mut gone) = (make(), make());
    let before = thick(&stay);
    stay.run(240.0);
    gone.journey(AWAY, 240.0);
    gone.arrive(sea);
    eprintln!("冰 {before:.3} 米；4 分钟后守着 {:.3}，走开 {:.3}", thick(&stay), thick(&gone));
    assert!(before > ICE_HOLD && (thick(&stay) - thick(&gone)).abs() < 0.015);
    gone.journey(AWAY, 1500.0);
    gone.arrive(sea);
    assert!(thick(&gone) == 0.0, "离开这么久冰还没化 {}", thick(&gone));

    let wet = |s: &Sim| s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == "crate").map(|p| p.wet).sum::<f32>();
    let make = || {
        let mut s = island(HERE);
        let v = put(&mut s, "crate", HERE.x, 0.0, HERE.z);
        s.run(0.5);
        v.iter().for_each(|i| s.parts[*i].wet = 0.5);
        for i in s.field.around(vec2(HERE.x, HERE.z), 2.0) {
            s.field.wet(i, 1.0);
        }
        s
    };
    let (mut stay, mut gone) = (make(), make());
    stay.run(120.0);
    gone.journey(AWAY, 120.0);
    gone.arrive(HERE);
    eprintln!("2 分钟后含水：守着 {:.2}，走开 {:.2} kg", wet(&stay), wet(&gone));
    assert!((wet(&stay) - wet(&gone)).abs() < 0.3 && wet(&gone) < 4.8);
    assert!(gone.field.around(vec2(HERE.x, HERE.z), 2.0).iter().all(|i| gone.field.damp[*i] < 0.1), "地还是湿的");
    gone.journey(AWAY, 3000.0);
    gone.arrive(HERE);
    assert!(wet(&gone) < 0.01, "过了大半天还没干：{}", wet(&gone));
}
/// 离开期间下过大雨：露天的火被浇灭，没烧完的留着
#[test]
fn rain_puts_out_fires_while_away() {
    let old = left(&island(HERE), "wood", HERE, 8.0).0;
    let after = |sky| {
        let mut s = lit_crates();
        s.arrive(AWAY);
        s.set_sky(sky, true);
        s.run(100.0);
        s.arrive(HERE);
        left(&s, "wood", HERE, 8.0).0 - old
    };
    let (rain, dry) = (after(engine::world::weather::Sky::Storm), after(engine::world::weather::Sky::Clear));
    eprintln!("剩下的木头：下雨 {rain:.0}，没下雨 {dry:.0} kg");
    assert!(rain > 150.0, "雨没起作用，只剩 {rain}");
    assert!(rain > dry + 40.0, "下不下雨一个样：{rain} 和 {dry}");
}
/// 走开时草地还在烧：火在看不见的地方接着蔓延，最后自己熄灭，烧过的地方是黑的
#[test]
fn grass_fire_creeps_out_of_sight() {
    let at = vec3(-120.0, 0.0, -470.0);
    let mut s = island(at);
    for i in s.field.around(vec2(at.x, at.z), 6.0) {
        s.field.ignite(i);
    }
    s.run(6.0);
    let soot = |s: &Sim| s.field.around(vec2(at.x, at.z), 60.0).iter().filter(|i| s.field.soot[**i] > 0.4).count();
    let before = soot(&s);
    s.arrive(-AWAY);
    s.run(1.0);
    s.journey(-AWAY, 900.0);
    s.arrive(at);
    let fire = s.field.around(vec2(at.x, at.z), 8.0).iter().filter(|i| s.field.fire[**i] > 0.0).count();
    eprintln!("焦土 {before} 格 -> {} 格，原地还在烧 {fire} 格", soot(&s));
    assert!(soot(&s) > before + 100 && fire == 0);
}
/// 走开以后草火才烧到跟前：放过来的木箱、从没碰过的房子都会着，和守着看差不多
#[test]
fn far_grass_fire_burns_what_it_reaches() {
    let at = vec3(-120.0, 0.0, -470.0);
    let wood = |s: &Sim, name: &str| s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == name).map(|p| p.mass).sum::<f32>();
    let burn = |s: &mut Sim, p: Vec3, far: bool| {
        for k in 0..12 {
            let q = p + Quat::from_rotation_y(k as f32 * 0.52) * Vec3::X * 6.0;
            s.field.around(vec2(q.x, q.z), 0.8).into_iter().for_each(|i| s.field.ignite(i));
        }
        if far {
            s.arrive(-AWAY);
            s.journey(-AWAY, 150.0);
            s.arrive(at);
        } else {
            s.run(150.0);
        }
    };
    // 草火往哪烧有运气，多试几次。守着看木屋每次都着，走开以后也得每次都着，烧掉的也差不多
    for (name, whole, times) in [("crate", 109.0, 1), ("house", 3729.0, 4)] {
        let go = |far: bool, wait: f32| {
            let mut s = island(at);
            put(&mut s, name, at.x, 0.0, at.z);
            s.run(wait);
            assert!(name != "house" || s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == name).count() == 47, "木屋刚放下就磕碎了");
            burn(&mut s, at, far);
            wood(&s, name)
        };
        let [stay, gone] = [false, true].map(|far| [0.8, 1.0, 1.2, 1.5].map(|w| go(far, w)));
        eprintln!("{name} 原有 {whole}：守着剩 {stay:.0?}，走开剩 {gone:.0?}");
        assert!(stay.iter().filter(|s| **s < whole * 0.7).count() >= times, "{name}：守着剩 {stay:?}");
        assert!(gone.iter().filter(|g| **g < whole * 0.8).count() >= times, "{name}：守着剩 {stay:?}，走开剩 {gone:?}");
        assert!(name != "house" || gone.iter().all(|g| stay.iter().all(|s| (g - s).abs() < whole * 0.15)), "{name}：守着剩 {stay:?}，走开剩 {gone:?}，差得太多");
    }
    // 村里的房子，玩家从没动过，远远地也会着；再走开，烧剩的样子留得住
    let village = vec3(-13.0, 0.0, 7.0);
    let mut s = island(village);
    let whole = wood(&s, "house");
    for k in 0..16 {
        let p = village + Quat::from_rotation_y(k as f32 * 0.39) * Vec3::X * 4.5;
        s.field.around(vec2(p.x, p.z), 0.6).into_iter().for_each(|i| s.field.ignite(i));
    }
    s.arrive(AWAY);
    s.run(100.0);
    s.arrive(village);
    let left = wood(&s, "house");
    eprintln!("村里的房子 {whole:.0} -> {left:.0}");
    assert!(left < whole - 500.0, "村里的房子没着：{whole} -> {left}");
}
/// 塌到一半存档：读档后接着塌，不会定在半空，也不会变回好的
#[test]
fn half_fallen_house_keeps_falling_after_loading() {
    let mut g = game("fall");
    g.start_new();
    let at = vec3(-120.0, 0.0, -470.0);
    stand(&mut g, at + Vec3::X * 12.0);
    let v = put(&mut g.sim, "house", at.x, 0.0, at.z);
    g.sim.run(1.0);
    for i in v {
        if g.sim.parts[i].anchor {
            g.sim.remove(i);
        }
    }
    g.sim.run(0.5);
    let bonds = |g: &lulu::game::Game| {
        let s = &g.sim;
        s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == "house" && p.level == 0).map(|p| p.bonds.len()).sum::<usize>()
    };
    let near = |g: &lulu::game::Game| {
        let s = &g.sim;
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "house" && s.pos(*i).distance(at.with_y(s.ground(at.x, at.z))) < 12.0).map(|i| s.part_aabb(i).1.y - s.ground(at.x, at.z)).fold(0.0, f32::max)
    };
    let (tall, tied) = (near(&g), bonds(&g));
    g.save_now();
    g.to_title_unsaved();
    g.resume();
    assert_eq!(g.mode, lulu::game::Mode::Island);
    let same = bonds(&g);
    g.sim.run(6.0);
    let (end, loose) = (near(&g), bonds(&g));
    eprintln!("存档时高 {tall:.2} 米、连着 {tied} 处，读出来 {same} 处，六秒后高 {end:.2} 米、{loose} 处");
    assert!(same == tied, "存档改了房子的连接：{tied} -> {same}");
    assert!(tall > 2.0 && end < tall * 0.7 && loose * 2 < tied, "读档后房子没接着塌");
}
/// 0.4 和 0.5 的存档照样能读，读进来再存、再读也没事
#[test]
fn round_two_save_opens() {
    let mut g = game("round2");
    std::fs::copy("tests/data/stage4.sav", &g.save_path).unwrap();
    for _ in 0..2 {
        g.resume();
        assert_eq!(g.mode, lulu::game::Mode::Island, "0.5 的存档读不出来");
        stand(&mut g, HERE);
        assert!(left(&g.sim, "wood", HERE, 8.0).0 > 100.0, "木箱没读出来");
        g.save_now();
    }
}
fn game(name: &str) -> lulu::game::Game {
    let mut g = lulu::game::Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-rules-{}-{name}.sav", std::process::id())).to_string_lossy().into();
    g
}
fn stand(g: &mut lulu::game::Game, at: Vec3) {
    g.sim.arrive(at);
    g.me.pos = vec3(at.x, g.sim.ground(at.x, at.z) + 0.95, at.z);
}
/// 离开、存档、读档、再过一阵才回来：离开的时间一秒不少；同一个存档总是得到同样的结果
#[test]
fn time_away_survives_saving() {
    let mut g = game("away");
    g.start_new();
    g.sim = lit_crates();
    let full = left(&g.sim, "wood", HERE, 8.0).0;
    stand(&mut g, AWAY);
    g.sim.run(20.0);
    g.save_now();
    let t = g.sim.time;
    let mut back = vec![];
    for _ in 0..2 {
        g.to_title_unsaved();
        g.resume();
        assert!((g.sim.time - t).abs() < 0.01, "读档后世界时间变了");
        g.sim.run(180.0);
        g.sim.arrive(HERE);
        back.push(left(&g.sim, "wood", HERE, 8.0));
    }
    eprintln!("{full:.0} -> {back:?}");
    assert!(back[0].0 < full - 300.0 && back[0].1 == 0, "读档以后没有接着烧：{back:?}");
    assert_eq!(back[0], back[1]);
}
/// 第三阶段的存档没有记时间：照样读得出来，里面烧着的箱子从读档起接着烧
#[test]
fn untimed_save_opens() {
    let mut g = game("untimed");
    std::fs::copy("tests/data/stage3.sav", &g.save_path).unwrap();
    g.resume();
    assert_eq!(g.mode, lulu::game::Mode::Island, "第三阶段的存档读不出来");
    let at = vec3(-113.0, 0.0, -470.0);
    let crates = |g: &lulu::game::Game| g.sim.parts.iter().filter(|p| p.alive && g.sim.ents[p.ent].name == "crate" && p.mat == mat(&g.sim, "wood")).count();
    stand(&mut g, at);
    let n = crates(&g);
    stand(&mut g, HERE);
    g.sim.run(200.0);
    stand(&mut g, at);
    assert!(n >= 30 && crates(&g) + 10 <= n, "{n} -> {}", crates(&g));
    g.save_now();
    g.resume();
    assert_eq!(g.mode, lulu::game::Mode::Island);
}
/// 一片烧着的树林，走远再走回来，补算不造成停顿
#[test]
fn coming_back_is_smooth() {
    let at = vec3(-120.0, 0.0, -470.0);
    let mut s = island(at);
    // 走一步，火才碰得到刚摆好的树；不然只点着草，要靠运气才烧成大火
    s.step();
    for k in 0..60 {
        let p = at + vec3((k as f32 * 2.4).cos(), 0.0, (k as f32 * 2.4).sin()) * (2.0 + k as f32 * 0.5);
        for dy in [0.1, 1.0, 2.5, 4.0] {
            let q = vec3(p.x, s.ground(p.x, p.z) + dy, p.z);
            (0..8).for_each(|_| s.tool_fire(q, 0.1));
        }
    }
    s.run(20.0);
    let hot = s.parts.iter().filter(|p| p.alive && p.burning).count();
    s.focus = at + vec3(220.0, 0.0, 0.0);
    let mut worst = vec![];
    let walk = |s: &mut Sim, worst: &mut Vec<f32>, d: f32| {
        s.focus.x += d;
        let t = std::time::Instant::now();
        s.step();
        worst.push(t.elapsed().as_secs_f32() * 1000.0);
    };
    s.run(100.0);
    for _ in 0..1650 {
        walk(&mut s, &mut worst, -8.0 / 60.0);
    }
    let after = s.parts.iter().filter(|p| p.alive && p.burning).count();
    worst.sort_by(f32::total_cmp);
    let n = worst.len();
    eprintln!("离开时 {hot} 块在烧，回来 {after} 块；每步中位 {:.1}，99% {:.1}，最长 {:.1} 毫秒", worst[n / 2], worst[n * 99 / 100], worst[n - 1]);
    assert!(hot > 60 && worst[n - 1] < 80.0);
}
/// 走到每个村子、每个地点，放着不动几秒：没人碰过的东西不该自己断
#[test]
fn nothing_breaks_by_itself() {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut bad = vec![];
    let mut spots: Vec<(String, f32, f32)> = pg.defs("place").filter_map(|d| d.nums("at").map(|a| (d.name.clone(), a.x, a.y))).collect();
    spots.dedup_by(|a, b| vec2(a.1, a.2).distance(vec2(b.1, b.2)) < 12.0);
    assert!(spots.len() > 20);
    for (name, x, y) in spots {
        let mut s = Sim::vacant(pg.clone(), "island");
        s.arrive(vec3(x, 0.0, -y));
        let state = |s: &Sim| -> Vec<(usize, usize, usize)> { (0..s.parts.len()).filter(|i| s.parts[*i].alive).map(|i| (i, s.parts[i].ent, s.parts[i].bonds.len())).collect() };
        let was = state(&s);
        let pos: Vec<Vec3> = was.iter().map(|w| s.pos(w.0)).collect();
        s.run(5.0);
        for ((i, e, n), at) in was.into_iter().zip(pos) {
            let p = &s.parts[i];
            if !p.alive || p.ent != e || p.bonds.len() < n {
                bad.push(format!("{name}：{} 在东 {:.0} 北 {:.0}，连接 {n} -> {}", s.ents[e].name, at.x, -at.z, if p.alive { p.bonds.len() } else { 0 }));
            }
        }
    }
    assert!(bad.is_empty(), "{} 处自己断了：\n{}", bad.len(), bad.join("\n"));
}
/// 站在各种东西旁边，身上的感觉要对得上常识
#[test]
fn standing_near_things_feels_right() {
    let feel = |s: &Sim, x: f32, y: f32| s.touch(vec3(x, s.ground(x, 0.0) + y, 0.0), 1.7);
    // 火堆：远处没事，一米外暖和，站上去着火；烟在火的上头，不在旁边
    let mut s = world();
    let v = put(&mut s, "fire_ring", 0.0, 0.0, 0.0);
    s.field.wind = Vec2::ZERO;
    s.step();
    assert_eq!(feel(&s, 1.6, 0.0).heat, 0.0);
    let y = s.ground(0.0, 0.0);
    (0..60).for_each(|_| s.tool_fire(vec3(0.0, y + 0.2, 0.0), DT));
    s.run(8.0);
    let edge = v.iter().filter(|i| s.parts[**i].alive && s.parts[**i].burning).map(|i| s.part_aabb(*i).1.x).fold(0.0, f32::max);
    let (far, near, on, above) = (feel(&s, edge + 6.0, 0.0), feel(&s, edge + 1.28, 0.0), feel(&s, 0.0, 0.1), feel(&s, 0.0, 1.5));
    eprintln!("火堆：远 {far:?}\n一米 {near:?}\n火里 {on:?}\n上方 {above:?}");
    assert!(far.heat < 0.2 && far.smoke == 0.0 && !far.flame);
    assert!((1.0..6.0).contains(&near.heat) && !near.flame && near.smoke < 0.15);
    assert!(on.flame && on.heat > 20.0);
    assert!(above.smoke > 0.3);
    // 烫的铁：不冒火，挨着烫，走开就好
    let mut s = world();
    let b = put(&mut s, "iron_ball", 0.0, 0.0, 0.0)[0];
    s.run(0.5);
    s.parts[b].t = 700.0;
    s.run(0.3);
    let r = s.part_aabb(b).1.x;
    let (by, off) = (feel(&s, r + 0.3, 0.0), feel(&s, r + 3.0, 0.0));
    eprintln!("铁球：挨着 {:.1}，三米 {:.1}", by.heat, off.heat);
    assert!(by.heat > 15.0 && !by.flame && by.smoke == 0.0 && off.heat < 1.0);
    // 电池发麻，手里放的电更疼，隔开就没有；水把电带到脚下
    let mut s = world();
    let b = put(&mut s, "iron_ball", 0.0, 0.0, 0.0)[0];
    s.run(0.5);
    let r = s.part_aabb(b).1.x;
    assert_eq!(feel(&s, r + 0.25, 0.0).shock, 0.0);
    s.electrify(&[b], 1.5);
    assert!(feel(&s, r + 0.25, 0.0).shock > 1.0 && feel(&s, r + 0.8, 0.0).shock == 0.0);
    s.run(2.0);
    assert_eq!(feel(&s, r + 0.25, 0.0).shock, 0.0);
    // 电光打中的人只在一步里挨一下，放电的人自己不挨
    let y = s.ground(5.0, 0.0) + 1.2;
    s.tool_zap(vec3(8.5, y, 0.0), vec3(5.2, y, 0.0), None);
    let hits: Vec<f32> = (0..4).map(|_| { let t = feel(&s, 5.0, 0.0).shock; assert_eq!(feel(&s, 8.0, 0.0).shock, 0.0); s.step(); t }).collect();
    assert_eq!(hits.iter().filter(|x| **x > 10.0).count(), 1, "{hits:?}");
}
/// 躲到砖墙后面就不烤了，从墙头探出来又烤；墙塌了、站到旁边都挡不住
#[test]
fn walls_keep_the_heat_off() {
    let mut s = world();
    s.field.wind = Vec2::ZERO;
    put(&mut s, "fire_ring", 0.0, 0.0, 0.0);
    let wall = put(&mut s, "brick_wall", 0.0, 0.0, 1.3);
    let (lo, hi) = wall.iter().map(|i| s.part_aabb(*i)).fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    s.step();
    let y = s.ground(0.0, 0.0);
    (0..60).for_each(|_| s.tool_fire(vec3(0.0, y + 0.2, 0.0), DT));
    s.run(8.0);
    let x = (lo.x + hi.x) / 2.0;
    let feel = |s: &Sim, up: f32, z: f32| s.touch(vec3(0.0, y + up, z), 1.7).heat;
    let d = hi.z + 0.6;
    let (front, behind, over) = (feel(&s, 0.0, -d), feel(&s, 0.0, d), feel(&s, hi.y - y - 0.2, d));
    eprintln!("墙 x {x:.2}，高 {:.2}，{:.2}..{:.2}；没遮 {front:.2}，墙后 {behind:.2}，墙头 {over:.2}", hi.y - y, lo.z, hi.z);
    assert!(front > 0.8 && behind < front * 0.15);
    for i in wall {
        s.remove(i);
    }
    s.step();
    let (open, high) = (feel(&s, 0.0, d), feel(&s, hi.y - y - 0.2, d));
    eprintln!("墙没了：{open:.2}，原来墙头的位置 {high:.2}");
    assert!(open > front * 0.6 && over > high * 0.45);
}
/// 池塘带电，站在水里的人都会触电，岸上的没事
#[test]
fn live_water_shocks() {
    let mut s = world();
    let i = put(&mut s, "iron_ball", -21.0, 1.0, -3.0)[0];
    s.run(4.0);
    let p = s.pos(i);
    let wade = s.field.pos(s.field.around(vec2(p.x, p.z), 4.0).into_iter().filter(|c| s.field.depth(*c) > 0.1).max_by(|a, b| {
        let d = |c: usize| s.field.pos(c).distance(vec2(p.x, p.z));
        d(*a).total_cmp(&d(*b))
    }).unwrap());
    let at = vec3(wade.x, s.ground(wade.x, wade.y), wade.y);
    assert_eq!(s.touch(at, 1.7).shock, 0.0);
    assert!(s.touch(at, 1.7).depth > 0.05);
    s.electrify(&[i], 1.5);
    assert!(s.touch(at, 1.7).shock > 1.0, "离铁球 {:.1} 米", p.distance(at));
    assert_eq!(s.touch(vec3(0.0, s.ground(0.0, 0.0), 0.0), 1.7).shock, 0.0);
}
/// 硫磺烧出来的气呛人；着火的屋子里全是烟
#[test]
fn fumes_and_smoky_rooms_choke() {
    let mut s = world();
    put(&mut s, "sulfur_pile", 0.0, 0.0, 0.0);
    s.run(0.5);
    let y = s.ground(0.0, 0.0);
    let mut worst = 0.0f32;
    for k in 0..900 {
        if k < 60 {
            s.tool_fire(vec3(0.0, y + 0.1, 0.0), DT);
        }
        s.step();
        worst = worst.max(s.touch(vec3(0.8, y, 0.0), 1.7).smoke);
    }
    assert!(worst > 0.3, "{worst}");
    let mut s = world();
    put(&mut s, "house", 0.0, 0.0, 0.0);
    s.run(0.5);
    let y = s.ground(0.0, 0.0);
    assert_eq!(s.touch(vec3(0.0, y + 0.1, 0.0), 1.7).smoke, 0.0);
    for k in 0..12 {
        let a = k as f32 * 0.52;
        for h in [0.3, 1.0, 1.8] {
            (0..40).for_each(|_| s.tool_fire(vec3(a.cos() * 2.4, y + h, a.sin() * 2.4), DT));
        }
    }
    s.run(6.0);
    let t = s.touch(vec3(0.0, y + 0.1, 0.0), 1.7);
    eprintln!("屋里 {t:?}，在烧 {}", s.parts.iter().filter(|p| p.alive && p.burning).count());
    assert!(t.smoke > 0.2);
}
/// 房子塌了、烧了，木板和炭只会断开、掉下来、碎成木屑、烧掉，不会一整块凭空没了
#[test]
fn wreckage_does_not_vanish() {
    let hut = || {
        let mut s = world();
        s.field.wind = Vec2::ZERO;
        let v = put(&mut s, "hut", 0.0, 0.0, 0.0);
        s.run(1.0);
        (s, v)
    };
    let kg = |s: &Sim| s.parts.iter().filter(|p| p.alive).map(|p| p.mass).sum::<f32>();
    // 柱子全断，自己塌
    let (mut s, v) = hut();
    let all = kg(&s);
    for i in v {
        if s.parts[i].anchor {
            let p = s.pos(i);
            s.damage(i, 1e6, p);
        }
    }
    // 每一步里没了的部件，最重的一块多重（裂成小块的不算没了）
    let mut chunk = 0.0f32;
    for _ in 0..600 {
        let was = kg(&s);
        s.step();
        chunk = chunk.max(was - kg(&s));
    }
    eprintln!("塌之前 {all:.1} 公斤，塌完 {:.1}，一步里最多成了木屑 {chunk:.1} 公斤", kg(&s));
    assert!(kg(&s) > all * 0.96 && chunk < 15.0);
    // 烧：每一步少掉的分量都不超过一点碎屑
    let (mut s, _) = hut();
    let y = s.ground(0.0, 0.0);
    let (mut worst, mut most) = (0.0f32, 0);
    for k in 0..240 * 60 {
        if k < 240 {
            s.tool_fire(vec3(2.1, y + 0.3 + (k / 60) as f32 * 0.3, 0.0), DT);
        }
        let was = kg(&s);
        s.step();
        worst = worst.max(was - kg(&s));
        most = most.max(s.parts.iter().filter(|p| p.alive).count());
    }
    eprintln!("烧之前 {all:.1} 公斤，四分钟后 {:.1}；一步里最多少 {worst:.2} 公斤，最多 {most} 件", kg(&s));
    assert!(kg(&s) < all * 0.4 && worst < 3.0);
}
/// 营火底下挖空，围石跟着掉进坑里，不悬在半空；挖一边，另一边的还在原地
#[test]
fn digging_under_a_fire_ring_drops_the_stones() {
    let mut s = Sim::vacant(world().pg.clone(), "island");
    let c = vec3(9.0, 0.0, -28.0);
    s.arrive(c);
    let c = c.with_y(s.ground(c.x, c.z));
    let e = s.spawn_asset("fire_ring", c, 0.0).unwrap();
    s.run(1.0);
    let stones = |s: &Sim| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].ent == e && s.lib().get(s.parts[*i].mat).name == "stone").map(|i| s.pos(i)).collect::<Vec<_>>();
    let was = stones(&s);
    s.reshape(c + vec3(1.4, 0.0, 0.0), 1.2, -0.8);
    s.run(2.0);
    let half = stones(&s);
    let fell = |v: &[Vec3]| v.iter().zip(&was).filter(|(a, b)| a.y < b.y - 0.1).count();
    eprintln!("挖一边，掉了 {} 块，共 {}", fell(&half), was.len());
    assert!(fell(&half) < was.len() - 2);
    for _ in 0..3 {
        s.reshape(c, 2.2, -0.6);
    }
    s.run(3.0);
    let all = stones(&s);
    eprintln!("全挖空，掉了 {} 块", fell(&all));
    assert_eq!(fell(&all), was.len(), "还有悬着的");
}
