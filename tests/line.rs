//! 长线风筝：在桩子跟前按一下 E 拿住线，风就把人吊起来；按住右键放绳子、左键收绳子，再按 E 松手。
//! 解开地绳的一路被拖着跑，离不了地。自动玩家只用真人也有的按键：走过去、对准、E、G、鼠标左右键。
use engine::base::math::*;
use engine::world::soft::Knot;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn pay() -> Input {
    Input { rmb: true, ..Default::default() }
}
fn reel() -> Input {
    Input { lmb: true, ..Default::default() }
}
/// (在实验场, 木桩的东北坐标, 风往哪边吹)
const POSTS: [(bool, Vec2, Vec3); 2] = [(true, vec2(-7.0, -19.0), Vec3::NEG_X), (false, vec2(20.0, 24.0), Vec3::NEG_Z)];

fn go(g: &mut Game, secs: f32, i: Input) {
    (0..(secs / DT) as usize).for_each(|_| g.update(&i, DT));
}
fn tap(g: &mut Game, i: Input) {
    g.update(&i, DT);
    go(g, 0.3, Input::default());
}
fn look(g: &mut Game, p: Vec3) {
    let to = p - g.me.eye();
    (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
}
/// 站到木桩上风一边两米，对准桩子
fn stand((lab, at, wind): (bool, Vec2, Vec3)) -> (Game, Vec3) {
    let mut g = if lab { Game::lab(false) } else { let mut g = Game::new(false); g.start_new(); g };
    let p = vec3(at.x, 0.0, -at.y) - wind * 1.8;
    g.me.pos = p.with_y(g.sim.ground(p.x, p.z) + 0.95);
    g.update(&Input { camera: true, ..Default::default() }, DT);
    go(&mut g, 4.0, Input::default());
    let post = vec3(at.x, g.sim.ground(at.x, -at.y) + 0.3, -at.y);
    // 不用对准桩子，脸朝着它、平视就行
    g.me.yaw = (wind.x * -1.0).atan2(-wind.z);
    g.me.pitch = 0.0;
    (g, post)
}
fn high(g: &Game) -> f32 {
    g.hoist().map_or(0.0, |h| h.0)
}
fn hurt(g: &Game) -> f32 {
    g.me.hero.ail.now.hurt
}
fn take(g: &mut Game) {
    tap(g, Input { take: true, ..Default::default() });
}
/// 按一下拿住线，什么都不按就离地三米以上；再按着右键放绳子，直到升到 up 米。返回用了几秒
fn rise(g: &mut Game, up: f32) -> f32 {
    take(g);
    assert!(g.hoist().is_some(), "没拿住线");
    assert!(g.hoist().unwrap().1 > 0.0, "地绳没系上");
    let mut t = 0.0;
    while high(g) < up && t < 40.0 {
        g.update(&if high(g) < 3.0 { Input::default() } else { pay() }, DT);
        t += DT;
    }
    assert!(high(g) >= up, "四十秒了才离地 {:.1} 米，拉力 {:?}", high(g), g.hoist());
    t
}
/// 拴好、升起来、半空停一阵、收绳子落地，一点没伤着
fn up_and_down(spot: (bool, Vec2, Vec3)) {
    let (mut g, post) = stand(spot);
    let was = hurt(&g);
    let t = rise(&mut g, 6.0);
    // 什么都不按，也稳稳吊着
    let mut low = f32::MAX;
    for _ in 0..15 * 60 {
        g.update(&Input::default(), DT);
        low = low.min(high(&g));
    }
    println!("{t:.0} 秒升到 6 米，停十五秒里最低 {low:.1}");
    assert!(low > 3.0, "半空里掉到 {low:.1} 米");
    // 按着左键往下降，再按右键又上去
    let top = high(&g);
    go(&mut g, 3.5, reel());
    let mid = high(&g);
    assert!(mid < top - 1.5, "按着左键没降下来：{top:.1} 到 {mid:.1}");
    go(&mut g, 5.0, pay());
    assert!(high(&g) > mid + 1.0, "按着右键没升上去：{mid:.1} 到 {:.1}", high(&g));
    look(&mut g, post + vec3(0.0, 0.0, -80.0));
    // 按 E：有滑翔布的当场松手、张开飘下来，没有的顺着绳子收下来，落了地才松手
    take(&mut g);
    assert_eq!(g.flight().open, spot.0, "有没有张开滑翔布");
    let mut t = 0.0;
    while (g.hoist().is_some() || !g.me.grounded) && t < 40.0 {
        // 飘着的往北飞出风口，那边是平地
        g.update(&Input { fwd: spot.0 as u32 as f32, ..Default::default() }, DT);
        t += DT;
    }
    go(&mut g, 2.0, Input::default());
    println!("{t:.0} 秒落地，离桩子 {:.1} 米，伤 {:.2}", (g.me.pos - post).with_y(0.0).length(), hurt(&g) - was);
    assert!(g.hoist().is_none() && t < 15.0, "{t:.0} 秒没落地");
    assert!(hurt(&g) <= was + 0.01, "摔伤了 {:.2}", hurt(&g) - was);
    assert!(spot.0 || (g.me.pos - post).with_y(0.0).length() < 10.0);
    // 线系回桩子上，或者绊在桩子跟前的地上，还能再来一回
    go(&mut g, 4.0, Input::default());
    let low = |g: &Game| g.sim.strands().iter().filter_map(|s| g.sim.ends(s.id)).map(|[a, b]| (a.1, b.1)).map(|(a, b)| if a.y < b.y { (a, b) } else { (b, a) }).filter(|e| e.1.y - e.0.y > 6.0).map(|e| e.0).min_by(|a, b| a.distance(post).total_cmp(&b.distance(post)));
    let end = low(&g).expect("风筝掉下来了");
    println!("线头离桩子 {:.1} 米", end.distance(post));
    assert!(end.distance(post) < 10.0);
    let back = end - spot.2 * 1.5;
    g.me.pos = back.with_y(g.sim.ground(back.x, back.z) + 0.95);
    go(&mut g, 0.5, Input::default());
    look(&mut g, post);
    take(&mut g);
    assert!(g.hoist().is_some(), "落地以后拿不起线了");
}
#[test]
fn staked_you_rise_in_the_lab() {
    up_and_down(POSTS[0]);
}
#[test]
fn staked_you_rise_on_the_island() {
    up_and_down(POSTS[1]);
}
#[test]
fn unstaked_you_are_dragged() {
    let (mut g, _) = stand(POSTS[0]);
    let (was, from) = (hurt(&g), g.me.pos);
    take(&mut g);
    // 解开地绳
    tap(&mut g, Input { tie: true, ..Default::default() });
    assert!(g.hoist().unwrap().1 == 0.0, "地绳没解开");
    let mut top = 0.0f32;
    for _ in 0..12 * 60 {
        g.update(&Input::default(), DT);
        top = top.max(high(&g));
    }
    let far = (g.me.pos - from).with_y(0.0).length();
    println!("不拴地：最高 {top:.1} 米，被拖了 {far:.1} 米");
    assert!(top < 1.5 && far > 2.0, "最高 {top:.1}，拖了 {far:.1}");
    take(&mut g);
    assert!(g.hoist().is_none() && hurt(&g) <= was + 0.01);
}
/// 半空里自动存档：手上照旧拿着；读回来人站在地上，风筝拴在桩上
#[test]
fn saving_in_the_air() {
    let (mut g, _) = stand(POSTS[1]);
    let dir = std::env::temp_dir().join(format!("lulu-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    g.save_path = dir.join("line.sav").to_string_lossy().into_owned();
    rise(&mut g, 4.0);
    let was = g.hoist().unwrap();
    g.save_now();
    let now = g.hoist().expect("一存档就松了手");
    assert!((now.0 - was.0).abs() < 0.01 && (now.1 - was.1).abs() < 0.01);
    go(&mut g, 3.0, Input::default());
    assert!(high(&g) > 2.0, "存完档掉到 {:.1} 米", high(&g));
    g.save_now();
    let mut b = Game::new(false);
    b.save_path = g.save_path.clone();
    b.resume();
    let was = hurt(&g);
    go(&mut b, 3.0, Input::default());
    assert!(b.hoist().is_none() && b.me.grounded && hurt(&b) <= was + 0.01, "读档以后摔了 {:.2}", hurt(&b) - was);
    assert!(b.sim.strands().iter().filter(|s| b.sim.length(s.id) > 15.0).count() == 4, "读档以后风筝线不见了");
}
/// 松开线让风吹到世界边上：不会顶着看不见的墙一直往上升
#[test]
fn the_edge_is_no_kite_string() {
    let (mut g, _) = stand(POSTS[0]);
    take(&mut g);
    go(&mut g, 9.0, pay());
    take(&mut g);
    let (mut top, mut end) = (0.0f32, 0.0);
    for _ in 0..60 {
        go(&mut g, 1.0, Input::default());
        end = g.flight().high;
        top = top.max(end);
    }
    println!("最高离地 {top:.0} 米，一分钟后 {end:.1} 米，在 {:?}", g.me.pos);
    assert!(top < 45.0 && end < 3.0, "最高 {top}，一分钟后还在 {end}，{:?}", g.me.pos);
}
/// 长绳斜着拉过一屋子东西：隔得远的不逐点去比，算得还是快。绳子贴着谁、停在哪和逐点比一样
#[test]
fn long_ropes_over_clutter_are_cheap() {
    let mut g = Game::lab(false);
    go(&mut g, 3.0, Input::default());
    let rope = g.sim.strands()[0].mat;
    for (a, b) in [((-14.0, 20.0), (8.0, 6.0)), ((-20.0, 10.0), (4.0, 0.0)), ((-10.0, 22.0), (12.0, 8.0)), ((-14.0, 14.0), (12.0, 14.0))] {
        let p = |q: (f32, f32), y| vec3(q.0, g.sim.ground(q.0, q.1) + y, q.1);
        let (a, b) = (p(a, 6.0), p(b, 0.1));
        g.sim.tie_with(rope, Knot { part: None, at: a }, Knot { part: None, at: b }, a.distance(b).min(29.0) + 0.3).unwrap();
    }
    // 取最快的一秒，免得旁边别的检查抢了处理器
    let ms = (0..4).map(|_| {
        engine::base::meter::take();
        go(&mut g, 1.0, Input::default());
        engine::base::meter::take().iter().find(|x| x.0.contains("绳布")).map_or(f32::MAX, |x| x.1) / 60.0
    }).fold(f32::MAX, f32::min);
    println!("四根长绳，一步 {ms:.2} 毫秒");
    assert!(ms < 3.0, "{ms:.2}");
}
