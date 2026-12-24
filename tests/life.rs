//! 受伤、歇息、昏倒和背包：伤从哪来，怎么好，撑不住时丢了什么，东西收进去还在不在。
use engine::base::math::*;
use engine::world::sim::DT;
use engine::world::touch::Touch;
use lulu::body::Body;
use lulu::game::{Game, Input};

fn island(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-life-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.story.tools = [true, true, true, true, true, true, false];
    g.sim.sky.hold = true;
    g
}
fn put(g: &mut Game, x: f32, y: f32) {
    g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
    g.sim.arrive(g.me.pos);
    g.me.pos.y = g.sim.ground(x, -y) + 0.95;
    g.me.vel = Vec3::ZERO;
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
/// 一直这样待着，多少秒会撑不住
fn lasts(g: &Game, t: Touch) -> f32 {
    let mut b = Body::default();
    let mut s = 0.0;
    while b.hurt < 1.0 && s < 900.0 {
        b.step(&t, g.sim.lib(), 1.7, DT);
        b.wound(&t, g.sim.lib(), 1.7, DT, 1.0);
        s += DT;
    }
    s
}
#[test]
fn dangers_hurt_and_daily_life_does_not() {
    let g = Game::new(false);
    let lib = g.sim.lib();
    let mild = Touch { air: 15.0, ..Default::default() };
    let water = lib.find("water");
    for (what, t) in [
        ("淋雨", Touch { rain: 1.0, air: 6.0, ..mild }),
        ("营火边", Touch { heat: 2.0, ..mild }),
        ("干着身子在雪地", Touch { air: -12.0, ..mild }),
        ("水里", Touch { depth: 1.5, liquid: water, liquid_t: 15.0, ..mild }),
        ("薄烟", Touch { smoke: 0.4, ..mild }),
    ] {
        assert!(lasts(&g, t) > 890.0, "{what}也会伤人");
    }
    for (what, t, from, to) in [
        ("站在火里", Touch { heat: 25.0, flame: true, ..mild }, 10.0, 40.0),
        ("铁水", Touch { depth: 0.2, liquid: lib.find("iron"), liquid_t: 1500.0, heat: 100.0, ..mild }, 1.0, 4.0),
        ("酸池", Touch { depth: 0.8, liquid: lib.find("acid"), liquid_t: 15.0, ..mild }, 5.0, 25.0),
        ("开水", Touch { depth: 0.8, liquid: water, liquid_t: 95.0, ..mild }, 5.0, 40.0),
        ("湿着在雪地", Touch { air: -25.0, rain: 1.0, ..mild }, 60.0, 300.0),
        ("浓烟", Touch { smoke: 1.0, ..mild }, 20.0, 60.0),
    ] {
        let s = lasts(&g, t);
        assert!((from..to).contains(&s), "{what}撑了 {s:.0} 秒");
    }
}
/// 从多高掉下来会伤：三米没事，八米疼，二十米撑不住
#[test]
fn falls_hurt_by_height() {
    let mut g = island("fall");
    let mut hurt = vec![];
    for h in [3.0, 8.0, 20.0] {
        put(&mut g, 4.0, -50.0);
        g.me.state = Body::default();
        g.me.pos.y += h;
        g.me.grounded = false;
        let mut most = 0.0f32;
        for _ in 0..180 {
            g.update(&Input::default(), 1.0 / 60.0);
            most = most.max(g.me.state.hurt);
        }
        hurt.push(most);
    }
    assert!(hurt[0] == 0.0 && (0.1..0.8).contains(&hurt[1]) && hurt[2] >= 1.0, "{hurt:?}");
}
/// 飞来的石头砸得疼，轻轻碰到不疼；爆炸越近越疼
#[test]
fn blows_and_blasts() {
    let mut g = island("blow");
    put(&mut g, 4.0, -50.0);
    tick(&mut g, &Input::default(), 0.5);
    let stone = g.sim.lib().find("stone").unwrap();
    let hit = |g: &mut Game, v: f32| {
        g.me.state = Body::default();
        let at = g.me.pos + vec3(1.6, 0.2, 0.0);
        let i = g.sim.spawn_loose(stone, 14.0, at, vec3(-v, 1.0, 0.0), 15.0);
        tick(g, &Input::default(), 0.6);
        let h = g.me.state.hurt;
        g.sim.remove(i);
        g.sim.rebuild();
        tick(g, &Input::default(), 1.2);
        h
    };
    let (soft, hard) = (hit(&mut g, 2.0), hit(&mut g, 14.0));
    assert!(soft == 0.0 && (0.2..=0.7).contains(&hard), "慢 {soft} 快 {hard}");
    // 火药桶在三米外炸开
    g.me.state = Body::default();
    let p = g.me.pos + vec3(3.0, 0.0, 0.0);
    g.sim.spawn_asset("powder_keg", p.with_y(g.sim.ground(p.x, p.z)), 0.0).unwrap();
    let mut most = 0.0f32;
    for _ in 0..600 {
        g.sim.tool_fire(p, DT);
        g.update(&Input::default(), 1.0 / 60.0);
        most = most.max(g.me.state.hurt);
    }
    assert!(most > 0.2, "三米外的火药桶只伤到 {most}");
}
/// 走远了再拿出来，东西就在手边，不会飞到别处
#[test]
fn draw_far_away() {
    let mut g = island("far");
    put(&mut g, 4.0, -50.0);
    tick(&mut g, &Input::default(), 0.5);
    let salt = g.sim.lib().find("saltpeter").unwrap();
    for hold in [true, false] {
        let at = g.me.pos + vec3(0.0, 0.0, -1.2);
        let i = g.sim.spawn_loose(salt, 6.0, at, Vec3::ZERO, 15.0);
        let p = g.sim.pocket(i).ok().unwrap();
        g.me.bag.items.push(p);
        let x = if hold { 0.0 } else { 4.0 };
        put(&mut g, x, if hold { 2.0 } else { -50.0 });
        tick(&mut g, &Input::default(), 0.5);
        g.draw_out(0, hold);
        tick(&mut g, &Input::default(), 1.0);
        let near = (0..g.sim.parts.len()).any(|i| g.sim.parts[i].alive && g.sim.parts[i].mat == salt && g.sim.pos(i).distance(g.me.pos) < 2.5);
        assert!(near, "拿出来的东西不在手边，拿在手里 {hold}");
    }
}
/// 同一下只算一次：石头压在身上不会接着伤人，一次爆炸也只伤一回
#[test]
fn one_blow_counts_once() {
    let mut g = island("once");
    put(&mut g, 4.0, -50.0);
    tick(&mut g, &Input::default(), 0.5);
    let stone = g.sim.lib().find("stone").unwrap();
    let rises = |g: &mut Game, s: f32| {
        let (mut n, mut last) = (0, g.me.state.hurt);
        for _ in 0..(s * 60.0) as usize {
            g.update(&Input::default(), 1.0 / 60.0);
            n += (g.me.state.hurt > last + 0.01) as i32;
            last = g.me.state.hurt;
        }
        n
    };
    // 从头顶落下来，砸完还靠在身上
    let at = g.me.pos + Vec3::Y * 4.0;
    g.sim.spawn_loose(stone, 20.0, at, vec3(0.0, -6.0, 0.0), 15.0);
    assert_eq!(rises(&mut g, 3.0), 1, "一块石头算了好几下");
    g.me.state = Body::default();
    let p = g.me.pos + vec3(4.5, 0.0, 0.0);
    g.sim.spawn_asset("powder_keg", p.with_y(g.sim.ground(p.x, p.z)), 0.0).unwrap();
    let mut n = 0;
    for _ in 0..300 {
        g.sim.tool_fire(p, DT);
        let was = g.me.state.hurt;
        g.update(&Input::default(), 1.0 / 60.0);
        n += (g.me.state.hurt > was + 0.05) as i32;
    }
    assert_eq!(n, 1, "一次爆炸算了 {n} 下");
}
/// 撑不住就倒下，在歇过的地方醒来；背包留在原地，走回去能捡回来，存档也记得
#[test]
fn faint_wake_and_get_the_bag_back() {
    let mut g = island("faint");
    // 在营地的火堆边歇一会儿
    let ring = (0..g.sim.parts.len()).find(|i| g.sim.ents[g.sim.parts[*i].ent].name == "fire_ring" && g.sim.parts[*i].mass > 1.0 && !g.sim.is_fixed(*i));
    let p = ring.map(|i| g.sim.pos(i)).expect("附近没有火堆");
    put(&mut g, p.x + 1.7, -p.z);
    for _ in 0..240 {
        g.sim.tool_fire(p + Vec3::Y * 0.2, DT);
        g.update(&Input::default(), 1.0 / 60.0);
    }
    g.me.state.hurt = 0.5;
    tick(&mut g, &Input::default(), 9.0);
    assert!(g.me.state.hurt < 0.3 && g.me.life.rest.is_some(), "火边歇着没有好转 {:?} {:?} {}", g.me.state, g.me.felt, g.me.life.ease);
    let home = g.me.pos;
    // 走远一点，背上一件东西，然后倒下
    put(&mut g, 4.0, -50.0);
    let salt = g.sim.lib().find("saltpeter").unwrap();
    let i = g.sim.spawn_loose(salt, 6.0, g.me.pos + vec3(0.0, 0.0, -1.2), Vec3::ZERO, 15.0);
    let p = g.sim.pocket(i).ok().unwrap();
    g.me.bag.items.push(p);
    let fell = g.me.pos;
    let story = g.story.done.clone();
    g.me.state.hurt = 1.0;
    tick(&mut g, &Input::default(), 0.5);
    assert!(g.fainted());
    tick(&mut g, &Input { fwd: 1.0, ..Default::default() }, 3.0);
    assert!(!g.fainted() && g.me.pos.distance(home) < 9.0, "醒在 {:?}，歇的地方是 {home:?}", g.me.pos);
    assert!((0.2..0.5).contains(&g.me.state.hurt) && g.me.bag.items.is_empty() && g.me.left.len() == 1 && g.story.done == story);
    g.save_now();
    g.resume();
    assert!(g.me.left.len() == 1 && g.me.left[0].items[0].kg > 5.9 && g.me.life.rest.is_some());
    put(&mut g, fell.x, -fell.z);
    g.update(&Input { take: true, ..Default::default() }, 1.0 / 60.0);
    assert!(g.me.left.is_empty() && g.me.bag.items.len() == 1);
    let _ = std::fs::remove_file(&g.save_path);
}
/// 收进来、拿到手里、放到脚边，质量一点不差；太重太烫的收不了
#[test]
fn stow_and_draw() {
    let mut g = island("bag");
    put(&mut g, 4.0, -50.0);
    tick(&mut g, &Input::default(), 0.5);
    let lib = g.sim.lib();
    let (salt, stone) = (lib.find("saltpeter").unwrap(), lib.find("stone").unwrap());
    let front = |g: &Game| g.me.pos + g.me.dir().with_y(0.0).normalize() * 1.2;
    let look = |g: &mut Game, i: usize| {
        g.cam.third = false;
        g.aim_camera();
        let d = (g.sim.pos(i) - g.me.eye()).normalize();
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
        g.aim_camera();
    };
    let f = Input { stow: true, ..Default::default() };
    let at = front(&g);
    let i = g.sim.spawn_loose(salt, 6.0, at, Vec3::ZERO, 15.0);
    tick(&mut g, &Input::default(), 0.6);
    look(&mut g, i);
    g.update(&f, 1.0 / 60.0);
    assert!(g.me.bag.items.len() == 1 && (g.me.bag.kg() - 6.0).abs() < 0.05 && !g.sim.parts[i].alive, "{:?}", g.target());
    // 太烫、太重
    for (kg, t, why) in [(6.0, 400.0, "烫手"), (80.0, 15.0, "公斤")] {
        let at = front(&g);
        let i = g.sim.spawn_loose(stone, kg, at, Vec3::ZERO, t);
        tick(&mut g, &Input::default(), 0.6);
        look(&mut g, i);
        g.update(&f, 1.0 / 60.0);
        assert!(g.me.bag.items.len() == 1 && g.said(why), "{why}");
        g.sim.remove(i);
        g.sim.rebuild();
    }
    // 拿到手里再收回去，再放到脚边
    g.draw_out(0, true);
    tick(&mut g, &Input::default(), 0.3);
    assert!(g.me.bag.items.is_empty() && g.held_part().is_some());
    g.update(&f, 1.0 / 60.0);
    assert!(g.me.bag.items.len() == 1 && g.held_part().is_none());
    g.draw_out(0, false);
    let near = |i: &usize| g.sim.parts[*i].alive && g.sim.parts[*i].mat == salt && g.sim.pos(*i).distance(g.me.pos) < 3.0;
    let kg: f32 = (0..g.sim.parts.len()).filter(near).map(|i| g.sim.parts[i].mass).sum();
    assert!((kg - 6.0).abs() < 0.1, "{kg}");
    let _ = std::fs::remove_file(&g.save_path);
}
