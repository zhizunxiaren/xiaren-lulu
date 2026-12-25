//! 草的踩痕：走过就倒，过一会儿起来；压在东西底下的一直倒着；跳过去不倒；重东西滚过也倒；走远了不留在别处；不动的时候不花钱。
use engine::base::math::*;
use engine::view::tread::Tread;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;

fn meadow() -> Game {
    let mut g = Game::new(false);
    g.start_new();
    g.sim.hour = 10.0;
    g.sim.arrive(vec3(9.0, 0.0, -28.0));
    g.me.pos = vec3(9.0, g.sim.ground(9.0, -28.0) + 0.95, -28.0);
    (0..30).for_each(|_| g.update(&Input::default(), DT));
    g
}
fn wait(g: &mut Game, s: f32) {
    (0..(s / DT) as usize).for_each(|_| g.update(&Input::default(), DT));
}
#[test]
fn walking_lays_the_grass_and_it_rises_again() {
    let mut g = meadow();
    g.me.yaw = 0.0;
    let from = vec2(g.me.pos.x, g.me.pos.z);
    (0..90).for_each(|_| g.update(&Input { fwd: 1.0, ..Default::default() }, DT));
    let to = vec2(g.me.pos.x, g.me.pos.z);
    let (mid, side) = ((from + to) / 2.0, (to - from).perp().normalize());
    println!("走了 {:.1} 米", from.distance(to));
    assert!(from.distance(to) > 3.0);
    assert!(g.trod(mid) > 0.8 && g.trod(mid + side * 1.2) == 0.0, "只有走过的一条倒下：{} {}", g.trod(mid), g.trod(mid + side * 1.2));
    wait(&mut g, 15.0);
    let half = g.trod(mid);
    wait(&mut g, 20.0);
    println!("十五秒后还倒 {half:.2}，三十五秒后 {:.2}", g.trod(mid));
    assert!(half > 0.2 && half < 0.8 && g.trod(mid) == 0.0);
    assert!(g.trod(vec2(g.me.pos.x, g.me.pos.z)) > 0.8, "脚底下的一直倒着");
}
#[test]
fn a_rolling_rock_leaves_a_wide_trail() {
    let mut g = meadow();
    let at = vec3(3.0, g.sim.ground(3.0, -31.0), -31.0);
    let e = g.sim.spawn_asset("boulder", at, 0.0).unwrap();
    wait(&mut g, 1.0);
    let k = g.sim.parts.iter().position(|p| p.alive && p.ent == e).unwrap();
    let from = g.sim.pose(k).translation;
    let b = g.sim.parts[k].body;
    g.sim.phys.bodies[b].set_linvel(vec3(4.0, 0.0, 0.0), true);
    wait(&mut g, 1.0);
    let to = g.sim.pose(k).translation;
    let (a, b) = (vec2(from.x, from.z), vec2(to.x, to.z));
    let (mid, side) = ((a + b) / 2.0, (b - a).perp().normalize());
    println!("滚了 {:.1} 米，中间倒 {:.2}，旁边半米 {:.2}，旁边两米 {:.2}", a.distance(b), g.trod(mid), g.trod(mid + side * 0.45), g.trod(mid + side * 2.0));
    assert!(a.distance(b) > 1.0 && g.trod(mid) > 0.9 && g.trod(mid + side * 0.45) > 0.9 && g.trod(mid + side * 2.0) == 0.0);
}
#[test]
fn marks_stay_where_they_were_made() {
    let mut t = Tread::default();
    let eye = vec3(-3.0, 2.0, 700.0);
    t.follow(eye);
    let p = vec2(-10.0, 690.0);
    t.press(p, 0.3, 1.0, Vec2::X, 5.0);
    assert!(t.at(p, 6.0) > 0.99);
    // 走几步还在，走远一圈再回来就没了，也不会冒到六十四米外去
    t.follow(eye + vec3(9.0, 0.0, 4.0));
    assert!(t.at(p, 6.0) > 0.99);
    t.follow(eye + vec3(64.0, 0.0, 0.0));
    assert_eq!(t.at(p + vec2(64.0, 0.0), 6.0), 0.0);
    t.follow(eye);
    assert_eq!(t.at(p, 6.0), 0.0);
    // 窗口外面的不记
    t.press(vec2(60.0, 700.0), 0.3, 1.0, Vec2::X, 5.0);
    assert_eq!(t.at(vec2(60.0 - 64.0, 700.0), 6.0), 0.0);
}

/// 平放在草地上的木板底下，草一直倒着，不会从木板里穿出来；拿走以后再慢慢起来
#[test]
fn grass_stays_down_under_a_board() {
    let mut g = meadow();
    let me = g.me.pos;
    let at = vec2(me.x + 4.0, me.z);
    let ground = g.sim.ground(at.x, at.y);
    let e = g.sim.spawn_asset("plank", vec3(at.x, ground + 0.05, at.y), 0.0).unwrap();
    wait(&mut g, 40.0);
    println!("木板底下倒 {:.2}，旁边 {:.2}", g.trod(at), g.trod(at + vec2(0.0, 1.5)));
    assert!(g.trod(at) > 0.9, "底下的草还立着");
    assert!(g.trod(at + vec2(0.0, 1.5)) < 0.1, "没盖住的草不该倒");
    let b = g.sim.parts[g.sim.parts.iter().position(|p| p.alive && p.ent == e).unwrap()].body;
    g.sim.phys.bodies[b].set_translation(vec3(at.x, ground + 0.5, at.y + 6.0), true);
    wait(&mut g, 45.0);
    assert!(g.trod(at) < 0.1, "拿走以后草该起来了：{:.2}", g.trod(at));
}
