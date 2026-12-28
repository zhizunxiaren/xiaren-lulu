//! 磁极下的液面、回流和反作用力。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use engine::world::field::{pole_mean, AREA, B, CELL, N, NB};
use rapier3d::prelude::RigidBodyType;
use std::sync::OnceLock;

#[test]
fn whole_cell_matches_quadrature() {
    let step = CELL as f64 / 800.0;
    for (p, z) in [(Vec2::ZERO, 0.0008), (vec2(0.249, -0.24), 0.0004), (vec2(-0.32, 0.09), 0.002), (vec2(1.3, 0.7), 0.01)] {
        let coord = |x: f32, i| x as f64 + (i as f64 - 399.5) * step;
        let mut sum = 0.0;
        for i in 0..800 {
            let a = coord(p.x, i).powi(2) + z as f64;
            for j in 0..800 {
                sum += 1.0 / (a + coord(p.y, j).powi(2)).powi(2);
            }
        }
        let (mean, exact) = (sum / 800.0f64.powi(2), pole_mean(p, z));
        eprintln!("偏移 {p:?}，积分 {mean:.6}，闭式 {exact:.6}，相对误差 {:.2e}", (exact as f64 / mean - 1.0).abs());
        assert!((exact as f64 / mean - 1.0).abs() < 5e-5);
    }
}

const EXTRA: &str = r#"
material ink "水基磁墨" { density = 1100; phase = liquid; water = 0.8; rock = 0.2; magnetic = 0.3; curie = 80; thick = 0; }
material weak "弱磁悬液" { density = 1400; phase = liquid; fat = 0.4; rock = 0.6; magnetic = 0.15; thick = 0; }
asset winding "绕组" () { anchor() coil(turns = 50) copper() translate([-0.42, -0.045, -0.045]) cube([0.84, 0.09, 0.09]); }
"#;
const DEEP: f32 = 0.035;
const FLOOR: f32 = 1.0;
const POLE: Vec3 = vec3(CELL, FLOOR + DEEP + 0.02, 0.0);

fn slot(s: &Sim, name: &str) -> usize {
    s.field.slot(s.lib().find(name).unwrap()).unwrap()
}
fn target(s: &Sim) -> usize {
    s.field.cell(POLE.x, POLE.z).unwrap()
}
fn pool(name: &str) -> Sim {
    static PG: OnceLock<Arc<Program>> = OnceLock::new();
    let pg = PG.get_or_init(|| compile(include_str!("exam/things.lulu").to_owned() + EXTRA));
    let mut s = world(pg);
    s.phys.gravity = Vec3::ZERO;
    let k = slot(&s, name);
    // 平底四周留岸，避免薄膜蒸发也算进重量差
    s.field.awake.fill(0);
    for z in -3..=3 {
        for x in -3..=3 {
            let i = s.field.cell(x as f32 * CELL, z as f32 * CELL).unwrap();
            s.field.h[i] = FLOOR;
            if x == -3 || x == 3 || z == -3 || z == 3 {
                s.field.h[i] += 0.4;
            } else {
                s.field.liq[k][i] = DEEP;
            }
        }
    }
    s
}
fn neo(s: &mut Sim, pole: Vec3, fixed: bool) -> usize {
    block(s, pole, fixed, vec3(0.025, 0.01, 0.025))
}
fn block(s: &mut Sim, pole: Vec3, fixed: bool, h: Vec3) -> usize {
    let m = s.lib().find("nd_magnet").unwrap();
    let kg = s.lib().get(m).density * h.x * h.y * h.z * 8.0;
    let j = s.spawn_piece(m, Shape::Box, h, Pose::from_translation(pole + Vec3::Y * h.y), kg, Vec3::ZERO, 18.0);
    if fixed {
        s.phys.bodies[s.parts[j].body].set_body_type(RigidBodyType::Fixed, true);
    }
    j
}

