//! 烧水：石灶上带嘴的铁壶喷白汽，喷汽小车自己跑，没嘴的铁罐憋炸。
//! 自动玩家和真人一样走到跟前，拿火喷着，再退开；实验场和灰湾岛各来一遍。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;

fn game(lab: bool) -> Game {
    if lab {
        return Game::lab(false);
    }
    let mut g = Game::new(false);
    g.start_new();
    g.story.tools[2] = true;
    g
}
/// 站到 at 南边 far 米，等四周摆好。返回那只装水的罐子
fn stand(g: &mut Game, at: Vec2, far: f32) -> usize {
    let z = -at.y + far;
    g.me.pos = vec3(at.x, g.sim.ground(at.x, z) + 0.95, z);
    // 第一人称，准星在眼前，瞄哪打哪
    (0..300).for_each(|k| g.update(&Input { camera: k == 0, ..Default::default() }, DT));
    (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].mix.is_some() && flat(g, *i, at) < 0.7).expect("罐子不在")
}
fn flat(g: &Game, i: usize, at: Vec2) -> f32 {
    let p = g.sim.pos(i);
    vec2(p.x - at.x, p.z + at.y).length()
}
fn hurt(g: &Game) -> f32 {
    g.me.hero.ail.now.hurt
}
/// 对着柴、炭喷火，着了就停。返回喷了几秒
fn light(g: &mut Game, at: Vec2) -> f32 {
    let fuel: Vec<usize> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && flat(g, *i, at) < 0.7 && matches!(g.sim.lib().get(g.sim.parts[*i].mat).name.as_str(), "wood" | "charcoal" | "straw")).collect();
    assert!(!fuel.is_empty(), "底下没有柴");
    for k in 0..900 {
        let near = fuel.iter().copied().filter(|i| g.sim.parts[*i].alive).min_by(|a, b| g.sim.pos(*a).distance(g.me.pos).total_cmp(&g.sim.pos(*b).distance(g.me.pos))).unwrap();
        if fuel.iter().any(|i| g.sim.parts[*i].burning) {
            return k as f32 * DT;
        }
        let to = g.sim.pos(near) - g.me.eye();
        (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
        g.update(&Input { tool: (k == 0).then_some(2), lmb: true, lmb_down: k == 0, ..Default::default() }, DT);
    }
    for i in &fuel { println!("{} {:.0} 度 在 {:.2?} 活 {}", g.sim.lib().get(g.sim.parts[*i].mat).name, g.sim.parts[*i].t, g.sim.pos(*i), g.sim.parts[*i].alive); }
    println!("人 {:.2?} 眼 {:.2?} 工具 {}", g.me.pos, g.me.eye(), g.me.tool);
    panic!("喷了十五秒还没点着");
}
fn trace(g: &Game, was: &mut f32, t: f32) {
    let a = &g.me.hero.ail.now;
    if a.hurt > *was + 0.01 {
        println!("  {t:.1} 秒 伤 {:.2} 人在 {:.1?} {:?}", a.hurt, g.me.pos, a);
        *was = a.hurt;
    }
}
/// 倒退着走开，再看它烧 secs 秒，每帧叫一次 see，返回真就停
fn back_off(g: &mut Game, secs: f32, mut see: impl FnMut(&Game, f32) -> bool) -> Option<f32> {
    let mut was = g.me.hero.ail.now.hurt;
    for k in 0..(secs / DT) as usize {
        let t = k as f32 * DT;
        trace(g, &mut was, t);
        g.update(&Input { fwd: if t < 1.5 { -1.0 } else { 0.0 }, ..Default::default() }, DT);
        if see(g, t) {
            return Some(t);
        }
    }
    None
}
const HURT: f32 = 0.3;
/// (在实验场, 东北坐标)
const KETTLE: [(bool, Vec2); 2] = [(true, vec2(19.0, 3.4)), (false, vec2(23.0, -13.5))];
const CAN: [(bool, Vec2); 2] = [(true, vec2(24.0, 3.4)), (false, vec2(27.2, -15.6))];
const CART: [(bool, Vec2); 2] = [(true, vec2(16.2, -0.6)), (false, vec2(22.0, -5.6))];

