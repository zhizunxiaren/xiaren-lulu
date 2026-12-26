//! 湿木料慢慢变干：近火快、远火慢，怎么摆都一样，走远了照算，下雨又湿。
//! 林火顺着风走，刨掉一条草就挡得住，走远了也一样。
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::weather::Sky;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const HERE: Vec3 = vec3(-120.0, 0.0, -470.0);
const AWAY: Vec3 = vec3(300.0, 0.0, 400.0);
/// 泡透了的木料含多少水（公斤）
const SOAKED: f32 = 2.3;
/// 一根六十公斤的木料，一堆交叉码着、钉住不会滚的柴
const SRC: &str = "asset wet_beam \"木料\" () { wood() translate([-1, -0.13, 0]) cube([2, 0.26, 0.2]); }
asset pyre \"火堆\" () { wood() anchor() for (i = [0:5]) rotate(i * 30) translate([-0.45, -0.06, 0.01 + i * 0.12]) cube([0.9, 0.12, 0.12]); }";
fn pg() -> Arc<engine::content::lang::Program> {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), SRC.into()));
    Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])))
}
fn timber(s: &Sim) -> usize {
    (0..s.parts.len()).find(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "wet_beam").expect("木料没了")
}
/// at 处一堆点着的柴，离火堆边 d 米搁一根湿木料，整个摆法转过 deg 度。没有 d 就只有木料
fn bake(mut s: Sim, at: Vec3, d: Option<f32>, deg: f32) -> Sim {
    s.sky.hold = true;
    for i in s.field.around(vec2(at.x, at.z), 12.0) {
        s.field.grass[i] = 0.0;
    }
    let turn = deg.to_radians();
    let p = at + Quat::from_rotation_y(turn) * vec3(0.0, 0.0, 0.58 + d.unwrap_or(0.0));
    s.spawn_asset("wet_beam", p.with_y(s.ground(p.x, p.z)), turn).unwrap();
    if d.is_some() {
        s.spawn_asset("pyre", at, 0.0).unwrap();
    }
    s.run(1.0);
    let i = timber(&s);
    s.parts[i].wet = SOAKED;
    for _ in 0..180 {
        if d.is_some() {
            s.tool_fire(at + Vec3::Y * 0.1, DT);
            s.tool_fire(at + Vec3::Y * 0.4, DT);
        }
        s.step();
    }
    s
}
fn island(at: Vec3) -> Sim {
    let mut s = Sim::vacant(pg(), "island");
    s.arrive(at);
    s.sky.hold = true;
    s
}
#[test]
fn a_fire_dries_timber() {
    // 几秒干透；着了就是负的
    let time = |d: f32, deg: f32| {
        let mut s = bake(Sim::empty(pg()), Vec3::ZERO, Some(d), deg);
        let i = timber(&s);
        for k in 0..400 {
            if s.parts[i].burning {
                return -(k as f32);
            }
            if s.parts[i].wet <= 0.0 {
                // 离得远的，火灭了以后才自己晾干，不算烤干
                assert!(s.parts[i].char < 0.01 && (d > 0.6 || s.happened.contains("dried")));
                return k as f32;
            }
            s.run(1.0);
        }
        400.0
    };
    let all: Vec<[f32; 3]> = [0.5, 0.8, 1.1].iter().map(|d| [0.0, 45.0, 90.0].map(|a| time(*d, a))).collect();
    // 紧挨着的干得最快，再不拿开就着了
    let mut s = bake(Sim::empty(pg()), Vec3::ZERO, Some(0.1), 0.0);
    let near = (0..120).find(|_| {
        s.run(1.0);
        s.parts[timber(&s)].burning
    });
    eprintln!("湿木料离火 0.5、0.8、1.1 米，平行、斜着、顶着，几秒干透：{all:?}（负的是着了）；紧挨着的 {near:?} 秒着火");
    for v in &all {
        let (lo, hi) = (v.iter().copied().fold(f32::MAX, f32::min), v.iter().copied().fold(0.0, f32::max));
        assert!(lo > 0.0 && hi - lo < hi * 0.3, "怎么摆差得太多：{v:?}");
    }
    // 火堆怎么塌有运气，单看一种摆法上下能差一成，三种摆法合起来比
    let mean = |v: &[f32; 3]| v.iter().sum::<f32>() / 3.0;
    assert!((60.0..180.0).contains(&all[0][0]) && mean(&all[1]) > mean(&all[0]) * 1.2 && mean(&all[2]) > mean(&all[1]) * 1.2);
    assert!(near.is_some_and(|t| t > 5), "紧挨着火堆也不着，或者一下就着");
}
#[test]
fn drying_goes_on_while_away() {
    let water = |s: &Sim| s.parts[timber(s)].wet;
    for (what, d, secs) in [("离火半米", Some(0.5), 10.0), ("离火一米", Some(1.0), 40.0), ("离火一米", Some(1.0), 300.0), ("晾着", None, 600.0), ("晾着", None, 1500.0)] {
        let make = || {
            let s = island(HERE);
            let at = HERE.with_y(s.ground(HERE.x, HERE.z));
            bake(s, at, d, 45.0)
        };
        let (mut stay, mut gone) = (make(), make());
        stay.run(secs);
        gone.journey(AWAY, secs);
        gone.arrive(HERE);
        let (a, b) = (water(&stay), water(&gone));
        eprintln!("{what} {secs} 秒：守着还含水 {a:.2}，走开 {b:.2} 公斤");
        assert!((a - b).abs() < 0.35 && b < SOAKED - 0.1);
        assert!(secs < 1500.0 || a + b == 0.0, "晾了二十五分钟还没干");
    }
    // 干了的木料淋了雨又湿，守着和走开一样
    let rain = |away: bool| {
        let mut s = island(HERE);
        let at = HERE.with_y(s.ground(HERE.x, HERE.z));
        s = bake(s, at, None, 0.0);
        let i = timber(&s);
        s.parts[i].wet = 0.0;
        if away {
            s.arrive(AWAY);
        }
        s.set_sky(Sky::Storm, true);
        s.run(90.0);
        if away {
            s.arrive(HERE);
        }
        water(&s)
    };
    let (a, b) = (rain(false), rain(true));
    eprintln!("淋一分半雨：守着含水 {a:.2}，走开 {b:.2} 公斤");
    assert!(a > 0.5 && (a - b).abs() < 0.35);
}
#[test]
fn a_forest_fire_runs_downwind() {
    // 只看树冠：两棵着了的树，没风和大风里各引着几棵，最远烧到下风多远
    let crowns = |wind: f32| {
        let mut s = island(HERE);
        s.run(1.0);
        s.field.grass.fill(0.0);
        let tree = |s: &Sim, e: usize| ["wild_pine", "birch", "wild_oak"].contains(&s.ents[e].name.as_str());
        let mut first: Vec<usize> = (0..s.parts.len())
            .filter(|i| s.parts[*i].alive && tree(&s, s.parts[*i].ent) && s.pos(*i).with_y(0.0).distance(HERE) < 4.0)
            .map(|i| s.parts[i].ent)
            .collect();
        first.dedup();
        first.truncate(2);
        for p in s.parts.iter_mut().filter(|p| p.alive && first.contains(&p.ent)) {
            (p.t, p.burning) = (700.0, true);
        }
        let mut lit = std::collections::BTreeSet::new();
        let mut far = 0.0f32;
        for _ in 0..60 * 60 {
            s.field.wind = vec2(wind, 0.0);
            s.step();
            for i in 0..s.parts.len() {
                if s.parts[i].alive && s.parts[i].burning && tree(&s, s.parts[i].ent) {
                    lit.insert(s.parts[i].ent);
                    far = far.max(s.pos(i).x - HERE.x);
                }
            }
        }
        (lit.len(), far)
    };
    let (calm, gale) = (crowns(0.0), crowns(4.0));
    eprintln!("一分钟引着的树、最远烧到下风几米：没风 {calm:?}，大风 {gale:?}");
    assert!(gale.0 > calm.0 && gale.1 > calm.1 + 5.0);
}
#[test]
fn a_dug_strip_stops_a_grass_fire() {
    // 刨一条草带；守着看，或者点着就走。返回带子两边各烧黑几格
    let burn = |dig: bool, away: bool| {
        let mut s = island(HERE);
        s.run(1.0);
        if dig {
            // 和锤子刨地一样大小，隔一米一下，一直刨过火的两头
            for k in -45..=45 {
                let p = HERE + vec3(8.0, 0.0, k as f32);
                s.reshape(p.with_y(s.ground(p.x, p.z)), 1.3, -0.65);
            }
        }
        for k in -8..=8 {
            s.field.around(vec2(HERE.x, HERE.z + k as f32), 0.7).into_iter().for_each(|i| s.field.ignite(i));
        }
        if away {
            s.arrive(AWAY);
        }
        for _ in 0..80 * 60 {
            s.field.wind = vec2(3.0, 0.0);
            s.step();
        }
        if away {
            s.arrive(HERE);
        }
        let black = |lo: f32, hi: f32| {
            let hit = |c: &usize| (lo..hi).contains(&(s.field.pos(*c).x - HERE.x)) && s.field.soot[*c] > 0.3;
            s.field.around(vec2(HERE.x, HERE.z), 24.0).iter().filter(|c| hit(c)).count()
        };
        (black(0.0, 6.5), black(9.5, 24.0))
    };
    for away in [false, true] {
        let (open, dug) = (burn(false, away), burn(true, away));
        eprintln!("走开 {away}：没刨，带前 {} 带后 {} 格；刨了，带前 {} 带后 {} 格", open.0, open.1, dug.0, dug.1);
        assert!(open.1 > 20 && dug.0 > 100 && dug.1 == 0);
    }
}
