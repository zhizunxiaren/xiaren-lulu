//! 铁壶、喷汽小车、没嘴的铁罐：烧开了喷汽，喷汽推着车跑，没处走的就憋炸。
use engine::base::math::*;
use engine::world::sim::*;
use lulu::game::{Game, Input};

const ATM: f32 = 101325.0;

fn game() -> Game {
    let mut g = Game::lab(false);
    g.me.pos = vec3(20.0, g.sim.ground(20.0, 20.0) + 0.95, 20.0);
    g
}
fn put(s: &mut Sim, name: &str, x: f32, z: f32, yaw: f32) -> (usize, usize) {
    let e = s.spawn_asset(name, vec3(x, s.ground(x, z) + 0.01, z), yaw).unwrap();
    (e, s.parts.iter().position(|p| p.alive && p.ent == e && p.mix.is_some()).unwrap())
}
/// 把柴、炭点着
fn light(s: &mut Sim, e: usize) {
    for i in 0..s.parts.len() {
        if s.parts[i].alive && s.parts[i].ent == e && matches!(s.lib().get(s.parts[i].mat).name.as_str(), "wood" | "charcoal") {
            s.parts[i].t = 700.0;
        }
    }
}
fn watch(name: &str, secs: usize) {
    let mut g = game();
    let (X, Z): (f32, f32) = std::env::var("AT").ok().map(|s| { let v: Vec<f32> = s.split(',').map(|x| x.parse().unwrap()).collect(); (v[0], v[1]) }).unwrap_or((14.0, 22.0));
    g.me.pos = vec3(X, g.sim.ground(X, Z + 6.0) + 0.95, Z + 6.0);
    let stove = (name != "steam_cart").then(|| g.sim.spawn_asset("stove", vec3(X, g.sim.ground(X, Z), Z), 0.0).unwrap());
    let (e, i) = if let Some(s) = stove {
        let e = g.sim.spawn_asset(name, vec3(X, g.sim.ground(X, Z) + 0.50, Z), 0.0).unwrap();
        let _ = e;
        (s, g.sim.parts.iter().position(|p| p.alive && p.ent == e && p.mix.is_some()).unwrap())
    } else { put(&mut g.sim, name, X, Z, std::env::var("YAW").map_or(0.0, |s| s.parse().unwrap())) };
    
    g.sim.run(1.0);
    
    light(&mut g.sim, e);
    for k in 0..secs {
        for _ in 0..60 { g.update(&Input::default(), 1.0 / 60.0); }
        if !g.sim.parts[i].alive || g.sim.parts[i].mix.is_none() { println!("{k} 秒 没了 {:?}", g.sim.happened); break; }
        if k % 3 == 0 {
            let x = g.sim.parts[i].mix.as_ref().unwrap();
            println!("{k} 秒 水温 {:.0} 压 {:?} 推 {:.1} 水 {:.2} 在 {:.1?} 全重 {:.1} 着 {}", g.sim.parts[i].t, g.sim.pressure(i).map(|p| (p.0 / ATM, p.1 / ATM)), g.sim.jets().iter().map(|j| j.force).sum::<f32>(), x.mass(), g.sim.pos(i), g.sim.body_mass(i), (0..g.sim.parts.len()).filter(|j| g.sim.parts[*j].alive && g.sim.parts[*j].burning).count());
        }
    }
}
#[test]
fn zz_isle() {
    let g = Game::new(false);
    let mut v = vec![];
    for x in (-40..=70).step_by(3) { for z in (-60..=45).step_by(3) {
        let (x, z) = (x as f32, z as f32);
        let mut lo = 1e9f32; let mut hi = -1e9f32;
        for a in 0..9 { for b in 0..9 { let y = g.sim.ground(x - 4.0 + a as f32, z - 4.0 + b as f32); lo = lo.min(y); hi = hi.max(y); } }
        let near = g.sim.parts.iter().enumerate().filter(|(_, p)| p.alive).map(|(i, _)| { let p = g.sim.pos(i); vec2(p.x - x, p.z - z).length() }).fold(99.0, f32::min);
        if near > 5.0 && hi - lo < 1.0 && lo > 0.8 { v.push((hi - lo, x, z, near)); }
    } }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (d, x, z, n) in v.iter().take(60) { println!("起伏 {d:.2} 东 {x} 北 {} 最近 {n:.1}", -z); }
}
#[test]
fn zz_flat() {
    let g = game();
    let mut v = vec![];
    for x in (-32..=32).step_by(2) { for z in (-32..=32).step_by(2) {
        let (x, z) = (x as f32, z as f32);
        let mut lo = 1e9f32; let mut hi = -1e9f32;
        for a in 0..9 { for b in 0..9 { let y = g.sim.ground(x - 4.0 + a as f32, z - 4.0 + b as f32); lo = lo.min(y); hi = hi.max(y); } }
        let near = g.sim.parts.iter().enumerate().filter(|(_, p)| p.alive).map(|(i, _)| { let p = g.sim.pos(i); vec2(p.x - x, p.z - z).length() }).fold(99.0, f32::min);
        if near > 3.0 && hi - lo < 1.2 { v.push((hi - lo, x, z, near)); }
    } }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (d, x, z, n) in v.iter().take(60) { println!("起伏 {d:.2} 东 {x} 北 {} 最近 {n:.1}", -z); }
}
#[test]
fn zz_watch() {
    let n = std::env::var("WHAT").unwrap_or("steam_kettle".into());
    watch(&n, 120);
}
#[test]
fn zz_roll() {
    let mut g = game();
    let (e, i) = put(&mut g.sim, "steam_cart", 16.0, 0.0, 0.0);
    g.sim.run(1.0);
    let ids: Vec<usize> = (0..g.sim.parts.len()).filter(|k| g.sim.parts[*k].alive && g.sim.parts[*k].ent == e).collect();
    let mut bodies = vec![];
    for k in &ids { let b = g.sim.parts[*k].body; if !bodies.contains(&b) { bodies.push(b); } }
    for b in &bodies { let r = &g.sim.phys.bodies[*b]; println!("{:?} 重 {:.1} 在 {:.2?} 件 {}", b, r.mass(), r.translation(), ids.iter().filter(|k| g.sim.parts[**k].body == *b).count()); }
    let h = g.sim.parts[i].body;
    for t in 0..180 {
        g.sim.phys.bodies[h].apply_impulse(vec3(110.0 / 60.0, 0.0, 0.0), true);
        g.sim.run(1.0 / 60.0);
        if t % 30 == 0 { println!("{t} {:.3?} 轮 {:.2?}", g.sim.phys.bodies[h].linvel(), bodies.iter().map(|b| g.sim.phys.bodies[*b].angvel().z).collect::<Vec<_>>()); }
    }
}