fn mass(s: &Sim, k: usize) -> f64 {
    let rho = s.lib().get(s.field.kinds[k]).density;
    s.field.liq[k].iter().map(|d| *d as f64).sum::<f64>() * (AREA * rho) as f64
}
fn same(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    let diff = a.iter().zip(b).position(|(x, y)| x.to_bits() != y.to_bits());
    assert!(diff.is_none(), "第 {} 格不同", diff.unwrap());
}

#[test]
fn open_spill() {
    let mut s = pool("ferrofluid");
    let (k, i) = (slot(&s, "ferrofluid"), target(&s));
    s.field.h.fill(FLOOR);
    s.field.liq[k].fill(0.0);
    let m = s.field.kinds[k];
    put(&mut s, m, 0.2, 18.0);
    let (start, kg) = (s.field.liq[k][i], mass(&s, k));
    neo(&mut s, POLE.with_y(FLOOR + start + 0.02), true);
    s.run(3.0);
    let rest = s.field.liq[k].to_vec();
    s.run(1.0);
    let err = mass(&s, k) - kg;
    eprintln!("平地 {start:.6} → {:.6} 米，{kg:.6} 公斤，差 {err:.3e}", rest[i]);
    assert!(rest[i] > start + 0.002 && err.abs() < kg * 2e-7);
    same(&rest, &s.field.liq[k]);
}

#[test]
fn wide_pole_settles() {
    for half in [0.04, 0.05, 0.06] {
        let mut s = pool("ink");
        let (k, i) = (slot(&s, "ink"), target(&s));
        block(&mut s, POLE, true, vec3(half, 0.015, half));
        s.run(4.0);
        let before = s.field.liq[k].to_vec();
        let mut drift = 0.0f32;
        for _ in 0..60 {
            s.step();
            drift = drift.max((s.field.depth(i) - before[i]).abs());
        }
        eprintln!("极宽 {:.2} 米，液深 {:.6} 米，最后一秒最大变化 {drift:.7} 米", 2.0 * half, before[i]);
        assert!(before[i] > DEEP + 0.02 && drift == 0.0);
        same(&before, &s.field.liq[k]);
    }
}
#[test]
fn three_liquids_rise_and_rest() {
    for name in ["ferrofluid", "ink", "weak"] {
        let mut s = pool(name);
        let (k, i) = (slot(&s, name), target(&s));
        let before = mass(&s, k);
        neo(&mut s, POLE, true);
        s.run(3.0);
        let level = s.field.liq[k].to_vec();
        s.run(1.0);
        let err = mass(&s, k) - before;
        let awake = s.field.awake[i / N / B * NB + i % N / B];
        eprintln!("{name}：{DEEP} → {:.8} 米，{before:.4} 公斤，差 {err:.2e}，还醒 {awake} 轮", level[i]);
        assert!(level[i] > DEEP + 0.002 && err.abs() < before * 2e-7 && awake <= 1);
        same(&level, &s.field.liq[k]);
    }
}

#[test]
fn ordinary_or_distant_flow_is_identical() {
    for (name, gap) in [("water", 0.02), ("oil", 0.02), ("alcohol95", 0.02), ("ferrofluid", 3.0), ("ferrofluid", 0.1)] {
        let run = |on| {
            let mut s = pool(name);
            let (i, k) = (target(&s), slot(&s, name));
            s.field.liq[k][i - 1] += 0.08;
            s.field.wake(i - 1);
            if on {
                neo(&mut s, POLE.with_y(FLOOR + DEEP + gap), true);
            }
            s.run(1.5);
            eprintln!("{name} 相隔 {gap} 米，有磁铁 {on}，邻格深 {:.8}", s.field.liq[k][i]);
            assert!(s.field.liq[k][i] > DEEP);
            s.field.liq[k].to_vec()
        };
        same(&run(true), &run(false));
    }
}

