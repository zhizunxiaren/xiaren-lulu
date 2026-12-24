//! 撞击比软硬：软的撞硬的，吃亏的是软的；人推着、举着的东西使不出比人还大的力气。
use engine::base::math::*;
use engine::world::sim::*;
use lulu::game::*;

fn named(s: &Sim, n: &str) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == n).collect()
}
/// 抱着木箱朝大圆石跑过去撞几回
#[test]
fn a_carried_crate_does_not_break_a_boulder() {
    for (fwd, tries) in [("跑着撞", 5), ("顶着推", 1)] {
        let mut g = Game::lab(false);
        g.update(&Input::default(), DT);
        let rock = named(&g.sim, "boulder")[0];
        let (kg, hp) = (g.sim.parts[rock].mass, g.sim.parts[rock].hp);
        let p = g.sim.pos(rock);
        let from = p + vec3(0.0, 0.0, 6.0);
        g.me.pos = vec3(from.x, g.sim.ground(from.x, from.z) + 0.95, from.z);
        g.me.vel = Vec3::ZERO;
        g.cam.third = false;
        let at = g.me.pos + vec3(0.0, -0.5, -1.7);
        let e = g.sim.spawn_asset("crate", at, 0.0).unwrap();
        for _ in 0..70 { g.update(&Input::default(), DT); }
        let boards: Vec<usize> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].ent == e).collect();
        let look = |g: &mut Game, i: usize| {
            let to = g.sim.pos(i) - g.me.eye();
            (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
        };
        look(&mut g, boards[0]);
        g.update(&Input::default(), DT);
        g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, DT);
        eprintln!("{fwd} 抓着 {:?}", g.held_part());
        for _ in 0..tries {
            for k in 0..240 {
                look(&mut g, rock);
                g.me.pitch = 0.0;
                g.update(&Input { fwd: if tries == 1 || k < 90 { 1.0 } else if k < 150 { -1.0 } else { 0.0 }, run: true, ..Default::default() }, DT);
                if !g.sim.parts[rock].alive { break }
            }
            let left = boards.iter().filter(|i| g.sim.parts[**i].alive).count();
            eprintln!("  石头 {kg:.0} 公斤 耐久 {hp:.0} -> {:.0} 活 {}，挪了 {:.2}；箱板 {left}/{}，手里 {:?}", g.sim.parts[rock].hp, g.sim.parts[rock].alive, g.sim.pos(rock).distance(p), boards.len(), g.held_part().is_some());
        }
        assert!(g.sim.parts[rock].alive);
    }
}
