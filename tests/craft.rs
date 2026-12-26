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
/// 没见过的料子：抽得出丝的都搓得成绳，结实和怕火随原料；抽不出丝的不行
#[test]
fn any_long_soft_fibre_makes_cord() {
    use engine::content::geom::Shape;
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), r#"
material cotton "棉花" { density = 40; tough = 40; hard = 0; break = splinter; fiber = 1; absorb = 4; ignite = 210; }
material wool "羊毛" { density = 90; tough = 60; hard = 0; break = splinter; protein = 0.95; fat = 0.03; absorb = 1; }
material nylon "尼龙丝" { density = 120; tough = 160; hard = 0; break = splinter; resin = 1; melt = 220; }
material hide "皮条" { density = 900; tough = 500; hard = 0.05; break = splinter; protein = 0.85; fat = 0.1; water = 0.05; }
material asbestos "石棉" { density = 140; tough = 60; hard = 0; break = splinter; rock = 1; }
material sponge "泡沫" { density = 30; tough = 30; hard = 0.02; resin = 1; }
material dough "面团" { density = 700; tough = 20; hard = 0; sugar = 0.5; water = 0.4; protein = 0.1; }
"#.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let put = |s: &mut Sim, n: &str, size: Vec3| {
        let m = s.lib().find(n).unwrap();
        let kg = (s.lib().get(m).density * size.element_product() * 8.0).max(0.3);
        s.spawn_piece(m, Shape::Box, size, rapier3d::prelude::Pose::from_translation(vec3(0.0, s.ground(0.0, 0.0) + size.y + 0.01, 0.0)), kg, Vec3::ZERO, 18.0)
    };
    let (wad, strip) = (vec3(0.2, 0.15, 0.2), vec3(0.6, 0.01, 0.02));
    let world = || {
        let mut s = Sim::empty(pg.clone());
        s.sky.hold = true;
        s.field.grass.fill(0.0);
        s
    };
    // 搓得成的：分量不变，紧了，韧了；着火点、化不化和原料一样
    let mut tough = vec![];
    for (n, shape) in [("straw", wad), ("cotton", wad), ("wool", wad), ("nylon", wad), ("hide", strip), ("cloth", strip)] {
        let mut s = world();
        let i = put(&mut s, n, shape);
        let kg = s.parts[i].mass;
        let c = s.twist(i).unwrap_or_else(|e| panic!("{n}: {e}"));
        let (raw, m) = (s.lib().get(s.lib().find(n).unwrap()).clone(), s.lib().get(s.parts[c].mat).clone());
        eprintln!("{n} -> {} 韧 {:.0} 密 {:.0}", m.title, m.tough, m.density);
        assert!((s.parts[c].mass - kg).abs() < 1e-3 && m.tough >= raw.tough && m.density >= 500.0 && m.melt == raw.melt && s.lib().is_cord(s.parts[c].mat), "{n}");
        assert!(["straw", "cloth"].contains(&n) == (m.name == "rope"), "{n} {}", m.name);
        // 拿它绑两块石头，用掉一段
        let mat = s.parts[c].mat;
        let (a, b) = (put(&mut s, "stone", Vec3::splat(0.08)), put(&mut s, "wood", vec3(0.03, 0.03, 0.4)));
        let h = s.parts[b].body;
        let by = s.pos(a) + vec3(0.12, 0.0, 0.0);
        s.phys.bodies[h].set_translation(by, true);
        s.lash_with(mat, a, b).unwrap();
        tough.push((m.tough, s.parts[a].bonds[0].1));
        assert!(s.spend(c, kg * 0.3));
        let id = s.lashed(a, b).unwrap();
        assert!(s.cord_kg(id) > 0.0);
    }
    // 越韧的绑得越牢
    assert!(tough.iter().all(|(t, h)| (h / t - 1500.0 / 900.0).abs() < 1e-3), "{tough:?}");
    // 搓不成的：不是细丝的，团成一坨的，本来就是绳子的
    for (n, shape) in [("asbestos", wad), ("sponge", wad), ("dough", strip), ("hide", wad), ("cloth", wad), ("rope", wad), ("wood", strip), ("iron", strip)] {
        let mut s = world();
        let i = put(&mut s, n, shape);
        assert!(s.twist(i).is_err(), "{n}");
    }
    // 尼龙的烤化了断，棉的烧断
    let fire = |n: &str| {
        let mut s = world();
        let m = s.lib().find(&format!("{n}~cord")).unwrap();
        let g = s.ground(0.0, 0.0);
        let i = put(&mut s, "iron", Vec3::splat(0.3));
        s.tie_with(m, engine::world::soft::Knot { part: Some(i), at: vec3(0.0, g + 0.6, 0.0) }, engine::world::soft::Knot { part: None, at: vec3(1.5, g, 0.0) }, 2.0).unwrap();
        s.run(0.5);
        let mut hot = 0.0f32;
        for k in 0..900 {
            // 绳子会晃，跟着它烧
            let Some(r) = s.strands().first().cloned() else { return (k, hot) };
            if s.strands().len() > 1 {
                return (k, hot);
            }
            hot = r.t.iter().copied().fold(hot, f32::max);
            s.tool_fire(r.pts[r.pts.len() / 2], DT);
            s.step();
        }
        (900, hot)
    };
    let (cotton, nylon) = (fire("cotton"), fire("nylon"));
    eprintln!("几步断、最热多少度：棉绳 {cotton:?} 尼龙绳 {nylon:?}");
    assert!(cotton.0 < 900 && cotton.1 > 600.0 && nylon.0 < cotton.0 && nylon.1 < 230.0);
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
