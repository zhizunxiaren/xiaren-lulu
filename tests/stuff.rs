//! 没见过的东西：材料表里只写它由什么做成、几度化，不写任何反应，看表现对不对。
//! 除了实验场摆的那几样，这里的材料都不在游戏里。规则改了以后，它们该怎样还得怎样；为了过测试给谁单独写规则，就是错的。
use engine::base::math::*;
use engine::content::matter::*;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const NEW: &str = r#"
material bakelite "电木" { color = [0.25, 0.12, 0.08]; density = 1350; tough = 40; hard = 0.5; resin = 0.6; fiber = 0.4; }
material rosin "松脂" { color = [0.80, 0.52, 0.18]; density = 1070; tough = 10; hard = 0.2; resin = 1; melt = 90; }
material foam "泡沫塑料" { color = [0.95, 0.95, 0.95]; density = 30; tough = 30; hard = 0.02; resin = 1; melt = 110; }
material alcohol "酒精" { color = [0.80, 0.85, 0.90]; density = 800; phase = liquid; spirit = 0.95; water = 0.05; }
material egg "蛋液" { color = [0.95, 0.75, 0.25]; density = 1040; phase = liquid; water = 0.75; protein = 0.13; fat = 0.11; rock = 0.01; }
material soap "肥皂" { color = [0.90, 0.88, 0.75]; density = 1000; tough = 60; hard = 0.05; fat = 0.75; salt = 0.10; water = 0.15; dissolves = true; }
material flour "面粉" { color = [0.94, 0.91, 0.84]; density = 600; tough = 10; hard = 0; phase = powder; sugar = 0.75; protein = 0.12; fiber = 0.03; water = 0.10; }
material cotton "棉花" { color = [0.95, 0.95, 0.93]; density = 40; tough = 40; hard = 0; break = splinter; fiber = 1; absorb = 4; }
material apple "苹果" { color = [0.80, 0.20, 0.15]; density = 850; tough = 40; hard = 0.1; water = 0.85; sugar = 0.12; fiber = 0.03; }
material wool "羊毛" { color = [0.90, 0.87, 0.80]; density = 90; tough = 60; hard = 0; break = splinter; protein = 0.95; fat = 0.03; absorb = 1; }
material horn "牛角" { color = [0.35, 0.28, 0.20]; density = 1300; tough = 300; hard = 0.4; protein = 0.93; water = 0.07; }
material propane "煤气" { density = 1.9; cp = 1.7; phase = gas; fat = 1; }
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
/// 试验点二十米以内现在有多少公斤这种东西。岛上别处摆着的奶酪、糖不算
fn kg(s: &Sim, name: &str) -> f32 {
    let Some(m) = s.lib().find(name) else { return 0.0 };
    let here = |p: Vec3| vec2(p.x - 9.0, p.z + 28.0).length() < 20.0;
    let solid: f32 = s.parts.iter().enumerate().filter(|(i, p)| p.alive && p.mat == m && here(s.pos(*i))).map(|(_, p)| p.mass).sum();
    let pool = s.field.slot(m).map_or(0.0, |k| s.field.liq[k].iter().sum::<f32>() * 0.25 * s.lib().get(m).density);
    // 面上结的冰，记在那种液体的格子里
    let ice = name.strip_suffix("~ice").and_then(|n| s.lib().find(n)).map_or(0.0, |k| {
        let main = |i: usize| s.field.main_liquid(i) == Some(k);
        (0..s.field.ice.len()).filter(|i| s.field.ice[*i] > 0.0 && main(*i)).map(|i| s.field.ice[i]).sum::<f32>() * 0.25 * s.lib().get(k).density
    });
    solid + pool + ice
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
/// 引擎的正式代码不许按名字认材料。能叫出名字的只有下面这几样公共产物，每样写明为什么；
/// 名字恰好和材料一样、其实说的是别的东西，列在后一张里。多出来一处、或者名单里有用不上的，都不过
#[test]
fn no_material_is_known_by_name() {
    #[rustfmt::skip]
    let common = [
        ("air", "空气：世界本来就泡在里头，烧东西从里头取氧"),
        ("water", "清水：海、湖、雨、雪、法杖喷的，还有东西里烤出来的都是它"),
        ("steam", "水汽：水烧开、东西烧着都冒"),
        ("co2", "烧完的废气，石灰质遇酸也冒"),
        ("so2", "带硫的东西烧着冒的毒气"),
        ("monoxide", "碳没烧透冒的毒气"),
        ("charcoal", "有机质闷着烧剩下的炭"),
        ("ash", "烧完剩下的灰"),
        ("hydrogen", "酸和水碰上活泼金属冒的气"),
        ("smoke", "火药一类炸开冒的烟"),
        ("soap", "油脂遇碱成的皂"),
        ("salt", "酸和石灰质反应剩下的盐"),
        ("pulp", "有机质被酸泡烂剩下的软渣"),
        ("sand", "石头类被酸蚀散剩下的砂"),
        ("oxygen", "带氧的东西分解冒的气，火遇着它更旺"),
        ("ammonia", "铵盐遇碱、受热冒的气"),
        ("sulfide_gas", "硫化物遇酸冒的气"),
        ("nitrogen_dioxide", "硝酸蚀金属冒的气"),
        ("white_lees", "换出来化不开的盐，多半是白的"),
        ("blue_lees", "铜的氢氧化物、碳酸盐是蓝的"),
        ("brown_lees", "三价铁的沉淀是红褐的"),
        ("black_lees", "重金属的硫化物是黑的"),
    ];
    #[rustfmt::skip]
    let other = [
        ("content/made.rs", "PARTS", "成分表里的一栏"),
        ("content/matter.rs", "=> m.made.", "成分表里的一栏"),
        ("content/matter.rs", "m.look", "画成什么样子"),
        ("content/matter.rs", "if name == \"air\"", "登记空气时定它是气"),
        ("content/lang.rs", "\"stone_look\"", "画成什么样子"),
        ("content/lang.rs", "lib.add(", "没写空气的内容里补上空气"),
        ("view/render/passes.rs", "&|ps|", "画面分几遍画，每遍叫什么"),
        ("content/lang.rs", "没有材料，例如写成", "写错时给的例子"),
        ("world/terrain.rs", "ZONES", "地形的名字"),
        ("world/terrain.rs", "=> ball(", "地形的名字"),
        ("world/chem/kiln.rs", "self.event(", "报一声烧成了炭，给任务听的"),
    ];
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let (mut bad, mut used) = (vec![], std::collections::HashSet::new());
    let mut dirs = vec![std::path::PathBuf::from("engine/src")];
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
                continue;
            }
            let (at, text) = (f.display().to_string().replace('\\', "/"), std::fs::read_to_string(&f).unwrap());
            // 文件末尾自带的测试不算
            let text = text.split("#[cfg(test)]").next().unwrap();
            for (k, l) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                for m in pg.lib.mats.iter().filter(|m| !m.name.contains('~')) {
                    if ![&m.name, &m.title].iter().any(|n| l.contains(&format!("\"{n}\""))) {
                        continue;
                    }
                    if let Some(o) = other.iter().position(|o| at.ends_with(o.0) && l.contains(o.1)) {
                        used.insert(format!("{o}"));
                    } else if l.contains("find(") && common.iter().any(|c| c.0 == m.name) {
                        used.insert(m.name.clone());
                    } else {
                        bad.push(format!("{at}:{} {}：{}", k + 1, m.name, l.trim()));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "按名字认材料，改成看它的特性：{bad:#?}");
    let idle: Vec<_> = common.iter().map(|c| c.0.to_string()).chain((0..other.len()).map(|o| o.to_string())).filter(|n| !used.contains(n)).collect();
    assert!(idle.is_empty(), "名单里这几条用不上了，删掉：{idle:?}");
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
    last.1 = last.1.replace("resin = 1; melt = 90;", "resin = 1;");
    let say = engine::world::stream::renew::fits(&build(&more), &build(&bent), "island");
    assert!(say[0].msg.contains("rosin") && say[0].msg.contains("重新进入"), "{}", say[0].msg);
}
/// 地上倒一摊
fn pour(name: &str, kg: f32) -> (Sim, Vec3) {
    let mut s = world();
    let m = s.lib().find(name).unwrap();
    let at = vec3(9.0, s.ground(9.0, -28.0), -28.0);
    s.emit(m, kg, at, 18.0);
    s.run(0.5);
    (s, at)
}
/// 塑料：烤了变软、化成一摊、那一摊凉了凝住；接着烧着火；不怕酸，不导电，浮在水上
#[test]
fn plastics_melt_set_and_burn() {
    for (n, w, soon) in [("plastic", 0.2, 40.0), ("rosin", 0.2, 40.0), ("foam", 0.6, 20.0)] {
        let (mut s, i) = put(n, w);
        let (m0, runny) = (s.parts[i].mass, format!("{n}~melt"));
        let t = fire(&mut s, i, 60.0, |s| kg(s, &runny) > m0 * 0.2);
        say(&s, i, &format!("{n} 烤 {t:.1} 秒"), &[n, &runny]);
        assert!(t < soon, "{n} 没化");
        let mut cool = 0;
        while kg(&s, &runny) > 0.02 * m0 && cool < 90 && !s.happened.contains(&format!("burn_{n}~melt")) {
            s.run(1.0);
            cool += 1;
        }
        say(&s, i, &format!("{n} 凉 {cool} 秒"), &[n, &runny]);
        // 对着凝住的那一片接着烧
        let near = |q: &usize| s.parts[*q].alive && s.lib().get(s.parts[*q].mat).name == n;
        let i = (0..s.parts.len()).filter(near).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass)).unwrap();
        assert!((kg(&s, n) + kg(&s, &runny) - m0).abs() < 0.03 * m0, "{n} 少了");
        fire(&mut s, i, 60.0, |s| s.happened.iter().any(|h| h.starts_with(&format!("burn_{n}"))));
        assert!(s.happened.iter().any(|h| h.starts_with(&format!("burn_{n}"))), "{n} 烧不着");
    }
    let s = world();
    let m = |n: &str| s.lib().get(s.lib().find(n).unwrap());
    let acid = s.lib().find("acid").unwrap();
    for n in ["plastic", "rubber", "bakelite", "rosin"] {
        assert!(!m(n).conducts && !s.lib().pair.contains_key(&(s.lib().find(n).unwrap(), acid)), "{n}");
    }
    assert!(m("plastic").bounce > 0.3 && m("plastic").give(100.0) > 0.2 && m("bakelite").give(400.0) == 0.0);
}
/// 橡胶平常打不碎，在寒气里冻透了一敲就碎；电木、橡胶不化，直接烧
#[test]
fn rubber_snaps_when_frozen_and_burns() {
    for (n, cold) in [("rubber", true), ("bakelite", false)] {
        let (mut s, i) = put(n, 0.2);
        let t = fire(&mut s, i, 90.0, |s| s.parts[i].burning);
        say(&s, i, &format!("{n} 烧 {t:.1} 秒"), &[n]);
        assert!(s.parts[i].burning && s.lib().find(&format!("{n}~melt")).is_none());
        if !cold {
            continue;
        }
        let (mut s, i) = put(n, 0.2);
        let warm = taps(&mut s, i);
        let (mut s, i) = put(n, 0.2);
        for _ in 0..60 * 30 {
            let p = s.pos(i);
            s.tool_cold(p, DT);
            s.step();
        }
        let (t, m) = (s.parts[i].t, s.lib().get(s.parts[i].mat).clone());
        let hits = taps(&mut s, i);
        eprintln!("{n} 平常 {warm} 下，冻到 {t:.0} ℃ 脆 {:.2}，{hits} 下", m.brittle(t));
        assert!(m.brittle(t) > 0.5 && m.brk_at(t) == Break::Shatter && hits < warm);
        assert!(m.brittle(-15.0) == 0.0, "普通的冷天不该脆");
    }
}
/// 酒精、汽油：不自己着，一点就着；烧开了跑出来的气遇火就炸开
#[test]
fn spirits_flash() {
    for n in ["alcohol", "petrol", "oil"] {
        let (mut s, at) = pour(n, 4.0);
        s.run(5.0);
        assert!(s.happened.iter().all(|h| !h.starts_with("burn_")), "{n} 自己着了");
        let m0 = kg(&s, n);
        let mut t = 0.0;
        while !s.happened.contains(&format!("burn_{n}")) && t < 30.0 {
            s.tool_fire(at, DT);
            s.step();
            t += DT;
        }
        s.run(20.0);
        eprintln!("{n} {t:.2} 秒点着，20 秒后 {m0:.2} → {:.2}；{:?}", kg(&s, n), s.happened);
        assert!(t < 5.0 && kg(&s, n) < m0 - 1.0, "{n}");
    }
    let mut s = world();
    // 离草滩的风口远一点，煤气不会一下子吹散
    let here = vec3(-6.0, s.ground(-6.0, -28.0), -28.0);
    let gas = s.lib().find("propane").unwrap();
    for k in 0..6 {
        s.emit(gas, 0.5, here + vec3(k as f32 * 0.9 - 2.0, 0.6, 0.0), 18.0);
    }
    s.run(1.0);
    assert!(!s.happened.contains("burn_propane"));
    fire_at(&mut s, here, 3.0);
    s.run(1.0);
    assert!(s.happened.contains("burn_propane"), "煤气没着");
}
fn fire_at(s: &mut Sim, at: Vec3, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        s.tool_fire(at, DT);
        s.step();
    }
}
/// 牛奶烧不着，煮干了剩奶皮，冻得成冰；蛋液一烫就凝住，接着烤就干
#[test]
fn milk_and_eggs() {
    for (n, firm) in [("milk", "milk~dry"), ("egg", "egg~set")] {
        let mut s = world();
        let here = vec3(9.0, s.ground(9.0, -28.0), -28.0);
        let e = s.spawn_asset("cauldron", here, 0.0).unwrap();
        s.run(1.0);
        let pot = (0..s.parts.len()).find(|i| s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
        let m = s.lib().find(n).unwrap();
        s.parts[pot].mix.as_mut().unwrap().add(m, 3.0);
        let has = |s: &Sim, n: &str| s.lib().find(n).and_then(|m| s.parts[pot].mix.as_ref().unwrap().items.iter().find(|q| q.0 == m)).map_or(0.0, |q| q.1);
        let mut t = 0.0;
        while has(&s, firm) < 0.32 && t < 240.0 {
            s.tool_fire(here + Vec3::Y * 0.1, DT);
            s.step();
            t += DT;
        }
        eprintln!("锅里的 {n} {t:.0} 秒：{:?}；{:?}", s.parts[pot].mix.as_ref().unwrap().items.iter().map(|q| (s.lib().get(q.0).title.as_str(), q.1)).collect::<Vec<_>>(), s.happened);
        assert!(has(&s, firm) > 0.3, "{n} 没剩下 {firm}");
        assert!(!s.happened.contains(&format!("burn_{n}")), "{n} 着了");
        let (mut s, at) = pour(n, 3.0);
        let mut t = 0.0;
        while kg(&s, &format!("{n}~ice")) < 1.0 && t < 40.0 {
            s.tool_cold(at, DT);
            s.step();
            t += DT;
        }
        eprintln!("{n} {t:.0} 秒冻上 {:.2}，还淌着 {:.2}", kg(&s, &format!("{n}~ice")), kg(&s, n));
        assert!(kg(&s, &format!("{n}~ice")) >= 1.0, "{n} 冻不上");
        let mut t = 0.0;
        while kg(&s, &format!("{n}~ice")) > 0.5 && t < 60.0 {
            s.tool_fire(at, DT);
            s.step();
            t += DT;
        }
        eprintln!("{n} 烤 {t:.0} 秒又化开 {:.2}，剩下 {:.2}", kg(&s, n), kg(&s, firm));
        assert!(t < 60.0, "{n} 化不开");
    }
}
/// 肥皂化进水里；棉花、面粉、羊毛点得着；苹果先烤干；谁能吃谁不能吃
#[test]
fn everyday_organics() {
    let (mut s, i) = put("soap", 0.12);
    let (m0, at, w) = (s.parts[i].mass, s.pos(i), s.field.slot(s.lib().find("water").unwrap()).unwrap());
    for c in s.field.around(vec2(at.x, at.z), 5.0) {
        s.field.liq[w][c] = 0.2;
        s.field.wake(c);
    }
    s.run(30.0);
    assert!(kg(&s, "soap") < m0 * 0.95 && kg(&s, "soap~sol") > 0.1, "肥皂没化");
    for (n, soon) in [("cotton", 5.0), ("wool", 15.0), ("flour", 40.0), ("apple", 90.0), ("horn", 60.0)] {
        let (mut s, i) = put(n, 0.2);
        let t = fire(&mut s, i, 90.0, |s| s.happened.iter().any(|h| h.starts_with(&format!("burn_{n}"))));
        say(&s, i, &format!("{n} 烧 {t:.1} 秒"), &[n]);
        assert!(t < soon, "{n} {t}");
    }
    let s = world();
    let food = |n: &str| s.lib().get(s.lib().find(n).unwrap()).food();
    for n in ["apple", "milk", "egg", "egg~set", "flour"] {
        assert!(food(n) > 200.0, "{n} 该能吃");
    }
    for n in ["wool", "horn", "leather", "soap", "plastic", "rosin", "alcohol", "petrol", "rubber", "cotton"] {
        assert!(food(n) == 0.0, "{n} 不该能吃");
    }
}
/// 塑料布、尼龙绳：离火近了先化开断掉，化下来的滴在地上
#[test]
fn plastic_sheets_and_nylon_melt_through() {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), NEW.into()));
    f.push(("u.lulu".into(), r#"
asset t_line "尼龙绳" () {
  wood() anchor() translate([-0.08, -0.08, 0]) cube([0.16, 0.16, 2.6]);
  wood() anchor() translate([0, -0.05, 2.5]) cube([0.9, 0.1, 0.1]);
  plastic() cord(from = [0.8, 0, 2.5], to = [0.8, 0, 1.4], r = 0.03);
  iron() translate([0.65, -0.15, 1.1]) cube([0.3, 0.3, 0.3]);
}
asset t_sheet "塑料布" () {
  wood() anchor() translate([-0.05, -0.05, 0]) cube([0.1, 0.1, 3]);
  plastic() translate([0, 0, 1.2]) drape(u = [0, 0, 1.2], v = [1.4, 0, 0], r = 0.004);
}
"#.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    for (n, what, x, y, all) in [("t_line", "burn_rope", 0.8, 1.7, 3.3), ("t_sheet", "burn_cloth", 0.1, 1.5, 7.0)] {
        let mut s = Sim::vacant(pg.clone(), "island");
        let here = vec3(9.0, 0.0, -28.0);
        s.arrive(here);
        s.sky.hold = true;
        let here = here.with_y(s.ground(9.0, -28.0));
        s.spawn_asset(n, here, 0.0).unwrap();
        s.run(1.0);
        let (mut t, mut drops) = (0.0, 0.0f32);
        while !s.happened.contains(what) && t < 20.0 {
            s.tool_fire(here + vec3(x, y, 0.0), DT);
            s.step();
            t += DT;
        }
        for _ in 0..60 {
            s.step();
            drops = drops.max(kg(&s, "plastic~melt") + kg(&s, "plastic"));
        }
        eprintln!("{n} {t:.2} 秒断开，滴下 {drops:.3} 公斤；{:?}", s.happened);
        assert!(s.happened.contains(what) && drops > 0.01 && drops < all, "{n}");
    }
}
/// 倒在地上的一摊：干地湿地都不会一下变硬，凝住以后还是薄薄一片，盖着原来那块地，一点不少；再稀也摊不成一张纸
#[test]
fn puddles_set_slowly_and_in_place() {
    for (n, damp) in [("cheese", 0.0), ("cheese", 1.0), ("wax", 0.0), ("chocolate", 0.0)] {
        let mut s = world();
        let at = vec3(9.0, s.ground(9.0, -28.0), -28.0);
        for c in s.field.around(vec2(at.x, at.z), 2.0) {
            s.field.damp[c] = damp;
        }
        let (solid, runny) = (s.lib().find(n).unwrap(), s.lib().find(&format!("{n}~melt")).unwrap());
        let hot = s.lib().get(solid).melt + 10.0;
        s.emit(runny, 30.0, at, hot);
        s.run(3.0);
        let k = s.field.slot(runny).unwrap();
        let wet = s.field.liq[k].iter().filter(|d| **d > 0.002).count() as f32 * 0.25;
        assert!(wet < 5.0, "{n} 摊了 {wet} 平方米");
        assert!(kg(&s, n) < 1.0, "{n} 三秒就硬了 {:.1} 公斤", kg(&s, n));
        let mut t = 3.0;
        while s.field.liq[k].iter().sum::<f32>() > 0.0 && t < 90.0 {
            s.run(1.0);
            t += 1.0;
        }
        let p = s.parts.iter().filter(|p| p.alive && p.mat == solid).max_by(|a, b| a.mass.total_cmp(&b.mass)).unwrap();
        let size = engine::content::geom::half_extents(&p.geo, p.size * p.scale) * 2.0;
        println!("{n} 湿 {damp}：摊开 {wet} 平方米，{t:.0} 秒凝住，{:.1} 公斤，{size:.2}", p.mass);
        assert!(t < 60.0 && p.mass > 29.0, "{n}");
        assert!(size.y < 0.25 && size.x * size.z > 0.8 * wet && size.x * size.z < 2.5 * wet, "{n} {size}，原来 {wet}");
    }
}
/// 铁水、玻璃液、奶酪、蜡、糖凝住是同一条规则：摊在平地上的凝成一张，倒在坑里的凝成坑的样子、面上是平的，一点不少；倒得越多凝得越久
#[test]
fn metal_glass_and_wax_set_alike() {
    let mut mold = None;
    for n in ["molten_iron", "molten_glass", "cheese~melt", "wax~melt", "sugar_lump~melt"] {
        let go = |pit: bool, litres: f32| {
            let mut s = world();
            let mut at = vec3(9.0, s.ground(9.0, -28.0), -28.0);
            if pit {
                s.reshape(at, 1.0, -0.35);
                at.y = s.ground(at.x, at.z);
            }
            let k = s.lib().find(n).unwrap();
            let l = s.lib().get(k).clone();
            let (slot, want) = (s.field.slot(k).unwrap(), l.density * litres / 1000.0);
            let pg = s.pg.clone();
            let old: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive).collect();
            s.field.add_liquid(&pg.lib, at, k, want, l.freeze + 30.0);
            let mut t = 0.0;
            while s.field.liq[slot].iter().sum::<f32>() > 0.0 && t < 120.0 {
                s.run(0.25);
                t += 0.25;
            }
            let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == l.freezes.unwrap() && !old.contains(i)).collect();
            let kg: f32 = v.iter().map(|i| s.parts[*i].mass).sum();
            let (lo, hi) = s.part_aabb(v[0]);
            println!("{n} {litres} 升 {}：{t} 秒，{} 块 {kg:.1} 公斤，{:.2?}", if pit { "坑里" } else { "平地" }, v.len(), hi - lo);
            assert!(v.len() == 1 && (kg / want - 1.0).abs() < 0.02, "{n}：{} 块，{kg:.1} 公斤，应该是 {want:.1}", v.len());
            (t, hi - lo)
        };
        let (thin, pool, more) = (go(false, 10.0), go(true, 10.0), go(true, 25.0));
        assert!(thin.0 <= pool.0 && pool.0 < more.0, "{n}：厚的该凝得更久");
        assert!(more.0 < 90.0, "{n}");
        // 糖浆太稠，平地上也堆着不摊开；别的都比坑里摊得开
        assert!(thin.1.x * thin.1.z > pool.1.x * pool.1.z || n == "sugar_lump~melt", "{n}：平地上的该摊得更开");
        // 坑是一样的坑，倒什么进去凝出来都是一样的形状
        let mold = *mold.get_or_insert(pool.1);
        assert!((pool.1 - mold).abs().max_element() < 0.02, "{n}：坑里凝成 {}，铁是 {mold}", pool.1);
    }
}
/// 锅里有两千度的东西：铁锅烧穿了底，耐火泥的坩埚烧不化，一直兜得住
#[test]
fn fireclay_holds_what_burns_through_iron() {
    for (asset, holds) in [("cauldron", false), ("crucible", true)] {
        let mut s = world();
        let here = vec3(9.0, s.ground(9.0, -28.0), -28.0);
        let e = s.spawn_asset(asset, here, 0.0).unwrap();
        s.run(1.0);
        let pot = (0..s.parts.len()).find(|i| s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
        let walls = s.parts[pot].bonds.len();
        let iron = s.lib().find("molten_iron").unwrap();
        s.parts[pot].mix.as_mut().unwrap().add(iron, 20.0);
        for _ in 0..(8.0 / DT) as usize {
            if s.parts[pot].alive {
                s.parts[pot].t = 2000.0;
            }
            s.step();
        }
        let left = s.parts[pot].mix.as_ref().map_or(0.0, |x| x.mass());
        eprintln!("{asset}：{walls} 块锅壁剩 {}，锅里还有 {left:.1} 公斤", s.parts[pot].bonds.len());
        assert_eq!(s.parts[pot].bonds.len() == walls && left > 19.0, holds, "{asset}");
    }
}

fn materials(extra: &str) -> Matter {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), extra.into()));
    lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])).lib
}

