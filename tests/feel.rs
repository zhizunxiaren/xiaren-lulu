//! 手感：拿、放、推、扔、挥各要多久，按下去有没有回应。数字打印出来，好坏看它；断言只拦明显变差。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn idle() -> Input {
    Input::default()
}
fn click() -> Input {
    Input { lmb: true, lmb_down: true, ..idle() }
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    (0..(s / DT).round() as usize).for_each(|_| g.update(i, DT));
}
fn look(g: &mut Game, at: Vec3) {
    for _ in 0..4 {
        g.aim_camera();
        let d = (at - g.me.eye()).normalize();
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
    }
    g.aim_camera();
}
/// 实验场南边的空地，人面朝北，身前 far 米处摆一件
fn yard(name: &str, far: f32) -> (Game, usize) {
    let mut g = Game::lab(false);
    g.cam.third = false;
    let at = vec3(0.0, g.sim.ground(0.0, 16.0) + 0.02, 16.0);
    let n = g.sim.parts.len();
    g.sim.spawn_asset(name, at, 0.0).unwrap();
    let z = 16.0 + far;
    g.me.pos = vec3(0.0, g.sim.ground(0.0, z) + 0.9, z);
    g.me.yaw = 0.0;
    tick(&mut g, &idle(), 1.0);
    let p = g.sim.pos(n);
    look(&mut g, p);
    (g, n)
}
fn vel(g: &Game, i: usize) -> Vec3 {
    g.sim.phys.bodies[g.sim.parts[i].body].linvel()
}
fn low(g: &Game, i: usize) -> f32 {
    let b = &g.sim.phys.bodies[g.sim.parts[i].body];
    let y = b.colliders().iter().map(|c| g.sim.phys.colliders[*c].compute_aabb().mins.y).fold(f32::MAX, f32::min);
    let p = g.sim.pos(i);
    y - g.sim.field.ground(p.x, p.z)
}
/// 拿：按下去到稳稳停在手边要多久
#[test]
fn takes_quickly() {
    for (name, most) in [("cobble", 0.55), ("empty_barrel", 0.8), ("crate", 0.9)] {
        let (mut g, i) = yard(name, 2.4);
        g.update(&click(), DT);
        assert!(g.held_part().is_some(), "{name} 没拿起来");
        let (mut settled, mut top, mut moved) = (None, 0.0f32, None);
        for k in 0..180 {
            g.update(&idle(), DT);
            let (v, t) = (vel(&g, i).length(), k as f32 * DT);
            top = top.max(v);
            if v > 0.5 && moved.is_none() {
                moved = Some(t);
            }
            if v < 0.15 && moved.is_some() {
                settled = settled.or(Some(t));
            } else {
                settled = None;
            }
        }
        println!("拿 {name} {:.0} 公斤：{moved:.2?} 秒动起来，{settled:.2?} 秒到手边，最快 {top:.1} 米/秒，离地 {:.2}", g.sim.body_mass(i), low(&g, i));
        assert!(moved.unwrap() < 0.1 && settled.is_some_and(|s| s < most), "{name} {moved:?} {settled:?}");
    }
}
/// 放：手送到地上，落地轻、不翻不滚；举得高也一样
#[test]
fn sets_down_gently() {
    for name in ["crate", "empty_barrel", "cobble"] {
        for pitch in [-0.35f32, 0.2] {
            let (mut g, i) = yard(name, 2.4);
            g.update(&click(), DT);
            tick(&mut g, &idle(), 1.2);
            g.me.pitch = pitch;
            tick(&mut g, &idle(), 0.8);
            let (h, from) = (low(&g, i), g.sim.pos(i));
            let hp = g.sim.parts[i].hp;
            g.update(&click(), DT);
            let (mut fast, mut down) = (0.0f32, None);
            for k in 0..150 {
                g.update(&idle(), DT);
                let v = -vel(&g, i).y;
                if low(&g, i) < 0.03 {
                    down = down.or(Some(k as f32 * DT));
                } else {
                    fast = fast.max(v);
                }
            }
            let to = g.sim.pos(i);
            let slid = vec2(to.x - from.x, to.z - from.z).length();
            println!("放 {name}：从离地 {h:.2} 米，{down:.2?} 秒着地，最快 {fast:.1} 米/秒，滑开 {slid:.2} 米，掉血 {:.1}", hp - g.sim.parts[i].hp);
            assert!(down.is_some_and(|t| t < 1.4) && fast < 2.6 && slid < 0.5, "{name}");
        }
    }
}
/// 放到台子外头：手够不着了就照常掉下去，不会慢悠悠飘
#[test]
fn falls_when_out_of_reach() {
    let (mut g, i) = yard("cobble", 2.0);
    g.update(&click(), DT);
    tick(&mut g, &idle(), 1.0);
    let up = Vec3::Y * 12.0;
    g.me.pos += up;
    let b = g.sim.parts[i].body;
    let p = g.sim.phys.bodies[b].translation() + up;
    g.sim.phys.bodies[b].set_translation(p, true);
    g.update(&click(), DT);
    let mut fast = 0.0f32;
    for _ in 0..90 {
        g.me.pos.y = p.y;
        g.update(&idle(), DT);
        fast = fast.max(-vel(&g, i).y);
    }
    assert!(fast > 5.0, "最快才 {fast:.1} 米/秒");
}
/// 扔：出手就飞，轻的飞得远；身子跟着一晃
#[test]
fn throws_far_enough() {
    let mut last = f32::MAX;
    for (name, least) in [("cobble", 9.0), ("empty_barrel", 4.0), ("crate", 3.0)] {
        let (mut g, i) = yard(name, 2.0);
        g.update(&click(), DT);
        tick(&mut g, &idle(), 1.0);
        g.me.pitch = 0.15;
        tick(&mut g, &idle(), 0.6);
        let from = g.sim.pos(i);
        g.update(&Input { rmb: true, rmb_down: true, ..idle() }, DT);
        let v = vel(&g, i).length();
        let mut land = None;
        for k in 0..240 {
            g.update(&idle(), DT);
            if low(&g, i) < 0.05 && land.is_none() {
                let p = g.sim.pos(i);
                land = Some((k as f32 * DT, vec2(p.x - from.x, p.z - from.z).length()));
            }
        }
        let (t, d) = land.unwrap();
        println!("扔 {name} {:.0} 公斤：出手 {v:.1} 米/秒，飞 {t:.2} 秒，落在 {d:.1} 米外", g.sim.body_mass(i));
        assert!(d > least && d < last + 0.5, "{name} {d:.1}");
        last = d;
    }
}
/// 数一数 secs 秒里砸下去几下
fn blows(g: &mut Game, secs: f32, press: impl Fn(usize) -> Input) -> usize {
    let mut n = 0;
    for k in 0..(secs / DT) as usize {
        let was = g.me.strike;
        g.update(&press(k), DT);
        n += (was && !g.me.strike) as usize;
    }
    n
}
/// 挥：按住就一下接一下；早按一点不白按；点一下就只抡一下
#[test]
fn swings_keep_coming() {
    let (mut g, _) = yard("lime_block", 2.0);
    g.me.tool = 1;
    tick(&mut g, &idle(), 0.6);
    let held = blows(&mut g, 4.0, |k| Input { lmb: true, lmb_down: k == 0, ..idle() });
    tick(&mut g, &idle(), 1.0);
    let once = blows(&mut g, 2.0, |k| Input { lmb: k < 5, lmb_down: k == 0, ..idle() });
    // 一秒点三下多一点，节奏和锤子对不齐
    let taps = blows(&mut g, 4.0, |k| Input { lmb: k % 23 < 5, lmb_down: k % 23 == 0, ..idle() });
    let asked = 240 / 23 + 1;
    println!("挥：按住四秒 {held} 下，点一下 {once} 下，四秒点 {asked} 下砸了 {taps} 下");
    assert!((8..=13).contains(&held) && once == 1 && taps + 1 >= asked, "{held} {once} {taps}");
    // 右键按住一直刨
    g.me.pitch = -0.9;
    g.me.yaw = std::f32::consts::PI;
    let dug = blows(&mut g, 3.0, |k| Input { rmb: true, rmb_down: k == 0, ..idle() });
    println!("按住右键三秒刨了 {dug} 下，背着 {:.1} 方土", g.me.soil);
    assert!(dug >= 5);
}
/// 拿起有柄的东西时左键还按着，不会顺势就挥出去
#[test]
fn taking_a_stick_is_not_a_swing() {
    let (mut g, _) = yard("stick", 1.8);
    let n = blows(&mut g, 1.5, |k| Input { lmb: true, lmb_down: k == 0, ..idle() });
    assert!(g.held_part().is_some(), "没拿起来");
    assert_eq!(n, 0);
}
