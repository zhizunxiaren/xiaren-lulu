//! 化学的通用规律：反应表里没写、游戏里也没有的东西，只写化学性格，碰到一起该怎样就怎样。
use engine::{base::math::*, content::matter::*, world::sim::*};
use rapier3d::prelude::Pose;
use std::sync::Arc;

/// 游戏里没有的几样，只写特性
const NEW: &str = r#"
material vinegar "醋" { color = [0.85, 0.75, 0.45]; density = 1010; phase = liquid; water = 0.95; sour = 0.8; strong = 0.3; }
material zinc "锌" { density = 7140; tough = 600; hard = 0.5; break = ductile; look = metal; metal = 1; melt = 420; active = 0.76; share = 32.7; grip = 175; }
material gold "金" { density = 19300; tough = 900; hard = 0.3; break = ductile; look = metal; metal = 1; melt = 1064; active = -1.5; share = 65.7; grip = 5; }
material potassium "钾" { density = 860; tough = 40; hard = 0.05; break = ductile; look = metal; active = 2.93; share = 39; }
material soda "小苏打" { dissolves = true; salt = 0.9; density = 1100; phase = powder; alkali = 11.9; strong = 0.4; fizz = 0.52; }
material patina "氧化铜" { density = 3000; phase = powder; ore_of = copper; bound = 0.20; }
material vitriol "蓝矾" { density = 1200; phase = powder; salt = 0.6; water = 0.36; dissolves = true; salt_of = copper; held = 0.25; }
material flour "面粉" { density = 600; phase = powder; sugar = 0.75; protein = 0.12; fiber = 0.03; water = 0.10; }
material juice "果汁" { density = 1050; phase = liquid; water = 0.84; sugar = 0.14; fiber = 0.02; }
material shell "贝壳" { density = 2500; lime = 0.95; protein = 0.05; }
"#;
fn pg() -> Arc<engine::content::lang::Program> {
    let mut f = lulu::content::builtin();
    f.push(("new.lulu".into(), NEW.into()));
    Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])))
}
fn pair<'a>(l: &'a Matter, a: &str, b: &str) -> Option<&'a Reaction> {
    l.pair.get(&(l.find(a).unwrap(), l.find(b).unwrap())).map(|r| &l.reactions[*r])
}
/// 推出来的配比和热量跟课本、跟原来手写的反应表对得上
#[test]
fn the_sums_match_the_book() {
    let pg = pg();
    let l = &pg.lib;
    // 两样东西，第一样占几成，每公斤放多少热，几度开始，多快，产物里最多的是什么、占几成
    let book = [
        ("rust", "aluminum", 0.747, 3950.0, 900.0, 0.5, "iron", 0.523),
        ("rust", "charcoal", 0.899, -1310.0, 1000.0, 0.3, "iron", 0.629),
        ("iron", "acid", 0.434, 680.0, -273.0, 0.18, "salt", 0.9845),
        ("sodium", "water", 0.561, 4490.0, -273.0, 1.2, "lye", 0.9756),
        ("limestone", "acid", 0.578, 60.0, -273.0, 0.35, "salt", 0.642),
    ];
    for (a, b, share, heat, at, rate, main, much) in book {
        let r = pair(l, a, b).unwrap_or_else(|| panic!("{a} 和 {b} 不反应"));
        let ka = r.input.iter().find(|x| l.get(x.0).name == a).unwrap().1;
        let got = r.out.iter().find(|x| l.get(x.0).name == main).map_or(0.0, |x| x.1);
        eprintln!("{}：{a} {ka:.3}（书上 {share}），放热 {:.0}（{heat}），{main} {got:.3}（{much}），{:?}", r.title, r.heat, r.out.iter().map(|x| (&l.get(x.0).name, x.1)).collect::<Vec<_>>());
        assert!((ka - share).abs() < 0.01 && (r.heat - heat).abs() < heat.abs() * 0.05 && (got - much).abs() < 0.015);
        assert!((r.at - at).abs() < 10.0 && (r.rate - rate).abs() < rate * 0.05);
    }
    for r in &l.reactions {
        let (i, o): (f32, f32) = (r.input.iter().map(|x| x.1).sum::<f32>() + r.air, r.out.iter().map(|x| x.1).sum());
        assert!((i - o).abs() < 2e-3 * i, "{} 分量不对：{i} -> {o}", r.title);
    }
}
/// 手写的反应只许减，不许加；每条上面都写着为什么留
#[test]
fn few_reactions_are_written_by_hand() {
    let f = lulu::content::builtin();
    let mut n = 0;
    for (file, text) in &f {
        let lines: Vec<&str> = text.lines().collect();
        for (k, l) in lines.iter().enumerate().filter(|x| x.1.trim_start().starts_with("reaction ")) {
            n += 1;
            assert!(k > 0 && lines[k - 1].starts_with("// 留着："), "{file}:{} 没写为什么推不出来：{l}", k + 1);
        }
    }
    assert!(n <= 7, "手写的反应多了：{n} 条。先看能不能写成材料的特性，由规律推出来");
}
/// 单质怎么烧，跟原来手写的一样
#[test]
fn plain_things_burn_by_the_book() {
    let pg = pg();
    let l = &pg.lib;
    for (n, to, air, heat, at) in [("sulfur", "so2", 1.0, 9300.0, 230.0), ("sulfur_ore", "so2", 1.0, 9300.0, 230.0), ("hydrogen", "steam", 8.0, 120000.0, 500.0), ("sodium", "salt", 0.35, 9000.0, 250.0)] {
        let r = &l.reactions[l.solo[&l.find(n).unwrap()]];
        assert!((r.air - air).abs() < 0.01 && (r.heat - heat).abs() < heat * 0.01 && r.at == at && l.get(r.out[0].0).name == to && r.name == format!("burn_{n}"), "{} {} {}", r.title, r.air, r.heat);
    }
}
/// 该反应的反应，不该的不反应
#[test]
fn who_reacts_with_whom() {
    let pg = pg();
    let l = &pg.lib;
    let yes = [
        ("acid", "zinc"), ("acid", "aluminum"), ("acid", "sodium"), ("vinegar", "iron"), ("vinegar", "zinc"), ("vinegar", "soda"), ("vinegar", "shell"), ("acid", "lye"), ("acid", "slaked_lime"),
        ("vinegar", "lye"), ("acid", "rust"), ("acid", "patina"), ("acid", "bone"), ("acid", "meat"), ("lye", "aluminum"), ("lye", "zinc"), ("lye", "oil"), ("lye", "meat"),
        ("potassium", "water"), ("rust", "zinc"), ("patina", "iron"), ("patina", "charcoal"), ("patina", "aluminum"),
        ("water", "iron"), ("brine", "iron"), ("vitriol~sol", "iron"), ("vitriol~sol", "zinc"), ("saltpeter", "wood"), ("soda~sol", "vinegar"), ("saltpeter", "flour"), ("saltpeter", "oil"), ("milk", "vinegar"), ("sodium", "brine"), ("potassium", "milk"), ("milk", "acid"),
    ];
    let no = [
        ("acid", "copper"), ("acid", "gold"), ("vinegar", "gold"), ("acid", "glass"), ("acid", "stone"), ("acid", "plastic"), ("acid", "wax"), ("acid", "vinegar"), ("acid", "wood"),
        ("lye", "iron"), ("lye", "copper"), ("lye", "gold"), ("lye", "stone"), ("lye", "soda"), ("lye", "limestone"), ("vinegar", "meat"),
        ("water", "zinc"), ("water", "copper"), ("brine", "gold"), ("water", "aluminum"), ("water", "gold"),
        ("rust", "copper"), ("rust", "gold"), ("rust", "iron"), ("alumina", "charcoal"), ("alumina", "zinc"), ("alumina", "iron"), ("patina", "gold"),
        ("vitriol~sol", "copper"), ("vitriol~sol", "gold"), ("saltpeter", "stone"), ("saltpeter", "iron"), ("juice", "vinegar"), ("milk", "water"),
    ];
    let bad: Vec<_> = yes.iter().filter(|p| pair(l, p.0, p.1).is_none()).map(|p| format!("{} 和 {} 该反应", p.0, p.1)).chain(no.iter().filter_map(|p| Some(format!("{} 和 {} 不该反应：{}", p.0, p.1, pair(l, p.0, p.1)?.title)))).collect();
    assert!(bad.is_empty(), "{bad:#?}");
    // 越活泼越快，越强越快
    let rate = |a, b| pair(l, a, b).unwrap().rate;
    assert!(rate("acid", "aluminum") > rate("acid", "zinc") && rate("acid", "zinc") > rate("acid", "iron") && rate("acid", "iron") > rate("vinegar", "iron") * 2.0);
}
fn world(pg: Arc<engine::content::lang::Program>) -> Sim {
    let mut s = Sim::empty(pg);
    s.field.grass.iter_mut().for_each(|g| *g = 0.0);
    s
}
/// 地上每种液体、每种东西一共多少公斤
fn stock(s: &Sim, n: &str) -> f32 {
    let Some(m) = s.lib().find(n) else { return 0.0 };
    let wet = s.field.slot(m).map_or(0.0, |k| s.field.around(Vec2::ZERO, 6.0).iter().map(|c| s.field.liq[k][*c]).sum::<f32>() * 0.25 * s.lib().get(m).density);
    wet + s.parts.iter().filter(|p| p.alive && p.mat == m).map(|p| p.mass).sum::<f32>() + s.grit().filter(|g| g.0 == m).map(|g| g.1).sum::<f32>()
}
/// 酸和碱液泼在一处：发热，两样都没了，剩下盐和水，一公斤不少
#[test]
fn acid_meets_lye_on_the_ground() {
    let mut s = world(pg());
    let id = |s: &Sim, n: &str| s.lib().find(n).unwrap();
    let at = vec3(0.0, s.ground(0.0, 0.0) + 0.1, 0.0);
    let (acid, lye) = (id(&s, "acid"), id(&s, "lye"));
    s.emit(acid, 10.0, at, 18.0);
    s.emit(lye, 10.0 * 27.4 / 25.0, at, 18.0);
    let all = ["acid", "lye", "salt", "water", "brine"];
    let sum = |s: &Sim| all.iter().map(|n| stock(s, n)).sum::<f32>();
    let m0 = sum(&s);
    let mut top = 0.0f32;
    for _ in 0..300 {
        s.step();
        let i = s.field.cell(0.0, 0.0).unwrap();
        top = top.max(s.field.t[i]);
    }
    let left = all.map(|n| (n, stock(&s, n)));
    eprintln!("最热 {top:.0} 度，{m0:.2} 公斤 -> {:.2}：{left:?}", sum(&s));
    assert!(s.happened.contains("neutral") && top > 60.0);
    // 热得把一部分酸烧开了，另一样会多出一点来
    assert!(left[0].1.min(left[1].1) < 0.1 && left[0].1.max(left[1].1) < 1.2, "没中和完：{left:?}");
    // 少掉的只能是烧开的水
    assert!(sum(&s) <= m0 * 1.01 && sum(&s) > m0 * 0.75);
}
/// 一个三十厘米深的坑里装满 bath，沉一块二十厘米见方的 metal 进去
fn dip(metal: &str, bath: &str) -> (Sim, usize) {
    let mut s = world(pg());
    for i in s.field.around(Vec2::ZERO, 1.2) {
        s.field.h[i] -= 0.3;
    }
    s.reshape(Vec3::ZERO, 2.0, 0.0);
    let k = s.field.slot(s.lib().find(bath).unwrap()).unwrap();
    for i in s.field.around(Vec2::ZERO, 1.0) {
        s.field.liq[k][i] = 0.25;
    }
    s.field.wake_all();
    let m = s.lib().find(metal).unwrap();
    let g = s.ground(0.0, 0.0);
    let kg = 0.008 * s.lib().get(m).density;
    let i = s.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(0.1), Pose::from_translation(vec3(0.0, g + 0.11, 0.0)), kg, Vec3::ZERO, 18.0);
    (s, i)
}
/// 几样金属各放一块在酸里：锌比铁快，铜和金一点不少
#[test]
fn metals_in_acid() {
    let left = |metal: &str, bath: &str| {
        let (mut s, i) = dip(metal, bath);
        let kg = s.parts[i].mass;
        s.run(20.0);
        if s.parts[i].alive { s.parts[i].mass / kg } else { 0.0 }
    };
    let v: Vec<(&str, f32)> = ["aluminum", "zinc", "iron", "copper", "gold"].into_iter().map(|m| (m, left(m, "acid"))).collect();
    let weak = (left("iron", "vinegar"), left("zinc", "lye"), left("iron", "lye"));
    eprintln!("泡酸二十秒剩几成：{v:?}；铁泡醋 {:.3}，锌泡碱 {:.3}，铁泡碱 {:.3}", weak.0, weak.1, weak.2);
    assert!(v[1].1 < v[2].1 && v[2].1 < 0.99 && v[3].1 == 1.0 && v[4].1 == 1.0);
    assert!(weak.0 > v[2].1 && weak.0 < 1.0 && weak.1 < 1.0 && weak.2 == 1.0);
}
/// 热油掺碱液搅成肥皂，凉的搅不动
#[test]
fn oil_and_lye_make_soap() {
    let make = |t: f32| {
        let mut s = world(pg());
        let id = |s: &Sim, n: &str| s.lib().find(n).unwrap();
        let at = vec3(0.0, s.ground(0.0, 0.0) + 0.1, 0.0);
        let (oil, lye) = (id(&s, "oil"), id(&s, "lye"));
        s.emit(oil, 10.0, at, t);
        s.emit(lye, 2.0, at, t);
        // 地皮也得是热的，不然薄薄一层一下就凉了
        for c in s.field.around(Vec2::ZERO, 2.0) {
            s.field.t[c] = t;
        }
        s.run(10.0);
        stock(&s, "soap") + stock(&s, "soap~melt")
    };
    let (hot, cold) = (make(90.0), make(18.0));
    eprintln!("热的出皂 {hot:.2} 公斤，凉的 {cold:.2}");
    assert!(hot > 2.0 && cold == 0.0);
}
/// 铁块沉在蓝矾水里：铁少了，铜出来了，正好是课本上的比例；金块什么也不发生
#[test]
fn iron_drives_copper_out() {
    let (mut s, i) = dip("iron", "vitriol~sol");
    let kg = s.parts[i].mass;
    s.run(30.0);
    let (gone, copper) = (kg - s.parts[i].mass, stock(&s, "copper"));
    let (mut t, j) = dip("gold", "vitriol~sol");
    let gold = t.parts[j].mass;
    t.run(30.0);
    eprintln!("铁少了 {gone:.3} 公斤，出来铜 {copper:.3} 公斤");
    assert!(gone > 0.02 && (copper / gone - 32.0 / 28.0).abs() < 0.12);
    assert!(t.parts[j].mass == gold && stock(&t, "copper") == 0.0);
}
/// 铁泡水慢慢锈，盐水里快得多；铜和铝泡着没事
#[test]
fn iron_rusts_in_water() {
    let lost = |metal: &str, bath: &str| {
        let (mut s, i) = dip(metal, bath);
        let kg = s.parts[i].mass;
        s.run(60.0);
        (1000.0 * (kg - s.parts[i].mass), s.happened.contains("rust_iron"))
    };
    let (fresh, briny, copper, al) = (lost("iron", "water"), lost("iron", "brine"), lost("copper", "brine"), lost("aluminum", "water"));
    eprintln!("泡一分钟锈掉几克：清水 {:.2}，盐水 {:.2}，铜 {:.2}，铝 {:.2}", fresh.0, briny.0, copper.0, al.0);
    assert!(fresh.1 && fresh.0 > 0.0 && briny.0 > fresh.0 * 2.5 && briny.0 < 60.0 && copper.0 == 0.0 && al.0 == 0.0);
}
/// 锈了的铁变成锈色，也变脆；没锈的铜原样
#[test]
fn rust_shows_and_weakens() {
    let after = |metal: &str| {
        let (mut s, i) = dip(metal, "brine");
        let hp = s.parts[i].hp0;
        s.run(120.0);
        let own = s.lib().get(s.parts[i].mat).color;
        (Vec3::from_array(s.parts[i].color.unwrap_or(own)).distance(Vec3::from_array(own)), s.parts[i].hp0 / hp)
    };
    let (iron, copper) = (after("iron"), after("copper"));
    eprintln!("盐水里泡两分钟：铁变色 {:.2}、还剩 {:.2} 的结实；铜 {:.2}、{:.2}", iron.0, iron.1, copper.0, copper.1);
    assert!(iron.0 > 0.15 && (0.3..0.95).contains(&iron.1) && copper == (0.0, 1.0));
}
/// 铁块丢在水里走开，回来照样锈了，和守着看差不多
#[test]
fn iron_rusts_while_you_are_away() {
    let gone = |away: bool| {
        let (mut s, at) = pond("water");
        let iron = s.lib().find("iron").unwrap();
        let g = s.ground(at.x, at.z);
        s.spawn_piece(iron, engine::content::geom::Shape::Box, Vec3::splat(0.1), Pose::from_translation(vec3(at.x, g + 0.11, at.z)), 60.0, Vec3::ZERO, 18.0);
        s.run(2.0);
        if away {
            s.journey(vec3(300.0, 0.0, 400.0), 60.0);
            s.arrive(at);
        } else {
            s.run(60.0);
        }
        let i = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mat == iron && s.parts[*i].mass > 50.0).unwrap();
        1000.0 * (60.0 - s.parts[i].mass)
    };
    let (seen, away) = (gone(false), gone(true));
    eprintln!("一分钟锈掉几克：守着 {seen:.2}，走开 {away:.2}");
    assert!(seen > 0.5 && (away / seen - 1.0).abs() < 0.1);
}
/// 岛上挖个坑灌满
fn pond(bath: &str) -> (Sim, Vec3) {
    let mut s = Sim::vacant(pg(), "island");
    let at = vec3(-120.0, 0.0, -470.0);
    s.arrive(at);
    s.sky.hold = true;
    let c = vec2(at.x, at.z);
    for i in s.field.around(c, 1.2) {
        s.field.h[i] -= 0.4;
    }
    s.reshape(at, 2.0, 0.0);
    let k = s.field.slot(s.lib().find(bath).unwrap()).unwrap();
    for i in s.field.around(c, 1.0) {
        s.field.liq[k][i] = 0.3;
    }
    s.field.wake_all();
    (s, at)
}
/// 面粉和硝石混在一锅里烧会炸；只有面粉的不炸。木头挨着硝石烧得更猛
#[test]
fn saltpeter_feeds_the_fire() {
    let boom = |salt: f32| {
        let mut s = world(pg());
        s.spawn_asset("cauldron", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        let (flour, giver) = (s.lib().find("flour").unwrap(), s.lib().find("saltpeter").unwrap());
        let i = (0..s.parts.len()).find(|i| s.parts[*i].mix.is_some()).unwrap();
        s.parts[i].mix.as_mut().unwrap().items = vec![(flour, 5.0), (giver, salt)].into_iter().filter(|x| x.1 > 0.0).collect();
        s.parts[i].t = 400.0;
        s.run(3.0);
        s.happened.contains("boom")
    };
    assert!(boom(12.0) && !boom(0.0), "混了硝石 {}，没混 {}", boom(12.0), boom(0.0));
    let pg = pg();
    let l = &pg.lib;
    let r = pair(l, "saltpeter", "flour").unwrap();
    assert!(r.blast && r.air == 0.0 && r.heat > 1500.0, "{} {}", r.title, r.heat);
    let r = pair(l, "saltpeter", "wood").unwrap();
    assert!(!r.blast && r.air == 0.0 && r.rate > 10.0 * l.burns(l.find("wood").unwrap()).unwrap().rate);
    let g = &l.reactions[l.solo[&l.find("gunpowder").unwrap()]];
    eprintln!("火药 {:.0} 千焦", g.heat);
    assert!(g.blast && (g.heat - 3000.0).abs() < 60.0);
}
/// 糖水在锅里放久了成酒，烫着的、冰着的不成；牛奶滴了醋马上结块，自己放着要久得多
#[test]
fn slow_changes() {
    let pot = |items: &[(&str, f32)], t: f32, secs: f32| {
        let mut s = world(pg());
        s.spawn_asset("cauldron", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        let list: Vec<_> = items.iter().map(|(n, kg)| (s.lib().find(n).unwrap_or_else(|| panic!("没有 {n}")), *kg)).collect();
        let i = (0..s.parts.len()).find(|i| s.parts[*i].mix.is_some()).unwrap();
        s.parts[i].mix.as_mut().unwrap().items = list;
        for _ in 0..secs as usize {
            // 一直是这个温度
            for p in &mut s.parts {
                p.t = t;
            }
            s.run(1.0);
        }
        let x = s.parts[i].mix.clone().unwrap();
        let has = move |s: &Sim, n: &str| x.items.iter().filter(|q| s.lib().get(q.0).name == n).map(|q| q.1).sum::<f32>();
        move |n: &str| has(&s, n)
    };
    let (warm, hot, cold) = (pot(&[("juice", 20.0)], 25.0, 300.0), pot(&[("juice", 20.0)], 70.0, 300.0), pot(&[("juice", 20.0)], 5.0, 300.0));
    eprintln!("果汁放五分钟：温的出酒 {:.1} 公斤，烫的 {:.1}，凉的 {:.1}", warm("juice~wine"), hot("juice~wine"), cold("juice~wine"));
    assert!(warm("juice~wine") > 8.0 && hot("juice~wine") == 0.0 && cold("juice~wine") == 0.0);
    let (sour, plain) = (pot(&[("milk", 20.0), ("vinegar", 2.0)], 25.0, 20.0), pot(&[("milk", 20.0)], 25.0, 20.0));
    eprintln!("牛奶二十秒：加了醋结块 {:.2} 公斤，没加 {:.2}", sour("milk~curd"), plain("milk~curd"));
    assert!(sour("milk~curd") > 2.0 && plain("milk~curd") < 0.2);
}
/// 肉掉在土里慢慢烂；冻着的、摆在石头上的不烂；离开一阵回来，和一直看着的差不多
#[test]
fn meat_rots_in_the_dirt() {
    let left = |t: f32, up: f32, away: bool| {
        let mut s = Sim::vacant(pg(), "island");
        let at = vec3(-120.0, 0.0, -470.0);
        s.arrive(at);
        s.sky.hold = true;
        let g = s.ground(at.x, at.z);
        let stone = s.lib().find("stone").unwrap();
        if up > 0.0 {
            s.spawn_piece(stone, engine::content::geom::Shape::Box, vec3(0.5, up / 2.0, 0.5), Pose::from_translation(vec3(at.x, g + up / 2.0, at.z)), 300.0, Vec3::ZERO, t);
            s.run(1.0);
        }
        let meat = s.lib().find("meat").unwrap();
        let i = s.spawn_piece(meat, engine::content::geom::Shape::Box, Vec3::splat(0.08), Pose::from_translation(vec3(at.x, g + up + 0.1, at.z)), 4.0, Vec3::ZERO, t);
        s.parts[i].t = t;
        if away {
            s.run(2.0);
            s.journey(vec3(300.0, 0.0, 400.0), 300.0);
            s.arrive(at);
        } else {
            for _ in 0..300 {
                if t < 0.0 {
                    s.parts[i].t = t;
                }
                s.run(1.0);
            }
        }
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == meat).map(|i| s.parts[i].mass).sum::<f32>() / 4.0
    };
    let v = (left(18.0, 0.0, false), left(18.0, 0.0, true), left(-20.0, 0.0, false), left(18.0, 0.3, false));
    eprintln!("肉放五分钟剩几成：土里 {:.2}，走开再回来 {:.2}，冻着 {:.2}，石头上 {:.2}", v.0, v.1, v.2, v.3);
    assert!((0.4..0.85).contains(&v.0) && (v.0 - v.1).abs() < 0.06 && v.2 == 1.0 && v.3 == 1.0);
}
/// 哪些东西放久了会变，列给人看
#[test]
fn what_changes_in_time() {
    let l = &pg().lib;
    let mut v: Vec<_> = l.slow.iter().map(|(m, s)| format!("{} → {}（{:.0} 秒去一半）", l.get(*m).name, s.out.iter().map(|o| format!("{} {:.2}", l.get(o.0).name, o.1)).collect::<Vec<_>>().join(" "), 0.693 / s.rate)).collect();
    v.sort();
    eprintln!("{}", v.join("\n"));
    assert!(l.slow.values().all(|s| (s.out.iter().map(|o| o.1).sum::<f32>() - 1.0).abs() < 1e-3 && s.rate > 0.0));
}
/// 酸里多半是水：糖化得进去，化完淡了三成，还是酸，照样蚀铁；同样多的铁要多用些
#[test]
fn sugar_melts_into_acid() {
    let l = &pg().lib;
    let f = |n: &str| l.find(n).unwrap_or_else(|| panic!("没有 {n}"));
    for bath in ["acid", "lye"] {
        let mix = f(&format!("sugar_lump~{bath}"));
        let r = &l.reactions[l.pair[&(f("sugar_lump"), f(bath))]];
        assert!(r.out == [(mix, 1.0)] && l.get(mix).leaves == Some(f("sugar_lump")));
        let (a, b) = (l.get(mix).nature, l.get(f(bath)).nature);
        assert!(((a.sour + a.alkali) / (b.sour + b.alkali) - 0.7).abs() < 0.01);
    }
    let iron = |bath: &str| {
        let r = &l.reactions[l.pair[&(f("iron"), f(bath))]];
        (r.input.iter().find(|x| x.0 == f("iron")).unwrap().1, r.rate, r.out.iter().map(|o| o.1).sum::<f32>())
    };
    let (pure, thin) = (iron("acid"), iron("sugar_lump~acid"));
    assert!(thin.0 < pure.0 && thin.1 == pure.1 && (thin.2 - 1.0).abs() < 1e-3, "{pure:?} {thin:?}");
}
