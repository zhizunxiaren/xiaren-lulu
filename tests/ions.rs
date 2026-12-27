//! 盐、酸、碱拆成两半以后的几条规律：换出沉淀和气、分解、结晶水、升华、氯气、浓酸、催化。分量都对得上。
//! 用的东西都不在第三次考试的题库里，免得拿考题当练习。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;

const STUFF: &str = r#"
material lead_water "硝酸铅水" { density = 1100; phase = liquid; water = 0.9; salt = 0.1; cation = "Pb"; anion = "NO3"; }
material glauber_water "芒硝水" { density = 1080; phase = liquid; water = 0.9; salt = 0.1; cation = "Na"; anion = "SO4"; }
material potash_water "硫酸钾水" { density = 1080; phase = liquid; water = 0.9; salt = 0.1; cation = "K"; anion = "SO4"; }
material epsom "泻盐" { density = 1680; phase = powder; salt = 0.49; water = 0.51; cation = "Mg"; anion = "SO4"; }
material nickel_salt "带水的绿盐" { density = 1950; hard = 0.2; tough = 5; salt = 0.55; water = 0.45; color = [0.1, 0.6, 0.3]; }
material dung_salt "硫铵" { density = 1000; phase = powder; salt = 1; cation = "NH4"; anion = "SO4"; }
material malachite "孔雀石" { density = 3900; hard = 0.3; tough = 8; break = shatter; rock = 1; cation = "Cu"; anion = "CO3"; splits = 220; }
material zinc_blende "闪锌矿" { density = 4000; hard = 0.3; tough = 8; break = shatter; rock = 1; cation = "Zn"; anion = "S"; }
material sal "升华的药块" { density = 1100; tough = 5; resin = 1; sublimes = true; ignite = 400; }
material bromide_gas "溴气" { density = 6.5; phase = gas; takes = 80; }
material dry_acid "发烟的酸" { density = 1800; phase = liquid; salt = 1; boil = 330; sour = 20; dehydrates = true; corrodes = true; }
material peroxide "过氧水" { density = 1100; phase = liquid; water = 0.7; gives = 0.14; }
material black_ore "催化的黑粉" { density = 2500; phase = powder; rock = 1; catalyzes = peroxide; }
material zinc "锌" { density = 7140; tough = 300; hard = 0.3; break = ductile; look = metal; metal = 1; melt = 420; active = 0.76; share = 32.7; grip = 175; }
material noble "贵金属" { density = 19300; tough = 300; hard = 0.2; break = ductile; look = metal; metal = 1; melt = 1064; active = -1.5; share = 65; grip = 0; }
material zinc_ore "锌白" { density = 1500; phase = powder; rock = 1; ore_of = zinc; bound = 0.2; }
material nitre_acid "硝酸水" { density = 1150; phase = liquid; water = 0.75; sour = 4; anion = "NO3"; corrodes = true; }
"#;
/// 两样挨着放 secs 秒，出了什么：每种材料多了多少公斤
fn meet(pg: &Arc<Program>, a: &str, b: &str, secs: f32, fire: bool) -> (Sim, Vec<f32>) {
    let mut s = world(pg);
    let ground = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, ground, 0.0), 1.0, -0.3);
    let (a, b) = (pg.lib.find(a).unwrap(), pg.lib.find(b).unwrap());
    let i = put(&mut s, a, 0.15, 18.0);
    let j = put(&mut s, b, 0.15, 18.0);
    let low = s.ground(0.0, 0.0) + 0.3;
    s.clouds.iter_mut().for_each(|c| c.p.y = low);
    let was = stock(&s);
    let mut most = was.clone();
    let mut bad = vec![];
    work(&mut s, i.or(j), secs, &mut bad, |s, p| {
        if fire {
            s.tool_fire(p, DT);
        }
        if s.ticks % 15 == 0 {
            most.iter_mut().zip(stock(s)).for_each(|(a, b)| *a = a.max(b));
        }
    });
    assert!(bad.is_empty(), "{bad:?}");
    let more = most.iter().zip(&was).map(|(a, b)| a - b).collect();
    (s, more)
}
fn show(pg: &Program, v: &[f32]) -> String {
    v.iter().enumerate().filter(|x| *x.1 > 1e-3).map(|(k, x)| format!("{} {x:.3}", pg.lib.mats[k].name)).collect::<Vec<_>>().join("，")
}
/// 登记的每条反应，进去多少出来多少
#[test]
fn every_law_balances() {
    let pg = compile(STUFF.into());
    for r in &pg.lib.reactions {
        let (a, b): (f32, f32) = (r.input.iter().map(|x| x.1).sum(), r.out.iter().map(|x| x.1).sum());
        assert!((a + r.air - b).abs() < 2e-3 && r.out.iter().all(|o| o.1 >= 0.0), "{}：进 {a} 加气 {}，出 {b}", r.name, r.air);
    }
}
/// 换出来化不开的就沉下来，什么也换不出的不反应
#[test]
fn salts_swap_halves() {
    let pg = compile(STUFF.into());
    for (a, b, out) in [("lead_water", "glauber_water", Some("white_lees")), ("lead_water", "potash_water", Some("white_lees")), ("glauber_water", "potash_water", None), ("zinc_blende", "acid", Some("sulfide_gas")), ("nitre_acid", "copper", Some("nitrogen_dioxide")), ("nitre_acid", "noble", None)] {
        let (s, more) = meet(&pg, a, b, 15.0, false);
        let pair = pg.lib.pair.get(&(pg.lib.find(a).unwrap(), pg.lib.find(b).unwrap()));
        assert_eq!(pair.is_some(), out.is_some(), "{a} + {b}");
        eprintln!("{a} + {b}：{}；{:?}", show(&pg, &more), s.happened);
        if let Some(o) = out {
            assert!(more[pg.lib.find(o).unwrap().0 as usize] > 1e-3, "{a} + {b} 没出 {o}：{}", show(&pg, &more));
        }
    }
}
/// 烤到头了：碳酸盐冒气，铵盐遇碱冒氨，结晶水跑掉发白、泡水变回来，闪锌矿不写几度就不分解
#[test]
fn heat_drives_things_off() {
    let pg = compile(STUFF.into());
    for (a, out) in [("malachite", "co2"), ("malachite", "malachite~spent"), ("nickel_salt", "nickel_salt~dry"), ("sal", "sal~gas")] {
        let (_, more) = meet(&pg, a, "air", 60.0, a != "sal");
        eprintln!("{a}：{}", show(&pg, &more));
        assert!(more[pg.lib.find(out).unwrap_or_else(|| panic!("没有 {out}")).0 as usize] > 1e-3, "{a} 没出 {out}");
    }
    let (_, more) = meet(&pg, "dung_salt", "lye", 20.0, true);
    eprintln!("硫铵加碱：{}", show(&pg, &more));
    assert!(more[pg.lib.find("ammonia").unwrap().0 as usize] > 1e-3);
    let (_, more) = meet(&pg, "nickel_salt~dry", "water", 30.0, false);
    eprintln!("泡回来：{}", show(&pg, &more));
    assert!(more[pg.lib.find("nickel_salt").unwrap().0 as usize] > 0.1);
}
/// 烫着的铁在卤素气里烧；浓酸把木头变成炭、兑水发烫；黑粉让过氧水冒氧，自己不少；氢气拿不走锌的氧
#[test]
fn the_rest_of_the_textbook() {
    let pg = compile(STUFF.into());
    let id = |n: &str| pg.lib.find(n).unwrap().0 as usize;
    let (_, more) = meet(&pg, "iron", "bromide_gas", 40.0, true);
    eprintln!("铁和溴气：{}", show(&pg, &more));
    assert!(more[id("salt")] > 1e-3);
    let (_, more) = meet(&pg, "wood", "dry_acid", 30.0, false);
    eprintln!("木头和浓酸：{}", show(&pg, &more));
    assert!(more[id("charcoal")] > 1e-2);
    let (s, more) = meet(&pg, "dry_acid", "water", 5.0, false);
    let c = s.field.cell(0.0, 0.0).unwrap();
    eprintln!("兑水：{} {} 度", show(&pg, &more), s.field.t[c]);
    assert!(s.field.t[c] > 40.0);
    let was = 0.15f32.powi(3) * 2500.0;
    let (s, more) = meet(&pg, "black_ore", "peroxide", 20.0, false);
    eprintln!("黑粉：{}", show(&pg, &more));
    assert!(more[id("oxygen")] > 1e-2 && (stock(&s)[id("black_ore")] - was).abs() < was * 0.01);
    let (_, more) = meet(&pg, "hydrogen", "chlorine", 10.0, true);
    eprintln!("氢气和氯气：{}", show(&pg, &more));
    assert!(more[id("muriatic_gas")] > 1e-3);
    let (_, more) = meet(&pg, "muriatic_gas", "ammonia", 5.0, false);
    eprintln!("氨气和氯化氢：{}", show(&pg, &more));
    assert!(more[id("smoke")] > 1e-3);
    assert!(!pg.lib.pair.contains_key(&(pg.lib.find("zinc_ore").unwrap(), pg.lib.find("hydrogen").unwrap())));
}
