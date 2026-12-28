//! 喷气和快炸的罐子看得见、听得见：炸之前先有动静，喷得猛的又远又响，气是什么颜色喷出来就是什么颜色。
use std::sync::Arc;

use engine::base::math::*;
use engine::view::fx::Effects;
use engine::world::sim::*;

const KIT: &str = r#"
asset t_tight "没嘴的罐" (what = 1) { iron() pot(h = 0.4, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(water, kg = 15); }
asset t_brick "砖罐" () { brick() pot(h = 0.4, r = 0.15, wall = 0.02, staves = 12, lid = true); inside() fill(water, kg = 15); }
asset t_thick "厚罐" () { iron() pot(h = 0.6, r = 0.3, wall = 0.02, staves = 12, lid = true); inside() fill(water, kg = 40); }
asset t_vent "有嘴的罐" (hole = 0.01) { iron() pot(h = 0.4, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(); translate([0.15, 0, 0.35]) vent(r = hole, aim = [1, 0, 0]); }
"#;
const DT: f32 = 1.0 / 60.0;
const EYE: Vec3 = vec3(0.0, 1.0, 3.0);
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
    s.focus = vec3(0.0, 1.0, 0.0);
    s.field.wind = Vec2::ZERO;
    s
}
fn put(s: &mut Sim, name: &str) -> usize {
    let e = s.spawn_asset(name, vec3(0.0, 0.05, 0.0), 0.0).unwrap();
    s.parts.iter().position(|p| p.alive && p.ent == e && p.mix.is_some()).unwrap()
}
fn charge(s: &mut Sim, i: usize, gas: &str, kg: f32, t: f32) {
    let m = s.lib().find(gas).unwrap();
    s.parts[i].t = t;
    let x = s.parts[i].mix.as_mut().unwrap();
    (x.gas, x.gases) = (kg, vec![(m, kg)]);
}
/// 一直往里添气，看半秒以后喷得多响、多高、画了些什么
fn blow(gas: &str, kg: f32, t: f32) -> (f32, f32, Vec<([f32; 4], [f32; 4])>, Effects, Sim, usize) {
    let mut s = world();
    let i = put(&mut s, "t_vent");
    let mut fx = Effects::new();
    for n in 0..40 {
        charge(&mut s, i, gas, kg, t);
        s.step();
        fx.update(&s, DT, n as f32 * DT, EYE);
    }
    let seen = fx.instances(&s, EYE, Vec3::NEG_Z).iter().filter(|f| f.k[0] == 1.0 || f.k[0] == 3.0).map(|f| (f.ps, f.c)).collect();
    (fx.spout.hiss.0, fx.spout.hiss.2, seen, fx, s, i)
}
/// 拿火烧到炸：炸之前几秒壁就往外鼓、嘎吱响、漏汽，越到后来越厉害；刚开始烧的时候一点动静没有
#[test]
fn it_warns_before_it_bursts() {
    for name in ["t_tight", "t_brick"] {
        let mut s = world();
        let i = put(&mut s, name);
        let mut fx = Effects::new();
        let (mut first, mut leak, mut most, mut late) = (None, None, 0.0f32, 0.0f32);
        let mut burst = None;
        for n in 0..3600 {
            for (j, _) in s.parts[i].bonds.clone() {
                s.parts[j].t = (20.0 + n as f32 * 0.5).min(260.0);
            }
            s.step();
            if !s.parts[i].alive || s.pressure(i).is_none() {
                burst = Some(n);
                break;
            }
            fx.update(&s, DT, n as f32 * DT, EYE);
            let out = fx.spout.swollen().values().map(|v| v.length()).fold(0.0, f32::max);
            if out > 0.0 && first.is_none() {
                first = Some(n);
                most = out;
            }
            late = out;
            if fx.spout.hiss.0 > 0.0 && leak.is_none() {
                leak = Some(n);
            }
        }
        let (burst, first, leak) = (burst.expect("没炸"), first.expect("没有预兆"), leak.expect("没漏汽"));
        eprintln!("{name}：第 {:.1} 秒开始鼓，{:.1} 秒开始漏，{:.1} 秒炸；鼓出去从 {:.1} 到 {:.1} 毫米", first as f32 / 60.0, leak as f32 / 60.0, burst as f32 / 60.0, most * 1000.0, late * 1000.0);
        assert!(first > 90 && burst - first > 90 && leak > first && burst - leak > 30 && leak < burst && late > most);
    }
}
/// 压力大的更响；口子近处的蒸汽看不见，走出一截才白；停了就不响，过一会儿也散干净
#[test]
fn stronger_is_louder_and_it_ends() {
    let (soft, _, _, ..) = blow("steam", 0.006, 140.0);
    let (loud, hz, seen, mut fx, mut s, i) = blow("steam", 0.03, 140.0);
    eprintln!("轻轻喷 {soft:.3}，使劲喷 {loud:.3}，音在 {hz:.0} 赫兹，画了 {} 团", seen.len());
    assert!(loud > soft * 1.3 && soft > 0.0 && seen.len() > 8 && seen.len() < 250);
    // 罐边在 0.15，短管两厘米多
    let near = seen.iter().map(|p| p.0[0]).fold(9.0, f32::min);
    let far = seen.iter().map(|p| p.0[0]).fold(0.0, f32::max);
    eprintln!("白汽从 {near:.2} 米到 {far:.2} 米");
    assert!(near > 0.2 && far > 1.5);
    for n in 0..150 {
        charge(&mut s, i, "steam", 0.0, 20.0);
        s.clouds.clear();
        s.step();
        fx.update(&s, DT, n as f32 * DT, EYE);
    }
    assert_eq!(fx.spout.hiss.0, 0.0);
}
/// 同一个口子，喷什么是什么颜色：氯气黄绿，二氧化氮红棕，二氧化碳没颜色也凝不了，不画白汽
#[test]
fn each_gas_looks_like_itself() {
    let colour = |gas: &str| {
        let (_, _, seen, ..) = blow(gas, 0.08, 30.0);
        let near: Vec<_> = seen.iter().filter(|p| p.0[0] < 1.5 && p.0[0] > 0.16).collect();
        let a = near.iter().map(|p| p.1[3]).sum::<f32>();
        let c = near.iter().map(|p| Vec3::from_slice(&p.1[..3]) * p.1[3]).sum::<Vec3>() / a.max(1e-6);
        eprintln!("{gas}：{} 团，浓 {a:.2}，颜色 {c:.2?}", near.len());
        (a, c)
    };
    let (green, brown, none) = (colour("chlorine"), colour("nitrogen_dioxide"), colour("co2"));
    assert!(green.0 > 0.3 && green.1.y > green.1.z * 1.5 && green.1.y >= green.1.x);
    assert!(brown.0 > 0.3 && brown.1.x > brown.1.y * 1.6 && brown.1.x > brown.1.z * 2.0);
    assert!(none.0 < green.0 * 0.2);
}
/// 憋破的喷一团白汽，没有火；火药炸的照样是火球
#[test]
fn steam_bursts_white_and_powder_bursts_in_flame() {
    let glare = |name: &str, hot: f32| {
        let mut s = world();
        let i = put(&mut s, name);
        let au = engine::view::audio::Audio::new(false);
        let mut fx = Effects::new();
        let mut boom = None;
        for n in 0..3600 {
            if s.parts[i].alive {
                for (j, _) in s.parts[i].bonds.clone() {
                    s.parts[j].t = (20.0 + n as f32 * 0.5).min(hot);
                }
            }
            s.step();
            if s.fx.iter().any(|f| matches!(f, Fx::Boom { .. })) {
                boom = Some(n);
            }
            fx.consume(&mut s, &au, EYE, Vec3::X);
            fx.update(&s, DT, n as f32 * DT, EYE);
            if boom.is_some_and(|b| n > b + 6) {
                break;
            }
        }
        boom.expect("没炸");
        let all = fx.instances(&s, EYE, Vec3::NEG_Z);
        let hot = all.iter().filter(|f| f.k[0] == 4.0 || f.k[0] == 3.0 && f.c[0] > 3.0).count();
        let white = all.iter().filter(|f| f.k[0] == 1.0 && f.c[2] > 0.75).count();
        eprintln!("{name}：火光 {hot}，白汽 {white}");
        (hot, white)
    };
    let (steam, powder) = (glare("t_thick", 260.0), glare("powder_keg", 420.0));
    // 铁片崩开、互相磕碰，也会溅几点火星
    assert!(steam.0 < 15 && steam.1 > 25);
    assert!(powder.0 > 60 && powder.1 < steam.1 / 2);
}
