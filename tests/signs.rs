//! 给画面和声音看的迹象，都要和模拟里真发生的对得上：水少了多少、东西多重、撞得多快。
use engine::base::math::*;
use engine::content::lang::Prim;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
fn lab() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s.field.grass.fill(0.0);
    s.field.wind = Vec2::ZERO;
    s
}
fn piece(s: &mut Sim, mat: &str, p: Prim, half: Vec3, at: Vec3) -> usize {
    let m = s.lib().find(mat).unwrap();
    let vol = if p == Prim::Sph { 4.18879 } else { 8.0 } * half.x * half.y * half.z;
    let kg = s.lib().get(m).density * vol;
    s.spawn_piece(m, (p, 0.0).into(), half, Pose::from_translation(at), kg, Vec3::ZERO, 20.0)
}
/// 台子上一池水从缺口掉下两米：流得多快、每秒掉多少，和池里真少了多少对得上；别处的死水不动
#[test]
fn falling_water_is_told_from_running_water() {
    let mut s = lab();
    let base = s.ground(0.0, 0.0);
    let m = s.lib().find("water").unwrap();
    let water = s.field.kinds.iter().position(|k| *k == m).unwrap();
    let cells = s.field.around(Vec2::ZERO, 24.0);
    let (mut pool, mut still) = (vec![], vec![]);
    for i in cells {
        let p = s.field.pos(i);
        let up = p.x < 0.0 && p.x > -10.0 && p.y.abs() < 3.0;
        let low = p.x >= 0.0 && p.x < 14.0 && p.y.abs() < 3.0;
        let far = p.x.abs() < 6.0 && (p.y - 12.0).abs() < 3.0;
        s.field.h[i] = base + if up { 2.0 } else if low || far { 0.0 } else { 4.0 };
        s.field.liq.iter_mut().for_each(|l| l[i] = 0.0);
        if up {
            pool.push(i);
            s.field.liq[water][i] = 0.6;
        }
        if far {
            still.push(i);
            s.field.liq[water][i] = 0.5;
        }
        s.field.wake(i);
    }
    let kg = |s: &Sim| pool.iter().map(|i| s.field.depth(*i)).sum::<f32>() * 250.0;
    s.run(2.0);
    let (a, mut told, mut id) = (kg(&s), 0.0, None);
    for _ in 0..120 {
        s.step();
        let f = s.falls();
        told += f.iter().map(|f| f.rate).sum::<f32>() * DT;
        for f in &f {
            assert!(f.at.x.abs() < 1.0 && f.at.z.abs() < 3.5 && f.drop > 1.0 && f.drop < 2.1, "{f:?}");
        }
        let n: Vec<_> = f.iter().map(|f| f.id).collect();
        assert!(id.replace(n.clone()).is_none_or(|o| o == n), "落水的地方换了编号");
    }
    let lost = a - kg(&s);
    let v = pool.iter().map(|i| s.field.flow[*i].x).fold(0.0, f32::max);
    eprintln!("两秒从缺口掉下 {lost:.0} 公斤，报的是 {told:.0}；水往缺口流，最快每秒 {v:.2} 米");
    assert!(lost > 50.0 && (told / lost - 1.0).abs() < 0.3);
    assert!(v > 0.1);
    assert!(still.iter().all(|i| s.field.flow[*i].length() < 0.02), "死水也在流");
}
/// 冒的汽加起来，等于湿东西少掉的水；停了就不再冒，编号一直不变
#[test]
fn steam_adds_up() {
    let mut s = lab();
    let y = s.ground(0.0, 0.0);
    let i = piece(&mut s, "iron", Prim::Box, Vec3::splat(0.25), vec3(0.0, y + 0.25, 0.0));
    s.run(1.0);
    (s.parts[i].t, s.parts[i].wet) = (400.0, 1.0);
    let (mut told, mut id, mut most) = (0.0, None, 0.0f32);
    for _ in 0..1200 {
        s.step();
        for v in &s.signs.vapours {
            told += v.rate * DT;
            most = most.max(v.rate);
            assert!(*id.get_or_insert(v.id) == v.id);
        }
    }
    let lost = 1.0 - s.parts[i].wet;
    eprintln!("少了 {lost:.2} 公斤水，报的汽 {told:.2} 公斤，最多每秒 {most:.2}");
    assert!(lost > 0.5 && (told / lost - 1.0).abs() < 0.1);
    s.parts[i].wet = 0.0;
    s.run(6.0);
    assert!(s.signs.vapours.is_empty());
}
/// 掉下来撞一下，报的速度和能量就是真的速度和能量；取走就没了，放着不会再撞
#[test]
fn a_drop_strikes_once() {
    let mut s = lab();
    // 世界刚摆好的一小会儿不算撞击
    s.run(1.0);
    let y = s.ground(0.0, 0.0);
    let i = piece(&mut s, "stone", Prim::Box, Vec3::splat(0.2), vec3(0.0, y + 2.2, 0.0));
    let kg = s.parts[i].mass;
    s.signs.take_strikes();
    s.run(3.0);
    let v = s.signs.take_strikes();
    let top = v.iter().max_by(|a, b| a.e.total_cmp(&b.e)).unwrap();
    eprintln!("{kg:.0} 公斤从两米掉下：{top:?}，一共 {} 下", v.len());
    let want = 9.8 * 2.0 * kg;
    assert!((top.speed - 6.26).abs() < 0.4 && (top.e / want - 1.0).abs() < 0.15 && (top.kg / kg - 1.0).abs() < 0.01);
    assert!(top.parts.contains(&Some(i)) && top.parts.contains(&None));
    s.run(3.0);
    assert!(s.signs.take_strikes().is_empty() && s.signs.rubs.is_empty(), "放着不动还有声音");
}
/// 拖着走的蹭得快，滚着走的几乎不蹭；同一件东西编号不变
#[test]
fn dragging_is_told_from_rolling() {
    let go = |prim, spin: f32| {
        let mut s = lab();
        let y = s.ground(0.0, 0.0);
        let i = piece(&mut s, "stone", prim, Vec3::splat(0.4), vec3(0.0, y + 0.4, 0.0));
        s.run(1.0);
        let b = s.parts[i].body;
        let (mut seen, kg) = (vec![], s.parts[i].mass);
        for _ in 0..40 {
            let b = &mut s.phys.bodies[b];
            b.set_linvel(vec3(2.0, b.linvel().y, 0.0), true);
            b.set_angvel(vec3(0.0, 0.0, -spin), true);
            s.step();
            seen.extend(s.signs.rubs.iter().copied());
        }
        assert!(seen.len() > 20 && seen.iter().all(|r| r.id == seen[0].id));
        let mid = |f: fn(&engine::world::signs::Rub) -> f32| seen.iter().map(f).sum::<f32>() / seen.len() as f32;
        (mid(|r| r.slide), mid(|r| r.roll), mid(|r| r.load) / kg / 9.8)
    };
    let (drag, roll) = (go(Prim::Box, 0.0), go(Prim::Sph, 5.0));
    eprintln!("（蹭、走、压几倍自重）拖着 {drag:?}，滚着 {roll:?}");
    assert!(drag.0 > 1.4 && drag.1 > 1.4 && drag.2 > 0.7 && drag.2 < 1.4);
    assert!(roll.0 < 0.5 && roll.1 > 1.5);
}
/// 烧着的箱子是一处火，火力是真实的功率；脚下分得清桥板、实地和水
#[test]
fn fires_and_floors() {
    let mut s = lab();
    let y = s.ground(1.0, 1.0);
    let at = vec3(1.0, y, 1.0);
    s.spawn_asset("crate", at, 0.0).unwrap();
    s.run(1.0);
    assert!(s.blazes().is_empty());
    for _ in 0..240 {
        s.tool_fire(at + Vec3::Y * 0.4, DT);
        s.step();
    }
    s.run(4.0);
    let b = s.blazes();
    eprintln!("{b:?}");
    let kw: f32 = b.iter().map(|b| b.kw).sum();
    assert!(!b.is_empty() && b.iter().all(|b| b.at.distance(at) < 1.5 && b.r > 0.1 && b.r < 1.5) && kw > 50.0 && kw < 5000.0);

    let mut s = lab();
    let y = s.ground(0.0, 0.0);
    for x in [-1.4, 1.4] {
        piece(&mut s, "stone", Prim::Box, Vec3::splat(0.4), vec3(x, y + 0.4, 0.0));
    }
    piece(&mut s, "wood", Prim::Box, vec3(1.8, 0.05, 0.4), vec3(0.0, y + 0.86, 0.0));
    s.run(1.0);
    let (deck, land) = (s.sole(vec3(0.0, y + 0.9, 0.0)), s.sole(vec3(0.0, y, 5.0)));
    eprintln!("{deck:?}\n{land:?}");
    assert!(deck.mat == s.lib().find("wood") && (deck.gap - 0.8).abs() < 0.1);
    assert!(land.mat.is_none() && land.gap == 0.0 && land.water == 0.0);
    let water = s.lib().find("water").unwrap();
    let pg = s.pg.clone();
    s.field.add_liquid(&pg.lib, vec3(0.0, y, 5.0), water, 400.0, 20.0);
    s.run(0.3);
    let pond = s.sole(vec3(0.0, y, 5.0));
    assert!(pond.water > 0.01 && pond.wet > 0.9, "{pond:?}");
}
