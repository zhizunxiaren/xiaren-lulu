//! 大场面的镜头：该放的时候放，随时能跳过，不锁住玩家，有危险时不放。
use engine::base::math::*;
use lulu::game::film::Reel;
use lulu::game::{Game, Input};

const HZ: f32 = 1.0 / 60.0;

fn fresh(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-film-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g
}
fn island(name: &str) -> Game {
    let mut g = fresh(name);
    run(&mut g, 6.0, &Input::default());
    g
}
fn put(g: &mut Game, x: f32, y: f32) {
    for _ in 0..2 {
        g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
        g.sim.arrive(g.me.pos);
    }
    g.me.vel = Vec3::ZERO;
    run(g, 0.5, &Input::default());
}
fn run(g: &mut Game, s: f32, i: &Input) {
    (0..(s / HZ).round() as usize).for_each(|_| g.update(i, HZ));
}
/// 放了多久
fn lasts(g: &mut Game, i: &Input) -> f32 {
    let mut t = 0.0;
    while g.reel().is_some() && t < 20.0 {
        g.update(i, HZ);
        t += HZ;
    }
    t
}
fn far(g: &Game) -> f32 {
    g.view().eye.distance(g.me.eye())
}
/// 铸好灯座、雷劈草垛都切过去看，自己放完就还给玩家，人没挪地方
#[test]
fn plays_and_gives_back() {
    let mut g = island("plays");
    put(&mut g, 30.0, -1.0);
    let at = g.me.pos;
    g.story.done.push("q4".into());
    run(&mut g, HZ, &Input::default());
    assert_eq!(g.reel(), Some(Reel::Cast));
    let t = lasts(&mut g, &Input::default());
    assert!((2.0..5.0).contains(&t), "放了 {t:.1} 秒");
    assert!(at.distance(g.me.pos) < 0.1);
    put(&mut g, 45.0, -8.0);
    g.story.active.insert("q5".into(), 0.0);
    run(&mut g, HZ, &Input::default());
    assert_eq!(g.reel(), Some(Reel::Bolt));
    assert!(far(&g) > 6.0, "镜头没有切过去");
    lasts(&mut g, &Input::default());
    assert!(far(&g) < 6.0, "镜头没有回来");
}
/// 按一下就跳过；一直按着走的人最多等一秒半，然后接着走；转鼠标也算
#[test]
fn never_traps_the_player() {
    let mut g = island("skips");
    put(&mut g, 30.0, -2.0);
    let idle = Input::default();
    g.roll(Reel::Bridge);
    run(&mut g, 0.5, &idle);
    assert!(g.reel().is_some());
    run(&mut g, HZ, &Input { fwd: 1.0, ..idle.clone() });
    assert!(g.reel().is_none(), "按了方向键还没跳过");
    run(&mut g, 0.3, &idle);
    for key in [Input { take: true, ..idle.clone() }, Input { esc: true, ..idle.clone() }, Input { jump: true, ..idle.clone() }, Input { lmb: true, lmb_down: true, ..idle.clone() }] {
        g.roll(Reel::Gate);
        run(&mut g, 0.5, &idle);
        run(&mut g, HZ, &key);
        assert!(g.reel().is_none() && !g.front.paused, "按键没有跳过");
        run(&mut g, 0.3, &idle);
    }
    let walk = Input { fwd: 1.0, ..idle.clone() };
    run(&mut g, 0.3, &walk);
    g.roll(Reel::Gate);
    let t = lasts(&mut g, &walk);
    assert!((1.0..1.7).contains(&t), "按着方向键等了 {t:.1} 秒");
    let from = g.me.pos;
    run(&mut g, 0.5, &walk);
    assert!(from.distance(g.me.pos) > 0.5, "跳过以后走不动");
    g.roll(Reel::Gate);
    let t = lasts(&mut g, &Input { look: vec2(0.05, 0.0), ..idle });
    assert!(t < 0.5, "转鼠标转了 {t:.1} 秒才回来");
}
/// 身上着火、离得太远、正在说话都不切镜头；着火时正放着的也马上还回来
#[test]
fn stays_out_of_the_way() {
    let idle = Input::default();
    let mut g = island("danger");
    g.story.done.push("q4".into());
    run(&mut g, HZ, &idle);
    assert_eq!(g.reel(), None, "人在南滩，不该切到铁匠铺");
    put(&mut g, 30.0, -1.0);
    g.me.state.burn = 0.8;
    g.story.active.insert("q5".into(), 0.0);
    run(&mut g, HZ, &idle);
    assert_eq!(g.reel(), None, "身上着着火还切镜头");
    g.me.state = Default::default();
    g.roll(Reel::Cast);
    run(&mut g, 0.3, &idle);
    assert!(g.reel().is_some());
    g.me.state.burn = 0.8;
    run(&mut g, HZ, &idle);
    assert_eq!(g.reel(), None, "着火了镜头还不还");
}
/// 一醒来就能走，不用等镜头放完；不动就慢慢坐起来
#[test]
fn wakes_on_the_beach() {
    let mut g = fresh("wake");
    let idle = Input::default();
    run(&mut g, 0.8, &idle);
    let head = g.me.hero.mouth.0.y;
    assert!(head < g.me.pos.y - 0.2, "没有躺在沙滩上");
    assert!(g.view().eye.y < g.me.pos.y + 0.6);
    run(&mut g, 4.8, &idle);
    assert!(g.me.hero.mouth.0.y > g.me.pos.y + 0.2, "没有站起来");
    let mut g = fresh("hurry");
    run(&mut g, 0.3, &idle);
    let from = g.me.pos;
    run(&mut g, 1.2, &Input { fwd: 1.0, ..idle });
    assert!(from.distance(g.me.pos) > 1.5, "刚醒来走不动");
    assert!(g.cam.waking().is_none() && !g.me.hero.ail.down(), "人都走了还在放开场");
}
/// 结局也能跳到出字，再按一下回到岛上；灯塔用火点亮的，之后也一直亮着
#[test]
fn ending_can_be_skipped() {
    let mut g = island("ending");
    put(&mut g, 1.0, 63.0);
    let (idle, press) = (Input::default(), Input { take: true, ..Default::default() });
    g.story.ending = Some(0.0);
    run(&mut g, 1.0, &idle);
    assert!(far(&g) > 6.0);
    run(&mut g, HZ, &press);
    assert!(g.story.ending.is_some_and(|t| (9.0..9.2).contains(&t)), "{:?}", g.story.ending);
    run(&mut g, 0.1, &idle);
    run(&mut g, HZ, &press);
    run(&mut g, 0.5, &idle);
    assert!(g.story.ending.is_some_and(|t| t > 900.0) && far(&g) < 7.0, "没有回到岛上");
}
