//! 第一章里用到的反应：起了头就走开，回来看到的和一直守着的差不多。
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::weather::Sky;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const AWAY: Vec3 = vec3(-300.0, 0.0, -400.0);
fn isle(x: f32, y: f32) -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(vec3(x, 0.0, -y));
    s.sky.hold = true;
    s.run(1.0);
    s
}
fn at(s: &Sim, x: f32, y: f32, up: f32) -> Vec3 {
    vec3(x, s.ground(x, -y) + up, -y)
}
/// 附近某种材料的公斤数（锅里的也算）、几处在烧、最热多少度
fn sum(s: &Sim, p: Vec3, r: f32, m: &str) -> (f32, usize, f32) {
    let m = s.lib().find(m).unwrap();
    let near = || s.parts.iter().enumerate().filter(|(i, q)| q.alive && s.pos(*i).distance(p) < r).map(|x| x.1);
    let kg = near().map(|q| q.mix.as_ref().map_or(if q.mat == m { q.mass } else { 0.0 }, |x| x.items.iter().filter(|k| k.0 == m).map(|k| k.1).sum())).sum();
    let v = || near().filter(|q| q.mat == m && q.mix.is_none());
    (kg, v().filter(|q| q.burning).count(), v().map(|q| q.t).fold(-99.0, f32::max))
}
fn fire(s: &mut Sim, p: Vec3, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        s.tool_fire(p, DT);
        s.step();
    }
}
/// 起了头以后，一个守着，一个走开，过 t 秒各看一眼
fn both(what: &str, make: impl Fn() -> Sim, p: Vec3, r: f32, mats: &[&str], times: &[f32]) -> Vec<[Vec<(f32, usize, f32)>; 2]> {
    let mut out = vec![];
    // 守着的那个只有一个，到点看一眼接着守；走开的每次从头来
    let (mut stay, mut past) = (make(), 0.0);
    for t in times {
        let mut gone = make();
        let home = gone.focus;
        stay.run(*t - past);
        past = *t;
        gone.journey(AWAY, *t);
        gone.arrive(home);
        let look = |s: &Sim| mats.iter().map(|m| sum(s, p, r, m)).collect::<Vec<_>>();
        let (a, b) = (look(&stay), look(&gone));
        for (k, m) in mats.iter().enumerate() {
            eprintln!("{what} {t} 秒 {m}：守着 {:.1} 公斤 {} 处火 {:.0} 度；走开 {:.1} 公斤 {} 处火 {:.0} 度", a[k].0, a[k].1, a[k].2, b[k].0, b[k].1, b[k].2);
        }
        out.push([a, b]);
    }
    out
}
fn body_to(s: &mut Sim, i: usize, to: Vec3) {
    let b = s.parts[i].body;
    s.phys.bodies[b].set_translation(to, true);
}
fn one(s: &Sim, p: Vec3, r: f32, m: &str) -> usize {
    let m = s.lib().find(m).unwrap();
    (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mat == m && s.parts[*i].mix.is_none() && s.pos(*i).distance(p) < r).unwrap()
}

