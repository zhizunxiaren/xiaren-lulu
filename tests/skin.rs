//! 地上的液体结冰：水没有特殊待遇。写着和水一样的数的东西，一格不差地和水一样结冰、化开；
//! 牛奶、酒按自己的冰点来，冻厚了一样站得住人；油结不出冰面。
use engine::base::math::*;
use engine::world::field::ICE_HOLD;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
const NEW: &str = r#"
material twin "另一种水" {
  color = [0.1, 0.25, 0.27]; density = 1000; cp = 4.18; k = 0.6; phase = liquid; conducts = true;
  freeze = 0; freezes = twin_ice; latent = 334; boil = 100; boils = steam; latent_boil = 2257;
}
material twin_ice "另一种冰" { density = 917; cp = 2.1; k = 0.6; tough = 6; hard = 0.25; break = shatter; melt = 0; melts = twin; latent = 334; }
material juice "果汁" { color = [0.95, 0.55, 0.10]; density = 1050; phase = liquid; water = 0.88; sugar = 0.12; }
"#;
/// 雪线营地旁边，零下九度；实验场，十八度
const CAMP: Vec3 = vec3(-15.0, 0.0, -646.0);
const LAWN: Vec3 = vec3(20.0, 0.0, -28.0);
const AWAY: Vec3 = vec3(300.0, 0.0, 400.0);