#[test]
fn removal_and_curie() {
    for how in 0..3 {
        let name = if how == 2 { "ink" } else { "ferrofluid" };
        let mut s = pool(name);
        let i = target(&s);
        let j = neo(&mut s, POLE, true);
        s.run(4.0);
        let high = s.field.depth(i);
        match how {
            0 => s.remove(j),
            1 => s.parts[j].t = 320.0,
            _ => s.field.t.fill(85.0),
        }
        s.run(2.0);
        let after = s.field.depth(i);
        eprintln!("{}，最深 {high:.6}，回落到 {after:.6} 米", ["移走", "退磁", "热液"][how]);
        assert!(high > DEEP + 0.003 && after < high - 0.002);
        if how == 1 {
            assert_eq!(s.parts[j].faded, 1.0);
        }
    }
}

#[test]
fn current_on_and_off() {
    let mut s = pool("ink");
    let i = target(&s);
    let at = POLE - vec3(0.42, 0.12, 0.36);
    let battery = s.spawn_asset("battery_box", at, 0.0).unwrap();
    let j = s.parts.iter().position(|p| p.ent == battery && p.battery).unwrap();
    let body = s.parts[j].body;
    s.phys.bodies[body].set_body_type(RigidBodyType::Fixed, true);
    s.spawn_asset("winding", at + vec3(0.0, 0.12, 0.36), 0.0).unwrap();
    s.run(1.5);
    let on = s.field.depth(i);
    assert_eq!(s.poles().len(), 2);
    s.phys.bodies[body].set_translation(at + Vec3::Y, true);
    s.run(2.0);
    let off = s.field.depth(i);
    eprintln!("线圈：通电 {on:.6}，断电 {off:.6} 米");
    assert!(s.poles().is_empty() && on > DEEP + 0.003 && (off - DEEP).abs() < 0.003);
}

#[test]
fn separates_and_repeats() {
    let run = || {
        let mut s = pool("ferrofluid");
        let (k, w, i) = (slot(&s, "ferrofluid"), slot(&s, "water"), target(&s));
        for j in s.field.around(Vec2::ZERO, 1.5) {
            if s.field.liq[k][j] > 0.0 {
                s.field.liq[k][j] *= 0.5;
                s.field.liq[w][j] = DEEP * 0.5;
            }
        }
        let before = [k, w].map(|k| mass(&s, k));
        neo(&mut s, POLE, true);
        let mut record = vec![];
        for _ in 0..240 {
            s.step();
            record.extend([s.field.liq[k][i], s.field.liq[w][i]]);
        }
        let share = s.field.liq[k][i] / s.field.depth(i);
        eprintln!("磁流体占比 50% → {:.2}%，水深 {:.6} 米", share * 100.0, s.field.liq[w][i]);
        assert!(share > 0.55 && s.field.liq[w][i] < DEEP * 0.5);
        for (k, old) in [k, w].into_iter().zip(before) {
            let err = mass(&s, k) - old;
            eprintln!("第 {k} 层质量差 {err:.3e} 公斤");
            assert!(err.abs() < old * 3e-7 && s.field.liq[k].iter().all(|v| *v >= 0.0));
            record.extend_from_slice(&s.field.liq[k]);
        }
        record
    };
    same(&run(), &run());
}

#[test]
fn slope_and_ice_win() {
    let mut s = pool("weak");
    let i = target(&s);
    for j in s.field.around(Vec2::ZERO, 1.5) {
        let x = s.field.pos(j).x;
        s.field.h[j] += 0.04 * (x - CELL);
        s.field.wake(j);
    }
    neo(&mut s, POLE, true);
    s.run(1.0);
    let (low, high) = (s.field.depth(i - 2), s.field.depth(i));
    eprintln!("坡下一格深 {low:.6}，坡上磁铁下 {high:.6} 米");
    assert!(low > DEEP && high < DEEP);

    let mut s = pool("ink");
    let (k, i) = (slot(&s, "ink"), target(&s));
    s.field.liq[k][i] = 0.06;
    s.field.ice[i] = 0.05;
    s.field.t[i] = 0.0;
    s.field.air[i] = 0.0;
    assert!(s.field.holds(i));
    let before = s.field.liq[k].to_vec();
    neo(&mut s, POLE + Vec3::Y * 0.025, true);
    s.run(1.0);
    eprintln!("冰厚 {:.6} 米，液深 {:.6} 米", s.field.ice[i], s.field.depth(i));
    assert!(s.field.holds(i));
    same(&before, &s.field.liq[k]);
}

