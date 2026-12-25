//! 没见过的东西：材料表里只写它由什么做成、几度化，不写任何反应，看表现对不对。
//! 这里的材料都不在游戏里。规则改了以后，它们该怎样还得怎样；为了过测试给谁单独写规则，就是错的。
use engine::base::math::*;
use engine::content::matter::*;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const NEW: &str = r#"
material cheese "奶酪" { color = [0.95, 0.75, 0.30]; density = 1080; tough = 60; hard = 0.05; water = 0.40; fat = 0.30; protein = 0.25; rock = 0.05; soften = 40; melt = 65; }
material wax "蜡" { color = [0.92, 0.88, 0.74]; density = 900; tough = 40; hard = 0.05; fat = 1; soften = 38; melt = 62; }
material chocolate "巧克力" { color = [0.24, 0.12, 0.06]; density = 1250; tough = 20; hard = 0.1; fat = 0.35; sugar = 0.5; protein = 0.08; fiber = 0.07; soften = 28; melt = 34; }
material bone "骨头" { color = [0.88, 0.84, 0.72]; density = 1800; tough = 90; hard = 0.45; lime = 0.6; protein = 0.3; water = 0.1; }
material sugar_lump "糖块" { color = [0.95, 0.94, 0.90]; density = 1500; tough = 12; hard = 0.1; sugar = 1; }
material bread "面包" { color = [0.78, 0.58, 0.32]; density = 260; tough = 25; hard = 0; water = 0.35; sugar = 0.5; protein = 0.1; fat = 0.03; fiber = 0.02; absorb = 0.6; }
material leather "皮革" { color = [0.40, 0.24, 0.13]; density = 900; tough = 500; hard = 0.05; protein = 0.8; fat = 0.1; water = 0.1; break = splinter; }
"#;
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), NEW.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::vacant(pg, "island");
    s.arrive(vec3(9.0, 0.0, -28.0));
    s.sky.hold = true;
    s.run(0.5);
    s
}
/// 边长 w 米的一块，落稳
fn put(name: &str, w: f32) -> (Sim, usize) {
    let mut s = world();
    let m = s.lib().find(name).unwrap();
    let at = vec3(9.0, s.ground(9.0, -28.0) + w / 2.0 + 0.02, -28.0);
    let kg = s.lib().get(m).density * w * w * w;
    let i = s.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(w / 2.0), Pose::from_translation(at), kg, Vec3::ZERO, 18.0);
    s.run(1.0);
    (s, i)
}
/// 世界上现在有多少公斤这种东西
fn kg(s: &Sim, name: &str) -> f32 {
    let Some(m) = s.lib().find(name) else { return 0.0 };
    let solid: f32 = s.parts.iter().filter(|p| p.alive && p.mat == m).map(|p| p.mass).sum();
    let pool = s.field.slot(m).map_or(0.0, |k| s.field.liq[k].iter().sum::<f32>() * 0.25 * s.lib().get(m).density);
    solid + pool
}
fn fire(s: &mut Sim, i: usize, secs: f32, mut stop: impl FnMut(&Sim) -> bool) -> f32 {
    let at = s.pos(i);
    for k in 0..(secs / DT) as usize {
        let p = if s.parts[i].alive { s.pos(i) } else { at };
        s.tool_fire(p, DT);
        s.step();
        if stop(s) {
            return k as f32 * DT;
        }
    }
    secs
}
/// 每下 150 焦轻轻敲，几下碎
fn taps(s: &mut Sim, i: usize) -> usize {
    for k in 0..30 {
        if !s.parts[i].alive {
            return k;
        }
        let at = s.pos(i);
        s.damage(i, 150.0, at);
    }
    99
}
fn say(s: &Sim, i: usize, what: &str, names: &[&str]) {
    let p = &s.parts[i];
    let v: Vec<String> = names.iter().map(|n| format!("{n} {:.2}", kg(s, n))).collect();
    eprintln!("{what}：在 {} {:.0} ℃ {:.2} 公斤 着 {} 焦 {:.2}；{v:?}；发生过 {:?}", p.alive, p.t, p.mass, p.burning, p.char, s.happened.iter().filter(|h| h.contains('~') || h.starts_with("acid") || h.starts_with("burn")).collect::<Vec<_>>());
}
/// 奶酪：烤软、化成一摊、凉了又凝住；接着烤就干成一块、着火；冻透了一敲就碎
#[test]
fn cheese_melts_sets_and_browns() {
    let (mut s, i) = put("cheese", 0.2);
    let m0 = s.parts[i].mass;
    let mut runny = 0.0f32;
    let t = fire(&mut s, i, 30.0, |s| {
        runny = runny.max(kg(s, "cheese~melt"));
        s.parts[i].mass < m0 * 0.65
    });
    say(&s, i, &format!("烤了 {t:.1} 秒，最多同时淌着 {runny:.2} 公斤"), &["cheese", "cheese~melt", "cheese~dry"]);
    assert!(t < 20.0 && runny > 0.02 && s.parts[i].t < 66.0, "没化");
    let was = s.parts[i].mass;
    s.run(60.0);
    say(&s, i, "凉了一分钟", &["cheese", "cheese~melt", "cheese~dry"]);
    let (set, melt, crust) = (kg(&s, "cheese"), kg(&s, "cheese~melt"), kg(&s, "cheese~dry"));
    assert!(melt < 0.05 && set + crust > was * 1.1, "淌下来的没凝住");
    // 烤干的只少了水，别的一点不少
    let all = set + melt + crust / 0.6;
    assert!((all - m0).abs() < m0 * 0.05, "{m0} {all}");
    fire(&mut s, i, 40.0, |s| s.happened.contains("burn_cheese~dry"));
    say(&s, i, "接着烤", &["cheese", "cheese~melt", "cheese~dry"]);
    assert!(s.happened.contains("burn_cheese~dry"), "烤不着");
}
#[test]
fn cold_makes_it_snap() {
    let (mut s, i) = put("cheese", 0.2);
    let warm = taps(&mut s, i);
    let (mut s, i) = put("cheese", 0.2);
    for _ in 0..60 * 20 {
        let p = s.pos(i);
        s.tool_cold(p, DT);
        s.step();
    }
    let (t, m) = (s.parts[i].t, s.lib().get(s.parts[i].mat).clone());
    let cold = taps(&mut s, i);
    eprintln!("奶酪平常 {warm} 下碎，冻到 {t:.0} ℃ {cold} 下碎；硬 {:.2} → {:.2}，脆 {:.2}", m.hard_at(18.0), m.hard_at(t), m.brittle(t));
    assert!(m.brittle(t) > 0.8 && m.brk_at(t) == Break::Shatter && m.hard_at(t) > m.hard_at(18.0) * 3.0);
    assert!(cold < warm, "{cold} {warm}");
    assert!(m.brk_at(50.0) == Break::Ductile && m.give(39.0) == 0.0 && m.give(65.0) == 1.0);
}
/// 蜡没有水，化了烧干也不留渣，那一摊点得着；巧克力三十几度就化
#[test]
fn wax_and_chocolate() {
    let (mut s, i) = put("wax", 0.2);
    let t = fire(&mut s, i, 60.0, |s| kg(s, "wax~melt") > 1.5);
    say(&s, i, &format!("蜡烤 {t:.1} 秒"), &["wax", "wax~melt"]);
    assert!(t < 30.0);
    let t = fire(&mut s, i, 90.0, |s| s.happened.contains("burn_wax~melt"));
    say(&s, i, &format!("蜡再烤 {t:.1} 秒"), &["wax", "wax~melt", "ash", "charcoal"]);
    assert!(s.happened.contains("burn_wax~melt"));
    assert!(s.lib().find("wax~dry").is_none());
    let (mut s, i) = put("chocolate", 0.12);
    let t = fire(&mut s, i, 60.0, |s| kg(s, "chocolate~melt") > 0.5);
    say(&s, i, &format!("巧克力烤 {t:.1} 秒"), &["chocolate", "chocolate~melt"]);
    assert!(t < 15.0);
}
/// 骨头：酸里冒泡，剩下软渣；火里只焦不着大火；石头一样不化。糖：化进水里，晾干了又析出来
#[test]
fn bone_and_sugar() {
    let (mut s, i) = put("bone", 0.2);
    let m0 = s.parts[i].mass;
    let g = s.pos(i);
    let acid = s.lib().find("acid").unwrap();
    s.emit(acid, 40.0, g, 18.0);
    s.run(40.0);
    say(&s, i, "骨头泡酸", &["bone", "pulp", "salt"]);
    assert!(kg(&s, "bone") < m0 * 0.95 && kg(&s, "pulp") > 0.02);
    let (mut s, i) = put("wax", 0.12);
    let m0 = s.parts[i].mass;
    let g = s.pos(i);
    s.emit(acid, 20.0, g, 18.0);
    s.run(20.0);
    assert!((kg(&s, "wax") - m0).abs() < 1e-3, "蜡不怕酸");
    let (mut s, i) = put("sugar_lump", 0.08);
    let m0 = s.parts[i].mass;
    let water = s.lib().find("water").unwrap();
    let (at, w) = (s.pos(i), s.field.slot(water).unwrap());
    for c in s.field.around(vec2(at.x, at.z), 5.0) {
        s.field.liq[w][c] = 0.2;
        s.field.wake(c);
    }
    s.run(30.0);
    say(&s, i, "糖泡水", &["sugar_lump", "sugar_lump~sol"]);
    assert!(kg(&s, "sugar_lump") < m0 * 0.9 && kg(&s, "sugar_lump~sol") > 0.2);
}
/// 面包、皮革：没有熔点，先烤干再烧，皮革成炭
#[test]
fn bread_and_leather_burn() {
    for n in ["bread", "leather"] {
        let (mut s, i) = put(n, 0.2);
        let t = fire(&mut s, i, 90.0, |s| s.happened.iter().any(|h| h.starts_with("burn_")));
        say(&s, i, &format!("{n} 烧 {t:.1} 秒"), &[n, "bread~dry", "leather~dry", "charcoal"]);
        assert!(t < 60.0, "{n} 烧不着");
    }
}
/// 丢进锅里烧：化开；倒出来是一摊，凉了又凝住，一点不少
#[test]
fn cheese_in_a_pot() {
    let mut s = world();
    let here = vec3(9.0, s.ground(9.0, -28.0), -28.0);
    let e = s.spawn_asset("cauldron", here, 0.0).unwrap();
    s.run(1.0);
    let pot = (0..s.parts.len()).find(|i| s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
    let m = s.lib().find("cheese").unwrap();
    for k in 0..3 {
        let at = Pose::from_translation(s.pos(pot) + Vec3::Y * (0.5 + 0.2 * k as f32));
        s.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(0.06), at, 1.8, Vec3::ZERO, 18.0);
    }
    s.run(3.0);
    let has = |s: &Sim, n: &str| s.lib().find(n).and_then(|m| s.parts[pot].mix.as_ref().unwrap().items.iter().find(|q| q.0 == m)).map_or(0.0, |q| q.1);
    assert!(has(&s, "cheese") > 5.0, "没掉进锅里");
    let mut t = 0.0;
    while has(&s, "cheese~melt") < 5.0 && t < 120.0 {
        s.tool_fire(here + Vec3::Y * 0.1, DT);
        s.step();
        t += DT;
    }
    eprintln!("锅里 {t:.1} 秒化开，{:.0} ℃：{:?}", s.parts[pot].t, s.parts[pot].mix.as_ref().unwrap().items.iter().map(|q| (s.lib().get(q.0).title.as_str(), q.1)).collect::<Vec<_>>());
    assert!(has(&s, "cheese~melt") >= 5.0, "锅里没化开");
    s.spill(pot);
    s.run(3.0);
    let runny = kg(&s, "cheese~melt");
    let mut secs = 3;
    while kg(&s, "cheese~melt") > 0.1 && secs < 90 {
        s.run(1.0);
        secs += 1;
    }
    let (set, melt, crust) = (kg(&s, "cheese"), kg(&s, "cheese~melt"), kg(&s, "cheese~dry"));
    eprintln!("倒出来淌着 {runny:.2}，{secs} 秒凝住 {set:.2}，还淌着 {melt:.2}，烤干 {crust:.2}");
    assert!(runny > 1.0 && melt < 0.1 && set + crust / 0.6 > 4.8, "倒出来该先淌一会儿再凝住");
}
/// 拿在手里按 E：奶酪吃得下，吃饱了剩下的还在手里；生肉要先烤；石头、蜡吃不了
#[test]
fn eats_what_is_food() {
    use lulu::game::{Game, Input};
    for (n, kg, eaten) in [("cheese", 1.0, true), ("bread", 0.1, true), ("roast", 2.0, true), ("meat", 2.0, false), ("wax", 1.0, false), ("stone", 2.0, false)] {
        let mut g = Game::new(false);
        g.save_path = std::env::temp_dir().join(format!("lulu-eat-{}.sav", std::process::id())).to_string_lossy().into();
        g.start_new();
        let mut f = lulu::content::builtin();
        f.push(("t.lulu".into(), NEW.into()));
        let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
        g.sim = Sim::vacant(pg, "island");
        g.me.pos = vec3(9.0, 0.0, -28.0);
        g.sim.arrive(g.me.pos);
        g.me.pos.y = g.sim.ground(9.0, -28.0) + 0.95;
        let m = g.sim.lib().find(n).unwrap();
        let w = (kg / g.sim.lib().get(m).density).cbrt() / 2.0;
        let at = g.me.pos + vec3(0.0, 0.3, -0.9);
        let i = g.sim.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(w), Pose::from_translation(at), kg, Vec3::ZERO, 18.0);
        g.take_hold(i, at, 0.9);
        g.update(&Input { take: true, ..Default::default() }, 1.0 / 60.0);
        let left = if g.sim.parts[i].alive { g.sim.parts[i].mass } else { 0.0 };
        eprintln!("{n} {kg} 公斤：还剩 {left:.2}，顶 {:.0} 秒", g.me.fed);
        assert_eq!(g.me.fed > 0.0, eaten, "{n}");
        assert_eq!(left < kg - 0.01, eaten, "{n}");
    }
}
/// 能不能吃，也从成分看
#[test]
fn what_is_food() {
    let s = world();
    let food = |n: &str| s.lib().get(s.lib().find(n).unwrap()).food();
    assert!(food("cheese") > 2000.0 && food("bread") > 1000.0 && food("chocolate") > 3000.0);
    assert!(food("bone") == 0.0 && food("wax") == 0.0 && food("wood") == 0.0 && food("stone") == 0.0);
}
/// 游戏里原来就有的，成分推出来的烧法要和照着实物定的数对得上
#[test]
fn known_things_burn_as_before() {
    let s = world();
    let lib = s.lib();
    // 几度着火、每公斤放热、烧多快、火苗几度、用多少氧气、留多少炭
    for (n, at, heat, rate, flame, air, coal) in [
        ("wood", 300.0, 15000.0, 0.018, 950.0, 0.85, 0.15),
        ("leaf", 250.0, 14000.0, 0.020, 850.0, 0.95, 0.0),
        ("straw", 220.0, 14000.0, 0.020, 850.0, 0.95, 0.0),
        ("cloth", 260.0, 15000.0, 0.020, 850.0, 0.95, 0.0),
        ("rope", 260.0, 15000.0, 0.015, 850.0, 0.95, 0.0),
        ("cut_reed", 220.0, 14000.0, 0.014, 850.0, 0.95, 0.0),
        ("charcoal", 350.0, 32800.0, 0.005, 1200.0, 2.67, 0.0),
        ("oil", 250.0, 42000.0, 0.030, 1050.0, 3.40, 0.0),
    ] {
        let r = lib.burns(lib.find(n).unwrap()).unwrap();
        let c = r.out.iter().find(|o| lib.get(o.0).name == "charcoal").map_or(0.0, |o| o.1);
        eprintln!("{n} {:.0} {:.0} {:.4} {:.0} {:.2} {c:.2}；{:?}", r.at, r.heat, r.rate, r.flame, r.air, r.out.iter().map(|o| (lib.get(o.0).name.as_str(), o.1)).collect::<Vec<_>>());
        let sum: f32 = r.out.iter().map(|o| o.1).sum();
        assert!((sum - 1.0 - r.air).abs() < 1e-3, "{n} 分量不守恒");
        let near = |a: f32, b: f32, k: f32| (a - b).abs() <= b.abs() * k + 1e-4;
        assert!(near(r.at, at, 0.01) && near(r.heat, heat, 0.12) && near(r.rate, rate, 0.06) && near(r.flame, flame, 0.10) && near(r.air, air, 0.15) && (c - coal).abs() < 0.13, "{n}");
    }
}
/// 模拟里不许再按名字认材料。只剩两种例外：世界本身有的水、冰、水汽、熔岩、灰；和一个动作做出来的东西（割草得干草，搓出绳子……）
#[test]
fn no_material_is_known_by_name() {
    let allow = ["water", "ice", "steam", "lava", "ash", "straw", "rope", "cut_reed", "wood"];
    // 这几样只能当产物，不能拿来判断一件东西是什么
    let made = ["straw", "rope", "cut_reed", "wood"];
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut bad = vec![];
    let mut dirs = vec![std::path::PathBuf::from("engine/src/world")];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
                continue;
            }
            for (k, l) in std::fs::read_to_string(&f).unwrap().lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                for m in pg.lib.mats.iter().map(|m| m.name.as_str()) {
                    let q = format!("\"{m}\"");
                    let named = l.contains(&q) && (l.contains("find(") || l.contains(".name") || l.contains("matches!"));
                    let ok = allow.contains(&m) && !(made.contains(&m) && l.contains(".name"));
                    if named && !ok {
                        bad.push(format!("{}:{} {}", f.display(), k + 1, l.trim()));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "按名字认材料，改成看它的特性：{bad:#?}");
}
/// 存完档，材料表最前面插进了七种新的：背包里的、收在远处的，都还是原来那样东西
#[test]
fn saves_open_after_new_things_are_added() {
    use lulu::{people::People, save, story::Story, wild::Wild};
    let build = |new: bool| {
        let mut f = lulu::content::builtin();
        if new {
            f.insert(0, ("a.lulu".into(), NEW.into()));
        }
        Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])))
    };
    let (home, away) = (vec3(9.0, 0.0, -28.0), vec3(9.0, 0.0, 300.0));
    let mut s = Sim::vacant(build(false), "island");
    s.arrive(home);
    s.sky.hold = true;
    let mut pl = save::Player { pos: away, ..Default::default() };
    for (k, n) in ["meat", "iron", "straw", "wood"].iter().enumerate() {
        let m = s.lib().find(n).unwrap();
        for far in [false, true] {
            let at = vec3(6.0 + k as f32, s.ground(9.0, -28.0) + 0.5, if far { -28.0 } else { -26.0 });
            let kg = s.lib().get(m).density * 0.008;
            let i = s.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(0.1), Pose::from_translation(at), kg, Vec3::ZERO, 18.0);
            if !far {
                pl.bag.items.push(s.pocket(i).unwrap());
            }
        }
    }
    s.run(1.0);
    let count = |s: &Sim| ["meat", "iron", "straw", "wood"].map(|n| kg(s, n));
    let was = count(&s);
    s.arrive(away);
    let (mut pp, mut wd, mut st) = (People::new(&mut s), Wild::new(&s), Story::new(false));
    let d = save::pack(&mut s, &mut pp, &mut wd, &mut st, &mut pl);
    // 再存一遍、再读一遍，编号不能越换越乱
    let (mut s, mut pp, mut wd, mut st, mut pl) = save::unpack(build(true), d).unwrap();
    let d = save::pack(&mut s, &mut pp, &mut wd, &mut st, &mut pl);
    let (mut s, _, _, _, pl) = save::unpack(build(true), d).unwrap();
    s.arrive(home);
    s.run(0.2);
    let now = count(&s);
    for k in 0..4 {
        assert!((was[k] - now[k]).abs() < 0.01 * was[k], "收在远处的变了：{was:?} → {now:?}");
    }
    for (p, n) in pl.bag.items.into_iter().zip(["meat", "iron", "straw", "wood"]) {
        assert_eq!(s.lib().get(p.mat).name, n);
        let ids = s.unpocket(p, home + Vec3::Y * 8.0);
        assert_eq!(s.lib().get(s.parts[ids[0]].mat).name, n, "背包里的 {n} 变了");
    }
}
/// 玩到一半热换：末尾添新材料行；给旧材料添熔点要重新进入，话要说得让人看懂
#[test]
fn live_edits_say_what_needs_reentering() {
    let build = |f: &[(String, String)]| lulu::content::compile(f).unwrap_or_else(|e| panic!("{}", e[0]));
    let f = lulu::content::builtin();
    let old = build(&f);
    let mut more = f.clone();
    more.push(("t.lulu".into(), NEW.into()));
    assert!(engine::world::stream::renew::fits(&old, &build(&more), "island").is_empty());
    let mut bent = more.clone();
    let last = bent.last_mut().unwrap();
    last.1 = last.1.replace("fat = 1; soften = 38; melt = 62;", "fat = 1;");
    let say = engine::world::stream::renew::fits(&build(&more), &build(&bent), "island");
    assert!(say[0].msg.contains("wax") && say[0].msg.contains("重新进入"), "{}", say[0].msg);
}
