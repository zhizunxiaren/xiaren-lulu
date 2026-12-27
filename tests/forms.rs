//! 从化学性格多出来的几种样子：粉凝成块，粉扬起来会炸，气化进水，细金属会烧，分量都对得上。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;

const STUFF: &str = r#"
material mortar "灰浆粉" { density = 1400; phase = powder; rock = 1; sets = 0.4; hard = 0.5; tough = 30; }
material starch "淀粉" { density = 600; phase = powder; sugar = 0.88; water = 0.12; }
material grit "石粉" { density = 1400; phase = powder; rock = 1; }
material harts "氨气" { density = 0.72; phase = gas; alkali = 58; strong = 0.1; }
material floss "铁丝绒" { density = 100; tough = 600; hard = 0.05; break = ductile; look = metal; metal = 1; absorb = 9.8; active = 0.44; share = 28; grip = 137; }
material bronze_floss "铜丝绒" { density = 300; tough = 600; hard = 0.05; break = ductile; look = metal; metal = 1; absorb = 3; active = -0.34; share = 32; grip = 79; }
material spoiled "变质的漂白粉" { density = 900; phase = powder; salt = 1; alkali = 10; strong = 0.3; fizz = 0.3; fizzes = so2; }
"#;
fn sum(s: &Sim) -> f32 {
    stock(s).iter().sum()
}
/// 粉泡在水里凝成石头一样的一块，一两水都不会少；不写 sets 的石粉泡多久还是粉
#[test]
fn powder_sets_with_water() {
    let pg = compile(STUFF.into());
    for (n, hard) in [("mortar", true), ("grit", false)] {
        let mut s = world(&pg);
        s.spawn_asset("cauldron", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        let i = (0..s.parts.len()).find(|i| s.parts[*i].mix.is_some()).unwrap();
        s.parts[i].mix.as_mut().unwrap().items = vec![(pg.lib.find(n).unwrap(), 5.0), (pg.lib.find("water").unwrap(), 3.0)];
        let mut top = 0.0f32;
        for _ in 0..90 {
            s.run(1.0);
            top = top.max(s.parts[i].t);
        }
        let x = s.parts[i].mix.as_ref().unwrap();
        let set = x.items.iter().filter(|q| pg.lib.get(q.0).phase == Phase::Solid).map(|q| q.1).sum::<f32>();
        assert!((x.mass() - 8.0).abs() < 0.05, "{n}：{} 公斤", x.mass());
        assert!(if hard { (set - 7.0).abs() < 0.1 } else { set == 0.0 }, "{n} 凝了 {set} 公斤");
        assert!((top > 25.0) == hard && top < 90.0, "{n} 最热 {top} 度");
    }
}
/// 烧得着的粉扬起来，一把火炸开；堆在地上的慢慢烧，不会烧的粉扬起来也不炸。扬的时候分量不变
#[test]
fn dust_flashes_only_when_aloft() {
    let pg = compile(STUFF.into());
    for (n, up, boom) in [("starch", true, true), ("starch", false, false), ("grit", true, false)] {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        let i = s.spawn_loose(pg.lib.find(n).unwrap(), 2.0, vec3(0.0, g + if up { 1.0 } else { 0.05 }, 0.0), Vec3::ZERO, 18.0);
        let was = sum(&s);
        if up {
            s.scatter(i, Vec3::Y);
        }
        assert!((sum(&s) - was).abs() < 1e-3);
        work(&mut s, None, 1.5, &mut vec![], |s, p| s.tool_fire(p + Vec3::Y * if up { 1.2 } else { 0.05 }, DT));
        assert_eq!(s.happened.contains("boom"), boom, "{n} 扬起来 {up}");
    }
}
/// 碱性的气贴着水面化进去，气少了多少，水里就多了多少；油里化不进去
#[test]
fn a_sharp_gas_goes_into_water() {
    let pg = compile(STUFF.into());
    let gas = pg.lib.find("harts").unwrap();
    for (l, goes) in [("water", true), ("oil", false)] {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), pg.lib.find(l).unwrap(), 40.0, 18.0);
        s.emit(gas, 1.0, vec3(0.0, g + 0.2, 0.0), 18.0);
        s.run(1.0);
        let kg = pg.lib.find("harts~sol").map(|k| stock(&s)[k.0 as usize]).unwrap();
        // 氨水里三成是气
        let left = stock(&s)[gas.0 as usize];
        assert!(if goes { kg > 0.5 } else { kg == 0.0 } && (left + kg * 0.3 - 1.0).abs() < 0.03, "{l} 里化了 {kg} 公斤，还飘着 {left} 公斤");
    }
}
/// 铁丝绒点得着，烧完比原来重；铜丝绒、整块的铁点不着
#[test]
fn only_fine_eager_metal_burns() {
    let pg = compile(STUFF.into());
    let r = pg.lib.burns(pg.lib.find("floss").unwrap()).expect("铁丝绒该烧得着");
    assert!((r.heat - 137000.0 / 28.0).abs() < 1.0 && r.out.iter().map(|o| o.1).sum::<f32>() > 1.2);
    for n in ["bronze_floss", "iron", "copper", "hard_steel"] {
        assert!(pg.lib.burns(pg.lib.find(n).unwrap()).is_none(), "{n} 不该烧得着");
    }
}
/// 遇酸冒什么气，照它自己写的
#[test]
fn it_fizzes_what_it_says() {
    let pg = compile(STUFF.into());
    let of = |n: &str| pg.lib.find(n).unwrap();
    let r = &pg.lib.reactions[pg.lib.pair[&(of("spoiled"), of("acid"))]];
    assert!(r.out.iter().any(|o| o.0 == of("so2") && o.1 > 0.05) && r.out.iter().all(|o| o.0 != of("co2")), "{r:?}");
}
