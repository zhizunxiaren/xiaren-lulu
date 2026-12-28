//! 看得见、听得见：生锈、裂纹、粉尘、几种气、磁力、落地压扁和敲击声，都由特性和状态推出来，不认名字。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::content::matter::*;
use engine::view::audio::{Audio, Stuff};
use engine::view::fx::Effects;
use engine::view::guise::{self, Build};
use engine::view::{lure, veil};
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const HERE: Vec3 = vec3(20.0, 0.0, -28.0);

fn world() -> Sim {
    let mut f = lulu::content::builtin();
    for (n, t) in [("a", include_str!("exam/things.lulu")), ("b", include_str!("exam/things2.lulu")), ("c", include_str!("exam/things3.lulu"))] {
        f.push((format!("{n}.lulu"), t.into()));
    }
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::vacant(pg, "lab");
    s.arrive(HERE);
    s.sky.hold = true;
    s.run(0.3);
    s
}
fn id(s: &Sim, n: &str) -> MatId {
    s.lib().find(n).unwrap_or_else(|| panic!("没有 {n}"))
}
/// 放一个方块，he 是半边长
fn block(s: &mut Sim, n: &str, at: Vec3, he: f32) -> usize {
    let m = id(s, n);
    let kg = s.lib().get(m).density * (he * 2.0).powi(3);
    s.spawn_piece(m, Shape::Box, Vec3::splat(he), Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
}
fn above(s: &Sim, h: f32) -> Vec3 {
    HERE.with_y(s.ground(HERE.x, HERE.z) + h)
}
/// 敲一下：音高、最久的那一声多久
fn ring(s: &Sim, n: &str, b: Build) -> (f32, f32) {
    match guise::voice(s.lib().get(id(s, n)), 18.0, 0.0, b) {
        Stuff::Made(r) => (r.pitch(), r.last()),
        Stuff::Metal => (520.0, 0.75),
        Stuff::Stone => (410.0, 0.024),
        x => panic!("{n} {x:?}"),
    }
}
#[test]
fn every_stuff_has_its_own_sound() {
    let s = world();
    let whole = Build::default();
    let v: Vec<_> = ["dough", "gum", "earthenware", "lead", "hard_steel"].iter().map(|n| (*n, ring(&s, n, whole))).collect();
    println!("{v:?}");
    let [dough, gum, pot, lead, steel] = [v[0].1, v[1].1, v[2].1, v[3].1, v[4].1];
    assert!(dough.1 < 0.05 && gum.1 < 0.06, "面团和橡胶只闷一声");
    assert!(gum.0 > dough.0 * 1.15, "橡胶比面团弹");
    assert!(pot.0 > gum.0 * 1.5, "陶比橡胶脆");
    assert!(steel.1 > 0.6 && steel.0 > lead.0 * 1.8 && lead.1 < 0.2 * steel.1, "钢响得久，铅闷");
    // 薄的、空的响得低而长，装满了就闷
    let jar = Build { thin: 0.8, hollow: 1.0, full: 0.0 };
    let (empty, full) = (ring(&s, "earthenware", jar), ring(&s, "earthenware", Build { full: 1.0, ..jar }));
    println!("空罐 {empty:?} 满罐 {full:?}");
    assert!(empty.0 < pot.0 && empty.1 > pot.1 * 2.0 && full.1 < empty.1 * 0.4);
}
/// 锈了几成照着颜色算回来；涂了漆的不算锈，石头不会锈
#[test]
fn rust_is_read_back_from_the_colour() {
    let s = world();
    let (iron, stone) = (id(&s, "iron"), id(&s, "stone"));
    let lib = s.lib();
    let ore = lib.mats.iter().find(|m| m.nature.ore_of == Some(iron)).unwrap().color;
    let own = Vec3::from_array(lib.get(iron).color);
    for want in [0.2f32, 0.5, 1.0] {
        let now = own.lerp(Vec3::from_array(ore), want).to_array();
        let (k, c, _) = guise::rust(lib, iron, now).unwrap();
        assert!((k - want).abs() < 0.02 && c == ore, "{want} {k}");
        assert!(guise::rust(lib, stone, now).is_none());
    }
    for paint in [[0.85, 0.12, 0.10], [0.60, 0.62, 0.66], [0.36, 0.34, 0.33], own.to_array()] {
        assert!(guise::rust(lib, iron, paint).is_none(), "{paint:?}");
    }
}
/// 内容里涂了颜色的金属件，没有一件被当成锈的
#[test]
fn painted_metal_is_not_rusty() {
    let s = Sim::world(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "lab");
    let metal: Vec<_> = s.parts.iter().filter(|p| p.alive && s.lib().get(p.mat).nature.active.is_some()).collect();
    assert!(metal.len() > 5);
    for p in metal {
        let k = p.color.and_then(|c| guise::rust(s.lib(), p.mat, c));
        assert!(k.is_none(), "{} {:?} {k:?}", s.lib().get(p.mat).title, p.color);
    }
}
#[test]
fn states_share_one_number() {
    for (w, t, r) in [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.4, 1.0, 0.0), (0.0, 0.3, 1.0), (1.0, 1.0, 1.0)] {
        let x = guise::stamp(w, t, r);
        // 和 scene.wgsl 里 surface 开头的算法一样
        let pack = (x * 0.5 + 0.005).floor();
        let (wet, rust) = ((x - pack * 2.0).min(1.0), (pack / 8.0).floor() / 7.0);
        let tense = (pack - (pack / 8.0).floor() * 8.0) / 7.0;
        assert!((wet - w).abs() < 1e-3 && (rust - r).abs() < 0.15 && (tense - t).abs() < 0.15, "{w} {t} {r}：{wet} {tense} {rust}");
    }
}
#[test]
fn clear_things_and_mirrors() {
    let s = world();
    let clear = |n: &str| guise::clear(s.lib().get(id(&s, n)));
    assert!(clear("quartz_glass") && clear("diamond"));
    assert!(!clear("porcelain") && !clear("stone") && !clear("iron") && !clear("water") && !clear("dough"));
    let haze = |n: &str| guise::haze(s.lib(), id(&s, n));
    assert_eq!(haze("mercury"), guise::MIRROR);
    assert!(haze("ferrofluid") > 200.0 && haze("water") == 0.0 && haze("molten_iron") == 0.0 && haze("oil") == 0.0);
}
/// 氯黄绿、二氧化氮红褐、氨几乎没颜色；重的贴地，轻的往上
#[test]
fn gases_can_be_told_apart() {
    let s = world();
    let draw = |n: &str| {
        let m = s.lib().get(id(&s, n));
        let c = Cloud { p: Vec3::ZERO, v: Vec3::ZERO, r: 1.0, mat: id(&s, n), kg: 0.2, t: 20.0, age: 2.0 };
        let v = veil::fume(&c, 3, 5.0, m.color, m.density);
        let n = v.len() as f32;
        let sum = v.iter().fold([0.0; 5], |a, i| [a[0] + i.c[0] / n, a[1] + i.c[1] / n, a[2] + i.c[2] / n, a[3] + i.c[3] / n, a[4] + i.ps[1] / n]);
        println!("{} {sum:.2?}", m.title);
        sum
    };
    let [cl, no, nh] = ["chlorine", "nitrogen_dioxide", "ammonia"].map(draw);
    assert!(cl[1] > cl[0] && cl[1] > cl[2] * 1.8, "氯该是黄绿的");
    assert!(no[0] > no[1] * 1.8 && no[1] > no[2], "二氧化氮该是红褐的");
    assert!((nh[0] - nh[2]).abs() < 0.08 && nh[3] < cl[3] * 0.8, "氨没什么颜色，也淡");
    assert!(cl[4] < 0.0 && nh[4] > 0.0, "氯往下沉，氨往上飘");
}
/// 扬起来是一团尘，颜色是它自己的；落了地就没有了
#[test]
fn flung_powder_is_a_cloud() {
    let mut s = world();
    let i = { let (m, at) = (id(&s, "charcoal_dust"), above(&s, 1.5)); s.spawn_loose(m, 1.0, at, Vec3::ZERO, 18.0) };
    s.scatter(i, Vec3::Y);
    s.step();
    let v = veil::motes(&s, above(&s, 1.6) + Vec3::Z * 5.0, &Default::default());
    assert!(v.len() > 20 && v.iter().all(|i| i.c[0] < 0.3), "{}", v.len());
    assert!(veil::motes(&s, HERE + Vec3::X * 200.0, &Default::default()).is_empty());
    s.run(4.0);
    assert!(veil::motes(&s, above(&s, 1.6) + Vec3::Z * 5.0, &Default::default()).is_empty());
}
/// 铁屑只在磁铁边上排开，一根根顺着磁力线；离远了还是一堆
#[test]
fn filings_follow_the_field() {
    let mut s = world();
    let eye = above(&s, 1.6);
    { let (m, at) = (id(&s, "iron_filings"), above(&s, 0.05)); s.spawn_loose(m, 0.2, at, Vec3::ZERO, 18.0) };
    s.run(0.5);
    assert!(lure::shown(&s, eye).is_empty(), "没有磁铁也排开了");
    let at = above(&s, 0.06) + Vec3::X * 0.28;
    block(&mut s, "nd_magnet", at, 0.05);
    s.run(0.2);
    let pins = lure::shown(&s, eye);
    let poles = s.poles();
    assert!(pins.len() > 60 && pins.len() <= 480, "{}", pins.len());
    let flat = |v: Vec3| vec2(v.x, v.z).normalize_or_zero();
    let along: Vec<f32> = pins.iter().map(|p| (p.rot * Vec3::Y, lure::field_at(&poles, p.pos))).filter(|(_, b)| b.y.abs() < b.length() * 0.8).map(|(w, b)| flat(w).dot(flat(b)).abs()).collect();
    assert!(along.len() > 20 && along.iter().sum::<f32>() / along.len() as f32 > 0.97, "{along:?}");
}
/// 磁流体近磁铁的面上起刺，水没有
#[test]
fn magnetic_liquid_bristles() {
    for (n, want) in [("ferrofluid", true), ("water", false)] {
        let mut s = world();
        let m = id(&s, n);
        let low = s.ground(HERE.x, HERE.z) - 0.3;
        for i in s.field.around(vec2(HERE.x, HERE.z), 0.8) {
            s.field.h[i] = low;
            let p = s.field.pos(i);
            let pg = s.pg.clone();
            s.field.add_liquid(&pg.lib, vec3(p.x, low, p.y), m, 0.15 * 0.25 * pg.lib.get(m).density, 18.0);
        }
        s.run(0.3);
        let eye = HERE.with_y(low + 1.5);
        assert!(lure::shown(&s, eye).is_empty());
        block(&mut s, "nd_magnet", HERE.with_y(low + 0.1), 0.06);
        s.run(0.1);
        let v = lure::shown(&s, eye);
        println!("{n} {}", v.len());
        assert_eq!(!v.is_empty(), want);
        assert!(v.len() <= 200 && v.iter().all(|e| e.kind == 1 && e.size.y < 0.04));
    }
}
/// 橡胶落地扁一下再弹回来，几下就停；铁的不会
#[test]
fn soft_things_squash_when_they_land() {
    let most = |n: &str| {
        let mut s = world();
        let (mut fx, au) = (Effects::new(), Audio::new(false));
        let at = above(&s, 1.5);
        let i = block(&mut s, n, at, 0.12);
        let eye = above(&s, 1.6) + Vec3::Z * 4.0;
        let (mut worst, mut last) = (0.0f32, 0.0);
        for _ in 0..360 {
            s.step();
            fx.consume(&mut s, &au, eye, Vec3::X);
            fx.update(&s, DT, 0.0, eye);
            let w = fx.wobble();
            last = w.get(&i).map_or(0.0, |w| w.1);
            worst = worst.max(last);
        }
        println!("{n} 最多扁 {worst:.3}，最后 {last:.3}");
        (worst, last)
    };
    let (gum, iron) = (most("gum"), most("iron"));
    assert!((0.05..0.35).contains(&gum.0) && gum.1.abs() < 0.02 && iron.0 == 0.0);
}
/// 沉淀落进水里，先浑一片，只在水面上；过一阵沉干净
#[test]
fn lees_cloud_the_water_then_clear() {
    // 实验场里浅坑的位置
    let pit = vec3(-9.75, 0.0, 13.25);
    let mut s = world();
    let (water, lees) = (id(&s, "water"), id(&s, "white_lees"));
    let low = s.ground(pit.x, pit.z);
    let pg = s.pg.clone();
    s.field.add_liquid(&pg.lib, pit.with_y(low), water, 120.0, 18.0);
    s.run(1.0);
    let i = s.spawn_loose(lees, 0.4, pit.with_y(low + 0.1), Vec3::ZERO, 18.0);
    s.run(2.0);
    assert!(s.parts[i].alive);
    let eye = pit.with_y(low + 2.0);
    let look = |s: &Sim, age: f32| veil::motes(s, eye, &[(i, age)].into());
    let sum = |v: &[engine::view::render::FxInst]| v.iter().map(|i| i.c[3]).sum::<f32>();
    let (new, old) = (look(&s, 1.0), look(&s, 60.0));
    assert!(new.len() >= 3 && new.iter().all(|i| s.field.level(i.ps[0], i.ps[2]).is_some()), "{}", new.len());
    assert!(sum(&old) < sum(&new) * 0.2 && veil::motes(&s, eye, &Default::default()).is_empty());
}