/// 铁壶：喷汽，一直有后劲，不炸，也不从灶上掉下来
#[test]
fn the_kettle_whistles() {
    for (lab, at) in KETTLE {
        let mut g = game(lab);
        let i = stand(&mut g, at, 2.6);
        let had = hurt(&g);
        let lit = light(&mut g, at);
        let (mut long, mut near, mut hurt, from) = (0.0, 0.0f32, 0.0f32, g.sim.pos(i));
        let mut off = 0.0f32;
        let first = back_off(&mut g, 45.0, |g, _| {
            hurt = hurt.max(g.me.hero.ail.now.hurt - had);
            if let Some((p, most)) = g.sim.pressure(i) {
                near = near.max(p / most);
            }
            if g.sim.jets().iter().any(|j| j.part == i && j.force > 15.0) {
                long += DT;
                off = off.max(g.sim.pos(i).distance(from));
            }
            false
        });
        println!("实验场 {lab}：喷火 {lit:.1} 秒点着，喷汽 {long:.0} 秒，最憋的时候到撑破的 {near:.2}，挪了 {off:.2}，伤 {hurt:.2}");
        assert!(first.is_none() && g.sim.happened.contains("jet") && !g.sim.happened.contains("burst"));
        assert!(long > 20.0 && near < 0.75, "喷 {long:.1} 秒，憋到 {near:.2}");
        assert!(off < 0.3 && hurt < HURT, "挪了 {off:.2} 米，伤 {hurt:.2}");
    }
}
/// 小车：水一开就往前跑，跑得出去也停得下来
#[test]
fn the_cart_runs_on_steam() {
    for (lab, at) in CART {
        let mut g = game(lab);
        let i = stand(&mut g, at, 2.6);
        let from = g.sim.pos(i);
        let lit = light(&mut g, at);
        let (mut fast, mut far) = (0.0f32, 0.0f32);
        back_off(&mut g, 60.0, |g, _| {
            fast = fast.max(g.sim.phys.bodies[g.sim.parts[i].body].linvel().length());
            far = far.max(g.sim.pos(i).x - from.x);
            false
        });
        let up = (g.sim.pose(i).rotation * Vec3::Y).y;
        println!("实验场 {lab}：喷火 {lit:.1} 秒点着，最快 {fast:.1} 米每秒，跑出 {far:.1} 米，立着 {up:.2}");
        assert!(g.sim.happened.contains("jet_run") && !g.sim.happened.contains("burst"), "{:?}", g.sim.happened);
        assert!(far > 6.0 && far < 14.0 && fast > 1.0 && up > 0.8, "跑了 {far:.1} 米，最快 {fast:.1}，{up:.2}");
    }
}
/// 没嘴的罐：憋炸。点着就退开的人来得及，也不受伤
#[test]
fn the_sealed_can_bursts() {
    for (lab, at) in CAN {
        let mut g = game(lab);
        let i = stand(&mut g, at, 2.6);
        let had = hurt(&g);
        let lit = light(&mut g, at);
        let mut hurt = 0.0f32;
        let mut warned = 0.0;
        let t = back_off(&mut g, 60.0, |g, _| {
            if g.sim.pressure(i).is_some_and(|(p, most)| p > most * 0.4) {
                warned += DT;
            }
            g.sim.happened.contains("burst")
        }).expect("一分钟了还没炸");
        back_off(&mut g, 4.0, |g, _| {
            hurt = hurt.max(g.me.hero.ail.now.hurt - had);
            false
        });
        println!("实验场 {lab}：喷火 {lit:.1} 秒点着，{t:.1} 秒后炸，炸前鼓了 {warned:.1} 秒，伤 {hurt:.2}");
        assert!(t > 2.0 && warned > 0.15, "{t:.1} 秒就炸，只鼓了 {warned:.2} 秒");
        assert!(hurt < HURT, "退开了还伤 {hurt:.2}");
    }
}
/// 烧到一半把火浇灭，汽凉回水，就不炸了
#[test]
fn water_saves_the_can() {
    let (lab, at) = CAN[0];
    let mut g = game(lab);
    let i = stand(&mut g, at, 2.6);
    light(&mut g, at);
    for k in 0..600 {
        let to = vec3(at.x, g.sim.ground(at.x, -at.y) + 0.25, -at.y) - g.me.eye();
        (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
        g.story.tools[3] = true;
        g.update(&Input { tool: (k == 0).then_some(3), lmb: true, lmb_down: k == 0, ..Default::default() }, DT);
    }
    back_off(&mut g, 20.0, |_, _| false);
    println!("压 {:?}", g.sim.pressure(i));
    assert!(!g.sim.happened.contains("burst") && g.sim.pressure(i).is_some_and(|(p, _)| p < 1.4e5), "浇灭了还是炸");
}

/// 灶里散放的柴草，刚摆出来不能算房子塌了
#[test]
fn nothing_collapses_at_the_start() {
    let mut g = game(true);
    (0..240).for_each(|_| g.update(&Input::default(), DT));
    let odd: Vec<_> = g.sim.happened.iter().filter(|h| h.as_str() != lulu::story::GLIDE).collect();
    assert!(odd.is_empty(), "{odd:?}");
}
/// 一直按着喷，喷过了头：有嘴的壶和小车只是喷得更猛，不会当面炸开。垫在底下的柴烧断了也不算壶裂了
#[test]
fn too_much_fire_only_whistles() {
    for (at, name) in [(KETTLE[1].1, "壶"), (CART[1].1, "小车")] {
        for secs in [2.0, 6.0] {
            let mut g = game(false);
            let i = stand(&mut g, at, 2.6);
            light(&mut g, at);
            let (mut near, mut hot, mut most_p) = (0.0f32, 0.0f32, 0.0f32);
            for k in 0..2400 {
                let hold = k as f32 * DT < secs;
                if hold {
                    let to = vec3(at.x, g.sim.ground(at.x, -at.y) + 0.25, -at.y) - g.me.eye();
                    (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
                }
                g.update(&Input { lmb: hold, ..Default::default() }, DT);
                near = near.max(g.sim.pressure(i).map_or(0.0, |(p, most)| p / most));
                // 烧干了就没有沸点这回事了
                if g.sim.parts[i].mix.as_ref().is_some_and(|x| x.mass() > 0.05) {
                    hot = hot.max(g.sim.parts[i].t);
                }
                most_p = most_p.max(g.sim.pressure(i).map_or(0.0, |p| p.0));
            }
            let boil = g.sim.lib().boils_at(g.sim.lib().find("water").unwrap(), most_p);
            println!("{name} 多喷 {secs} 秒：最憋的时候到撑破的 {near:.2}，{:.1} 个大气压，水最烫 {hot:.0} 度，那时的沸点 {boil:.0} 度", most_p / 101325.0);
            assert!(hot < boil + 5.0, "水比沸点还烫：{hot:.0} 度，{boil:.0} 度");
            assert!(g.sim.happened.contains("jet") && !g.sim.happened.contains("burst") && near < 0.9, "{near:.2}");
        }
    }
}