#[test]
fn known_materials_keep_k_and_absorb() {
    let lib = materials("");
    for (k, absorb, names) in [
        (0.12, 0.3, "wood"),
        (0.05, 0.4, "leaf"),
        (0.08, 0.2, "straw"),
        (0.05, 0.8, "cloth"),
        (0.05, 0.5, "rope"),
        (0.5, 0.0, "stone stone~melt limestone"),
        (0.4, 0.0, "brick glass roast"),
        (3.0, 0.0, "iron"),
        (4.0, 0.0, "copper copper~melt"),
        (0.2, 0.3, "charcoal"),
        (0.45, 0.0, "meat"),
        (0.08, 0.0, "rubber"),
        (0.3, 0.2, "sand"),
        (0.08, 1.0, "cut_reed"),
        (1.4, 0.0, "fireclay"),
        (0.2, 0.0, "oil cheese cheese~melt chocolate chocolate~melt wax wax~melt bone bone~burnt"),
        (0.2, 0.0, "sugar_lump sugar_lump~melt sugar_lump~dry plastic plastic~melt milk milk~dry wine wine~dry petrol petrol~gas"),
        (0.2, 0.1, "cheese~dry bone~dry"),
        (0.45, 0.1, "meat~dry"),
        (0.4, 0.1, "roast~dry"),
        (0.6, 0.0, "milk~ice wine~ice sugar_lump~sol"),
    ] {
        for n in names.split_whitespace() {
            let m = lib.get(lib.find(n).unwrap_or_else(|| panic!("缺了 {n}")));
            assert_eq!((m.k, m.absorb), (k, absorb), "{n}");
        }
    }
}

