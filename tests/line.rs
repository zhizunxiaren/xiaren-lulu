//! 长线风筝：拿住线，把自己拴在地上，风就把人吊起来；不拴地的一路被拖着跑。
//! 自动玩家只用真人也有的按键：走过去、对准、E、G、W、S。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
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
    look(&mut g, post);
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
/// 拿住线、拴好，按着 W 放绳子，直到升到 up 米。返回用了几秒
fn rise(g: &mut Game, post: Vec3, up: f32) -> f32 {
    take(g);
    assert!(g.hoist().is_some(), "没拿住线");
    look(g, post);
    tap(g, Input { tie: true, ..Default::default() });
    assert!(g.hoist().unwrap().1 > 0.0, "没拴上");
    let mut t = 0.0;
    while high(g) < up && t < 40.0 {
        g.update(&Input { fwd: 1.0, ..Default::default() }, DT);
        t += DT;
    }
    assert!(high(g) >= up, "四十秒了才离地 {:.1} 米，拉力 {:?}", high(g), g.hoist());
    t
}
/// 拴好、升起来、半空停一阵、收绳子落地，一点没伤着
fn up_and_down(spot: (bool, Vec2, Vec3)) {
    let (mut g, post) = stand(spot);
    let was = hurt(&g);
    let t = rise(&mut g, post, 6.0);
    // 什么都不按，也稳稳吊着
    let mut low = f32::MAX;
    for _ in 0..15 * 60 {
        g.update(&Input::default(), DT);
        low = low.min(high(&g));
    }
    println!("{t:.0} 秒升到 6 米，停十五秒里最低 {low:.1}");
    assert!(low > 3.0, "半空里掉到 {low:.1} 米");
    // 按着 S 往下降，再按 W 又上去
    let top = high(&g);
    go(&mut g, 3.5, Input { fwd: -1.0, ..Default::default() });
    let mid = high(&g);
    assert!(mid < top - 1.5, "按着 S 没降下来：{top:.1} 到 {mid:.1}");
    go(&mut g, 5.0, Input { fwd: 1.0, ..Default::default() });
    assert!(high(&g) > mid + 1.0, "按着 W 没升上去：{mid:.1} 到 {:.1}", high(&g));
    // 按 E：先收绳子，落了地才松手
    take(&mut g);
    let mut t = 0.0;
    while g.hoist().is_some() && t < 20.0 {
        g.update(&Input::default(), DT);
        t += DT;
    }
    go(&mut g, 2.0, Input::default());
    println!("{t:.0} 秒落地，离桩子 {:.1} 米，伤 {:.2}", (g.me.pos - post).with_y(0.0).length(), hurt(&g) - was);
    assert!(g.hoist().is_none() && t < 15.0, "二十秒没落地");
    assert!(hurt(&g) <= was + 0.01, "摔伤了 {:.2}", hurt(&g) - was);
    assert!((g.me.pos - post).with_y(0.0).length() < 10.0);
    // 线系回了桩子，还能再来一回
    go(&mut g, 4.0, Input::default());
    let back = post + (g.me.pos - post).with_y(0.0).normalize_or(-spot.2) * 1.5;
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
    let (mut g, post) = stand(POSTS[1]);
    let dir = std::env::temp_dir().join(format!("lulu-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    g.save_path = dir.join("line.sav").to_string_lossy().into_owned();
    rise(&mut g, post, 4.0);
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
