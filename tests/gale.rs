//! 大风看得见、听得见；举着大布飞的人像吊在布底下。
use engine::base::math::*;
use engine::view::breeze::{stiff, Breeze, STEP};
use engine::view::render::FxInst;
use lulu::game::{Game, Input};
use lulu::hero::sail::Sail;
use lulu::hero::{Act, Hero};

const DT: f32 = 1.0 / 60.0;

fn act(feet: Vec3, vel: Vec3, grounded: bool) -> Act {
    Act {
        feet, vel, grounded,
        swim: false, look_yaw: 0.0, pitch: 0.0, tool: 0, using: false, swing: 1.0, held: None, grip: None, wield: false, load: 0.0,
        target: vec3(0.0, 1.4, -3.0), glide: false, climb: false, brake: None, push: None, plight: Default::default(), deed: None,
    }
}
fn sail(feet: Vec3, turn: Quat, air: Vec3, high: f32) -> Sail {
    let at = feet + vec3(0.0, 1.79, 0.0) + turn * vec3(0.0, 0.0, -0.16);
    Sail { hold: [-1.0, 1.0].map(|k| at + turn * Vec3::X * k * 0.24), turn, air, lift: 1.0, stall: 0.2, high }
}
/// 身体里离 p 最近的一块有多远；最低的一块在哪
fn near(h: &mut Hero, a: &Act, p: Vec3) -> f32 {
    h.build(a, |_, _| -99.0, false).iter().map(|e| e.pos.distance(p)).fold(f32::MAX, f32::min)
}
fn foot(h: &mut Hero, a: &Act) -> Vec3 {
    h.build(a, |_, _| -99.0, false).iter().map(|e| e.pos).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
}
/// 在空中保持一个样子飞几秒
fn fly(turn: Quat, air: Vec3, acc: Vec3, high: f32) -> (Hero, Act, Sail) {
    let (mut h, mut vel) = (Hero::new(), vec3(0.0, if high < 3.0 { -1.5 } else { 0.0 }, 0.0));
    let feet = vec3(0.0, 40.0, 0.0);
    let s = sail(feet, turn, air, high);
    let mut a = act(feet, vel, false);
    for _ in 0..360 {
        vel += acc * DT;
        a.vel = vel;
        h.sail = Some(s);
        h.update(&a, DT);
        h.build(&a, |_, _| -99.0, false);
    }
    (h, a, s)
}
#[test]
fn both_hands_stay_on_the_bar() {
    for turn in [Quat::IDENTITY, Quat::from_rotation_y(1.2) * Quat::from_rotation_z(-0.5), Quat::from_rotation_x(0.6), Quat::from_rotation_y(-2.0) * Quat::from_rotation_z(0.5) * Quat::from_rotation_x(-0.25)] {
        let back = turn * Vec3::Z * 12.0;
        let (mut h, a, s) = fly(turn, back, Vec3::ZERO, 30.0);
        for p in s.hold {
            let d = near(&mut h, &a, p);
            assert!(d < 0.06, "手离握把 {d:.3} 米");
        }
        // 人朝着布的前沿，被风吹着倒退也不转身
        let f = turn * Vec3::NEG_Z;
        assert!((h.yaw - (-f.x).atan2(-f.z)).sin().abs() < 0.05, "人没有朝着布的前面");
    }
}
#[test]
fn body_swings_like_a_pendulum() {
    let down = |air: f32, acc: Vec3, high: f32| {
        let (mut h, a, _) = fly(Quat::IDENTITY, vec3(0.0, 0.0, air), acc, high);
        foot(&mut h, &a) - a.feet
    };
    let (still, windy, right, low) = (down(1.0, Vec3::ZERO, 30.0), down(14.0, Vec3::ZERO, 30.0), down(1.0, vec3(-5.0, 0.0, 0.0), 30.0), down(8.0, Vec3::ZERO, 0.8));
    println!("没风 {still:.2?}，迎面风 {windy:.2?}，向左拐 {right:.2?}，快落地 {low:.2?}");
    assert!(windy.z > still.z + 0.4, "迎面的风没有把腿吹到后面");
    assert!(right.x > still.x + 0.3, "拐弯时身子没有往外荡");
    assert!(low.z < -0.15, "快落地时没有把腿伸到前面");
    // 荡得圆滑，不跳
    let (mut h, mut a, s) = fly(Quat::IDENTITY, vec3(0.0, 0.0, 10.0), Vec3::ZERO, 30.0);
    // 同一块身体前后两帧比，左右脚轮流最低不算跳
    let all = |h: &mut Hero, a: &Act| h.build(a, |_, _| -99.0, false).iter().map(|e| e.pos).collect::<Vec<_>>();
    let (mut old, mut same) = (all(&mut h, &a), 0);
    for k in 0..240 {
        a.vel.x = if k < 60 { 0.0 } else { 4.0 * ((k - 60) as f32 / 40.0).min(1.0) };
        h.sail = Some(s);
        h.update(&a, DT);
        let now = all(&mut h, &a);
        // 眨眼、张嘴时脸上会多一块少一块，那一帧不比
        same += (now.len() == old.len()) as usize;
        let far = if now.len() != old.len() { 0.0 } else { now.iter().zip(&old).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max) };
        assert!(far < 0.10, "第 {k} 帧身上有一块跳了 {far:.2} 米");
        old = now;
    }
    assert!(same > 200);
}
#[test]
fn back_cloth_opens_and_leans() {
    let mut h = Hero::new();
    let (feet, turn) = (vec3(0.0, 40.0, 0.0), Quat::from_rotation_z(-0.4));
    let a = Act { glide: true, ..act(feet, Vec3::ZERO, false) };
    assert!(h.canopy().is_empty());
    for _ in 0..60 {
        h.sail = Some(sail(feet, turn, turn * vec3(0.0, 2.0, 10.0), 30.0));
        h.update(&a, DT);
    }
    let all: Vec<Vec3> = h.canopy().iter().flat_map(|s| s.pts.clone()).map(|p| turn.inverse() * (p - feet)).collect();
    let size = |f: fn(&Vec3) -> f32| all.iter().map(f).fold(f32::MIN, f32::max) - all.iter().map(f).fold(f32::MAX, f32::min);
    println!("翼展 {:.2} 前后 {:.2} 厚 {:.2}", size(|p| p.x), size(|p| p.z), size(|p| p.y));
    assert!((5.7..6.1).contains(&size(|p| p.x)) && (2.6..3.8).contains(&size(|p| p.z)), "大小和算力用的那块不一样");
    // 收起来就没有了
    for _ in 0..60 {
        h.sail = None;
        h.update(&act(feet, Vec3::ZERO, true), DT);
    }
    assert!(h.canopy().is_empty());
}
fn island() -> Game {
    let mut g = Game::new(false);
    g.start_new();
    g.sim.sky.hold = true;
    g.sim.sky.on = false;
    g.sim.hour = 11.0;
    g
}
/// 站在（东，北）往北看几秒，风是 w：飘着的东西，按颜色分成 风痕、别的
fn watch(g: &mut Game, x: f32, y: f32, w: Vec2) -> (Breeze, Vec<FxInst>, Vec3) {
    g.sim.arrive(vec3(x, 0.0, -y));
    g.sim.field.wind = w;
    let eye = vec3(x, g.sim.ground(x, -y) + 1.8, -y);
    let (mut b, mut out) = (Breeze::default(), vec![]);
    for k in 0..240 {
        b.step(&g.sim, eye, Vec3::NEG_Z, k as f32 * DT);
    }
    b.motes(eye, &mut out);
    (b, out, eye)
}
#[test]
fn only_a_strong_wind_shows() {
    let mut g = island();
    let (_, calm, _) = watch(&mut g, 62.0, -52.0, vec2(2.0, 0.0));
    let (b, hard, eye) = watch(&mut g, 52.0, 40.0, vec2(-13.0, 0.0));
    let white = |v: &[FxInst]| v.iter().filter(|i| i.c[0] == 1.0 && i.c[2] == 1.0).cloned().collect::<Vec<_>>();
    println!("微风 {}，大风 {}，其中风痕 {}", calm.len(), hard.len(), white(&hard).len());
    assert!(calm.is_empty(), "微风里不该有风痕");
    let trails = white(&hard);
    assert!(trails.len() > 30 && hard.len() > trails.len() && hard.len() < 260);
    // 风痕顺着风：大多往西
    let west = trails.iter().filter(|i| -i.vel[0] > i.vel[2].abs() * 1.5).count();
    assert!(west * 10 > trails.len() * 8, "风痕没有顺着风 {west}/{}", trails.len());
    // 表里的风就是那里的风
    let q = (vec2(eye.x, eye.z) / STEP).round() * STEP;
    let q = vec3(q.x, g.sim.ground(q.x, q.y).max(0.0) + 2.0, q.y);
    let (a, c) = (b.at(q), g.sim.wind_at(q));
    assert!((a - c).with_y(0.0).length() < 0.5, "{a} {c}");
    assert!(stiff(2.6) == 0.0 && stiff(5.0) > 0.03 && stiff(13.0) > 0.99);
}
#[test]
fn dry_ground_sheds_dust_and_slopes_lift_grass() {
    let mut g = island();
    let brown = |v: &[FxInst]| v.iter().filter(|i| i.k[0] == 1.0 || i.k[0] == 3.0 && i.c[0] != 1.0 && i.c[0] > i.c[1] * 1.2).count();
    let (_, sand, _) = watch(&mut g, 632.0, 280.0, vec2(0.0, -13.0));
    let (_, lawn, _) = watch(&mut g, -14.0, -62.0, vec2(0.0, -13.0));
    g.sim.field.soak = 0.9;
    let (_, wet, _) = watch(&mut g, 632.0, 280.0, vec2(0.0, -13.0));
    g.sim.field.soak = 0.0;
    println!("沙地 {}，草地 {}，下过雨的沙地 {}", brown(&sand), brown(&lawn), brown(&wet));
    assert!(brown(&sand) > 20 && brown(&lawn) * 10 < brown(&sand) * 7 && brown(&wet) < 4);
}
#[test]
fn table_follows_the_eye_without_a_jump() {
    let mut g = island();
    g.sim.arrive(vec3(20.0, 0.0, -20.0));
    g.sim.field.wind = vec2(9.0, 4.0);
    let (mut b, mut old) = (Breeze::default(), None::<Vec3>);
    for k in 0..400 {
        let x = 10.0 + k as f32 * 0.15;
        let eye = vec3(x, g.sim.ground(x, -20.0) + 2.0, -20.0);
        b.step(&g.sim, eye, Vec3::X, k as f32 * DT);
        let w = b.at(eye);
        if let Some(o) = old {
            assert!((w - o).length() < 0.6, "走着走着风跳了 {o} 到 {w}");
        }
        old = Some(w);
    }
}
#[test]
fn flying_sounds_like_the_air_you_meet() {
    let mut g = island();
    g.sim.happened.insert("glide".into());
    let (x, z) = (52.0, -40.0);
    g.sim.arrive(vec3(x, 0.0, z));
    let ground = g.sim.ground(x, z);
    g.me.pos = vec3(x, ground + 0.95, z);
    for _ in 0..90 {
        g.update(&Input::default(), DT);
    }
    let still = g.audio.heard();
    g.me.pos.y = ground + 60.0;
    let (mut most, mut taut) = (0.0f32, 0.0f32);
    for k in 0..240 {
        // 掉下来以后按一下空格，布张开
        g.update(&Input { jump: (18..20).contains(&k), ..Default::default() }, DT);
        let a = g.audio.heard();
        (most, taut) = (most.max(a.wind), taut.max(a.taut));
    }
    println!("站着 风 {:.1} 布 {:.2}；滑翔 风 {most:.1} 布 {taut:.2}", still.wind, still.taut);
    assert!(still.taut == 0.0 && still.flap == 0.0 && taut > 0.4 && most > still.wind + 4.0);
}