/// 站在旁边三米半的地方看它烧，什么时候喷、什么时候炸、草着没着
#[test]
fn zz_place() {
    for (name, lab, x, z) in [("steam_kettle", true, 19.0, -3.4), ("sealed_can", true, 24.0, -3.4), ("steam_kettle", false, 22.4, 14.0), ("sealed_can", false, 28.0, 16.6), ("steam_cart", true, 16.2, 0.6), ("steam_cart", false, 22.0, 5.6)] {
        for far in [2.5f32, 5.0] {
            let mut g = if lab { Game::lab(false) } else { Game::new(false) };
            g.me.pos = vec3(x, g.sim.ground(x, z + far) + 0.95, z + far);
            for _ in 0..60 { g.update(&Input::default(), 1.0 / 60.0); }
            let i = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].mix.is_some() && vec2(g.sim.pos(*i).x - x, g.sim.pos(*i).z - z).length() < 0.6).unwrap();
            let ents: Vec<usize> = (0..g.sim.parts.len()).filter(|k| g.sim.parts[*k].alive && vec2(g.sim.pos(*k).x - x, g.sim.pos(*k).z - z).length() < 0.6).collect();
            for k in ents { if matches!(g.sim.lib().get(g.sim.parts[k].mat).name.as_str(), "wood" | "charcoal") { g.sim.parts[k].t = 700.0; } }
            let (n0, from) = (g.sim.parts.iter().filter(|p| p.alive).count(), g.sim.pos(i));
            println!("== {name} 实验场 {lab} 离 {far} 血 {:.2}", g.me.life.hurt);
            let mut seen = vec![];
            for k in 0..6000 {
                g.update(&Input::default(), 1.0 / 60.0);
                for e in ["jet", "jet_run", "burst", "boom"] { if g.sim.happened.contains(e) && !seen.contains(&e) { seen.push(e); println!("{:.1} 秒 {e} 伤 {:.2}", k as f32 / 60.0, g.me.life.hurt); } }
            }
            let c: usize = g.sim.field.around(vec2(g.me.pos.x, g.me.pos.z), 14.0).into_iter().filter(|c| g.sim.field.soot[*c] > 0.4).count();
            println!("末了 伤 {:.2} 件数 {n0}->{} 烧黑 {c} 格 走了 {:.1} 水 {:.1} 说 {:?}", g.me.life.hurt, g.sim.parts.iter().filter(|p| p.alive).count(), if g.sim.parts[i].alive { g.sim.pos(i).distance(from) } else { -1.0 }, g.sim.parts[i].mix.as_ref().map_or(0.0, |m| m.mass()), g.me.pos);
        }
    }
}
