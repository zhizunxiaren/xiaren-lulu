//! 挖了沟就走：水照样流到地里，回来看见的和守着差不多。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DAM: Vec3 = vec3(150.0, 0.0, -409.5);
const FIELD: Vec3 = vec3(130.0, 0.0, -405.0);
const AWAY: Vec3 = vec3(-300.0, 0.0, 300.0);

/// 从湖边到桦溪的田挖一条沟，越靠近田越深
fn ditch() -> Sim {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut s = Sim::vacant(pg, "island");
    s.arrive(DAM);
    s.sky.hold = true;
    s.run(1.0);
    for k in 0..28 {
        let x = 143.0 + k as f32 * 0.57;
        let want = 8.0 - (158.0 - x) * 0.07;
        for _ in 0..12 {
            let y = s.ground(x, DAM.z);
            if y > want {
                s.reshape(vec3(x, y, DAM.z), 1.3, -0.65f32.min(y - want).max(0.05));
            }
        }
    }
    s
}
fn wet(s: &Sim) -> f32 {
    let v = s.field.around(vec2(FIELD.x, FIELD.z), 9.0);
    v.iter().filter(|i| s.field.damp[**i] > 0.4 || s.field.depth(**i) > 0.005).count() as f32 / v.len() as f32
}
#[test]
fn a_ditch_keeps_running_while_away() {
    let (mut stay, mut gone) = (ditch(), ditch());
    assert!(wet(&stay) < 0.02, "刚挖通，水还没到田里");
    let lake = |s: &Sim| s.field.around(vec2(DAM.x, DAM.z), 40.0).iter().map(|i| s.field.depth(*i)).sum::<f32>();
    let full = lake(&stay);
    stay.run(120.0);
    gone.journey(AWAY, 120.0);
    gone.arrive(DAM);
    assert!((lake(&gone) - full).abs() < full * 0.02, "水平白多了或少了");
    // 回来以后水赶着流，欠两分钟的一分钟追上，每一步不能卡
    let mut slow = vec![];
    for _ in 0..65 * 60 {
        let t = std::time::Instant::now();
        gone.step();
        slow.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    slow.sort_by(f64::total_cmp);
    let (a, b, late) = (wet(&stay), wet(&gone), slow[slow.len() * 99 / 100]);
    eprintln!("田湿了几成：守两分钟 {a:.2}，走开两分钟回来 {b:.2}；一步 99% 在 {late:.1} 毫秒内");
    assert!(a > 0.4 && b > a - 0.05 && b < a + 0.2);
    assert!(late < 10.0);
}
/// 湖岸外坡上不会凭空多出几格水，没人挖沟就一滴也不往田里漏
#[test]
fn the_bank_does_not_leak() {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut s = Sim::vacant(pg, "island");
    s.arrive(DAM);
    s.sky.hold = true;
    // 岸顶在 153 米，往西是朝着田的外坡
    let slope = |s: &Sim| {
        let f = &s.field;
        f.around(vec2(147.0, DAM.z), 14.0).iter().filter(|i| f.pos(**i).x < 152.0 && f.pos(**i).x > 136.0).map(|i| f.depth(*i)).fold(0.0, f32::max)
    };
    let before = slope(&s);
    s.run(30.0);
    eprintln!("外坡上最深的水：一来 {before:.3} 米，半分钟后 {:.3} 米", slope(&s));
    assert!(before < 0.005 && slope(&s) < 0.005);
}
