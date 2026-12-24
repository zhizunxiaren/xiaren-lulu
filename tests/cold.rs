//! 雪线上的冷：化出来的水、凿开的冰洞过一阵又冻上，走开也一样；铁冻透了几锤就断，焐热了又结实。
use engine::base::math::*;
use engine::world::heft::Heft;
use engine::world::sim::*;
use std::sync::Arc;
const SRC: &str = "asset shaft \"灯轴\" (t = 18) { iron() heat(t) translate([-1, 0, 0.05]) rotate([0, 90, 0]) cylinder(h = 2, r = 0.045); }";
fn world(p: Vec3) -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), SRC.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::vacant(pg, "island");
    s.arrive(p);
    s.sky.hold = true;
    s.run(1.0);
    s
}
fn of(s: &Sim, n: &str) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == n).collect()
}
/// 雪线营地旁边，零下九度
const CAMP: Vec3 = vec3(-15.0, 0.0, -646.0);
const AWAY: Vec3 = vec3(300.0, 0.0, 400.0);
#[test]
fn cold_iron_snaps() {
    // 旧锤几锤砸断一百公斤的铁轴；三十锤不断就不砸了
    let blows = |t: f32| {
        let mut s = world(CAMP);
        s.spawn_asset("shaft", CAMP.with_y(s.ground(CAMP.x, CAMP.z) + 0.1), 0.0).unwrap();
        s.run(0.5);
        let i = of(&s, "shaft")[0];
        (0..30)
            .find(|_| {
                s.parts[i].t = t;
                let at = s.pos(i);
                s.wield(&Heft::HAMMER, i, at, -Vec3::Y);
                s.run(0.3);
                !s.parts[i].alive
            })
            .map_or(30, |n| n + 1)
    };
    let v = [18.0, -3.0, -14.0, -40.0].map(|t| (t, blows(t)));
    eprintln!("铁轴几度、几锤断：{v:?}");
    assert!(v[0].1 == 30 && v[1].1 == 30, "没冻透的不该断");
    assert!((3..12).contains(&v[2].1) && v[3].1 <= v[2].1);
}
/// 挖个坑倒上水：坑中间有多深的水、多厚的冰
fn pond(depth: f32) -> Sim {
    let mut s = world(CAMP);
    let pg = s.pg.clone();
    let w = pg.lib.find("water").unwrap();
    let c = vec2(CAMP.x, CAMP.z);
    let low = s.ground(CAMP.x, CAMP.z) - 0.8;
    for i in s.field.around(c, 1.2) {
        s.field.h[i] = low;
        let p = s.field.pos(i);
        s.field.add_liquid(&pg.lib, vec3(p.x, low, p.y), w, depth * 250.0, 2.0);
    }
    s
}
fn ice(s: &Sim) -> (f32, f32) {
    let c = s.field.cell(CAMP.x, CAMP.z).unwrap();
    (s.field.depth(c), s.field.ice[c])
}
#[test]
fn meltwater_freezes_again() {
    let mut s = pond(0.2);
    let mut seen = vec![];
    for k in 1..=24 {
        s.run(20.0);
        seen.push((k * 20, ice(&s).1));
    }
    let when = |thick: f32| seen.iter().find(|x| x.1 >= thick).map_or(9999, |x| x.0);
    let (skin, firm) = (when(0.01), when(engine::world::field::ICE_HOLD));
    eprintln!("零下九度的水：{skin} 秒结一层薄冰，{firm} 秒站得住人；{:?}", ice(&s));
    assert!((10..60).contains(&skin) && (60..480).contains(&firm));
    // 走开两分钟和守两分钟一样厚
    let (mut stay, mut gone) = (pond(0.2), pond(0.2));
    stay.run(120.0);
    gone.journey(AWAY, 120.0);
    gone.arrive(CAMP);
    let (a, b) = (ice(&stay), ice(&gone));
    eprintln!("两分钟后水深、冰厚：守着 {a:.3?}，走开 {b:.3?}");
    assert!(a.1 > 0.02 && (a.1 - b.1).abs() < 0.008);
}
