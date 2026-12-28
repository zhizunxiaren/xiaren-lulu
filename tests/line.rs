//! 长线风筝：拿住线，把自己拴在地上，风就把人吊起来；不拴地的一路被拖着跑。
//! 自动玩家只用真人也有的按键：走过去、对准、E、G、W、S。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
/// (在实验场, 木桩的东北坐标)
const POSTS: [(bool, Vec2); 1] = [(true, vec2(-7.0, -19.0))];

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
fn stand(lab: bool, at: Vec2) -> (Game, Vec3) {
    let mut g = if lab { Game::lab(false) } else { let mut g = Game::new(false); g.start_new(); g };
    let w = g.sim.wind_at(vec3(at.x, 3.0, -at.y));
    let up = -w.with_y(0.0).normalize();
    let p = vec3(at.x, 0.0, -at.y) + up * 1.8;
    g.me.pos = p.with_y(g.sim.ground(p.x, p.z) + 0.95);
    g.update(&Input { camera: true, ..Default::default() }, DT);
    go(&mut g, 4.0, Input::default());
    let k = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.pos(*i).distance(p) < 25.0).max_by(|a, b| g.sim.pos(*a).y.total_cmp(&g.sim.pos(*b).y)).unwrap();
    println!("风筝 {} 公斤 {:.1} 在 {:.1?}", g.sim.ents[g.sim.parts[k].ent].title, g.sim.body_mass(k), g.sim.pos(k) - p);
    let post = vec3(at.x, g.sim.ground(at.x, -at.y) + 0.3, -at.y);
    look(&mut g, post);
    (g, post)
}
fn high(g: &Game) -> f32 {
    g.hoist().map_or(0.0, |h| h.0)
}
#[test]
fn staked_you_rise() {
    for (lab, at) in POSTS {
        let (mut g, post) = stand(lab, at);
        println!("风 {:.1?}", g.sim.wind_at(g.me.pos));
        tap(&mut g, Input { take: true, ..Default::default() });
        assert!(g.hoist().is_some(), "没拿住线");
        look(&mut g, post);
        tap(&mut g, Input { tie: true, ..Default::default() });
        println!("拴好 {:?}", g.hoist());
        let (mut top, mut up) = (0.0f32, 0);
        for k in 0..40 * 60 {
            g.update(&Input { fwd: if high(&g) > 0.3 { 1.0 } else { 0.0 }, ..Default::default() }, DT);
            top = top.max(high(&g));
            up += (high(&g) > 0.5) as i32;
            if k % 120 == 0 { println!("{} 秒 离地地绳拉力 {:.1?} 人 {:.1?} 速 {:.1?} 绳 {} 调 {:.2} 风筝处 {:.1?} 头 {:.2}", k / 60, g.hoist(), (g.me.pos - post).to_array(), g.me.vel.to_array(), g.sim.strands().len(), g.trimmed(), kite_at(&g, post), nose(&g, post)); }
        }
        println!("最高 {top:.1}，在空中 {:.0}%", up as f32 / 24.0);
        tap(&mut g, Input { take: true, ..Default::default() });
        let mut t = 0.0;
        while g.hoist().is_some() && t < 30.0 {
            g.update(&Input::default(), DT);
            t += DT;
            if (t * 60.0) as i32 % 120 == 0 { println!("下 {t:.0} {:.1?}", g.hoist()); }
        }
        go(&mut g, 2.0, Input::default());
        println!("收了 {t:.1} 秒，人 {:.1?} 伤 {:.2} 绳 {}", (g.me.pos - post).to_array(), g.me.hero.ail.now.hurt, g.sim.strands().len());
        assert!(top > 5.0 && t < 20.0 && g.me.hero.ail.now.hurt < 0.1);
    }
}
#[test]
fn unstaked_you_are_dragged() {
    for (lab, at) in POSTS {
        let (mut g, post) = stand(lab, at);
        tap(&mut g, Input { take: true, ..Default::default() });
        let mut top = 0.0f32;
        for k in 0..12 * 60 {
            g.update(&Input::default(), DT);
            top = top.max(high(&g));
            if k % 60 == 0 { println!("{} 秒 {:.1?} 人 {:.1?}", k / 60, g.hoist(), (g.me.pos - post).to_array()); }
        }
        println!("不拴地 最高 {top:.1}");
        tap(&mut g, Input { take: true, ..Default::default() });
        println!("松手 {:?} 伤 {:.2}", g.hoist(), g.me.hero.ail.now.hurt);
    }
}
fn top(g: &Game, post: Vec3) -> usize {
    (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].title == "长线大风筝" && g.sim.pos(*i).y > post.y + 5.0).min().unwrap_or(0)
}
fn kite_at(g: &Game, post: Vec3) -> [f32; 3] { (g.sim.pos(top(g, post)) - post).to_array() }
fn nose(g: &Game, post: Vec3) -> f32 { let i = top(g, post); let k = g.sim.pose(i).rotation * Vec3::X; (-k.y).asin().to_degrees() }