/// 只留一格，液面不升降。从远处把两极受的压力积回来。
#[test]
fn free_magnet_does_no_extra_work() {
    let mut s = pool("ferrofluid");
    let (k, i) = (slot(&s, "ferrofluid"), target(&s));
    s.field.liq[k].fill(0.0);
    s.field.h.fill(FLOOR + 0.3);
    s.field.h[i] = FLOOR;
    s.field.liq[k][i] = DEEP;
    let j = neo(&mut s, POLE, false);
    let body = s.parts[j].body;
    s.phys.bodies[body].set_linear_damping(0.0);
    s.phys.bodies[body].sleep();
    let a2 = 0.05f32.powi(2) / std::f32::consts::TAU;
    let m = s.lib().get(s.field.kinds[k]);
    let strength = m.magnetic * m.lure(18.0);
    let m = s.lib().get(s.parts[j].mat);
    let scale = AREA * strength * (m.magnet * m.lure(18.0) * a2).powi(2) / (8e-7 * std::f32::consts::PI);
    let energy = |s: &Sim| {
        let mut u = 0.0;
        for (p, _) in s.poles() {
            let step = 0.0001;
            let mut d = (p.y - FLOOR - DEEP).abs() + 0.5 * step;
            while d < 3.0 {
                let z = d * d + a2;
                let r = (d * d + z).sqrt();
                let net = 1.0 - (r * r + a2) / ((r + 0.02).powi(2) + a2);
                u -= (step * scale * net * net * pole_mean(Vec2::ZERO, z)) as f64;
                d += step;
            }
        }
        u + s.phys.bodies[body].kinetic_energy() as f64
    };
    let (start, y) = (energy(&s), s.pos(j).y);
    let (mut peak, mut prev, mut jump) = (f64::NEG_INFINITY, start, 0.0f64);
    let mut travel = 0.0f32;
    for tick in 0..60 {
        s.step();
        if tick == 0 {
            let b = &s.phys.bodies[body];
            eprintln!("第一步吸力 {:.5} 牛顿，速度 {:.6} 米/秒", -b.user_force().y, b.linvel().y);
            assert!(!b.is_sleeping() && b.user_force().y < 0.0 && b.linvel().y < 0.0);
        }
        let now = energy(&s);
        assert!(now.is_finite() && s.field.depth(i) == DEEP);
        jump = jump.max(now - prev);
        prev = now;
        peak = peak.max(now);
        travel = travel.max(y - s.pos(j).y);
    }
    eprintln!("移近 {travel:.6} 米，初始 {start:.8} 焦，最高 {peak:.8} 焦，单步最大增加 {jump:.8} 焦");
    assert!(travel > 0.005 && peak <= start + 1e-5 && jump < 1e-5);
}

#[test]
fn a_thin_film_cannot_pull() {
    let mut s = pool("ferrofluid");
    let k = slot(&s, "ferrofluid");
    let i = target(&s);
    s.field.liq[k].fill(0.0);
    s.field.liq[k][i] = 0.0019;
    let j = neo(&mut s, POLE - Vec3::Y * DEEP, false);
    s.step();
    let force = s.phys.bodies[s.parts[j].body].user_force();
    eprintln!("薄膜的吸力 {force:?} 牛顿");
    assert_eq!(force, Vec3::ZERO);
}
