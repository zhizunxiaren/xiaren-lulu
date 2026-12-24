//! 船长的船：绕过岛来不搁浅，靠稳后停在栈桥头，人能踩着跳板走上甲板再走回来；跳过、读旧存档都直接停好。
use engine::base::math::*;
use lulu::game::{Game, Input, Mode};
use lulu::hero::boat::{decks, FLOOR};

const DT: f32 = 1.0 / 60.0;

/// 灯塔早就亮了，人站在码头
fn dock() -> Game {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    g.sim.hour = 10.0;
    g.story.ending = Some(1300.0);
    stand(&mut g, -24.6, 19.0);
    g
}
fn stand(g: &mut Game, x: f32, z: f32) {
    g.sim.arrive(vec3(x, 0.0, z));
    let y = g.sim.ray(vec3(x, 9.0, z), -Vec3::Y, 12.0).map_or(g.sim.ground(x, z), |h| h.1.y);
    g.me.pos = vec3(x, y + 0.95, z);
    g.cam.pivot = g.me.pos.y;
}
fn run(g: &mut Game, i: &Input, secs: f32) {
    (0..(secs / DT) as usize).for_each(|_| g.update(i, DT));
}
#[test]
fn the_way_round_is_deep_enough() {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    let mut last: Option<(Vec3, f32)> = None;
    let mut path: Vec<(Vec3, f32)> = vec![];
    for k in 0..700 {
        g.story.ending = Some(960.0 + k as f32 * 0.2);
        let b = g.boat().unwrap();
        path.push((b.at, b.yaw));
    }
    g.moor();
    let quiet = Input::default();
    let mut slow = 0.0;
    for _ in 0..(8.0 / DT) as usize {
        g.update(&quiet, DT);
        let b = g.boat().unwrap();
        slow = path.last().unwrap().0.distance(b.at) / DT;
        path.push((b.at, b.yaw));
    }
    assert!(slow < 0.05, "靠稳了还在动 {slow}");
    for (at, yaw) in path {
        // 船头、船尾、两舷都要有水
        for l in [vec3(0.0, 0.0, -5.5), vec3(0.0, 0.0, 4.6), vec3(-1.4, 0.0, 0.0), vec3(1.4, 0.0, 0.0)] {
            let p = at + Quat::from_rotation_y(yaw) * l;
            let h = g.sim.ground(p.x, p.z);
            // 船底在水线下 0.84 米
            assert!(h < -0.85, "船走到 {at} 时底下只有 {h:.2}");
        }
        if let Some((was, y)) = last {
            let turn = (yaw - y + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            assert!(was.distance(at) < 1.6 && turn.abs() < 0.12, "船从 {was} 跳到 {at}，转了 {turn:.2}");
        }
        last = Some((at, yaw));
    }
}
#[test]
fn she_moors_and_can_be_boarded() {
    let mut g = dock();
    run(&mut g, &Input::default(), 0.5);
    assert!(!g.berthed() && g.boat().is_some(), "船该在外面等着");
    g.moor();
    run(&mut g, &Input::default(), 10.0);
    assert!(g.berthed());
    let b = g.boat().unwrap();
    // 从桥上走到甲板中间
    stand(&mut g, -26.3, 26.6);
    let to = b.spot(vec3(0.1, FLOOR, 0.2));
    let walk = |g: &mut Game, to: Vec3| {
        for _ in 0..400 {
            let d = to - g.me.pos;
            if vec2(d.x, d.z).length() < 0.25 {
                return true;
            }
            g.me.yaw = (-d.x).atan2(-d.z);
            g.update(&Input { fwd: 1.0, ..Default::default() }, DT);
        }
        false
    };
    let foot = |g: &Game| g.me.pos.y - 0.87;
    assert!(walk(&mut g, to), "走不上船，停在 {}", g.me.pos);
    run(&mut g, &Input::default(), 0.5);
    assert!((foot(&g) - FLOOR).abs() < 0.12, "没站在甲板上，脚在 {:.2}", foot(&g));
    // 船舷和舱挡得住人
    g.me.yaw = b.yaw - std::f32::consts::FRAC_PI_2;
    run(&mut g, &Input { fwd: 1.0, ..Default::default() }, 1.5);
    let l = Quat::from_rotation_y(-b.yaw) * (g.me.pos - b.at);
    assert!(l.x < 1.55 && foot(&g) > FLOOR - 0.2, "从右舷穿出去了 {l}");
    assert!(walk(&mut g, to) && walk(&mut g, vec3(-26.3, 0.0, 26.6)), "走不回栈桥，停在 {}", g.me.pos);
    assert!(foot(&g) > 2.2, "没回到桥上 {:.2}", foot(&g));
}
/// 任务早就做完的存档：一进来船就停好，不再放一遍
#[test]
fn an_old_save_finds_her_moored() {
    let mut g = dock();
    g.story.done.push("o1".into());
    run(&mut g, &Input::default(), 0.1);
    assert!(g.berthed() && !g.filming());
    assert!(!decks().is_empty());
}
/// 任务做完的那一刻切过去看；按键跳过，船直接停好
#[test]
fn skipping_leaves_her_moored() {
    let mut g = dock();
    run(&mut g, &Input::default(), 8.0);
    g.story.done.push("o1".into());
    run(&mut g, &Input::default(), 1.0);
    assert!(g.filming() && !g.berthed());
    run(&mut g, &Input { jump: true, ..Default::default() }, 0.1);
    assert!(!g.filming() && g.berthed());
}

/// 交货：木料抬上车以后车留在装箱处；烽火一亮，海上的船看得见，放完它又回到栈桥边
#[test]
fn deliveries_leave_their_mark() {
    use lulu::game::film::Reel;
    let mut g = dock();
    g.story.done.push("o1".into());
    run(&mut g, &Input::default(), 0.1);
    let home = g.boat().unwrap().at;
    stand(&mut g, 41.0, -793.0);
    run(&mut g, &Input::default(), 0.2);
    g.roll(Reel::Axle);
    run(&mut g, &Input::default(), 3.0);
    let far = g.boat().unwrap().at;
    assert!(g.reel() == Some(Reel::Axle) && far.distance(g.me.pos) < 520.0 && g.sim.ground(far.x, far.z) < -1.0, "船在 {far}");
    // 从镜头到船，中间没有山挡着
    let eye = g.view().eye;
    for k in 1..200 {
        let p = eye.lerp(far + Vec3::Y * 8.0, k as f32 / 200.0);
        assert!(g.sim.ground(p.x, p.z) < p.y, "山挡住了船：{p}");
    }
    run(&mut g, &Input::default(), 3.0);
    assert!(g.reel().is_none() && g.boat().unwrap().at.distance(home) < 0.01);
}

/// 装箱处还没有的时候不放装车的场面，也不出错；按任意键能跳过
#[test]
fn deliveries_can_be_missing_or_skipped() {
    use lulu::game::film::Reel;
    let mut g = dock();
    g.story.done.extend(["o1".to_string()]);
    run(&mut g, &Input::default(), 0.1);
    let there = g.sim.pg.def("place", "birch_crate").is_some();
    // 离得远不切过去，先站到装箱处旁边
    stand(&mut g, 113.0, -384.0);
    run(&mut g, &Input::default(), 1.0);
    g.story.done.push("b2".into());
    run(&mut g, &Input::default(), 0.2);
    assert_eq!(g.reel() == Some(Reel::Frame), there);
    g.roll(Reel::Axle);
    run(&mut g, &Input::default(), 1.0);
    assert_eq!(g.reel(), Some(Reel::Axle));
    run(&mut g, &Input { jump: true, ..Default::default() }, 0.1);
    assert_eq!(g.reel(), None);
}
