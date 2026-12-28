//! 九处不靠任务也值得去的地方：东西摆得稳，危险是真的，对付的办法管用，奖赏拿得到。
use engine::base::math::*;
use engine::world::sim::DT;
use lulu::game::{Game, Input};

fn at(name: &str, dx: f32, dy: f32) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-place-{}-{name}{dx}{dy}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    let s = g.people.spots.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("没有 {name}")).clone();
    let p = s.at + vec2(dx, -dy);
    g.sim.arrive(vec3(p.x, 0.0, p.y));
    g.me.pos = vec3(p.x, g.sim.ground(p.x, p.y) + 0.95, p.y);
    g.cam.third = false;
    // 醒来时带着的伤先算养好了，这里只看各处险地自己伤人多少
    g.me.state = Default::default();
    g
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
fn parts(g: &Game, asset: &str) -> Vec<usize> {
    let me = g.me.pos;
    (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == asset && g.sim.pos(*i).distance(me) < 30.0).collect()
}
/// 没人碰的时候，摆着的东西一直好好的
#[test]
fn nothing_falls_apart_by_itself() {
    for (name, things) in [
        ("hold", vec!["wreck_hold", "powder_keg", "big_pack"]),
        ("den", vec!["fur_coat"]),
        ("frozen", vec!["ice_tomb", "ice_claws"]),
        ("power", vec!["live_fence", "copper_strap", "iron_blade"]),
        ("pile", vec!["propped", "prop_post", "loose_rock", "big_iron"]),
        ("kiln", vec!["kiln_house", "rubber_boots"]),
        ("crater", vec!["meteor"]),
        ("nest", vec!["nest_ring", "mask"]),
        ("gale_hill", vec!["great_kite", "small_kite"]),
        ("gale_cliff", vec!["great_kite"]),
        ("sealed", vec!["sealed_box", "cheese_wheel", "chocolate_brick"]),
    ] {
        let mut g = at(name, 12.0, 0.0);
        println!("{name} 气温 {:.0}", g.sim.air(g.me.pos));
        let was: Vec<_> = things.iter().flat_map(|t| parts(&g, t)).map(|i| (i, g.sim.pos(i))).collect();
        assert!(was.len() >= things.len());
        for _ in 0..60 * 40 {
            g.sim.step();
        }
        for (i, p) in was {
            let e = &g.sim.ents[g.sim.parts[i].ent].title;
            assert!(g.sim.parts[i].alive, "{name} 的{e}自己没了");
            let d = g.sim.pos(i).distance(p);
            if d > 0.12 { println!("{name} 的{e}挪了 {d:.2}"); }
            assert!(d < 0.35, "{name} 的{e}自己挪了 {d}");
        }
    }
}
/// 站在危险里 s 秒，最多伤到多少
fn stand(name: &str, dx: f32, dy: f32, s: f32) -> f32 {
    let mut g = at(name, dx, dy);
    let mut most = 0.0f32;
    for _ in 0..(s * 60.0) as usize {
        g.update(&Input::default(), DT);
        most = most.max(g.me.state.hurt);
        if std::env::var("SEE").is_ok() && g.sim.ticks % 60 == 0 {
            println!("{:?} {:?} {}", g.me.felt, g.me.pos, parts(&g, "live_fence").iter().filter(|i| g.sim.parts[**i].power > 0.0).count());
        }
    }
    println!("{name} 站 {s} 秒 伤 {most:.2} {:?} {:?}", g.me.state, g.me.felt);
    most
}
#[test]
fn dangers_are_real() {
    assert!(stand("kiln", 0.4, -0.6, 40.0) > 0.3);
    assert!(stand("crater", -0.2, -0.9, 15.0) > 0.3);
    assert!(stand("power", -2.40, 0.1, 15.0) > 0.3);
}
/// 白天走进狼窝会被咬，举着烧着的木棍就不敢过来；离开那里不追
#[test]
fn wolves_guard_their_den() {
    let mut hurt = vec![];
    for torch in [false, true] {
        let mut g = at("den", 6.0, 0.0);
        g.sim.hour = 12.0;
        let i = parts(&g, "stick")[0];
        if torch {
            g.sim.parts[i].t = 700.0;
            g.sim.parts[i].burning = true;
        }
        let mut most = 0.0f32;
        for n in 0..60 * 25 {
            if torch && n == 30 {
                let p = g.me.pos + vec3(0.0, 0.0, -1.2);
                let h = g.sim.parts[i].body;
                g.sim.phys.bodies[h].set_translation(p, true);
                g.update(&Input::default(), DT);
                let d = (g.sim.pos(i) - g.me.eye()).normalize();
                (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
                g.aim_camera();
                g.update(&Input { lmb_down: true, ..Default::default() }, DT);
                assert_eq!(g.held_part(), Some(i));
            }
            g.update(&Input::default(), DT);
            most = most.max(g.me.state.hurt);
        }
        println!("举火 {torch} 伤 {most} 狼 {} 棍 {:?} {:?}", g.wild.beasts.iter().filter(|b| b.pos.distance(g.me.pos) < 30.0).count(), g.held_part(), (g.sim.parts[i].burning, g.sim.parts[i].t));
        hurt.push(most);
    }
    assert!(hurt[0] > 0.2 && hurt[1] < 0.2, "{hurt:?}");
}
/// 穿上以后真的管用：冷、电、烟、爬、背
#[test]
fn rewards_work() {
    let g = at("hold", 12.0, 0.0);
    let pg = g.sim.pg.clone();
    let wear = |name: &str| {
        let d = pg.def("gear", name).unwrap();
        assert_eq!(pg.assets[name].title, d.title, "名字要和东西一样，不然穿不上");
        lulu::bag::Guard::of(d)
    };
    let shield = |name: &str, mut t: engine::world::touch::Touch| {
        wear(name).shield(&mut t);
        t
    };
    use engine::world::touch::Touch;
    assert!(shield("fur_coat", Touch { air: -30.0, ..Default::default() }).air > -10.0);
    assert!(shield("rubber_boots", Touch { shock: 3.0, ..Default::default() }).shock < 0.5);
    assert!(shield("mask", Touch { smoke: 1.0, ..Default::default() }).smoke < 0.3);
    assert!(wear("ice_claws").climb > 0.4 && wear("big_pack").hold > 40.0);
    assert!((5.0..15.0).contains(&wear("old_coat").warm), "旧外套只该挡挡海风");
    assert_eq!(pg.defs("gear").count(), 6);
}
fn look(g: &mut Game, at: Vec3) {
    for _ in 0..4 {
        g.aim_camera();
        let d = (at - g.me.eye()).normalize();
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.asin());
    }
    g.aim_camera();
}
/// 对着它抡锤，直到中间没东西挡着，再收进背包
fn dig_out(g: &mut Game, i: usize) {
    g.me.tool = 1;
    // 碎冰怎么滑全看运气，换十二个站位要挖十一到五十二下
    for _ in 0..60 {
        let p = g.sim.pos(i);
        look(g, p);
        let to = (p - g.me.eye()).normalize();
        if g.sim.ray(g.me.eye(), to, 6.0).is_some_and(|h| h.0.is_some_and(|k| g.sim.parts[k].body == g.sim.parts[i].body)) {
            break;
        }
        g.update(&Input { lmb_down: true, ..Default::default() }, DT);
        tick(g, &Input::default(), 0.5);
    }
    g.update(&Input { stow: true, ..Default::default() }, DT);
}
/// 直接穿上一件
fn put_on(g: &mut Game, asset: &str) {
    let p = g.me.pos + vec3(0.0, 2.0, 0.0);
    let i = g.sim.parts.len();
    g.sim.spawn_asset(asset, p, 0.0).unwrap();
    let it = g.sim.pocket(i).ok().unwrap();
    g.me.bag.items.push(it);
    let (k, pg) = (g.me.bag.items.len() - 1, g.sim.pg.clone());
    g.me.bag.wear(k, &pg);
    assert!(g.me.bag.worn.len() == 1 && g.me.bag.guard != Default::default(), "{asset} 穿不上");
}
/// 货舱：砸开木板，拿得到背包，火药没事；用火烧就炸，站在旁边会伤
#[test]
fn hold_opens_with_a_hammer_and_blows_with_fire() {
    let mut g = at("hold", 1.0, -3.0);
    let pack = parts(&g, "big_pack")[0];
    dig_out(&mut g, pack);
    assert!(g.me.bag.items.iter().any(|p| p.title == "大背包"), "砸了半天拿不到 {:?}", g.target());
    assert!(!g.sim.happened.contains("boom") && g.me.state.hurt < 0.1);
    let mut g = at("hold", -1.0, 3.0);
    let keg = parts(&g, "powder_keg")[0];
    let mut most = 0.0f32;
    for _ in 0..60 * 60 {
        let p = g.sim.pos(keg);
        if g.sim.parts[keg].alive { g.sim.tool_fire(p + vec3(0.0, 0.3, -1.0), DT); }
        g.update(&Input::default(), DT);
        most = most.max(g.me.state.hurt);
    }
    assert!(most > 0.3, "烧了一分钟也没炸伤人 {most}");
}
/// 陨铁烫手收不进来，泼水就凉
#[test]
fn meteor_cools_with_water() {
    let mut g = at("crater", 0.0, 3.4);
    tick(&mut g, &Input::default(), 0.5);
    let i = parts(&g, "meteor")[0];
    let p = g.sim.pos(i);
    look(&mut g, p);
    g.update(&Input { stow: true, ..Default::default() }, DT);
    assert!(g.me.bag.items.is_empty() && g.said("烫手"), "{:?}", g.target());
    let mut s = 0.0;
    while g.sim.parts[i].t > 55.0 && s < 60.0 {
        let p = g.sim.pos(i);
        g.sim.tool_water(p, Vec3::NEG_Y, DT);
        g.sim.step();
        s += DT;
    }
    println!("泼了 {s:.1} 秒，{:.0} 度", g.sim.parts[i].t);
    assert!(g.sim.parts[i].alive && g.sim.parts[i].t < 60.0);
    let h = g.sim.heft(i);
    assert!(h.hard > 0.9 && h.kg > 15.0, "{h:?}");
}
/// 炭窑：戴上面罩不呛；浇灭以后烟就散了
#[test]
fn kiln_can_be_tamed() {
    let mut hurt = vec![];
    for masked in [false, true] {
        let mut g = at("kiln", 1.1, -0.9);
        if masked {
            put_on(&mut g, "mask");
        }
        let mut most = 0.0f32;
        for n in 0..60 * 14 {
            g.update(&Input::default(), DT);
            most = most.max(g.me.state.hurt);
            if n % 240 == 239 { println!("面罩 {masked} {n} {:.2} 呛 {:.2} 烟 {:.2} 热 {:.0} 火 {}", g.me.state.hurt, g.me.state.choke, g.me.felt.smoke, g.me.felt.heat, g.me.felt.flame); }
        }
        hurt.push(most);
    }
    assert!(hurt[0] > 0.04 && hurt[1] == 0.0, "{hurt:?}");
    let mut g = at("kiln", 8.0, 0.0);
    for n in 0..60 * 40 {
        for i in parts(&g, "ember_pile") {
            if n % 6 == 0 {
                let p = g.sim.pos(i);
                g.sim.tool_water(p, Vec3::NEG_Y, DT * 3.0);
            }
        }
        g.update(&Input::default(), DT);
    }
    let k = g.people.spots.iter().find(|s| s.name == "kiln").unwrap().at;
    let t = g.sim.touch(vec3(k.x + 0.4, g.sim.ground(k.x, k.y + 0.6), k.y + 0.6), 1.7);
    assert!(t.smoke < 0.3, "浇灭了还呛 {t:?}");
    assert!(!parts(&g, "rubber_boots").is_empty());
}
/// 电房：穿胶靴碰着铁栏没事；把铜条拨开也没事
#[test]
fn power_can_be_cut() {
    for how in ["boots", "strap"] {
        let mut g = at("power", -2.40, 0.1);
        if how == "boots" {
            put_on(&mut g, "rubber_boots");
        } else {
            let i = parts(&g, "copper_strap")[0];
            let h = g.sim.parts[i].body;
            g.sim.phys.bodies[h].set_linvel(vec3(0.0, 3.0, 4.0), true);
            for _ in 0..90 { g.sim.step(); }
        }
        let mut most = 0.0f32;
        for _ in 0..60 * 10 {
            g.update(&Input::default(), DT);
            most = most.max(g.me.state.hurt);
        }
        assert!(most == 0.0, "{how} {most}");
    }
}
/// 压着的货：在底下弄断柱子会被砸，站远了没事；塌了以后铁拿得走
#[test]
fn pile_falls_when_the_prop_goes() {
    let mut hurt = vec![];
    for y in [0.2, -7.0] {
        let mut g = at("pile", 0.0, y);
        // 石板底下是垒平的石台
        if y > 0.0 { g.me.pos.y += 0.9; }
        tick(&mut g, &Input::default(), 0.3);
        let mut most = 0.0f32;
        let mut fell = false;
        for n in 0..60 * 9 {
            fell |= parts(&g, "loose_rock").iter().any(|i| g.sim.pos(*i).y < g.sim.ground(645.0, -327.0) + 1.5);
            // 一下一下敲柱子，敲到断开
            if n % 24 == 0 && n < 60 * 6 {
                if let Some(i) = parts(&g, "prop_post").first().copied() {
                    let p = g.sim.pos(i);
                    g.sim.wield(&engine::world::heft::Heft::HAMMER, i, p, Vec3::NEG_Z);
                }
            }
            g.update(&Input::default(), DT);
            most = most.max(g.me.state.hurt);
        }
        hurt.push(most);
        assert!(fell, "石头没塌");
        if y < 0.0 {
            // 塌完了，铁还在，收得进背包
            let i = parts(&g, "big_iron")[0];
            assert!(g.sim.body_mass(i) < 60.0 && g.sim.pocket(i).is_ok());
        }
    }
    println!("{hurt:?}");
    assert!(hurt[0] > 0.1 && hurt[1] == 0.0, "{hurt:?}");
}
/// 冰封的营地：锤子砸得开冰，冰爪拿得到；弄湿了站在那里会冻伤，穿着皮袄就不会
#[test]
fn frozen_camp_bites_when_wet() {
    let mut hurt = vec![];
    for coat in [false, true] {
        let mut g = at("frozen", 2.6, 0.0);
        if coat {
            put_on(&mut g, "fur_coat");
        }
        let mut most = 0.0f32;
        for _ in 0..60 * 200 {
            g.me.state.wet = 1.0;
            g.update(&Input::default(), DT);
            most = most.max(g.me.state.hurt);
        }
        println!("{:?} {:?}", g.me.state, g.me.felt);
        hurt.push(most);
    }
    assert!(hurt[0] > 0.2 && hurt[1] < 0.05, "{hurt:?}");
    let mut g = at("frozen", 0.0, -2.2);
    let claws = parts(&g, "ice_claws")[0];
    dig_out(&mut g, claws);
    assert!(g.me.bag.items.iter().any(|p| p.title == "冰爪"), "{:?} 剩 {}", g.target(), parts(&g, "ice_tomb").len());
}
/// 鹰巢：空着肚子一口气爬不上去，会滑下来；吃饱了，或者戴着冰爪，就上得去
#[test]
fn nest_needs_strength() {
    let mut got = vec![];
    for (fed, claws) in [(0.0, false), (300.0, false), (0.0, true)] {
        let mut g = at("nest", -7.5, 0.0);
        if claws {
            put_on(&mut g, "ice_claws");
        }
        g.me.fed = fed;
        let nest = g.people.spots.iter().find(|s| s.name == "nest").unwrap().at;
        let y0 = g.me.pos.y;
        let (mut top, mut low, mut hurt) = (0.0f32, 1.0f32, 0.0f32);
        for _ in 0..60 * 34 {
            let d = nest - vec2(g.me.pos.x, g.me.pos.z);
            if d.length() < 0.7 { break; }
            g.me.yaw = (-d.x).atan2(-d.y);
            g.update(&Input { fwd: 1.0, jump: true, ..Default::default() }, DT);
            (top, low, hurt) = (top.max(g.me.pos.y - y0), low.min(g.me.breath), hurt.max(g.me.state.hurt));
        }
        println!("肚子 {fed} 冰爪 {claws} 从 {y0:.0} 爬了 {top:.1} 米，最少剩 {low:.2} 口气，伤 {hurt}，在 {:?}", g.me.pos);
        got.push((top, low));
    }
    assert!(got[0].1 <= 0.0 && got[1].1 > 0.2 && got[2].1 > 0.2 && got[1].0 > 31.0 && got[2].0 > 31.0, "{got:?}");
}
/// 五种矿脉摆在地图上：开局附近的石锤敲得动，铁矿在远处
#[test]
fn veins_are_on_the_map() {
    let g = at("camp", 0.0, 0.0);
    for v in ["lime_vein", "copper_vein", "sulfur_vein", "niter_vein"] {
        let i = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == v).unwrap_or_else(|| panic!("附近没有 {v}"));
        assert!(g.sim.pos(i).distance(vec3(0.0, 0.0, 60.0)) < 60.0);
    }
    let mut g = at("pile", -127.0, 18.0);
    tick(&mut g, &Input::default(), 0.2);
    assert!(!parts(&g, "iron_vein").is_empty());
}
