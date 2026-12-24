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
        let r = [&wood, &STONE, &COPPER, &Heft::HAMMER].map(|h| mine(vein, ore, powder, h));
        eprintln!("{vein}：木 {:.1?}，石 {:.1?}，铜 {:.1?}，铁 {:.1?}", r[0], r[1], r[2], r[3]);
        let got = |r: (f32, f32)| r.0 > r.1 * 0.5;
        assert!(got(r[1]) == ok[0] && got(r[2]) == ok[1] && got(r[3]), "{vein}");
        assert!(vein == "sulfur_vein" || vein == "niter_vein" || !got(r[0]), "{vein}：木头不该敲得动");
        // 粉末和碎块加起来还是那么多
        assert!(vein == "lime_vein" || vein == "copper_vein" || (r[3].0 - r[3].1).abs() < r[3].1 * 0.05, "{vein}：{:?}", r[3]);
    }
}
