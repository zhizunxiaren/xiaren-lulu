//! 急水和落水听得见，停着的水不响；水小了声音跟着小。
use engine::base::math::*;
use engine::view::fx::Effects;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;

/// 高台上一池水，up 是开着口子往低沟里泻，否则四面围住
fn pool(open: bool) -> Sim {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut s = Sim::vacant(pg, "island");
    s.arrive(vec3(0.0, 3.0, 0.0));
    s.sky.hold = true;
    let water = s.lib().find("water").unwrap();
    let k = s.field.kinds.iter().position(|m| *m == water).unwrap();
    for i in s.field.around(Vec2::ZERO, 60.0) {
        let p = s.field.pos(i);
        let up = p.x < 0.0 && p.x > -10.0 && p.y.abs() < 3.0;
        let low = open && p.x >= 0.0 && p.x < 14.0 && p.y.abs() < 3.0;
        s.field.h[i] = 6.0 + if up { 2.0 } else if low { 0.0 } else { 4.0 };
        s.field.liq.iter_mut().for_each(|l| l[i] = 0.0);
        s.field.liq[k][i] = if up { 0.6 } else { 0.0 };
        s.field.wake(i);
    }
    s
}
/// 听 t 秒，返回这一段里最响和最后的响度
fn hear(s: &mut Sim, fx: &mut Effects, t: f32) -> (f32, f32) {
    let eye = vec3(3.0, 9.0, 5.0);
    let (mut most, mut now) = (0.0f32, 0.0);
    for k in 0..(t / DT) as usize {
        s.step();
        fx.update(s, DT, k as f32 * DT, eye);
        now = fx.torrent.sound(eye).0;
        most = most.max(now);
    }
    (most, now)
}
#[test]
fn only_moving_water_is_heard() {
    let (mut run, mut still) = (pool(true), pool(false));
    let (mut a, mut b) = (Effects::new(), Effects::new());
    let (loud, quiet) = (hear(&mut run, &mut a, 3.0), hear(&mut still, &mut b, 3.0));
    let end = hear(&mut run, &mut a, 60.0);
    println!("泻水最响 {:.2}，围住的水 {:.2}，一分钟后 {:.2}", loud.0, quiet.1, end.1);
    assert!(loud.0 > 0.4, "水从两米高泻下来听不见");
    assert!(quiet.1 < 0.03, "停着的水在响");
    // 一分钟后池子快浅了，还剩每秒一百来公斤，该小一半以上
    assert!(end.1 < loud.0 * 0.5, "水小了声音没有跟着小");
}
