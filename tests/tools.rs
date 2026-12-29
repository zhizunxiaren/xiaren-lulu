//! 自己做工具：把两件东西绑成一件，握着挥动。结果只看绑出来的东西是什么样。
use engine::base::math::*;
use engine::world::heft::Heft;
use lulu::game::film::Reel;
use lulu::game::{Game, Input};

fn yard(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-craft-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    g.sim.arrive(vec3(4.0, 0.0, 56.0));
    g.me.pos = vec3(4.0, g.sim.ground(4.0, 56.0) + 0.95, 56.0);
    g.cam.third = false;
    g.me.state = Default::default();
    tick(&mut g, &Input::default(), 0.5);
    g
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
fn press(g: &mut Game, i: Input) {
    g.update(&i, 1.0 / 60.0);
}
fn look(g: &mut Game, at: Vec3) {
    for _ in 0..4 {
        g.aim_camera();
        let d = (at - g.me.eye()).normalize();
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
    }
    g.aim_camera();
}
/// 放一件在身前，返回它的部件
fn lay(g: &mut Game, name: &str, x: f32, z: f32) -> usize {
    let p = g.me.pos + vec3(x, 0.0, z);
    let n = g.sim.parts.len();
    g.sim.spawn_asset(name, p.with_y(g.sim.ground(p.x, p.z) + 0.02), 0.0).unwrap();
    tick(g, &Input::default(), 0.4);
    n
}
/// 空手拔一把草，拿着搓成绳，自己进了背包
fn cord(g: &mut Game) {
    for (x, z) in [(1.6, 1.0), (-1.6, 1.0)] {
        let p = g.me.pos + vec3(x, 0.0, z);
        let at = p.with_y(g.sim.ground(p.x, p.z));
        for c in g.sim.field.around(vec2(p.x, p.z), 1.0) { g.sim.field.grass[c] = 0.9; }
        look(g, at);
        press(g, Input { stow: true, ..Default::default() });
        assert!(g.held_part().is_some(), "没拔到草");
        tick(g, &Input::default(), 0.3);
        press(g, Input { tie: true, ..Default::default() });
        tick(g, &Input::default(), 0.3);
    }
    assert!(g.me.bag.items.len() == 2 && g.me.bag.items.iter().all(|p| p.title == "绳子"), "{:?}", g.me.bag.items.iter().map(|p| &p.title).collect::<Vec<_>>());
}
fn grab(g: &mut Game, i: usize) {
    look(g, g.sim.pos(i));
    press(g, Input { lmb_down: true, ..Default::default() });
    tick(g, &Input::default(), 0.4);
}
/// 捡木棍，对准石头按 G，得到一把有柄的锤；先拿哪一件都行
#[test]
fn stick_and_stone_make_a_hammer() {
    for stick_first in [true, false] {
        let mut g = yard("make");
        let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, "cobble", 0.9, -1.3));
        cord(&mut g);
        let had = g.me.bag.kg();
        let (a, b) = if stick_first { (a, b) } else { (b, a) };
        grab(&mut g, a);
        assert_eq!(g.held_part(), Some(a), "没拿起来 {:?}", g.target());
        let at = g.sim.pos(b);
        look(&mut g, at);
        press(&mut g, Input { tie: true, ..Default::default() });
        assert!(g.sim.parts[a].body == g.sim.parts[b].body, "没绑上 {stick_first} {:?}", g.target());
        println!("绳子 {had:.2} 用掉 {:.2}", had - g.me.bag.kg());
        assert!(g.me.bag.kg() < had - 0.01, "没用绳子");
        tick(&mut g, &Input::default(), 1.0);
        let h = g.sim.heft(g.held_part().expect("绑好以后没拿在手里"));
        assert!(h.reach > 0.7 && h.hard > 0.5 && (2.0..8.0).contains(&h.kg), "{h:?}");
        // 握着的一端在手边，头朝上斜在身前
        let stone = if stick_first { b } else { a };
        let d = g.sim.pos(stone) - g.me.pos;
        assert!(d.length() < 1.6 && d.y > 0.3 && d.dot(g.me.dir().with_y(0.0)) > 0.1, "石头在 {d}");
        press(&mut g, Input { stow: true, ..Default::default() });
        assert!(g.me.bag.items.iter().any(|p| p.title == "石锤"), "{:?}", g.me.bag.items.iter().map(|p| &p.title).collect::<Vec<_>>());
    }
}
/// 抡到木箱上砸得坏，石头头敲不动铁；挥完手里的东西还在
#[test]
fn swing_what_you_made() {
    let mut g = yard("swing");
    cord(&mut g);
    let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, "cobble", 0.9, -1.3));
    grab(&mut g, a);
    let at = g.sim.pos(b);
    look(&mut g, at);
    press(&mut g, Input { tie: true, ..Default::default() });
    let hp = |g: &Game, r: std::ops::Range<usize>| r.map(|i| if g.sim.parts[i].alive { g.sim.parts[i].hp } else { 0.0 }).sum::<f32>();
    let from = g.sim.parts.len();
    lay(&mut g, "crate", 0.0, -2.0);
    let all = from..g.sim.parts.len();
    let was = hp(&g, all.clone());
    for _ in 0..6 {
        // 和人一样，朝箱子还没碎的那一块砸，不去追崩下来的碎木片
        let eye = g.me.pos;
        let at = all.clone().filter(|i| g.sim.parts[*i].alive).map(|i| g.sim.pos(i)).min_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye))).expect("箱子没了");
        look(&mut g, at);
        press(&mut g, Input { lmb_down: true, ..Default::default() });
        tick(&mut g, &Input::default(), 0.6);
    }
    let now = hp(&g, all);
    assert!(g.held_part().is_some_and(|i| g.sim.heft(i).reach > 0.7), "挥着挥着没了");
    assert!(now < was * 0.8, "六下只从 {was} 砸到 {now}");
}
/// 石片绑成斧，劈木头比石块快；太重的抡不起来
#[test]
fn edge_and_weight_matter() {
    let make = |head: &str| {
        let mut g = yard(head);
        cord(&mut g);
        let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, head, 0.9, -1.3));
        grab(&mut g, a);
        let at = g.sim.pos(b);
        look(&mut g, at);
        press(&mut g, Input { tie: true, ..Default::default() });
        assert!(g.sim.parts[a].body == g.sim.parts[b].body, "{head} 没绑上 {:?}", g.target());
        g.sim.heft(a)
    };
    let (flake, cobble) = (make("flake"), make("cobble"));
    assert!(flake.edge > 0.4 && cobble.edge < 0.1, "{flake:?} {cobble:?}");
    assert!(cobble.blow() > flake.blow() && Heft::HAMMER.blow() > flake.blow());
}
/// 没有绳子就绑不上，两件东西都还在原处
#[test]
fn no_cord_no_tool() {
    let mut g = yard("bare");
    let (a, b) = (lay(&mut g, "stick", 0.0, -1.4), lay(&mut g, "cobble", 0.9, -1.3));
    grab(&mut g, a);
    let at = g.sim.pos(b);
    look(&mut g, at);
    press(&mut g, Input { tie: true, ..Default::default() });
    assert!(g.sim.parts[a].body != g.sim.parts[b].body && g.said("绳子"), "{:?}", g.target());
    assert!(g.sim.pos(b).distance(at) < 0.1 && g.held_part() == Some(a));
}
/// 做过的事记进见闻本，没做过的不记；对着水能喝
#[test]
fn journal_keeps_what_you_saw() {
    let mut g = yard("notes");
    tick(&mut g, &Input::default(), 0.2);
    assert!(!g.noted().iter().any(|n| n == "mow" || n == "twist"));
    cord(&mut g);
    assert!(["mow", "twist"].iter().all(|n| g.noted().iter().any(|m| m == n)), "{:?}", g.noted());
    assert!(g.said("见闻本"));
    let pg = g.sim.pg.clone();
    assert!(pg.defs("note").count() >= 20);
    // 每条写的事情，世界里真有：是反应的名字，或者代码里会报的
    let code = [include_str!("../src/game/craft.rs"), include_str!("../src/game/rope.rs"), include_str!("../src/game/fly.rs"), include_str!("../src/game/line.rs"), include_str!("../engine/src/world/chem/press.rs"), include_str!("../engine/src/world/chem/vessel.rs"), include_str!("../engine/src/world/sim/jet.rs"), include_str!("../engine/src/world/craft.rs"), include_str!("../engine/src/world/sim/fracture.rs"), include_str!("../engine/src/world/sim/forces.rs"), include_str!("../engine/src/world/chem.rs"), include_str!("../engine/src/world/chem/tools.rs"), include_str!("../engine/src/world/chem/cast.rs"), include_str!("../engine/src/world/chem/dust.rs"), include_str!("../engine/src/world/chem/air.rs"), include_str!("../engine/src/world/stream.rs"), include_str!("../engine/src/world/sim/assembly.rs")].concat();
    for d in pg.defs("note") {
        for on in d.str("on").split(',') {
            let known = pg.lib.reactions.iter().any(|r| r.name == on) || code.contains(&format!("\"{on}\"")) || on.strip_prefix("mine_").is_some_and(|m| pg.lib.find(m).is_some());
            assert!(known, "{} 等的 {on} 永远不会发生", d.name);
        }
    }
}
/// 每条见闻都有线索，线索里不直接说出名字；大灯点亮以后才列出没见过的
#[test]
fn clues_for_what_is_left() {
    let mut g = yard("clues");
    let pg = g.sim.pg.clone();
    for d in pg.defs("note") {
        assert!(!d.str("clue").is_empty() && !d.str("clue").contains(&d.title), "{} 的线索", d.name);
    }
    assert!(!g.epilogue());
    g.story.done.push("a3".into());
    let (got, all) = g.tale_of_notes();
    assert!(g.epilogue() && got < all);
    cord(&mut g);
    tick(&mut g, &Input::default(), 0.2);
    assert!(g.tale_of_notes().0 > got);
    let c = g.credits();
    assert!(c.iter().any(|r| r.1.contains(&format!("{} / {all}", g.tale_of_notes().0))) && c.iter().any(|r| r.1.contains("老灯")), "{c:?}");
    if let Ok(dir) = std::env::var("PIC") {
        use engine::view::render::{all, instance, shot_format, Renderer};
        let mut r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
        (g.front.packing, g.front.reading) = (true, true);
        g.snap(&mut r, 1280, 720, &format!("{dir}/notes.png"), &Input::default());
        (g.front.packing, g.front.reading) = (false, false);
        g.roll(Reel::Great);
        for (name, secs) in [("one", 17.0), ("two", 11.0)] {
            for _ in 0..(secs * 60.0) as u32 {
                g.update(&Input::default(), 1.0 / 60.0);
            }
            g.snap(&mut r, 1280, 720, &format!("{dir}/{name}.png"), &Input::default());
        }
    }
}
#[test]
fn drink_from_the_sea() {
    let mut g = yard("drink");
    let c = (0..g.sim.field.h.len()).filter(|c| (0.3..0.5).contains(&g.sim.field.depth(*c))).min_by(|a, b| g.sim.field.pos(*a).distance_squared(vec2(4.0, 56.0)).total_cmp(&g.sim.field.pos(*b).distance_squared(vec2(4.0, 56.0)))).unwrap();
    let p = g.sim.field.pos(c);
    g.me.pos = vec3(p.x, g.sim.ground(p.x, p.y) + 0.95, p.y);
    g.me.breath = 0.2;
    let lv = g.sim.field.level(p.x, p.y).unwrap().0;
    look(&mut g, vec3(p.x + 1.0, lv, p.y));
    press(&mut g, Input { take: true, ..Default::default() });
    assert!(g.me.breath > 0.9 && g.said("喝了"), "{:?}", g.target());
}
/// 随身的旧锤敲得动木头、冰和软矿石，敲不动铜和铁矿，自己做的铁锤可以
#[test]
fn old_hammer_has_limits() {
    let bite = |asset: &str, h: Heft| {
        let g = Game::new(true);
        let mut s = g.sim;
        let first = s.parts.len();
        s.spawn_asset(asset, vec3(0.0, 30.0, 0.0), 0.0).unwrap();
        let i = (first..s.parts.len()).max_by(|a, b| s.lib().get(s.parts[*a].mat).hard.total_cmp(&s.lib().get(s.parts[*b].mat).hard)).unwrap();
        let at = s.pos(i);
        s.wield(&h, i, at, Vec3::X).bite
    };
    let old = Heft::HAMMER;
    assert!(bite("crate", old) > 0.9);
    assert!(bite("iron_lump", old) < 0.05 && bite("copper_vein", old) < 0.1 && bite("iron_vein", old) < 0.05);
    // 细铁条一砸就弯，头软也行
    assert!(bite("iron_bar", old) > 0.5);
    let made = Heft { hard: 1.0, ..old };
    assert!(bite("iron_lump", made) > 0.9 && bite("iron_vein", made) > 0.9);
}
