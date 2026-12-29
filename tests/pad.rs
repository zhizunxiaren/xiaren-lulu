//! 手柄：每个键做该做的事，画面上写的键名跟着换。
use engine::base::math::*;
use engine::host::pad::*;
use lulu::game::{Game, Input, Mode};

const DT: f32 = 1.0 / 60.0;
fn lab() -> Game {
    let mut g = Game::new(false);
    g.start_lab();
    g.update(&Input::default(), DT);
    g
}
fn step(g: &mut Game, s: State) -> Input {
    let mut i = Input::default();
    g.pad(&s, &mut i, 1080.0, DT);
    g.update(&i, DT);
    i
}
fn hold(held: u32) -> State {
    State { held, ..Default::default() }
}
fn words(g: &mut Game) -> String {
    g.worded("左键抓起东西，按 E 说话，W A S D 走动，按住空格，数字键换工具，按 Esc")
}
#[test]
fn walks_looks_jumps_and_runs() {
    let mut g = lab();
    let (at, yaw) = (g.me.pos, g.me.yaw);
    // 推到底和按着 W 一样快，推一半走得慢
    for _ in 0..60 {
        step(&mut g, State { left: vec2(0.0, 1.0), ..Default::default() });
    }
    let full = g.me.pos.distance(at);
    let at = g.me.pos;
    for _ in 0..60 {
        step(&mut g, State { left: vec2(0.0, 0.5), ..Default::default() });
    }
    let half = g.me.pos.distance(at);
    assert!(full > 3.0 && half > 0.8 && half < full * 0.7, "推到底 {full}，推一半 {half}");
    // 摇杆松着的微微晃动不算
    let i = step(&mut g, State { left: vec2(0.08, -0.05), right: vec2(0.05, 0.05), ..Default::default() });
    assert!(i.fwd == 0.0 && i.side == 0.0 && i.look == Vec2::ZERO);
    // 往右推就往右看
    for _ in 0..20 {
        step(&mut g, State { right: vec2(1.0, 0.0), ..Default::default() });
    }
    assert!(g.me.yaw < yaw - 0.6, "往右推没往右转：{yaw} -> {}", g.me.yaw);
    let i = step(&mut g, hold(NORTH | SOUTH | WEST | R1));
    assert!(i.jump && i.run && i.lmb && i.lmb_down && i.rmb && i.rmb_down && !i.take);
    // 一直按着，“刚按下”只算一次
    let i = step(&mut g, hold(WEST | R1));
    assert!(i.lmb && !i.lmb_down && i.rmb && !i.rmb_down);
}
#[test]
fn picks_tools_and_opens_pages() {
    let mut g = lab();
    let was = g.me.tool;
    step(&mut g, hold(RIGHT));
    step(&mut g, hold(0));
    assert!(g.me.tool != was, "十字键没换工具");
    step(&mut g, hold(LEFT));
    step(&mut g, hold(0));
    assert_eq!(g.me.tool, was);
    // 暂停，下面的键退回去；打开页面时左摇杆推的是光标，人不动
    step(&mut g, hold(START));
    step(&mut g, hold(0));
    assert!(g.free());
    let mut i = Input::default();
    let go = g.pad(&State { left: vec2(1.0, 0.0), ..Default::default() }, &mut i, 1080.0, DT);
    assert!(go.x > 5.0 && i.side == 0.0);
    let i = step(&mut g, hold(EAST));
    assert!(i.lmb_down && !i.take, "页面上右边的键是点下去");
    step(&mut g, hold(0));
    step(&mut g, hold(SOUTH));
    assert!(!g.free() && g.mode == Mode::Lab, "没退回去");
}
#[test]
fn camera_turns_behind_in_one_press() {
    let mut g = lab();
    for _ in 0..40 {
        g.update(&Input { side: 1.0, ..Default::default() }, DT);
    }
    // 人朝右边走了一阵，镜头偏在一旁。按一下，四分之一秒里转到身后、放平
    g.me.pitch = -0.9;
    let want = g.me.hero.yaw;
    step(&mut g, hold(L2));
    let mut most = 0.0f32;
    for _ in 0..16 {
        let was = g.me.yaw;
        step(&mut g, hold(L2));
        most = most.max((g.me.yaw - was).abs());
    }
    let off = (g.me.yaw - want + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    assert!(off.abs() < 0.1 && (g.me.pitch + 0.2).abs() < 0.05, "还差 {off}，俯角 {}", g.me.pitch);
    assert!(most < 0.6, "一帧里跳了 {most}");
}
#[test]
fn words_follow_the_pad() {
    let mut g = lab();
    assert_eq!(words(&mut g), "左键抓起东西，按 E 说话，W A S D 走动，按住空格，数字键换工具，按 Esc");
    step(&mut g, hold(DOWN));
    step(&mut g, hold(0));
    assert_eq!(words(&mut g), "X 抓起东西，按 B 说话，左摇杆走动，按住 Y，十字键左右换工具，按菜单键");
    step(&mut g, State { make: Make::Nintendo, ..hold(NORTH) });
    assert_eq!(words(&mut g), "Y 抓起东西，按 A 说话，左摇杆走动，按住 X，十字键左右换工具，按加号键");
    g.hands_off();
    assert!(words(&mut g).starts_with("左键"));
}
/// 隔空手照王国之泪的键：左肩键打开，右边的键抓、粘，按住右肩键再按十字键转，下面的键收起
#[test]
fn far_hand_follows_the_same_buttons() {
    let mut g = lab();
    step(&mut g, hold(L1));
    step(&mut g, hold(0));
    assert!(g.reaching());
    assert_eq!(g.worded("左键 抓起来　E 拆开　X 收起"), "B 抓起来　X 拆开　A 收起");
    let i = step(&mut g, hold(EAST));
    assert!(i.lmb_down && !i.take);
    let i = step(&mut g, hold(R1 | RIGHT));
    assert!(i.rmb && i.side == 1.0 && i.tool.is_none());
    let i = step(&mut g, hold(UP));
    assert!(i.wheel > 0.0 && !i.bag);
    step(&mut g, hold(0));
    step(&mut g, hold(SOUTH));
    step(&mut g, hold(0));
    assert!(!g.reaching());
    // 系绳子挪到了左摇杆上；见闻本从背包页翻过去
    assert!(step(&mut g, hold(L3)).tie);
    step(&mut g, hold(0));
    step(&mut g, hold(UP));
    step(&mut g, hold(0));
    assert!(g.front.packing && !g.front.reading);
    step(&mut g, hold(WEST));
    assert!(g.front.packing && g.front.reading, "没翻到见闻本");
}
