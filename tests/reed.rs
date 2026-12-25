//! 芦苇熬油：芦苇段加水，七十度就出油。生石灰的热够用，不冒火星；炭火也行，火太大会烧干着起来。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
/// 沙漠里一片空地，离驿站的旧窑远远的
const HERE: Vec3 = vec3(700.0, 0.0, -100.0);
const SRC: &str = "asset mire \"泥塘\" () { marsh_mud() anchor() for (x = [-3, 1]) for (y = [-1, 1]) translate([x, y - 1, -0.3]) cube([2, 2, 0.33]); }";

/// 平地上一口锅，锅里放着这些（公斤）。返回世界、锅里的部件和地面高度
fn pot(items: &[(&str, f32)], mire: bool) -> (Sim, usize, f32) {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), SRC.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(HERE);
    s.sky.hold = true;
    let top = s.ground(HERE.x, HERE.z);
    for i in s.field.around(vec2(HERE.x, HERE.z), 8.0) {
        s.field.h[i] = top;
    }
    s.reshape(HERE.with_y(top), 1.0, 0.0);
    s.field.grass.fill(0.0);
    let e = s.spawn_asset("cauldron", HERE.with_y(top), 0.0).unwrap();
    if mire {
        s.spawn_asset("mire", HERE.with_y(top), 0.0).unwrap();
        for _ in 0..60 * 40 {
            s.field.wind = Vec2::ZERO;
            s.step();
        }
    }
    let c = (0..s.parts.len()).find(|i| s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
    let ids: Vec<_> = items.iter().map(|(n, k)| (s.lib().find(n).unwrap(), *k)).collect();
    let x = s.parts[c].mix.as_mut().unwrap();
    x.items.clear();
    ids.into_iter().for_each(|(m, k)| x.add(m, k));
    s.parts[c].t = 20.0;
    (s, c, top)
}
fn has(s: &Sim, c: usize, what: &str) -> f32 {
    let m = s.lib().find(what).unwrap();
    s.parts[c].mix.as_ref().unwrap().items.iter().filter(|x| x.0 == m).map(|x| x.1).sum()
}
/// 锅底下点着 n 堆炭，过 secs 秒
fn coals(s: &mut Sim, y: f32, n: usize, secs: usize) {
    for k in 0..n {
        let a = k as f32 * 2.1;
        s.spawn_asset("charcoal_pile", vec3(HERE.x + 0.3 * a.cos(), y + 0.05, HERE.z + 0.3 * a.sin()), 0.0).unwrap();
    }
    for k in 0..secs * 60 {
        if k < 180 {
            s.tool_fire(vec3(HERE.x + 0.45, y + 0.08, HERE.z), DT);
        }
        s.step();
    }
}
/// 十五公斤生石灰够熬出二十公斤油；八公斤不够热
#[test]
fn lime_is_hot_enough() {
    let oil = |lime: f32| {
        let (mut s, c, _) = pot(&[("cut_reed", 50.0), ("water", 22.0 + lime * 0.33), ("quicklime", lime)], false);
        let all = |s: &Sim| s.parts[c].mix.as_ref().unwrap().mass();
        let was = all(&s);
        s.run(90.0);
        assert!((all(&s) - was).abs() < 1.5, "分量对不上：{was} -> {}", all(&s));
        has(&s, c, "oil")
    };
    let (few, enough) = (oil(8.0), oil(15.0));
    eprintln!("生石灰八公斤出油 {few:.1}，十五公斤 {enough:.1}");
    assert!(few < 1.0 && enough > 20.0);
}
/// 一堆炭慢慢熬，出二十多公斤；三堆太旺，水熬干了油就着
#[test]
fn a_small_fire_will_do() {
    let (mut s, c, y) = pot(&[("cut_reed", 50.0), ("water", 30.0)], false);
    coals(&mut s, y, 1, 90);
    let slow = has(&s, c, "oil");
    let (mut s, c, y) = pot(&[("cut_reed", 50.0), ("water", 30.0)], false);
    coals(&mut s, y, 3, 120);
    let (fast, lit) = (has(&s, c, "oil"), s.parts[c].burning);
    eprintln!("一堆炭 {slow:.1} 公斤，三堆 {fast:.1} 公斤，着了 {lit}");
    assert!(slow > 20.0 && fast < slow * 0.5 && lit);
}
/// 沼气里：石灰熬油没事，生炭火就烧起来
#[test]
fn no_flame_in_the_marsh() {
    for lime in [true, false] {
        let items = if lime { vec![("cut_reed", 50.0), ("water", 27.0), ("quicklime", 15.0)] } else { vec![("cut_reed", 50.0), ("water", 30.0)] };
        let (mut s, c, y) = pot(&items, true);
        assert!(s.fumes(HERE, 4.0) > 0.4, "没积起气来：{}", s.fumes(HERE, 4.0));
        if lime {
            s.run(60.0);
        } else {
            coals(&mut s, y, 1, 10);
        }
        let boom = s.happened.contains("burn_marsh_gas");
        eprintln!("用石灰 {lime}：沼气着了 {boom}，油 {:.1}", has(&s, c, "oil"));
        assert_eq!(boom, !lime);
        assert!(!lime || has(&s, c, "oil") > 20.0);
    }
}