/// 挖个坑倒上一池
fn pond(home: Vec3, what: &str, depth: f32, t: f32) -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), NEW.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = if home == LAWN { Sim::vacant(pg, "lab") } else { Sim::vacant(pg, "island") };
    s.arrive(home);
    s.sky.hold = true;
    s.run(0.5);
    let pg = s.pg.clone();
    let m = pg.lib.find(what).unwrap();
    let low = s.ground(home.x, home.z) - 0.8;
    for i in s.field.around(vec2(home.x, home.z), 1.2) {
        s.field.h[i] = low;
        let p = s.field.pos(i);
        s.field.add_liquid(&pg.lib, vec3(p.x, low, p.y), m, depth * 0.25 * pg.lib.get(m).density, t);
    }
    s
}
fn cell(s: &Sim, home: Vec3) -> usize {
    s.field.cell(home.x, home.z).unwrap()
}
fn top(s: &Sim, home: Vec3) -> Vec3 {
    home.with_y(s.field.level(home.x, home.z).unwrap().0)
}
fn spray(s: &mut Sim, home: Vec3, secs: f32) {
    let p = top(s, home);
    (0..(secs / DT) as usize).for_each(|_| (s.tool_cold(p, DT), s.step()).0);
}
fn burn(s: &mut Sim, home: Vec3, secs: f32) {
    let p = top(s, home);
    (0..(secs / DT) as usize).for_each(|_| (s.tool_fire(p, DT), s.step()).0);
}
#[test]
fn water_has_no_special_case() {
    type Story = fn(&mut Sim, Vec3);
    let all: [(&str, Vec3, f32, Story); 4] = [
        ("寒气冻、自己化", LAWN, 18.0, |s, p| (spray(s, p, 3.0), s.run(20.0)).1),
        ("冻上再拿火化开", LAWN, 4.0, |s, p| (spray(s, p, 2.0), burn(s, p, 3.0)).1),
        ("雪线上自己结冰", CAMP, 2.0, |s, _| s.run(60.0)),
        ("走开一阵回来", CAMP, 2.0, |s, _| {
            let home = s.focus;
            s.journey(AWAY, 240.0);
            s.arrive(home);
        }),
    ];
    for (what, home, t, go) in all {
        let [a, b] = ["water", "twin"].map(|n| {
            let mut s = pond(home, n, 0.25, t);
            go(&mut s, home);
            let v: Vec<(f32, f32, f32)> = s.field.around(vec2(home.x, home.z), 2.0).into_iter().map(|c| (s.field.ice[c], s.field.t[c], s.field.depth(c))).collect();
            v
        });
        let most = a.iter().map(|x| x.0).fold(0.0, f32::max);
        eprintln!("{what}：最厚 {most:.3} 米");
        assert!(most > 0.005, "{what} 没有结冰，比不出什么");
        assert_eq!(a, b, "{what}：和水不一样");
    }
}
#[test]
fn each_freezes_at_its_own_point() {
    for (n, at) in [("milk", -0.9), ("wine", -11.1), ("juice", -0.72)] {
        let mut s = pond(LAWN, n, 0.4, 10.0);
        let c = cell(&s, LAWN);
        let point = s.lib().get(s.lib().find(n).unwrap()).freeze;
        assert!((point - at).abs() < 0.2, "{n} {point}");
        let k = s.field.slot(s.lib().find(n).unwrap()).unwrap();
        let sum = |s: &Sim| s.field.liq[k].iter().sum::<f32>();
        let whole = sum(&s);
        let mut t = 0.0;
        while !s.field.holds(c) && t < 60.0 {
            spray(&mut s, LAWN, 0.25);
            t += 0.25;
        }
        eprintln!("{n} 喷 {t:.1} 秒站得住人，冰 {:.3} 米，{:.1} 度", s.field.ice[c], s.field.t[c]);
        assert!((0.5..12.0).contains(&t) && s.field.ice[c] >= ICE_HOLD);
        assert!(s.sole(top(&s, LAWN)).ice, "{n} 冻厚了应该踩得住");
        assert!((sum(&s) / whole - 1.0).abs() < 0.01, "冻上不该少了东西");
        // 敲得开，过一阵自己化
        assert!(s.crack(top(&s, LAWN), 0.6) && !s.field.holds(c));
        assert!(s.field.t[c] > point && s.field.t[c] < point + 4.0);
        spray(&mut s, LAWN, 2.0);
        let was = s.field.ice[c];
        let mut t = 0.0;
        while s.field.ice[c] > 0.0 && t < 60.0 {
            burn(&mut s, LAWN, 0.5);
            t += 0.5;
        }
        eprintln!("  又冻了 {was:.3} 米，{t:.1} 秒烤开");
        assert!(was > 0.0 && t < 60.0);
    }
}
/// 零下九度的雪线上：牛奶放着自己冻，葡萄酒冻不上，油也没有冰面，跟着天气一直凉下去
#[test]
fn the_snow_line_sorts_them() {
    let [milk, wine, oil] = ["milk", "wine", "oil"].map(|n| {
        let mut s = pond(CAMP, n, 0.25, 2.0);
        s.run(60.0);
        let home = s.focus;
        s.journey(AWAY, 900.0);
        s.arrive(home);
        s.run(5.0);
        let c = cell(&s, CAMP);
        eprintln!("{n} 一刻钟：冰 {:.3} 米，{:.1} 度", s.field.ice[c], s.field.t[c]);
        (s.field.ice[c], s.field.t[c])
    });
    assert!(milk.0 > 0.01 && milk.1 > -2.0, "冰底下的牛奶停在冰点附近");
    assert!(wine.0 == 0.0 && oil.0 == 0.0);
    assert!(wine.1 < -1.2 && oil.1 < -1.2);
}
/// 冻着一半存档，再打开还是那么厚
#[test]
fn saved_as_it_was() {
    let mut s = pond(CAMP, "milk", 0.25, 2.0);
    s.run(90.0);
    let c = cell(&s, CAMP);
    let was = (s.field.ice[c], s.field.depth(c));
    let home = s.focus;
    s.journey(AWAY, 0.0);
    s.arrive(home);
    let c = cell(&s, CAMP);
    eprintln!("{was:?} -> {:?}", (s.field.ice[c], s.field.depth(c)));
    assert!(was.0 > 0.005 && (s.field.ice[c] - was.0).abs() < 1e-3 && (s.field.depth(c) - was.1).abs() < 1e-3);
}
/// 实验场照着提示做：把罐子扔进浅坑砸开，对着那一池喷寒气，走得过去。汽油冻不上，一点就着
#[test]
fn jars_in_the_lab() {
    let bowl = vec3(-9.75, 0.0, 13.25);
    for (jar, what, cold) in [("milk_jar", "milk", 6.0), ("wine_jar", "wine", 12.0), ("petrol_jar", "petrol", 12.0)] {
        let mut s = Sim::world(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "lab");
        s.sky.hold = true;
        s.run(1.0);
        let i = (0..s.parts.len()).find(|i| s.ents[s.parts[*i].ent].name == jar && s.parts[*i].mix.is_some()).unwrap();
        let kg = s.body_mass(i);
        assert!((40.0..125.0).contains(&kg), "{jar} {kg} 公斤，比酸液罐还重");
        let b = s.parts[i].body;
        let over = bowl.with_y(s.ground(bowl.x, bowl.z) + 1.5);
        s.phys.bodies[b].set_translation(over, true);
        s.phys.bodies[b].set_linvel(vec3(0.0, -7.0, 0.0), true);
        s.run(3.0);
        let k = s.field.slot(s.lib().find(what).unwrap()).unwrap();
        let near = s.field.around(vec2(bowl.x, bowl.z), 1.6);
        let pool: f32 = near.iter().map(|c| s.field.liq[k][*c]).sum::<f32>() * 0.25;
        assert!(pool > 0.03, "{jar} 砸开以后坑里只有 {:.0} 升", pool * 1000.0);
        spray(&mut s, bowl, cold);
        let firm = near.iter().filter(|c| s.field.holds(**c)).count();
        eprintln!("{jar} {kg:.0} 公斤，坑里 {:.0} 升，喷 {cold} 秒，{firm} 格站得住人", pool * 1000.0);
        assert_eq!(s.happened.contains(&format!("freeze_{what}")), what != "petrol");
        assert_eq!(firm > 0, what != "petrol");
        if what == "petrol" {
            burn(&mut s, bowl, 8.0);
            assert!(s.happened.iter().any(|e| e.starts_with("burn_petrol")), "点不着：{:?}", s.happened);
        }
    }
}
