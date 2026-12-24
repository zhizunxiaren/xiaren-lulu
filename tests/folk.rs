//! 村民闲着时手上的活，和灯塔点亮以后岛上挂的灯。
use engine::base::math::*;
use lulu::game::{Game, Input};
use lulu::hero::Deed;

const HZ: f32 = 1.0 / 60.0;

fn island(name: &str, hour: f32) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-folk-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    run(&mut g, 6.0);
    g.sim.hour = hour;
    g
}
fn run(g: &mut Game, s: f32) {
    (0..(s / HZ).round() as usize).for_each(|_| g.update(&Input::default(), HZ));
}
fn put(g: &mut Game, x: f32, y: f32) {
    for _ in 0..2 {
        g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
        g.sim.arrive(g.me.pos);
    }
    g.me.vel = Vec3::ZERO;
}
fn who(g: &Game, n: &str) -> usize {
    g.people.npcs.iter().position(|p| p.name == n).unwrap()
}
/// 白天在自己的地方干活，傍晚围着火坐下，脸都朝着手上的事
#[test]
fn works_by_day_and_sits_by_night() {
    let mut g = island("day", 9.0);
    put(&mut g, 12.0, -4.0);
    let (smith, song, sea, girl) = (who(&g, "tiesheng"), who(&g, "song"), who(&g, "ahai"), who(&g, "xiaoman"));
    let mut seen = [0; 4];
    for _ in 0..240 {
        run(&mut g, 0.5);
        let m = g.manner(smith);
        if let Some((k, at)) = m.swing {
            let p = g.people.npcs[smith].pos;
            assert!((0.0..=1.0).contains(&k) && (0.7..1.7).contains(&vec2(at.x - p.x, at.z - p.z).length()));
            let yaw = m.face.expect("打铁不看铁砧");
            assert!(vec2(-yaw.sin(), -yaw.cos()).dot(vec2(at.x - p.x, at.z - p.z).normalize()) > 0.99);
            seen[0] += 1;
        }
        for (n, k, d) in [(1, song, Deed::Lash), (2, sea, Deed::Lash), (3, girl, Deed::Pick)] {
            seen[n] += (g.manner(k).deed.map(|x| x.0) == Some(d)) as usize;
        }
        for (k, n) in g.people.npcs.iter().enumerate() {
            if vec2(n.vel.x, n.vel.z).length() > 0.5 || n.beast {
                assert_eq!(g.manner(k), Default::default(), "{} 一边走一边比划", n.name);
            }
        }
    }
    println!("两分钟里在干活的次数（每半秒看一次）：{seen:?}");
    assert!(seen.iter().all(|n| *n >= 10), "有人整天不干活：{seen:?}");
    g.sim.hour = 18.1;
    let mut sat = 0;
    for _ in 0..160 {
        run(&mut g, 0.5);
        sat += (0..g.people.npcs.len()).filter(|k| g.manner(*k).deed.map(|x| x.0) == Some(Deed::Rest)).count();
    }
    assert!(sat > 10, "傍晚没有人坐到火边：{sat}");
}
/// 话说着的时候打手势、看着玩家；字出完了手就放下
#[test]
fn talks_with_hands() {
    let mut g = island("talk", 12.0);
    put(&mut g, 1.0, -39.0);
    run(&mut g, 1.0);
    let k = who(&g, "song");
    let n = &g.people.npcs[k];
    let (at, yaw) = (n.pos, n.yaw);
    g.me.pos = at + vec3(-yaw.sin(), 0.1, -yaw.cos()) * 1.5;
    g.me.yaw = yaw + std::f32::consts::PI;
    run(&mut g, 0.2);
    g.update(&Input { take: true, ..Default::default() }, HZ);
    run(&mut g, 0.4);
    assert_eq!(g.story.talk.as_ref().map(|t| t.npc), Some(k), "没有说上话");
    let m = g.manner(k);
    assert_eq!(m.deed.map(|d| d.0), Some(Deed::Talk));
    let (p, yaw) = (g.people.npcs[k].pos, m.face.unwrap());
    assert!(vec2(-yaw.sin(), -yaw.cos()).dot(vec2(g.me.pos.x - p.x, g.me.pos.z - p.z).normalize()) > 0.99);
    run(&mut g, 12.0);
    if g.story.talk.is_some() {
        assert_eq!(g.manner(k).deed, None, "说完了还在比划");
    }
}
/// 灯塔点亮以前没有灯；点亮以后处处有，柱子没了那里的灯也没了
#[test]
fn lanterns_hang_on_what_stands() {
    let mut g = island("lamp", 20.0);
    put(&mut g, 2.0, -6.0);
    run(&mut g, 1.0);
    assert!(g.lanterns().is_empty());
    g.story.ending = Some(1000.0);
    run(&mut g, 1.0);
    let all = g.lanterns();
    let homes = g.sim.ents.iter().filter(|e| e.name == "house").count();
    assert!(all.len() >= homes * 2 && homes >= 5, "{homes} 座房子，{} 盏灯", all.len());
    let near = |g: &Game, p: Vec3| (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive).map(|i| g.sim.pos(i).distance(p)).fold(9.0, f32::min);
    assert!(all.iter().all(|p| near(&g, *p) < 1.5), "有灯挂在半空");
    let post = |g: &Game| (0..g.sim.parts.len()).filter(|i| {
        let p = &g.sim.parts[*i];
        p.alive && p.anchor && g.sim.ents[p.ent].name == "house" && (p.size.x - 0.06).abs() < 0.005
    }).min_by(|a, b| g.sim.pos(*a).distance(g.me.pos).total_cmp(&g.sim.pos(*b).distance(g.me.pos))).unwrap();
    let gone = post(&g);
    g.sim.remove(gone);
    run(&mut g, 1.5);
    assert_eq!(g.lanterns().len(), all.len() - 2, "门柱没了灯还在");
}
