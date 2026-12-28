//! 举着大风筝借风飞：起飞、滑翔、转弯、失速、降落。
use engine::base::math::*;
use engine::world::sim::Sim;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn game(name: &str) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-fly-{}-{name}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    g
}
fn high(g: &Game) -> f32 {
    g.me.pos.y - 0.95 - g.sim.ground(g.me.pos.x, g.me.pos.z)
}
/// 在 (x, z) 举起一只 kind，面朝 yaw
fn lift(g: &mut Game, kind: &str, x: f32, z: f32, yaw: f32) -> usize {
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.me.yaw = yaw;
    g.sim.run(0.5);
    let e = g.sim.spawn_asset(kind, vec3(x, g.sim.ground(x, z) + 0.5, z) + Quat::from_rotation_y(yaw) * vec3(0.0, 0.0, -3.4), yaw).unwrap();
    g.sim.run(0.5);
    let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
    g.take_hold(p, g.sim.pos(p), 1.5);
    for k in 0..60 {
        g.update(&Input::default(), DT);
    }
    p
}
/// 连人带风筝搬到那么高，给个初速
fn toss(g: &mut Game, by: Vec3, v: Vec3) {
    g.me.pos += by;
    g.me.vel = v;
    g.me.grounded = false;
    let h = g.sim.parts[g.held_part().unwrap()].body;
    let b = &mut g.sim.phys.bodies[h];
    b.set_translation(b.translation() + by, true);
}
fn whole(s: &Sim) -> usize {
    s.sheets().iter().map(|s| s.gone.iter().filter(|g| **g).count()).sum()
}
#[test]
fn probe() {
    let mut g = game("probe");
    for q in ["great_kite", "small_kite"] {
        let e = g.sim.spawn_asset(q, vec3(-9.0, g.sim.ground(-9.0, 62.0) + 1.0, 62.0), 0.0).unwrap();
        let v: Vec<usize> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].ent == e).collect();
        println!("{q}: {} 件 {:.2} 公斤 布 {:.2} 平方米，刚体数 {}", v.len(), g.sim.body_mass(v[0]), g.sim.sail(v[0]).iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum::<f32>(), v.iter().map(|i| g.sim.parts[*i].body).collect::<std::collections::HashSet<_>>().len());
        for i in v { g.sim.remove(i); }
        g.sim.rebuild();
    }
    let n = whole(&g.sim);
    let p = lift(&mut g, "great_kite", -9.0, 62.0, 0.0);
    println!("拿着={:?} 破 {}", g.held_part() == Some(p), whole(&g.sim) - n);
    // 抬到四十米高空松手给初速，看滑翔
    toss(&mut g, vec3(0.0, 60.0, 0.0), vec3(0.0, 0.0, -9.0));
    for k in 0..1500 {
        let i = match k { 0..=599 => Input::default(), 600..=799 => Input { side: 1.0, ..Default::default() }, 800..=999 => Input { fwd: 1.0, ..Default::default() }, _ => Input { fwd: -1.0, ..Default::default() } };
        let y = g.me.pos.y;
        g.update(&i, DT);
        if k % 40 == 0 {
            println!("{k} 高 {:.1} 速 {:.1} 竖 {:.2} yaw {:.2} 破 {} 伤 {:.2} 握 {:?} {}", high(&g), g.me.vel.length(), (g.me.pos.y - y) / DT, g.me.yaw, whole(&g.sim) - n, g.me.state.hurt, g.holding().map(|p| p - g.me.pos), g.fly_note());
        }
    }
}

/// 迎着多大的风、怎么跑才离地
#[test]
fn takeoff() {
    for (wind, jump) in [(0.0, false), (0.0, true), (2.0, false), (4.0, false), (4.0, true), (8.0, false), (11.0, true), (14.0, false), (14.0, true)] {
        let mut g = game(&format!("t{wind}{jump}"));
        lift(&mut g, "great_kite", 540.0, 0.0, 1.5708);
        let (mut most, mut left) = (0.0f32, None);
        for k in 0..600 {
            g.sim.field.wind = vec2(wind, 0.0);
            g.update(&Input { fwd: 1.0, run: true, jump: jump && k > 200, ..Default::default() }, DT);
            if left.is_none() && high(&g) > 1.0 {
                left = Some(k);
            }
            most = most.max(high(&g));
            if k % 60 == 0 && wind > 7.0 { println!("  {k} 高 {:.1} 速 {:.1} {}", high(&g), g.me.vel.length(), g.fly_note()); }
        }
        println!("风 {wind} 按空格 {jump}：离地 {left:?} 最高 {most:.1} 走了 {:.0} 米 {}", 540.0 - g.me.pos.x, g.fly_note());
    }
}
#[test]
#[ignore]
fn survey() {
    let g = game("survey");
    let s = &g.sim;
    for (x0, z0, d) in [(47, -40, 6), (627, -280, 8), (32, -880, 10), (-9, 62, 8)] {
        println!("== {x0} {}", -z0);
        for z in -9..=9 {
            let l: String = (-10..=10).map(|x| format!("{:>5.1}", s.ground((x0 + x * d) as f32, (z0 + z * d) as f32))).collect();
            println!("北{:>5} {l}", -(z0 + z * d));
        }
    }
    if s.time < 1e9 { return; }
    // 陡崖：四十米内落差最大的地方，顶上要平
    let mut v = vec![];
    for x in (-1000..1000).step_by(12) {
        for z in (-1000..1000).step_by(12) {
            let (x, z) = (x as f32, z as f32);
            let y = s.ground(x, z);
            if y < 15.0 { continue; }
            for a in 0..16 {
                let d = vec2((a as f32 * 0.3927).cos(), (a as f32 * 0.3927).sin());
                let f = |k: f32| s.ground(x + d.x * k, z + d.y * k);
                let flat = (1..=6).map(|k| (f(-k as f32 * 4.0) - y).abs()).fold(0.0, f32::max);
                if flat < 2.5 {
                    v.push((y - f(45.0).max(0.0), y - f(150.0).max(0.0), x, -z, a, y, flat));
                }
            }
        }
    }
    v.sort_by(|a, b| (b.0 + b.1).total_cmp(&(a.0 + a.1)));
    let mut got: Vec<(f32, f32)> = vec![];
    for q in v {
        if got.iter().all(|g| (g.0 - q.2).hypot(g.1 - q.3) > 80.0) {
            println!("东{} 北{} 高{:.0} 朝{} 45米内落 {:.0} 150米内落 {:.0} 顶上起伏 {:.1}", q.2, q.3, q.5, q.4, q.0, q.1, q.6);
            got.push((q.2, q.3));
            if got.len() > 25 { break; }
        }
    }
}
