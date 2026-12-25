//! 盐和硝石：撒进水里化掉，水晾干、烧干了又析出来，一公斤不多一公斤不少。
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::weather::Sky;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const HERE: Vec2 = vec2(-15.0, -60.0);
const AWAY: Vec3 = vec3(-300.0, 0.0, -400.0);
const PAIRS: [(&str, &str, f32); 2] = [("salt", "brine", 0.26), ("saltpeter", "niter_water", 0.24)];

fn land() -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(vec3(HERE.x, 0.0, HERE.y + 6.0));
    s.set_sky(Sky::Cloudy, true);
    s.run(1.0);
    s
}
/// 平地上一个浅坑，里面 deep 米深的水
fn puddle(s: &mut Sim, r: f32, deep: f32) -> Vec3 {
    let top = s.ground(HERE.x, HERE.y);
    let w = s.field.slot(s.lib().find("water").unwrap()).unwrap();
    for i in s.field.around(HERE, r + 3.0) {
        let far = s.field.pos(i).distance(HERE);
        s.field.h[i] = if far < r { top - 0.3 } else { top };
        s.field.grass[i] = 0.0;
        s.field.liq[w][i] = if far < r { deep } else { 0.0 };
    }
    s.reshape(vec3(HERE.x, top, HERE.y), 0.6, 0.0);
    vec3(HERE.x, top - 0.3, HERE.y)
}
/// 没化的多少公斤，溶液里的多少公斤
fn count(s: &Sim, solid: &str, wet: &str, part: f32) -> (f32, f32) {
    let (a, b) = (s.lib().find(solid).unwrap(), s.lib().find(wet).unwrap());
    let near = || s.parts.iter().enumerate().filter(|(i, q)| q.alive && vec2(s.pos(*i).x, s.pos(*i).z).distance(HERE) < 6.0).map(|x| x.1);
    let of = |m| near().map(|q| q.mix.as_ref().map_or(if q.mat == m { q.mass } else { 0.0 }, |x| x.items.iter().filter(|k| k.0 == m).map(|k| k.1).sum())).sum::<f32>();
    let k = s.field.slot(b).unwrap();
    let pool: f32 = s.field.around(HERE, 6.0).iter().map(|i| s.field.liq[k][*i]).sum::<f32>() * 0.25 * s.lib().get(b).density;
    (of(a), (of(b) + pool) * part)
}
#[test]
fn melts_in_a_puddle_and_comes_back_when_it_dries() {
    for (solid, wet, part) in PAIRS {
        let mut s = land();
        let p = puddle(&mut s, 1.0, 0.04);
        let m = s.lib().find(solid).unwrap();
        s.spawn_loose(m, 12.0, p + Vec3::Y * 0.3, Vec3::ZERO, 15.0);
        let mut took = 0.0;
        while count(&s, solid, wet, part).0 > 0.5 && took < 300.0 {
            s.run(1.0);
            took += 1.0;
        }
        let (dry, sol) = count(&s, solid, wet, part);
        eprintln!("{solid}：{took:.0} 秒化完，剩 {dry:.2}，水里 {sol:.2}");
        assert!(took < 200.0 && (dry + sol - 12.0).abs() < 0.2);
        assert!(s.field.cell(p.x, p.z).is_some_and(|c| s.field.main_liquid(c) == s.lib().find("water")), "盐水也是水");
        // 舀干，只剩薄薄一层，等它晾干
        let before = count(&s, solid, wet, part).1;
        for i in s.field.around(HERE, 2.0) {
            let d = s.field.depth(i);
            for l in &mut s.field.liq {
                l[i] *= (0.005 / d.max(0.005)).min(1.0);
            }
        }
        s.field.wake_all();
        let left = count(&s, solid, wet, part);
        let mut gone = 0.0;
        while count(&s, solid, wet, part).1 > 0.01 && gone < 300.0 {
            s.run(1.0);
            gone += 1.0;
        }
        let end = count(&s, solid, wet, part);
        eprintln!("  水里 {before:.2}，舀剩 {:.2}，{gone:.0} 秒晾干，析出 {:.2}", left.0 + left.1, end.0);
        assert!(gone < 120.0 && end.0 > (left.0 + left.1) * 0.5 && end.0 < left.0 + left.1 + 0.05);
    }
}
#[test]
fn boils_out_in_a_pot() {
    for (solid, wet, part) in PAIRS {
        let mut s = land();
        let p = vec3(HERE.x, s.ground(HERE.x, HERE.y) + 0.05, HERE.y);
        let e = s.spawn_asset("cauldron", p, 0.0).unwrap();
        s.run(1.0);
        let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
        let [w, m] = ["water", solid].map(|n| s.lib().find(n).unwrap());
        s.parts[i].mix.as_mut().unwrap().add(w, 15.0);
        s.spawn_loose(m, 4.0, s.pos(i) + Vec3::Y * 0.2, Vec3::ZERO, 15.0);
        s.run(30.0);
        let (dry, sol) = count(&s, solid, wet, part);
        eprintln!("锅里 {solid}：没化 {dry:.2}，化了 {sol:.2}");
        assert!(dry < 0.1 && (sol - 4.0).abs() < 0.1);
        let at = s.pos(i);
        let mut secs = 0.0;
        while count(&s, solid, wet, part).1 > 0.05 && secs < 200.0 {
            for _ in 0..60 {
                s.tool_fire(at, DT);
                s.step();
            }
            secs += 1.0;
        }
        let (dry, sol) = count(&s, solid, wet, part);
        eprintln!("  喷火 {secs:.0} 秒烧干，锅里 {dry:.2}，还在水里 {sol:.2}");
        assert!(secs < 200.0 && (dry - 4.0).abs() < 0.2);
    }
}
/// 走开了也一样晾干、一样析出来；下雨不会把露天的一堆化掉
#[test]
fn the_same_while_away() {
    let make = || {
        let mut s = land();
        puddle(&mut s, 1.5, 0.0);
        let k = s.field.slot(s.lib().find("brine").unwrap()).unwrap();
        for i in s.field.around(HERE, 1.4) {
            s.field.liq[k][i] = 0.005;
        }
        s.field.wake_all();
        s
    };
    let (mut stay, mut gone) = (make(), make());
    let home = gone.focus;
    stay.run(90.0);
    gone.journey(AWAY, 90.0);
    gone.arrive(home);
    gone.run(1.0);
    let (a, b) = (count(&stay, "salt", "brine", 0.26), count(&gone, "salt", "brine", 0.26));
    eprintln!("晾一分半：守着 {a:.2?}，走开 {b:.2?}");
    assert!(a.1 < 0.01 && b.1 < 0.01 && a.0 > 1.0 && (a.0 - b.0).abs() < 1.5);
    let mut s = land();
    s.set_sky(Sky::Storm, true);
    let m = s.lib().find("saltpeter").unwrap();
    s.spawn_loose(m, 20.0, vec3(HERE.x, s.ground(HERE.x, HERE.y) + 0.3, HERE.y), Vec3::ZERO, 15.0);
    s.run(120.0);
    let left = count(&s, "saltpeter", "niter_water", 0.24).0;
    eprintln!("淋两分钟雷雨，二十公斤硝石还剩 {left:.1}");
    assert!(left > 19.0);
}