#[test]
fn shedding_uses_melt_thickness() {
    let lib = materials(r#"
material 稀胶 { resin = 1; melt = 100; k = 0.6; thick = 0; }
material 稠蜡 { fat = 1; melt = 100; k = 0.6; thick = 0.75; }
material 原胶 { resin = 1; melt = 100; k = 0.6; }
"#);
    for (n, thick) in [("稀胶", 0.0), ("稠蜡", 0.75), ("原胶", 0.95)] {
        let m = lib.get(lib.find(n).unwrap());
        assert_eq!(lib.get(m.melts.unwrap()).thick, thick, "{n}");
        assert_eq!(m.sheds(), 0.75 * (1.0 - thick) * (1.0 - thick), "{n}");
    }
}

#[test]
fn dissolves_overrides_sugar_and_salt() {
    let lib = materials(r#"
material 糖盐 { sugar = 0.4; salt = 0.4; }
material 封糖 { sugar = 1; dissolves = false; }
material 封盐 { salt = 1; phase = powder; dissolves = false; }
material 淡盐 { salt = 0.79; }
material 易溶 { salt = 0.1; dissolves = true; }
"#);
    let water = lib.find("water").unwrap();
    for (n, soluble) in [("糖盐", true), ("封糖", false), ("封盐", false), ("淡盐", false), ("易溶", true)] {
        let sol = lib.find(&format!("{n}~sol"));
        let rx = lib.pair.get(&(lib.find(n).unwrap(), water));
        assert_eq!(sol.is_some(), soluble, "{n}");
        assert_eq!(rx.map(|i| lib.reactions[*i].out[0].0), sol, "{n}");
    }
}

#[test]
fn heat_follows_parts_and_pores() {
    let lib = materials(r#"
material 实金 { metal = 1; density = 7800; }
material 清液 { phase = liquid; water = 1; }
material 石盐 { lime = 0.25; rock = 0.5; salt = 0.25; density = 2700; }
material 混料 { metal = 0.25; rock = 0.5; density = 4000; }
material 松石 { rock = 1; density = 500; }
material 油块 { fat = 1; density = 900; }
material 胶块 { resin = 1; density = 1100; }
material 杂料 { protein = 0.25; sugar = 0.25; carbon = 0.25; fiber = 0.25; density = 1800; }
material 未知 {}
"#);
    let m = |n: &str| lib.get(lib.find(n).unwrap());
    for (n, k) in [("实金", 3.0), ("清液", 0.6), ("石盐", 0.5), ("未知", 0.2)] {
        assert!((m(n).k - k).abs() < 0.01 && m(n).absorb < 0.01, "{n}");
    }
    assert!((m("混料").k - (3.0 + 2.0 * 0.5) / 3.0).abs() < 0.001);
    assert!(m("松石").k > 0.0 && m("松石").k < m("石盐").k);
    for n in ["油块", "胶块", "杂料"] {
        assert!((0.1..=0.2).contains(&m(n).k) && m(n).absorb < 0.01, "{n}");
    }
}

#[test]
fn loose_fibers_soak_up_water() {
    let lib = materials(r#"
material 绒 { fiber = 1; density = 50; melt = 80; }
material 板 { fiber = 1; density = 1200; }
material 泡沫 { resin = 1; density = 50; }
material 浆 { phase = liquid; fiber = 0.8; water = 0.2; density = 200; }
material 防水绒 { fiber = 1; density = 50; absorb = 0; }
material 隔热绒 { fiber = 1; density = 50; k = 0; }
material 特制浆 { phase = liquid; water = 1; k = 0.2; absorb = 4; }
"#);
    let m = |n: &str| lib.get(lib.find(n).unwrap());
    let fluff = m("绒");
    assert!((0.7..=1.0).contains(&fluff.absorb) && fluff.absorb > m("板").absorb && fluff.absorb > m("泡沫").absorb);
    assert!(fluff.k < m("板").k);
    assert_eq!(m("浆").absorb, 0.0);
    assert_eq!(m("绒~melt").absorb, 0.0);
    assert_eq!((m("防水绒").k, m("防水绒").absorb), (fluff.k, 0.0));
    assert_eq!((m("隔热绒").k, m("隔热绒").absorb), (0.0, fluff.absorb));
    assert_eq!((m("特制浆").k, m("特制浆").absorb), (0.2, 4.0));
}

#[test]
fn gas_needs_fuel_and_uses_burn_rate() {
    let lib = materials(r#"
material 淡气 { phase = gas; spirit = 0.2; burn = 0.4; }
material 浓气 { phase = gas; fat = 0.1; spirit = 0.11; burn = 0.4; }
material 轻气 { phase = gas; spirit = 1; }
material 慢酒 { phase = liquid; spirit = 1; burn = 0.12; }
material 零速酒 { phase = liquid; spirit = 1; burn = 0; }
"#);
    assert!(!lib.solo.contains_key(&lib.find("淡气").unwrap()));
    for (n, rate) in [("浓气", 0.4), ("轻气", 1.0), ("慢酒~gas", 0.12), ("零速酒~gas", 0.0), ("petrol~gas", 1.0)] {
        let r = &lib.reactions[lib.solo[&lib.find(n).unwrap()]];
        assert!(r.blast, "{n}");
        assert_eq!(r.rate, rate, "{n}");
    }
}

#[test]
fn sugar_melts_and_liquids_boil() {
    let lib = materials(r#"
material 硬糖 { sugar = 0.7; protein = 0.09; }
material 掺粉 { sugar = 0.7; protein = 0.05; fiber = 0.05; }
material 少糖 { sugar = 0.69; }
material 蛋酒 { phase = liquid; water = 0.4; protein = 0.08; spirit = 0.2; }
material 少水 { phase = liquid; water = 0.39; protein = 0.08; }
material 少蛋 { phase = liquid; water = 0.4; protein = 0.079; }
material 浓浆 { phase = liquid; water = 0.3; fat = 0.7; boil = 110; }
material 稀水 { phase = liquid; water = 0.99; salt = 0.01; }
material 烈酒 { phase = liquid; water = 0.8; spirit = 0.2; }
material 热油 { phase = liquid; water = 0.29; fat = 0.51; boil = 145; }
material 半油 { phase = liquid; water = 0.29; fat = 0.5; boil = 145; }
"#);
    let m = |n: &str| lib.get(lib.find(n).unwrap());
    assert_eq!(m("硬糖").melt, 160.0);
    assert_eq!(m("硬糖").melts.unwrap(), lib.find("硬糖~melt").unwrap());
    assert!(m("掺粉").melts.is_none() && m("少糖").melts.is_none());
    assert_eq!(m("蛋酒").boil, 72.0);
    assert_eq!(m("蛋酒").leaves.unwrap(), lib.find("蛋酒~set").unwrap());
    for n in ["少水", "少蛋", "浓浆"] {
        assert_eq!(m(n).boils.unwrap(), lib.find("steam").unwrap());
        assert_eq!(m(n).leaves.unwrap(), lib.find(&format!("{n}~dry")).unwrap());
    }
    assert_eq!(m("稀水").boils.unwrap(), lib.find("steam").unwrap());
    assert!(m("稀水").leaves.is_none() && lib.find("稀水~dry").is_none());
    for n in ["烈酒", "热油"] {
        assert_eq!(m(n).boils.unwrap(), lib.find(&format!("{n}~gas")).unwrap());
        assert!(m(n).leaves.is_none());
    }
    assert!(m("半油").boils.is_none() && m("oil").boils.is_none());
}

#[test]
fn lime_fizzes_and_leaves_pulp_or_sand() {
    let lib = materials(r#"
material 少灰 { lime = 0.049; rock = 0.5; }
material 灰壳 { lime = 0.05; rock = 0.4; fiber = 0.4; }
material 灰枝 { lime = 0.05; rock = 0.4; fiber = 0.41; }
"#);
    let id = |n: &str| lib.find(n).unwrap();
    let acid = id("acid");
    assert!(!lib.pair.contains_key(&(id("少灰"), acid)));
    for (n, rest) in [("灰壳", "sand"), ("灰枝", "pulp")] {
        let r = &lib.reactions[lib.pair[&(id(n), acid)]];
        for product in ["co2", rest] {
            assert!(r.out.iter().any(|&(k, x)| k == id(product) && x > 0.0), "{n} 没有{product}");
        }
    }
}
