//! 实验场南边的四个物理实验，照着提示用玩家自己的按键做一遍：走过去、对准、拿起、放下、扔、喷火、喷水、喷寒气。
use engine::base::math::*;
use engine::world::sim::DT;
use lulu::game::{Game, Input};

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
fn lab() -> Game {
    let mut g = Game::lab(false);
    g.cam.third = false;
    g.sim.sky.hold = true;
    tick(&mut g, &idle(), 1.0);
    g
}
/// 第 n 件叫这个名字的东西的第一个部件
fn part(g: &Game, name: &str, n: usize) -> usize {
    let e = (0..g.sim.ents.len()).filter(|e| g.sim.ents[*e].name == name).nth(n).unwrap();
    (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap()
}
/// 站到东 x 北 y
fn stand(g: &mut Game, x: f32, y: f32) {
    g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
    g.me.vel = Vec3::ZERO;
    tick(g, &idle(), 0.3);
}
fn tool(g: &mut Game, n: usize) {
    g.update(&Input { tool: Some(n), ..idle() }, DT);
    tick(g, &idle(), 0.3);
}
fn take(g: &mut Game, i: usize) {
    let p = g.sim.pos(i);
    look(g, p);
    g.update(&click(), DT);
    assert!(g.held_part().is_some_and(|h| g.sim.parts[h].body == g.sim.parts[i].body), "没拿起来，拿着 {:?}", g.held_part());
    tick(g, &idle(), 0.8);
}
fn throw(g: &mut Game) {
    g.update(&Input { rmb: true, rmb_down: true, ..idle() }, DT);
    tick(g, &idle(), 0.05);
}
/// 拿着的东西顺着准星慢慢移到 at
fn bring(g: &mut Game, at: Vec3, s: f32) {
    for _ in 0..(s / DT) as usize {
        reach(g, at);
    }
}
/// 对准 at，滚轮推到够得着它的远近
fn reach(g: &mut Game, at: Vec3) {
    look(g, at);
    let eye = g.me.eye();
    let far = g.held_part().map_or(0.0, |h| eye.distance(at) - eye.distance(g.sim.pos(h)));
    let wheel = if far.abs() > 0.15 { far.signum() } else { 0.0 };
    g.update(&Input { wheel, ..idle() }, DT);
}
fn did(g: &Game, name: &str) -> bool {
    g.sim.happened.contains(name)
}
#[test]
fn magnets_know_iron_and_heads() {
    let mut g = lab();
    assert!(!did(&g, "attract") && !did(&g, "repel"), "还没动手就完成了");
    let (m, nail) = (part(&g, "bar_magnet", 0), part(&g, "iron_nail", 1));
    let p = g.sim.pos(m);
    stand(&mut g, p.x, -p.z + 1.3);
    take(&mut g, m);
    let was = g.sim.pos(nail);
    stand(&mut g, was.x, -was.z + 0.95);
    // 用一头去够，不用腰
    bring(&mut g, was + vec3(0.12, 0.35, 0.0), 1.5);
    for k in 0..150 {
        reach(&mut g, was + vec3(0.12, 0.35 - k as f32 * 0.002, 0.0));
        if did(&g, "attract") {
            break;
        }
    }
    tick(&mut g, &idle(), 0.5);
    eprintln!("磁铁在 {:.2?} 朝 {:.2?}，铁钉在 {:.2?}（原来 {was:.2?}），磁铁离铁钉 {:.3} 米，吸住 {}", g.sim.pos(m), g.sim.pose(m).rotation * Vec3::X, g.sim.pos(nail), g.sim.pos(nail).distance(g.sim.pos(m)), did(&g, "attract"));
    assert!(did(&g, "attract"));
    // 举起来，钉子跟着走
    for k in 0..90 {
        reach(&mut g, was + vec3(0.12, 0.1 + k as f32 * 0.006, 0.0));
    }
    let up: Vec<f32> = (0..4).map(|k| g.sim.pos(part(&g, "iron_nail", k)).y - was.y).collect();
    eprintln!("举起来以后，四根铁钉升了 {up:.2?} 米");
    assert!(up.iter().any(|u| *u > 0.2));
}
/// 拿开压着的石块，同极相对的上面那块自己浮起来，停在半空
#[test]
fn like_poles_float() {
    let mut g = lab();
    let (top, stone) = (part(&g, "magnet_float", 0), part(&g, "stone_weight", 0));
    tick(&mut g, &idle(), 2.0);
    let was = g.sim.pos(top);
    assert!(!did(&g, "repel"), "还没动手就推开了");
    let p = g.sim.pos(stone);
    stand(&mut g, p.x, -p.z + 1.3);
    take(&mut g, stone);
    stand(&mut g, p.x + 3.0, -p.z + 1.3);
    tick(&mut g, &idle(), 3.0);
    let (up, v) = (g.sim.pos(top).y - was.y, g.sim.phys.bodies[g.sim.parts[top].body].linvel().length());
    eprintln!("拿开 {:.1} 公斤的石块，磁铁离底下那块从 {:.3} 升了 {up:.3} 米，速度 {v:.3}，相斥 {}", g.sim.body_mass(stone), was.y - g.sim.ground(was.x, was.z) - 0.075, did(&g, "repel"));
    assert!(did(&g, "repel") && up > 0.05 && v < 0.05);
}
#[test]
fn coil_lifts_then_drops() {
    let mut g = lab();
    let cube = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "iron_cube").min_by(|a, b| {
        let d = |i: usize| g.sim.pos(i).distance(vec3(12.0, g.sim.pos(i).y, 9.97));
        d(**&a).total_cmp(&d(**&b))
    }).unwrap();
    let bar = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "iron_bar").min_by(|a, b| {
        let d = |i: usize| g.sim.pos(i).distance(vec3(14.9, g.sim.pos(i).y, 11.6));
        d(**&a).total_cmp(&d(**&b))
    }).unwrap();
    let low = g.sim.pos(cube);
    assert!(!did(&g, "lift") && low.y - g.sim.ground(low.x, low.z) > 0.25);
    stand(&mut g, 14.9, -10.4);
    take(&mut g, bar);
    // 站在缺口东边，脸朝电池，铁条顺着视线伸过去
    stand(&mut g, 14.3, -11.0);
    let gap = vec3(13.15, g.sim.ground(13.15, 11.0) + 0.3, 11.0);
    bring(&mut g, gap, 2.0);
    g.update(&click(), DT);
    tick(&mut g, &idle(), 3.0);
    let up = g.sim.pos(cube);
    eprintln!("铁条在 {:.2?} 朝 {:.2?}，最强的极 {:.0}，铁块升 {:.3} 米，吸住 {}", g.sim.pos(bar), g.sim.pose(bar).rotation * Vec3::X, g.sim.poles().iter().fold(0.0f32, |a, p| a.max(p.1.abs())), up.y - low.y, did(&g, "lift"));
    assert!(did(&g, "lift") && up.y > low.y + 0.05);
    tick(&mut g, &idle(), 20.0);
    let hot = g.sim.parts.iter().filter(|p| p.turns > 0.0).map(|p| p.t).fold(0.0, f32::max);
    eprintln!("通电二十来秒，线圈 {hot:.0} 度，铁条 {:.0} 度", g.sim.parts[bar].t);
    assert!(g.sim.pos(cube).y > low.y + 0.05);
    take(&mut g, bar);
    tick(&mut g, &idle(), 1.0);
    eprintln!("拿开铁条，铁块离原来 {:.3} 米", g.sim.pos(cube).y - low.y);
    assert!(did(&g, "dropped") && (g.sim.pos(cube).y - low.y).abs() < 0.02);
}
#[test]
fn frozen_ball_does_not_bounce() {
    let mut g = lab();
    let ball = part(&g, "gum_ball", 0);
    let slab = g.sim.pos(part(&g, "stone_slab", 0));
    let mut up = vec![];
    for cold in [false, true] {
        let p = g.sim.pos(ball);
        // 站在球的西边或南边，别挡着
        stand(&mut g, p.x - 1.6, -p.z);
        if cold {
            tool(&mut g, 4);
            for _ in 0..600 {
                let p = g.sim.pos(ball);
                look(&mut g, p);
                g.update(&Input { lmb: true, ..idle() }, DT);
                if g.sim.parts[ball].t < -80.0 {
                    break;
                }
            }
            eprintln!("喷到 {:.0} 度", g.sim.parts[ball].t);
            tool(&mut g, 0);
        }
        let p = g.sim.pos(ball);
        stand(&mut g, p.x - 1.4, -p.z);
        take(&mut g, ball);
        stand(&mut g, slab.x - 1.9, -slab.z);
        look(&mut g, slab);
        tick(&mut g, &idle(), 0.8);
        look(&mut g, slab);
        throw(&mut g);
        let (mut low, mut top) = (f32::MAX, 0.0f32);
        for _ in 0..240 {
            g.update(&idle(), DT);
            let y = g.sim.pos(ball).y - slab.y;
            if y < low { (low, top) = (y, 0.0) } else { top = top.max(y - low) }
            if top > 0.02 && y < low + top * 0.7 { break }
        }
        assert!(g.sim.parts[ball].alive, "球碎了");
        up.push(top);
        tick(&mut g, &idle(), 3.0);
    }
    eprintln!("弹起 {up:.3?} 米");
    assert!(did(&g, "bounce") && did(&g, "dead_bounce") && up[0] > 4.0 * up[1]);
}
#[test]
fn hot_pot_cracks_iron_does_not() {
    let mut g = lab();
    let pot = part(&g, "clay_pot", 0);
    let e = g.sim.parts[pot].ent;
    let all = |g: &Game| (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).collect::<Vec<_>>();
    let mid = g.sim.pos(pot);
    stand(&mut g, mid.x + 0.2, -mid.z + 2.0);
    let (n, kg) = (all(&g).len(), all(&g).iter().map(|i| g.sim.parts[*i].mass).sum::<f32>());
    let hottest = |g: &Game| all(g).iter().map(|i| g.sim.parts[*i].t).fold(0.0, f32::max);
    // 不烧，先泼：没事
    tool(&mut g, 3);
    look(&mut g, mid);
    tick(&mut g, &Input { lmb: true, ..idle() }, 1.0);
    assert!(all(&g).len() == n && !did(&g, "crack"));
    tool(&mut g, 2);
    look(&mut g, mid);
    let mut t = 0.0;
    while hottest(&g) < 600.0 && t < 30.0 {
        tick(&mut g, &Input { lmb: true, ..idle() }, 0.1);
        t += 0.1;
    }
    // 接着燎几下，让里头也热透
    for _ in 0..24 {
        let fire = hottest(&g) < 650.0;
        tick(&mut g, &Input { lmb: fire, ..idle() }, 0.2);
    }
    let (hot, early) = (hottest(&g), did(&g, "crack"));
    tool(&mut g, 3);
    look(&mut g, mid);
    tick(&mut g, &Input { lmb: true, ..idle() }, 1.0);
    let left = all(&g).iter().map(|i| g.sim.parts[*i].mass).sum::<f32>();
    eprintln!("陶罐烧了 {t:.1} 秒到 {hot:.0} 度（烧的时候裂 {early}），泼水后 {n} → {} 件，{kg:.2} → {left:.2} 公斤", all(&g).len());
    assert!(!early && did(&g, "crack") && all(&g).len() > n);
}