#[test]
fn campfire() {
    let make = || {
        let mut s = isle(4.0, -56.0);
        s.spawn_asset("hay", at(&s, 4.0, -61.0, 0.5), 0.0).unwrap();
        s.run(1.5);
        let w = at(&s, 4.0, -61.0, 0.9);
        fire(&mut s, w, 3.0);
        s
    };
    let p = at(&make(), 4.0, -61.0, 0.0);
    let v = both("引火", make, p, 1.7, &["wood", "straw"], &[40.0, 300.0]);
    let [a, b] = &v[0];
    assert!((a[0].0 - b[0].0).abs() < 3.0 && a[0].1 > 0 && b[0].1 > 0, "走开以后湿柴没引着");
    assert!(v[1].iter().all(|x| x[0].0 < 3.0), "柴该烧完了");
}
#[test]
fn acid() {
    let g = (-36.4, 12.2);
    let make = || {
        let mut s = isle(-30.0, 8.0);
        let q = at(&s, -29.0, 8.6, 0.5);
        let j = (0..s.parts.len()).find(|i| s.ents[s.parts[*i].ent].name == "acid_jar" && s.parts[*i].mix.is_some() && s.pos(*i).distance(q) < 1.0).unwrap();
        let b = s.parts[j].body;
        let to = at(&s, g.0 + 0.9, g.1 - 0.35, 1.6);
        s.phys.bodies[b].set_translation(to, true);
        s.phys.bodies[b].set_linvel(vec3(-8.0, 0.0, 3.2), true);
        s.run(1.5);
        s
    };
    let p = at(&make(), g.0, g.1, 1.0);
    let v = both("酸", make, p, 2.4, &["iron", "salt", "acid"], &[10.0]);
    let [a, b] = &v[0];
    assert!((a[0].0 - b[0].0).abs() < 5.0 && (a[1].0 - b[1].0).abs() < 6.0, "走开以后酸就不蚀了");
}
#[test]
fn thermite() {
    let make = || {
        let mut s = isle(-46.0, 20.0);
        let (p, q) = (at(&s, -50.6, 23.4, 0.1), at(&s, -54.5, 24.0, 0.1));
        let (r, a) = (one(&s, p, 0.6, "rust"), one(&s, q, 0.6, "aluminum"));
        let to = s.pos(r) + vec3(0.05, 0.3, 0.0);
        body_to(&mut s, a, to);
        s.run(1.0);
        let p = s.pos(r);
        for _ in 0..1200 {
            if s.happened.contains("thermite") { break; }
            fire(&mut s, p, DT * 1.5);
        }
        s
    };
    let p = at(&make(), -50.6, 23.4, 0.0);
    let v = both("铝热", make, p, 3.0, &["rust", "aluminum", "iron", "alumina"], &[10.0, 600.0]);
    for [a, b] in &v {
        assert!((0..4).all(|k| (a[k].0 - b[k].0).abs() < 6.0), "走开以后铝热停了");
    }
    assert!(v[1][1][2].2 < 100.0, "十分钟了铁还烫");
}
#[test]
fn smelting() {
    let make = || {
        let mut s = isle(26.4, 2.0);
        let q = at(&s, 26.4, 5.2, 0.7);
        let c = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mix.is_some() && s.pos(*i).distance(q) < 1.0).unwrap();
        let (rust, coal) = (s.lib().find("rust").unwrap(), s.lib().find("charcoal").unwrap());
        let m = s.parts[c].mix.as_mut().unwrap();
        m.add(rust, 40.0);
        m.add(coal, 8.0);
        let q = s.pos(c);
        for _ in 0..3000 {
            if s.happened.contains("smelt") { break; }
            fire(&mut s, q, DT * 1.5);
        }
        s
    };
    let p = at(&make(), 26.4, 5.2, 0.7);
    let v = both("炼铁", make, p, 0.4, &["rust", "charcoal", "iron"], &[60.0]);
    let [a, b] = &v[0];
    assert!((0..3).all(|k| (a[k].0 - b[k].0).abs() < 1.0), "锅里的东西对不上");
}
/// 边上两垛各四十公斤，引不引得着每次不一样，单看一次全凭运气：换十二个随机起点，比平均
#[test]
fn hay_fire() {
    const TIMES: u32 = 12;
    let make = |seed: u32| {
        let mut s = isle(47.0, -8.0);
        s.rng = Rng::new(seed);
        s.set_sky(Sky::Cloudy, true);
        for p in [(45.2, -17.5), (46.1, -19.4)] {
            let q = at(&s, p.0, p.1, 0.6);
            s.thunder(q, true);
        }
        s.run(2.0);
        s
    };
    let p = at(&make(1), 47.0, -17.0, 0.5);
    let mut mean = [[[0.0; 2]; 2]; 2];
    // 十二回互不相干，三回一份同时烧
    let all: Vec<_> = std::thread::scope(|on| {
        let jobs: Vec<_> = (0..4).map(|k| on.spawn(move || (1..=TIMES).filter(|n| n % 4 == k).map(|n| both("草垛", || make(n), p, 11.0, &["straw", "wood"], &[60.0, 120.0])).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    for one in &all {
        for (t, pair) in one.iter().enumerate() {
            for (side, v) in pair.iter().enumerate() {
                (0..2).for_each(|m| mean[t][side][m] += v[m].0 / TIMES as f32);
            }
        }
    }
    for ([a, b], t) in mean.iter().zip([60, 120]) {
        eprintln!("草垛 {t} 秒平均（草、木）：守着 {a:.0?}，走开 {b:.0?}");
        assert!((a[0] - b[0]).abs() < 40.0 && (a[1] - b[1]).abs() < 30.0, "草垛烧得不一样");
    }
}
#[test]
fn tower_fire() {
    for n in ["hay", "crate"] {
        let make = || {
            let mut s = isle(5.0, 64.0);
            s.set_sky(Sky::Storm, true);
            s.run(5.0);
            let top = 4.65 + s.ground(5.0, -71.0);
            let e = s.spawn_asset(n, vec3(3.9, top, -71.6), 0.0).unwrap();
            s.run(3.0);
            let i = (0..s.parts.len()).find(|i| s.parts[*i].ent == e).unwrap();
            let p = s.pos(i);
            fire(&mut s, p, 4.0);
            s
        };
        let p = vec3(3.9, 4.65 + isle(5.0, 64.0).ground(5.0, -71.0), -71.6);
        for [a, b] in both(n, make, p, 1.6, &["straw", "wood"], &[60.0]) {
            assert!((0..2).all(|k| (a[k].0 - b[k].0).abs() < 6.0 && (a[k].1 > 0) == (b[k].1 > 0)), "塔顶的火对不上");
        }
    }
}
#[test]
fn keg() {
    let make = || {
        let mut s = isle(-30.0, 8.0);
        let k = (0..s.parts.len()).find(|i| s.ents[s.parts[*i].ent].name == "powder_keg" && s.parts[*i].mix.is_some() && s.pos(*i).distance(vec3(-25.8, s.pos(*i).y, -12.0)) < 1.0).unwrap();
        let to = at(&s, -35.6, 11.9, 0.3);
        body_to(&mut s, k, to);
        s.run(1.0);
        let p = s.pos(k);
        fire(&mut s, p, 1.0);
        eprint!("[炸了没 {}] ", s.happened.contains("boom"));
        s
    };
    let g = at(&isle(-30.0, 8.0), -36.4, 12.2, 1.0);
    let look = |s: &mut Sim| {
        let near: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.pos(*i).distance(g) < 6.0).collect();
        let bars = near.iter().filter(|i| s.is_fixed(**i) && s.ents[s.parts[**i].ent].name == "mine_gate" && s.lib().get(s.parts[**i].mat).name == "iron").count();
        let v = near.iter().filter_map(|i| s.phys.bodies.get(s.parts[*i].body)).map(|b| b.linvel().length()).fold(0.0, f32::max);
        let from = at(s, -32.0, 10.5, 0.05);
        (bars, s.path(from, vec2(-50.0, -20.0), 1.5).ok, v)
    };
    for t in [3.0, 60.0] {
        let (mut stay, mut gone) = (make(), make());
        let home = gone.focus;
        stay.run(t);
        gone.journey(AWAY, t);
        gone.arrive(home);
        eprintln!("火药桶 {t} 秒（栅栏剩几根、通不通、碎片多快）：守着 {:?}，走开 {:?}", look(&mut stay), look(&mut gone));
        stay.run(3.0);
        gone.run(3.0);
        let (a, b) = (look(&mut stay), look(&mut gone));
        eprintln!("  再过 3 秒 {a:?} {b:?}");
        assert!(a.0 == 0 && b.0 == 0 && b.2 < 5.0, "点着的火药桶该把栅栏炸开");
    }
}
/// 旁边烧着一捆草，桶还没着人就走了：桶板引着以后照样炸，地上有坑，旁边的木箱炸碎。
/// placed：摆放里原来就有、没人动过的那只桶
#[test]
fn keg_catches_later() {
    for placed in [false, true] {
        let spot = if placed { (-25.8, -12.0) } else { (-15.0, -60.0) };
        let make = || {
            let mut s = isle(spot.0, -spot.1 - 6.0);
            s.set_sky(Sky::Cloudy, true);
            let g = |s: &Sim, x: f32, z: f32, up: f32| vec3(x, s.ground(x, z) + up, z);
            if !placed {
                let p = g(&s, spot.0, spot.1, 0.02);
                s.spawn_asset("powder_keg", p, 0.0).unwrap();
            }
            let (h, c) = (g(&s, spot.0 + 1.0, spot.1, 0.4), g(&s, spot.0, spot.1 + 2.5, 0.1));
            s.spawn_asset("crate", c, 0.0).unwrap();
            s.spawn_asset("hay", h, 0.0).unwrap();
            s.run(1.0);
            fire(&mut s, h, 1.0);
            assert!(!s.happened.contains("boom"));
            s
        };
        let p = vec3(spot.0, make().ground(spot.0, spot.1), spot.1);
        let look = |s: &Sim| {
            let powder = sum(s, p, 8.0, "gunpowder").0;
            let whole = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "crate" && s.parts[*i].level == 0 && s.pos(*i).distance(p) < 5.0).count();
            (s.happened.contains("boom"), powder, p.y - s.ground(p.x, p.z), whole)
        };
        for t in [60.0] {
            let (mut stay, mut gone) = (make(), make());
            let home = gone.focus;
            stay.run(t);
            gone.arrive(AWAY);
            let near = gone.happened.contains("boom");
            // 走路过去，路上一直在算；隔一会儿就补算一次远处的火
            gone.run(t);
            let far = gone.happened.contains("boom");
            gone.arrive(home);
            gone.run(1.0);
            let (a, b) = (look(&stay), look(&gone));
            eprintln!("后来才着的桶（摆着的 {placed}）{t} 秒（炸了没、剩多少火药、坑多深、木箱几块）：守着 {a:?}，走开 {b:?}，走的时候 {near}，在远处时 {far}");
            assert!(a.0 && b.0 && !near && b.1 < 1.0 && (a.2 - b.2).abs() < 0.3 && b.2 > 0.3);
            let (mut jump, home) = (make(), home);
            jump.journey(AWAY, t);
            jump.arrive(home);
            jump.run(1.0);
            eprintln!("  一下跳过去 {:?}", look(&jump));
            assert!(look(&jump).0 && look(&jump).2 > 0.3);
        }
    }
}
/// 烧烫的、冻透的东西，人走开以后变回常温，和守着看一样快
#[test]
fn cools_the_same() {
    // 材料、边长（米；粉末是公斤）、多少度、几块挨在一起
    const LIST: [(&str, f32, f32, usize); 10] = [
        ("iron", 0.3, 900.0, 1), ("iron", 0.12, 900.0, 1), ("iron", 0.3, 900.0, 4), ("iron", 0.3, 150.0, 1), ("stone", 0.4, 700.0, 1),
        ("brick", 0.25, 800.0, 6), ("sand", 30.0, 600.0, 1), ("iron", 0.3, -60.0, 1), ("copper", 0.2, 500.0, 2), ("wood", 0.3, 150.0, 1),
    ];
    // 各放各的，隔开五米
    let spot = |s: &Sim, k: usize| {
        let (x, z) = (-25.0 + 5.0 * (k % 5) as f32, -62.0 - 5.0 * (k / 5) as f32);
        vec3(x, s.ground(x, z), z)
    };
    let make = || {
        let mut s = isle(-15.0, 54.0);
        s.set_sky(Sky::Cloudy, true);
        // 草着了会反过来烤它们，这里只比凉得快慢
        for i in s.field.around(vec2(-15.0, -64.0), 24.0) {
            s.field.grass[i] = 0.0;
        }
        for (k, (m, size, _, n)) in LIST.iter().enumerate() {
            let (m, p) = (s.lib().find(m).unwrap(), spot(&s, k));
            for j in 0..*n {
                if *size > 1.0 {
                    s.spawn_loose(m, *size, p + Vec3::Y * 0.2, Vec3::ZERO, 15.0);
                    continue;
                }
                let at = p + vec3((j % 2) as f32 * 1.02, 0.6 + (j / 2) as f32 * 1.02, 0.0) * *size;
                let kg = s.lib().get(m).density * size.powi(3);
                s.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(*size / 2.0), rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, 15.0);
            }
        }
        s.run(1.5);
        for (k, q) in LIST.iter().enumerate() {
            for i in found(&s, k, spot(&s, k)) {
                s.parts[i].t = q.2;
            }
        }
        s
    };
    fn found(s: &Sim, k: usize, p: Vec3) -> Vec<usize> {
        let m = s.lib().find(LIST[k].0).unwrap();
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == m && s.pos(*i).distance(p) < 2.0).collect()
    }
    let mut worst = 0.0f32;
    let (mut stay, mut past) = (make(), 0.0);
    for t in [15.0, 60.0, 240.0] {
        let mut gone = make();
        let home = gone.focus;
        stay.run(t - past);
        past = t;
        gone.journey(AWAY, t);
        gone.arrive(home);
        for (k, (m, size, hot, n)) in LIST.iter().enumerate() {
            let look = |s: &Sim| {
                let v = found(s, k, spot(s, k));
                v.iter().map(|i| s.parts[*i].t).sum::<f32>() / v.len() as f32
            };
            let (a, b) = (look(&stay), look(&gone));
            let off = (a - b).abs() / (hot - 15.0).abs();
            worst = worst.max(off);
            eprintln!("{t} 秒 {m} {size} × {n} 从 {hot} 度：守着 {a:.0}，走开 {b:.0}，差 {:.0}%", off * 100.0);
        }
    }
    assert!(worst < 0.08, "凉得不一样快：{worst}");
}
/// 锅里滚烫的东西也一样
#[test]
fn a_pot_cools_the_same() {
    for (m, kg, hot) in [("iron", 20.0, 1300.0), ("sand", 15.0, 700.0), ("water", 12.0, 95.0), ("oil", 10.0, 90.0)] {
        let make = || {
            let mut s = isle(-15.0, 54.0);
            s.set_sky(Sky::Cloudy, true);
            for i in s.field.around(vec2(-15.0, -60.0), 8.0) {
                s.field.grass[i] = 0.0;
            }
            let p = at(&s, -15.0, 60.0, 0.05);
            let e = s.spawn_asset("cauldron", p, 0.0).unwrap();
            s.run(1.0);
            let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
            let m = s.lib().find(m).unwrap();
            s.parts[i].mix.as_mut().unwrap().add(m, kg);
            s.parts[i].t = hot;
            s.run(3.0);
            s
        };
        let (mut stay, mut past) = (make(), 0.0);
        for t in [15.0, 90.0] {
            let mut gone = make();
            let home = gone.focus;
            stay.run(t - past);
            past = t;
            gone.journey(AWAY, t);
            gone.arrive(home);
            let p = at(&stay, -15.0, 60.0, 0.3);
            let look = |s: &Sim| {
                let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mix.is_some() && s.pos(*i).distance(p) < 1.5).unwrap();
                let w = s.parts[i].bonds.iter().map(|b| s.parts[b.0].t).sum::<f32>() / s.parts[i].bonds.len() as f32;
                (s.parts[i].t, w, s.parts[i].mass)
            };
            let (a, b) = (look(&stay), look(&gone));
            eprintln!("锅里 {m} {t} 秒（多烫、锅壁、公斤）：守着 {a:.0?}，走开 {b:.0?}");
            assert!((a.0 - b.0).abs() < 6.0 && (a.1 - b.1).abs() < 6.0 && (a.2 - b.2).abs() < 0.5, "锅里凉得不一样快");
        }
    }
}
/// 走开以后才炸的桶，也点着附近的干草，烧掉的和守着看时差不多；湿透的草点不着
#[test]
fn a_far_blast_lights_the_grass() {
    let spot = (-15.0, -60.0);
    let burnt = |wet: bool, leave: bool| {
        let mut s = isle(spot.0, -spot.1 - 6.0);
        s.set_sky(Sky::Cloudy, true);
        s.field.wind = Vec2::ZERO;
        // 桶周围四米光秃秃，烧着的草捆引不着外面的草，只有爆炸够得着
        let ring = |s: &Sim, a: f32, b: f32| s.field.around(vec2(spot.0, spot.1), b).into_iter().filter(|i| s.field.pos(*i).distance(vec2(spot.0, spot.1)) >= a).collect::<Vec<_>>();
        for i in ring(&s, 0.0, 16.0) {
            s.field.wake(i);
            s.field.grass[i] = if s.field.pos(i).distance(vec2(spot.0, spot.1)) < 4.0 { 0.0 } else { 0.9 };
            s.field.damp[i] = if wet { 1.0 } else { 0.0 };
        }
        let p = vec3(spot.0, s.ground(spot.0, spot.1) + 0.02, spot.1);
        s.spawn_asset("powder_keg", p, 0.0).unwrap();
        let h = vec3(spot.0 + 1.0, s.ground(spot.0 + 1.0, spot.1) + 0.4, spot.1);
        s.spawn_asset("hay", h, 0.0).unwrap();
        s.run(1.0);
        fire(&mut s, h, 1.0);
        assert!(!s.happened.contains("boom"));
        let home = s.focus;
        if leave {
            s.arrive(AWAY);
            assert!(!s.happened.contains("boom"));
        }
        s.run(45.0);
        let far = s.happened.contains("boom");
        s.arrive(home);
        s.run(1.0);
        assert!(far, "没炸");
        let v = ring(&s, 4.5, 14.0);
        v.iter().filter(|i| s.field.grass[**i] < 0.45).count() as f32 / v.len() as f32
    };
    let (stay, gone) = (burnt(false, false), burnt(false, true));
    let (wet, wet_far) = (burnt(true, false), burnt(true, true));
    eprintln!("四到十四米烧掉几成：守着 {stay:.2}，走开 {gone:.2}；湿草守着 {wet:.2}，走开 {wet_far:.2}");
    assert!(stay > 0.3 && gone > 0.3 && (stay - gone).abs() < 0.35);
    assert!(wet < stay * 0.5 && (wet - wet_far).abs() < 0.15);
}
