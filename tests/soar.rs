//! 背上的滑翔布：甩开、收回的样子和声音，转弯时腿怎么荡，三种飞法看得出差别，镜头不扑过来。
use engine::base::math::*;
use lulu::game::{Game, Input};
use lulu::hero::sail::Sail;
use lulu::hero::{Act, Beat, Hero};

const DT: f32 = 1.0 / 60.0;
const FEET: Vec3 = Vec3::new(0.0, 40.0, 0.0);

fn act(vel: Vec3, glide: bool) -> Act {
    Act {
        feet: FEET, vel, glide,
        grounded: false, swim: false, look_yaw: 0.0, pitch: 0.0, tool: 0, using: false, swing: 1.0, held: None, grip: None, wield: false, load: 0.0,
        target: vec3(0.0, 1.4, -3.0), climb: false, wall: None, brake: None, push: None, plight: Default::default(), deed: None,
    }
}
fn sail(turn: Quat, air: Vec3) -> Sail {
    let at = FEET + vec3(0.0, 1.67, 0.0);
    Sail { hold: [-1.0, 1.0].map(|k| at + turn * Vec3::X * k * 0.24), turn, air, lift: 1.0, stall: 0.0, high: 30.0 }
}
/// 过一帧，画出身上每一块在哪（离脚底）
fn frame(h: &mut Hero, a: &Act, s: Option<Sail>) -> Vec<Vec3> {
    h.sail = s;
    h.update(a, DT);
    h.build(a, |_, _| -99.0, false).iter().map(|e| e.pos - FEET).collect()
}
fn cloth(h: &Hero) -> Vec<Vec3> {
    h.canopy().iter().flat_map(|s| s.pts.clone()).map(|p| p - FEET).collect()
}
fn wide(c: &[Vec3]) -> f32 {
    c.iter().map(|p| p.x).fold(0.0, f32::max) - c.iter().map(|p| p.x).fold(0.0, f32::min)
}
#[test]
fn cloth_whips_off_the_back_and_returns() {
    let (mut h, falling) = (Hero::new(), vec3(0.0, -2.0, 0.0));
    for _ in 0..30 {
        frame(&mut h, &act(falling, false), None);
    }
    h.beats.clear();
    let s = sail(Quat::IDENTITY, vec3(0.0, 1.0, 8.0));
    let (mut old, mut spans) = (vec![], vec![]);
    for k in 0..60 {
        let on = k < 30;
        frame(&mut h, &act(falling, on), on.then_some(s));
        let c = cloth(&h);
        if k == 0 {
            // 从背上出来，不是在头顶凭空长出来的
            let far = c.iter().map(|p| p.distance(vec3(0.0, 1.1, 0.2))).fold(0.0, f32::max);
            assert!(far < 0.6, "第一帧布离背有 {far:.2} 米");
        }
        // 一帧里没有哪一点跳得太远
        let leap = c.iter().zip(&old).map(|(a, b): (&Vec3, &Vec3)| a.distance(*b)).fold(0.0, f32::max);
        assert!(leap < 1.1, "第 {k} 帧布上有一点跳了 {leap:.2} 米");
        spans.push(wide(&c));
        old = c;
    }
    println!("张开 {:.1?}\n收回 {:.1?}", &spans[..24], &spans[30..52]);
    assert!(spans[5] < 3.0 && spans[11] > 3.0 && spans[19] > 5.7, "张开的快慢不对");
    assert!(spans[33] > 4.0 && spans[42] < 4.0 && spans[42] > 0.3 && spans[50] == 0.0, "收回的快慢不对");
    let count = |b: Beat| h.beats.iter().filter(|x| **x == b).count();
    assert_eq!((count(Beat::Unfurl), count(Beat::Fold)), (1, 1), "张开、收回各响一声");
}
#[test]
fn letting_go_does_not_jerk_the_body() {
    let mut h = Hero::new();
    let (a, s) = (act(vec3(0.0, -1.0, -12.0), true), sail(Quat::IDENTITY, vec3(0.0, 1.0, 10.0)));
    let mut old = vec![];
    for _ in 0..180 {
        old = frame(&mut h, &a, Some(s));
    }
    // 收起时整个身子不能一下子弹回去：看最靠近胯的那块
    let mid = (0..old.len()).min_by(|i, j| (old[*i].y - 0.85).abs().total_cmp(&(old[*j].y - 0.85).abs())).unwrap();
    for k in 0..40 {
        let now = frame(&mut h, &Act { glide: false, ..a }, None);
        if now.len() == old.len() {
            let d = now[mid].distance(old[mid]);
            assert!(d < 0.12, "收起后第 {k} 帧身子跳了 {d:.2} 米");
        }
        old = now;
    }
}
#[test]
fn legs_swing_after_the_body_in_a_turn() {
    let mut h = Hero::new();
    let (mut yaw, mut vel, mut most, mut idx) = (0.0f32, vec3(0.0, -1.4, -8.3), 0.0f32, [0; 3]);
    for k in 0..240 {
        // 直飞一阵，用半秒多横过来，再直飞
        if (120..156).contains(&k) {
            yaw -= std::f32::consts::FRAC_PI_2 / 36.0;
            vel = Quat::from_rotation_y(yaw) * vec3(0.0, 0.0, -8.3) - Vec3::Y * 1.4;
        }
        let turn = Quat::from_rotation_y(yaw);
        let p = frame(&mut h, &act(vel, true), Some(sail(turn, -vel)));
        if k == 119 {
            let by = |y: f32| (0..p.len()).min_by(|i, j| (p[*i].y - y).abs().total_cmp(&(p[*j].y - y).abs())).unwrap();
            idx = [by(9.0), by(0.85), by(-9.0)];
        }
        if k > 119 {
            // 身子和腿各往旁边歪多少
            let lean = |a: Vec3, b: Vec3| {
                let d = turn.inverse() * (b - a);
                d.x.atan2(-d.y)
            };
            let [t, m, f] = idx.map(|i| p[i]);
            most = most.max((lean(t, m) - lean(m, f)).abs());
        }
    }
    println!("腿和身子最多差 {most:.2} 弧度");
    assert!(most > 0.15, "转弯时整个人像一块板");
}
#[test]
fn three_ways_of_flying_look_different() {
    let pose = |vel: Vec3, wind: Vec3| {
        let mut h = Hero::new();
        let mut p = vec![];
        for _ in 0..300 {
            p = frame(&mut h, &act(vel, true), Some(sail(Quat::IDENTITY, wind - vel)));
        }
        p.sort_by(|a, b| a.y.total_cmp(&b.y));
        // 两只脚的中间，和脚分得多开
        let low = &p[..4];
        (low.iter().sum::<Vec3>() / 4.0, wide(low))
    };
    let slow = pose(vec3(0.0, -1.4, -4.5), Vec3::ZERO);
    let fast = pose(vec3(0.0, -1.4, -20.0), vec3(0.0, 0.0, -12.0));
    let lift = pose(vec3(0.0, 2.0, -4.5), vec3(0.0, 3.5, 0.0));
    println!("平飘 {slow:.2?} 快飞 {fast:.2?} 托起 {lift:.2?}");
    assert!(fast.0.z > slow.0.z + 0.35, "飞快了身子没有放平");
    assert!(lift.0.y > slow.0.y + 0.10 && lift.1 > slow.1 + 0.05, "被托起来时腿没有弯起来、分开");
    assert!(lift.0.z < fast.0.z - 0.35);
}
#[test]
fn camera_never_lunges() {
    let mut g = Game::new(false);
    g.start_new();
    g.sim.sky.hold = true;
    g.sim.sky.on = false;
    g.sim.happened.insert(lulu::story::GLIDE.into());
    g.cam.third = true;
    let (x, z) = (-14.0, 62.0);
    g.sim.arrive(vec3(x, 0.0, z));
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.me.yaw = std::f32::consts::FRAC_PI_2;
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    let near = g.cam.boom;
    g.me.pos.y += 5.0;
    let (mut old, mut most, mut far, mut down) = (g.cam.boom, 0.0f32, 0.0f32, 0);
    for k in 0..420 {
        g.update(&Input { fwd: 1.0, jump: (18..20).contains(&k), ..Default::default() }, DT);
        let b = g.cam.boom;
        most = most.max((b - old).abs());
        far = far.max(b);
        down += (k > 60 && !g.flight().open) as usize;
        old = b;
    }
    println!("站着 {near:.1} 米，飞着 {far:.1} 米，一帧最多动 {most:.3} 米");
    assert!(far > near + 1.0 && down > 30, "没有飞起来，或者没有落地");
    assert!(most < 0.21, "镜头一下子动了 {most:.2} 米");
}
#[test]
fn a_hard_catch_is_felt_once() {
    // 布吃住的劲有体重的几倍，身子坠几下
    let jolts = |lift: f32| {
        let mut h = Hero::new();
        for k in 0..180 {
            let s = sail(Quat::IDENTITY, vec3(0.0, 1.0, 8.0));
            let lift = if (10..18).contains(&k) { lift } else { 1.0 };
            frame(&mut h, &act(vec3(0.0, -1.4, -8.0), true), Some(Sail { lift, ..s }));
        }
        h.beats.iter().filter(|b| matches!(b, Beat::Caught { .. })).count()
    };
    assert_eq!((jolts(1.3), jolts(7.0)), (0, 1), "寻常张开不坠，猛地拽住时坠一下");
}
