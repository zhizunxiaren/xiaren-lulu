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
    for t in times {
        let (mut stay, mut gone) = (make(), make());
        let home = gone.focus;
        stay.run(*t);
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
    for seed in 1..=TIMES {
        for (t, pair) in both("草垛", || make(seed), p, 11.0, &["straw", "wood"], &[60.0, 120.0]).iter().enumerate() {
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
