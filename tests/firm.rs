//! 软硬、弹性、胀缩的数：没写的按成分推，数量级要和实物对得上；原来就有的一个也不变。
use engine::content::matter::*;

const NEW: &str = r#"
material dough "面团" { density = 1200; tough = 60; hard = 0; water = 0.40; sugar = 0.47; protein = 0.09; fat = 0.02; fiber = 0.02; }
material jelly "果冻" { density = 1050; tough = 30; hard = 0; water = 0.85; protein = 0.13; sugar = 0.02; }
material clay "湿泥" { density = 1800; tough = 30; hard = 0; water = 0.25; rock = 0.75; }
material latex "乳胶" { density = 950; tough = 700; hard = 0.04; resin = 1; }
material steel "弹簧钢" { density = 7850; tough = 1200; hard = 1; break = ductile; metal = 1; }
material china "瓷" { density = 2400; tough = 2; hard = 0.6; break = shatter; rock = 1; }
material horn "牛角" { density = 1300; tough = 300; hard = 0.4; protein = 0.93; water = 0.07; }
"#;
fn lib(more: &str) -> Matter {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), more.into()));
    lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])).lib
}
#[test]
fn numbers_are_about_right() {
    let l = lib(NEW);
    for m in l.mats.iter().filter(|m| m.phase == Phase::Solid) {
        eprintln!("{}：硬挺 {:.4} 屈服 {:.4} 兆帕，弹 {:.2}，胀 {:.0}，差 {:.0} 度裂", m.title, m.stiff, m.yields, m.bounce, m.swell, m.shock());
        assert!(m.stiff > 0.0 && m.yields > 0.0 && (0.0..=1.0).contains(&m.bounce), "{}", m.name);
    }
    let m = |n: &str| l.get(l.find(n).unwrap());
    // 兆帕，上下限照实物的数量级
    for (n, lo, hi) in [("dough", 0.005, 0.5), ("jelly", 0.001, 0.1), ("clay", 0.02, 5.0), ("latex", 0.5, 50.0), ("steel", 1.5e5, 2.5e5), ("horn", 500.0, 6000.0), ("wood", 1000.0, 12000.0), ("stone", 3e4, 8e4), ("rubber", 0.5, 100.0), ("copper", 9e4, 1.6e5), ("plastic", 500.0, 4000.0)] {
        assert!((lo..hi).contains(&m(n).stiff), "{n} {}", m(n).stiff);
    }
    assert!(m("latex").bounce > 0.6 && m("steel").bounce > 0.4 && m("dough").bounce < 0.1 && m("clay").bounce < 0.1);
    assert!((99.9..100.1).contains(&m("glass").shock()) && m("china").shock() < 200.0);
    assert!((300.0..700.0).contains(&m("stone").shock()) && m("fireclay").shock() > 900.0 && m("iron").shock() > 1400.0);
    // 冻硬、烤软
    assert!(m("dough").stiff_at(-40.0) > 300.0 && m("latex").bounce_at(-90.0) < 0.3 * m("latex").bounce);
    assert!(m("plastic").stiff_at(125.0) < 0.05 * m("plastic").stiff);
    assert!(m("iron").lure(20.0) > 0.98 && m("iron").lure(770.0) == 0.0 && m("copper").magnetic == 0.0);
}
/// 0.20.2 里原有材料弹多少，一个也不变。后来加的不算
const LATER: [&str; 6] = ["glue", "black_magnet", "gum", "hard_steel", "earthenware", "granite_rock"];
#[test]
fn old_bounce_is_kept() {
    let l = lib("");
    for m in l.mats.iter().filter(|m| m.phase == Phase::Solid && !LATER.contains(&m.name.as_str())) {
        let want = match m.name.as_str() {
            "iron" => 0.1,
            "rubber" => 0.4,
            "plastic" => 0.425,
            _ => 0.05,
        };
        assert!((m.bounce - want).abs() < 1e-4, "{} {}", m.name, m.bounce);
    }
}
#[test]
fn bad_numbers_are_refused() {
    for (bad, say) in [("stiff = 0", "大于 0"), ("magnet = 9", "特斯拉"), ("magnetic = 2", "0 到 1")] {
        let mut f = lulu::content::builtin();
        f.push(("t.lulu".into(), format!("material x \"怪\" {{ {bad}; }}")));
        let e = lulu::content::compile(&f).err().unwrap();
        assert!(e[0].msg.contains(say), "{}", e[0].msg);
    }
}
