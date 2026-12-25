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
/// 抱着的大木料放进火堆的石头中间，挤着了也不会断；摔的、撞的照旧算
#[test]
fn putting_down_a_beam() {
    for up in [-0.3f32, -0.2, -0.1, 0.1] {
        let pg = std::sync::Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0])));
        let mut s = Sim::vacant(pg, "island");
        let p = vec3(300.0, 0.0, 400.0);
        s.arrive(p);
        s.sky.hold = true;
        s.spawn_asset("log_fire", p.with_y(s.ground(p.x, p.z)), 0.0).unwrap();
        let far = p + Vec3::X * 6.0;
        let e = s.spawn_asset("timber", far.with_y(s.ground(far.x, far.z) + 0.02), 0.0).unwrap();
        s.run(1.5);
        let i = s.parts.iter().position(|q| q.alive && q.ent == e).unwrap();
        let b = s.parts[i].body;
        let y = s.ground(p.x, p.z) + 0.2 + up;
        s.hold(Some(b));
        s.phys.bodies[b].set_translation(p.with_y(y), true);
        s.hold(None);
        s.run(3.0);
        assert!(s.parts[i].alive && s.parts[i].hp > 3000.0, "离地 {up} 放下就断了：{:?}", s.parts[i].hp);
    }
}
