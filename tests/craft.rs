//! 采集和加工：树能劈成木棍木柴，草能搓成绳，矿脉要够硬的工具才敲得下来。分量对得上。
use engine::base::math::*;
use engine::content::geom::half_extents;
use engine::world::heft::Heft;
use engine::world::sim::*;
use std::sync::Arc;

const AXE: Heft = Heft { kg: 3.0, reach: 0.8, hard: 1.0, edge: 0.9 };
const STONE: Heft = Heft { kg: 6.0, reach: 0.8, hard: 0.6, edge: 0.0 };
const COPPER: Heft = Heft { kg: 6.0, reach: 0.8, hard: 0.7, edge: 0.0 };

fn lab() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s
}
fn put(s: &mut Sim, name: &str) {
    s.spawn_asset(name, vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
    s.run(0.8);
}
fn kg(s: &Sim, mat: &str) -> f32 {
    let m = s.lib().find(mat).unwrap();
    s.parts.iter().filter(|p| p.alive && p.mat == m).map(|p| p.mass).sum()
}
/// 半长宽高，从小到大
fn dims(s: &Sim, i: usize) -> [f32; 3] {
    let p = &s.parts[i];
    let mut v = half_extents(&p.geo, p.size * p.scale).to_array();
    v.sort_by(f32::total_cmp);
    v
}
fn named(s: &Sim, title: &str) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].title == title).collect()
}
#[test]
fn a_tree_becomes_firewood_and_sticks() {
    let mut s = lab();
    put(&mut s, "birch");
    let wood = kg(&s, "wood");
    // 砍树干，倒下以后接着劈
    let mut n = 0;
    for _ in 0..80 {
        let m = s.lib().find("wood").unwrap();
        let next = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == m && dims(&s, *i)[1] > 0.045).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass));
        let Some(i) = next else { break };
        let at = s.pos(i);
        s.wield(&AXE, i, at, Vec3::X);
        n += 1;
        s.run(if n < 6 { 1.0 } else { 0.2 });
    }
    let (sticks, billets) = (named(&s, "木棍"), named(&s, "木柴"));
    let left = kg(&s, "wood");
    eprintln!("{n} 下，木棍 {} 根，木柴 {} 块，木头 {wood:.1} -> {left:.1} 公斤", sticks.len(), billets.len());
    assert!(sticks.len() >= 3 && (left - wood).abs() < wood * 0.1);
    // 劈出来的木棍能当锤柄
    let long = *sticks.iter().max_by(|a, b| dims(&s, **a)[2].total_cmp(&dims(&s, **b)[2])).unwrap();
    assert!(s.heft(long).reach > 0.4, "{:?}", s.heft(long));
}
#[test]
fn branches_fall_from_leaves() {
    let mut s = lab();
    put(&mut s, "pine");
    let leaf = s.lib().find("leaf").unwrap();
    let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == leaf).collect();
    for i in v {
        for _ in 0..4 {
            let at = s.pos(i);
            s.wield(&STONE, i, at, Vec3::X);
        }
    }
    s.run(2.0);
    let sticks = named(&s, "木棍");
    eprintln!("{} 根树枝", sticks.len());
    assert!(sticks.len() >= 2 && s.heft(sticks[0]).reach > 0.5);
}
#[test]
fn grass_and_reeds_make_rope() {
    let mut s = lab();
    s.field.grass.fill(0.9);
    let grass: f32 = s.field.grass.iter().sum();
    let a = s.mow(vec3(0.0, 0.0, 0.0)).unwrap();
    let got = s.parts[a].mass;
    assert!(s.field.grass.iter().sum::<f32>() < grass && s.mow(vec3(0.0, 0.0, 0.0)).is_none());
    s.run(1.0);
    let c = s.twist(a).unwrap();
    assert!((s.parts[c].mass - got).abs() < 0.01 && kg(&s, "straw") < 0.01, "{got}");
    // 芦苇一整丛
    let n = s.parts.len();
    s.spawn_asset("reed", vec3(4.0, 0.0, 0.0), 0.0).unwrap();
    let all = kg(&s, "leaf");
    let r = s.twist(n).unwrap();
    assert!((s.parts[r].mass - all).abs() < 0.01 && kg(&s, "leaf") == 0.0);
    s.run(1.0);
    eprintln!("割一次 {got:.2} 公斤，一丛芦苇 {all:.2} 公斤绳子");
    // 用刀斧割，得到一堆芦苇段，能下锅
    let n = s.parts.len();
    s.spawn_asset("reed", vec3(8.0, 0.0, 0.0), 0.0).unwrap();
    let all2 = kg(&s, "leaf");
    let c = s.chop_reed(n).unwrap();
    assert!((s.parts[c].mass - all2).abs() < 0.01 && kg(&s, "leaf") == 0.0 && s.ents[s.parts[c].ent].name == "reed_pile");
    s.run(1.0);
    assert!(s.parts[c].alive && s.chop_reed(c).is_none());
    // 用掉一段
    assert!(s.spend(r, all / 2.0) && (s.parts[r].mass - all / 2.0).abs() < 1e-3 && !s.spend(r, all));
    // 树叶和木头不行
    let n = s.parts.len();
    s.spawn_asset("pine", vec3(-6.0, 0.0, 0.0), 0.0).unwrap();
    assert!(s.twist(n).is_err());
}
/// 对着矿脉敲 60 下以内，敲下来多少公斤
fn mine(vein: &str, ore: &str, powder: &str, h: &Heft) -> (f32, f32) {
    let mut s = lab();
    put(&mut s, vein);
    let m = s.lib().find(ore).unwrap();
    let all = kg(&s, ore);
    for _ in 0..60 {
        let Some(i) = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == m).max_by(|a, b| (s.is_fixed(*a), s.parts[*a].mass).partial_cmp(&(s.is_fixed(*b), s.parts[*b].mass)).unwrap()) else { break };
        let at = s.pos(i);
        s.wield(h, i, at, Vec3::X);
        s.run(0.05);
    }
    s.run(1.0);
    let loose: f32 = (0..s.parts.len()).filter(|i| s.parts[*i].alive && !s.is_fixed(*i) && (s.parts[*i].mat == m || s.lib().find(powder) == Some(s.parts[*i].mat))).map(|i| s.parts[i].mass).sum();
    (loose, all)
}
#[test]
fn veins_need_a_hard_enough_head() {
    let wood = Heft { hard: 0.3, ..STONE };
    for (vein, ore, powder, ok) in [
        ("lime_vein", "limestone", "limestone", [true, true]),
        ("sulfur_vein", "sulfur_ore", "sulfur", [true, true]),
        ("niter_vein", "niter", "saltpeter", [true, true]),
        ("copper_vein", "copper", "copper", [true, true]),
        ("iron_vein", "iron_ore", "rust", [false, true]),
    ] {
        let iron = Heft { hard: 1.0, ..Heft::HAMMER };
        let r = [&wood, &STONE, &COPPER, &iron].map(|h| mine(vein, ore, powder, h));
        eprintln!("{vein}：木 {:.1?}，石 {:.1?}，铜 {:.1?}，铁 {:.1?}", r[0], r[1], r[2], r[3]);
        let got = |r: (f32, f32)| r.0 > r.1 * 0.5;
        assert!(got(r[1]) == ok[0] && got(r[2]) == ok[1] && got(r[3]), "{vein}");
        assert!(vein == "sulfur_vein" || vein == "niter_vein" || !got(r[0]), "{vein}：木头不该敲得动");
        // 粉末和碎块加起来还是那么多
        assert!(vein == "lime_vein" || vein == "copper_vein" || (r[3].0 - r[3].1).abs() < r[3].1 * 0.05, "{vein}：{:?}", r[3]);
    }
}
/// 附近四周没有树、最平的一处
fn level(s: &Sim, c: Vec3) -> Vec3 {
    let spots = (-12..=12).flat_map(|z| (-12..=12).map(move |x| c + vec3(x as f32, 0.0, z as f32)));
    let bump = |p: Vec3| {
        let v = (0..25).map(|k| s.ground(p.x + (k % 5) as f32 * 0.75 - 1.5, p.z + (k / 5) as f32 * 0.75 - 1.5));
        v.clone().fold(f32::MIN, f32::max) - v.fold(f32::MAX, f32::min)
    };
    let clear = |p: &Vec3| s.near(p.with_y(-50.0) - vec3(2.0, 0.0, 2.0), p.with_y(200.0) + vec3(2.0, 0.0, 2.0)).is_empty();
    spots.filter(clear).min_by(|a, b| bump(*a).total_cmp(&bump(*b))).unwrap()
}
/// 坑里架着木头，点着；盖不盖石板。返回剩下的木炭和木头
fn kiln(lid: bool, away: bool) -> (f32, f32, f32) {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), r#"
asset logs "木柴堆" () { wood() for (z = [0:1]) for (i = [0:2]) translate([-0.4, i * 0.17 - 0.24, z * 0.16]) cube([0.8, 0.14, 0.14]); }
asset slab "石板" () { stone() translate([-1.4, -1.4, 0]) cube([2.8, 2.8, 0.12]); }
"#.into()));
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&f).unwrap()), "island");
    let c = vec3(-120.0, 0.0, -470.0);
    s.arrive(c);
    // 石板是整块的，要找块平地才盖得严
    let c = level(&s, c);
    let top = s.ground(c.x, c.z);
    s.sky.hold = true;
    s.field.around(vec2(c.x, c.z), 3.0).into_iter().for_each(|i| s.field.grass[i] = 0.0);
    s.reshape(c, 1.3, -0.65);
    s.run(0.2);
    let n = s.parts.len();
    s.spawn_asset("logs", c.with_y(s.ground(c.x, c.z) + 0.05), 0.0).unwrap();
    s.run(1.0);
    let logs = |s: &Sim| s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == "logs").map(|p| p.mass).sum::<f32>();
    let wood = logs(&s);
    for _ in 0..180 {
        for i in n..n + 6 {
            let at = s.pos(i);
            s.tool_fire(at, DT);
        }
        s.step();
    }
    if lid {
        s.spawn_asset("slab", c.with_y(top + 0.12), 0.0).unwrap();
    }
    s.run(3.0);
    if away {
        s.arrive(vec3(-300.0, 0.0, -400.0));
        s.journey(vec3(-300.0, 0.0, -400.0), 200.0);
        s.arrive(c);
    } else {
        s.run(200.0);
    }
    (wood, kg(&s, "charcoal"), logs(&s))
}
#[test]
fn covered_wood_becomes_charcoal() {
    let (open, shut, away) = (kiln(false, false), kiln(true, false), kiln(true, true));
    eprintln!("敞着 {open:.1?}，盖着 {shut:.1?}，盖着走开 {away:.1?}");
    assert!((away.1 / shut.1 - 1.0).abs() < 0.35, "走开和守着差太多");
    assert!(shut.1 > shut.0 * 0.22 && shut.1 > open.1 * 1.8 && shut.2 < shut.0 * 0.1);
}
#[test]
fn molten_iron_takes_the_shape_of_the_pit() {
    let mut s = lab();
    s.field.grass.fill(0.0);
    // 一条沟
    for x in -2..=2 {
        s.reshape(vec3(x as f32 * 0.5, 0.0, 0.0), 0.6, -0.12);
    }
    let bed = s.ground(0.0, 0.0);
    let m = s.lib().find("molten_iron").unwrap();
    s.emit(m, 40.0, vec3(0.0, 0.1, 0.0), 1900.0);
    for _ in 0..60 {
        s.run(1.0);
        if kg(&s, "iron") > 0.0 { break; }
    }
    s.run(2.0);
    let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == s.lib().find("iron").unwrap()).collect();
    let all = kg(&s, "iron");
    for i in &v {
        let (lo, hi) = s.part_aabb(*i);
        eprintln!("{:.1} 公斤，{:.2?}，坑底 {bed:.2}，底 {:.2}", s.parts[*i].mass, hi - lo, lo.y);
    }
    assert!((all - 40.0).abs() < 0.5 && v.len() == 1);
    let (lo, hi) = s.part_aabb(v[0]);
    let e = hi - lo;
    // 沟有多长就多长，比宽长得多，贴着沟底
    assert!(e.x > e.z * 1.8 && e.x > 1.2 && (lo.y - bed).abs() < 0.05);
    // 收得起来，拿得出来，样子不变
    let p = s.pocket(v[0]).ok().unwrap();
    let i = s.unpocket(p, vec3(6.0, 1.0, 0.0))[0];
    let (lo, hi) = s.part_aabb(i);
    assert!((hi - lo).distance(e) < 0.05);
}
