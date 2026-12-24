//! 身体状况：火、水、冷、电、烟落到人身上会怎样，怎么自救，村民和动物会不会自己想办法。
use engine::base::math::*;
use engine::world::sim::DT;
use engine::world::touch::Touch;
use lulu::body::{water_near, Body, Pang};
use lulu::game::{Game, Input};
use lulu::people::Mood;

fn island(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-body-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.story.tools = [true, true, true, true, true, true, false];
    g
}
fn put(g: &mut Game, x: f32, y: f32) {
    let at = |g: &Game| vec3(x, g.sim.ground(x, -y) + 0.95, -y);
    g.me.pos = at(g);
    g.sim.arrive(g.me.pos);
    g.me.pos = at(g);
    g.me.vel = Vec3::ZERO;
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
/// 同样的处境待 s 秒，返回这期间出过的事
fn stay(g: &Game, b: &mut Body, t: Touch, s: f32) -> Vec<Pang> {
    (0..(s / DT) as usize).filter_map(|_| b.step(&t, g.sim.lib(), 1.7, DT)).collect()
}
fn mild() -> Touch {
    Touch { air: 15.0, ..Default::default() }
}

/// 日常的事都不碍事：淋雨、走近营火、一步跨过火堆
#[test]
fn everyday_things_do_not_bother() {
    let g = Game::new(false);
    let mut b = Body::default();
    assert_eq!(stay(&g, &mut b, Touch { rain: 1.0, air: 6.0, ..mild() }, 600.0), vec![]);
    assert!(b.wet > 0.5 && b.pace() == 1.0, "淋雨就走不快了 {b:?}");
    let mut b = Body::default();
    assert_eq!(stay(&g, &mut b, Touch { heat: 2.0, ..mild() }, 120.0), vec![]);
    assert!(b.pace() == 1.0 && b.hot < 0.1, "站在营火边就难受 {b:?}");
    assert_eq!(stay(&g, &mut b, Touch { heat: 25.0, flame: true, ..mild() }, 0.3), vec![]);
    assert_eq!(b.burn, 0.0, "跨过火堆就着了");
    // 雪地里身上是干的，走多久都行
    let mut b = Body::default();
    assert_eq!(stay(&g, &mut b, Touch { air: -12.0, ..mild() }, 600.0), vec![]);
    assert!(b.pace() == 1.0, "{b:?}");
}
/// 站在火里会着，下水就灭；湿透的人点不着；没人管也不会一直烧
#[test]
fn fire_catches_and_water_saves() {
    let g = Game::new(false);
    let water = g.sim.lib().find("water");
    let fire = Touch { heat: 25.0, flame: true, ..mild() };
    let mut b = Body::default();
    assert_eq!(stay(&g, &mut b, fire, 2.5), vec![Pang::Alight]);
    assert!(b.burn > 0.9);
    let mut alone = b;
    assert_eq!(stay(&g, &mut b, Touch { depth: 0.6, liquid: water, liquid_t: 15.0, ..mild() }, 0.1), vec![Pang::Doused]);
    assert!(b.wet > 0.35 && b.burn == 0.0);
    assert_eq!(stay(&g, &mut b, fire, 1.0), vec![], "刚从水里出来就又着了");
    assert_eq!(stay(&g, &mut alone, mild(), 20.0), vec![Pang::Doused]);
    // 油浇不灭火
    let mut b = Body::default();
    stay(&g, &mut b, fire, 2.0);
    stay(&g, &mut b, Touch { depth: 0.6, liquid: g.sim.lib().find("oil"), liquid_t: 15.0, ..mild() }, 0.5);
    assert!(b.burn > 0.5 && b.wet == 0.0);
}
/// 湿着待在雪地会冻僵，烤火能缓过来、也能烤干
#[test]
fn cold_when_wet_and_a_fire_helps() {
    let g = Game::new(false);
    let snow = Touch { air: -12.0, ..mild() };
    let mut b = Body::default();
    b.wet = 1.0;
    assert_eq!(stay(&g, &mut b, snow, 40.0), vec![Pang::Cold]);
    assert!((0.6..0.95).contains(&b.pace()), "{b:?}");
    stay(&g, &mut b, Touch { heat: 2.0, ..snow }, 20.0);
    assert!(b.wet < 0.1 && b.cold < 0.1 && b.pace() == 1.0, "烤了二十秒还没缓过来 {b:?}");
}
/// 一直站在带电的水里，也总有空当能走出来；烟散了就缓过来
#[test]
fn shock_and_smoke_let_go() {
    let g = Game::new(false);
    let mut b = Body::default();
    let live = Touch { shock: 5.0, ..mild() };
    let mut free = 0;
    let n = (10.0 / DT) as usize;
    for _ in 0..n {
        b.step(&live, g.sim.lib(), 1.7, DT);
        free += !b.stiff() as usize;
    }
    assert!(free * 10 > n * 6 && free * 10 < n * 9, "能动的时间 {free}/{n}");
    let mut b = Body::default();
    assert_eq!(stay(&g, &mut b, Touch { smoke: 1.0, ..mild() }, 5.0), vec![Pang::Choke]);
    assert!(b.pace() < 0.8 && b.wind() < 0.2);
    stay(&g, &mut b, mild(), 8.0);
    assert!(b.pace() == 1.0);
}
/// 草火烧到玩家身上，用法杖的水浇脚下能灭；存档记得身上湿着
#[test]
fn player_burns_and_saves_himself() {
    let mut g = island("me");
    put(&mut g, 4.0, -50.0);
    tick(&mut g, &Input::default(), 0.5);
    let c = g.sim.field.cell(g.me.pos.x, g.me.pos.z).unwrap();
    for _ in 0..90 {
        g.sim.field.fire[c] = 1.0;
        g.update(&Input::default(), 1.0 / 60.0);
    }
    assert!(g.me.state.burn > 0.2 && g.said("身上着火了"), "{:?}", g.me.state);
    g.sim.field.fire.fill(0.0);
    g.me.tool = 3;
    g.me.pitch = -1.4;
    let hose = Input { lmb: true, ..Default::default() };
    tick(&mut g, &hose, 2.0);
    assert!(g.me.state.burn == 0.0 && g.me.state.wet > 0.35, "浇自己没有用 {:?}", g.me.state);
    let wet = g.me.state.wet;
    let k = g.people.npcs.iter().position(|n| n.name == "ahe").unwrap();
    g.people.npcs[k].body.wet = 0.7;
    g.save_now();
    g.resume();
    assert!((g.me.state.wet - wet).abs() < 0.02 && g.people.npcs[k].body.wet > 0.6, "存档没记住身体状况");
    let _ = std::fs::remove_file(&g.save_path);
}
/// 村民身上着了会自己跑进水里灭掉，然后照常过日子
#[test]
fn villagers_run_for_water() {
    let mut g = island("npc");
    // 站在离海十来米的岸上
    put(&mut g, 4.0, -50.0);
    let k = g.people.npcs.iter().position(|n| n.name == "ahe").unwrap();
    tick(&mut g, &Input::default(), 2.0);
    let p = g.people.npcs[k].pos;
    assert!(water_near(&g.sim, p - Vec3::Y * 0.87, 26.0).is_some(), "营地附近没有水");
    g.people.npcs[k].body.burn = 1.0;
    let mut ran = false;
    let mut t = 0.0;
    while g.people.npcs[k].body.burn > 0.0 && t < 14.0 {
        tick(&mut g, &Input::default(), 0.1);
        ran |= g.people.npcs[k].mood == Mood::Douse;
        t += 0.1;
    }
    let n = &g.people.npcs[k];
    println!("{t:.1} 秒，从 {p:?} 跑到 {:?}，{:?}", n.pos, n.body);
    assert!(ran && n.body.burn == 0.0 && n.body.wet > 0.35 && t < 12.0, "没跑到水里");
    tick(&mut g, &Input::default(), 60.0);
    let n = &g.people.npcs[k];
    assert!(n.mood != Mood::Douse && n.body.wet < 0.5, "{:?} {:?}", n.mood, n.body);
}
/// 着了火的动物也往水里跑
#[test]
fn beasts_run_for_water() {
    let mut g = island("beast");
    let mut met = None;
    'all: for x in -6..=6 {
        for y in 3..=12 {
            put(&mut g, x as f32 * 60.0, y as f32 * 60.0);
            tick(&mut g, &Input::default(), 0.6);
            let me = g.me.pos;
            let near = g.wild.beasts.iter().filter(|b| b.pos.distance(me) < 55.0 && !g.wild.kinds[b.kind].hunter);
            let near = near.filter(|b| water_near(&g.sim, b.pos, 20.0).is_some()).map(|b| b.id).next();
            if let Some(id) = near {
                met = Some(id);
                break 'all;
            }
        }
    }
    let id = met.expect("水边一只动物也没有");
    let at = |g: &Game| g.wild.beasts.iter().position(|b| b.id == id);
    let i = at(&g).unwrap();
    g.wild.beasts[i].body.burn = 1.0;
    let mut t = 0.0;
    while t < 12.0 {
        tick(&mut g, &Input::default(), 0.1);
        t += 0.1;
        let i = at(&g).expect("还没跑到水里就倒下了");
        if g.wild.beasts[i].body.burn == 0.0 {
            break;
        }
    }
    let b = &g.wild.beasts[at(&g).unwrap()];
    println!("{} {t:.1} 秒 {:?}", g.wild.kinds[b.kind].title, b.body);
    assert!(b.body.wet > 0.35, "没跑到水里 {:?}", b.body);
}
/// 平常过日子：村里的火堆、铁匠铺和炉子都开着，没有人着火、呛着、冻着
#[test]
fn village_life_is_calm() {
    let mut g = island("calm");
    for (x, y) in [(4.0, -58.0), (3.0, 0.0), (-20.0, 10.0)] {
        put(&mut g, x, y);
        for _ in 0..40 {
            tick(&mut g, &Input::default(), 1.0);
            for n in &g.people.npcs {
                let b = &n.body;
                assert!(b.burn == 0.0 && !b.stiff() && b.cold < 0.3 && b.choke < 0.3, "{} 在 {:?} 出事了 {b:?}", n.title, n.pos);
            }
            assert!(g.me.state.pace() == 1.0, "{:?}", g.me.state);
        }
    }
}
/// 真的营火：贴上去会着，隔一米多站着没事；湿了的村民自己走过去烤干
#[test]
fn real_campfire() {
    let mut g = island("camp");
    put(&mut g, 4.0, -58.0);
    let mid = vec3(4.0, g.sim.ground(4.0, 61.0), 61.0);
    let keep = |g: &mut Game| {
        for i in 0..g.sim.parts.len() {
            let near = g.sim.parts[i].alive && g.sim.pos(i).distance(mid) < 1.0;
            if near && g.sim.lib().get(g.sim.parts[i].mat).name == "wood" {
                g.sim.parts[i].wet = 0.0;
                g.sim.tool_fire(g.sim.pos(i), 1.0 / 60.0);
            }
        }
    };
    for _ in 0..240 {
        keep(&mut g);
        g.update(&Input::default(), 1.0 / 60.0);
    }
    assert!(g.sim.nav.fires.iter().any(|f| f.distance(mid) < 1.3), "营火没点着");
    let k = g.people.npcs.iter().position(|n| n.name == "ahe").unwrap();
    // 玩家在一米八外站着
    g.me.pos = mid + vec3(0.0, 0.95, -1.8);
    for _ in 0..600 {
        keep(&mut g);
        g.update(&Input::default(), 1.0 / 60.0);
    }
    println!("一米八外 {:?} {:?}", g.me.state, g.sim.touch(g.me.pos - Vec3::Y * 0.87, 1.7));
    assert!(g.me.state.burn == 0.0 && g.me.state.pace() == 1.0);
    // 弄湿阿禾
    g.people.npcs[k].body.wet = 1.0;
    let mut near = false;
    for _ in 0..60 * 40 {
        keep(&mut g);
        g.update(&Input::default(), 1.0 / 60.0);
        near |= vec2(g.people.npcs[k].pos.x, g.people.npcs[k].pos.z).distance(vec2(4.0, 61.0)) < 3.0;
    }
    println!("阿禾 {:?} {:?}", g.people.npcs[k].pos, g.people.npcs[k].body);
    assert!(near && g.people.npcs[k].body.wet < 0.12 && g.people.npcs[k].body.burn == 0.0);
    // 走进火里
    for _ in 0..90 {
        g.me.pos = mid + vec3(0.0, 1.1, 0.0);
        keep(&mut g);
        g.update(&Input::default(), 1.0 / 60.0);
    }
    assert!(g.me.state.burn > 0.3, "站进营火里也不着 {:?}", g.me.state);
}
/// 实验场的冰块又大又沉，但底下是滑的：抓住往后退就跟着走，从后面也推得动。换成一样重的石头就拖不动
#[test]
fn ice_slides_when_dragged() {
    let mut told = vec![];
    for (name, burn) in [("ice_block", 0.0), ("ice_block", 1.5), ("stone", 0.0)] {
        let mut g = Game::lab(false);
        g.update(&Input::default(), DT);
        let ice = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "ice_block").unwrap();
        let mut i = ice;
        if name == "stone" {
            let (p, kg) = (g.sim.pos(ice), g.sim.parts[ice].mass);
            let m = g.sim.lib().find("stone").unwrap();
            g.sim.remove(ice);
            i = g.sim.spawn_loose(m, kg, p, Vec3::ZERO, 18.0);
        }
        let stand = |g: &mut Game, i: usize, far: f32| {
            let p = g.sim.pos(i);
            g.me.pos = vec3(p.x, g.sim.ground(p.x, p.z + far) + 0.95, p.z + far);
            g.me.vel = Vec3::ZERO;
            g.cam.third = false;
            for _ in 0..20 {
                let to = g.sim.pos(i) - g.me.eye();
                (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
                g.update(&Input::default(), DT);
            }
        };
        let run = |g: &mut Game, s: f32, i: Input| (0..(s / DT) as usize).for_each(|_| g.update(&i, DT));
        stand(&mut g, i, 1.9);
        if burn > 0.0 {
            g.me.tool = 2;
            run(&mut g, burn, Input { lmb: true, ..Default::default() });
            g.me.tool = 0;
        }
        let kg = g.sim.parts[i].mass;
        run(&mut g, 1.0, Input::default());
        let still = g.sim.pos(i);
        run(&mut g, 2.0, Input::default());
        let drift = still.distance(g.sim.pos(i));
        g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, DT);
        assert_eq!(g.held_part(), Some(i), "{name} 没抓住");
        let from = g.sim.pos(i);
        run(&mut g, 2.5, Input { fwd: -1.0, ..Default::default() });
        let (pulled, held) = (g.sim.pos(i).distance(from), g.held_part().is_some());
        if held {
            g.update(&Input { lmb_down: true, ..Default::default() }, DT);
        }
        run(&mut g, 3.0, Input::default());
        stand(&mut g, i, 1.6);
        let from = g.sim.pos(i);
        run(&mut g, 3.0, Input { fwd: 1.0, ..Default::default() });
        let pushed = g.sim.pos(i).distance(from);
        println!("{name} 烧 {burn} 秒 {kg:.0} 公斤：自己滑 {drift:.2} 拖 2.5 秒 {pulled:.2} 米，还抓着 {held}，推 3 秒 {pushed:.2} 米");
        told.push((drift, pulled, held, pushed));
    }
    for t in &told[..2] {
        assert!(t.0 < 0.05 && t.1 > 1.0 && t.2 && t.3 > 1.5, "{told:?}");
    }
    assert!(told[2].1 < 0.3 && !told[2].2, "{told:?}");
}
/// 平着推冰：地面三角形之间、区块之间的接缝都不挡它，也不会把它颠坏。实验场的冰往东半米就是区块边界
#[test]
fn seams_do_not_catch() {
    for burn in [0, 60, 90, 120, 150] {
        for to in [Vec3::Z, Vec3::X, Vec3::NEG_Z] {
            let mut g = Game::lab(false);
            g.update(&Input::default(), DT);
            let s = &mut g.sim;
            let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "ice_block").unwrap();
            for _ in 0..burn {
                if let Some((Some(_), at, _)) = s.ray(s.pos(i) + vec3(0.0, 0.0, 2.0), Vec3::NEG_Z, 3.0) {
                    s.tool_fire(at, DT);
                }
                s.step();
            }
            s.run(1.0);
            let (b, from, hp) = (s.parts[i].body, s.pos(i), s.parts[i].hp);
            for _ in 0..120 {
                s.phys.bodies[b].apply_impulse(to * 500.0 * DT, true);
                s.step();
            }
            let far = (s.pos(i) - from).dot(to);
            assert!(s.parts[i].alive && s.parts[i].hp == hp && far > 0.55, "烧 {burn} 步朝 {to}：走了 {far:.2} 米，还剩 {} / {hp}", s.parts[i].hp);
        }
    }
}
