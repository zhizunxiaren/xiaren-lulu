//! 憋着的气：压力看气有多少、多热、空着多大；壁厚的撑得久；开了口就喷，自己往反方向跑；喷完就没劲。
use std::sync::Arc;

use engine::base::math::*;
use engine::content::matter::*;
use engine::world::sim::*;

const KIT: &str = r#"
asset t_boiler "铁罐" (w = 0.02, r = 0.3, h = 0.6, kg = 40) { iron() pot(h = h, r = r, wall = w, staves = 12, lid = true); inside() fill(water, kg = kg); }
asset t_empty "空铁罐" (w = 0.02) { iron() pot(h = 0.6, r = 0.3, wall = w, staves = 12, lid = true); inside() fill(); }
asset t_rocket "有口的铁罐" (hole = 0.02) { iron() pot(h = 0.4, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(); translate([0.15, 0, 0.2]) vent(r = hole, aim = [1, 0, 0]); }
asset t_small "小铁罐" () { iron() pot(h = 0.3, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(water, kg = 5); }
asset t_kettle "有嘴的水罐" () { iron() pot(h = 0.4, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(water, kg = 15); translate([0.15, 0, 0.35]) vent(r = 0.01, aim = [1, 0, 0]); }
asset t_sheet "薄板" () { wood() cube([0.01, 0.6, 0.6]); }
"#;
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
    s.focus = vec3(0.0, 1.0, 0.0);
    s.field.wind = Vec2::ZERO;
    s
}
fn put(s: &mut Sim, name: &str, p: Vec3) -> usize {
    let e = s.spawn_asset(name, p, 0.0).unwrap();
    s.parts.iter().position(|p| p.alive && p.ent == e && p.mix.is_some()).unwrap()
}
/// 里头憋上 kg 公斤某种气，温度 t
fn charge(s: &mut Sim, i: usize, gas: &str, kg: f32, t: f32) {
    let m = s.lib().find(gas).unwrap();
    s.parts[i].t = t;
    let x = s.parts[i].mix.as_mut().unwrap();
    (x.gas, x.gases) = (kg, vec![(m, kg)]);
}
const ATM: f32 = 101325.0;

/// 喷多快、推多大，和课本上的一样：两到五个大气压的蒸汽每秒四百八到七百三十米
#[test]
fn a_jet_by_the_book() {
    let mut s = world();
    let i = put(&mut s, "t_boiler", vec3(0.0, 1.0, 0.0));
    charge(&mut s, i, "steam", 0.05, 120.0);
    let puff = s.cooped(i).unwrap().puff;
    for (atm, t, fast) in [(2.0, 393.0, 480.0), (5.0, 425.0, 730.0)] {
        let v = puff.speed(atm * ATM, t);
        let flow = puff.flow(atm * ATM, t);
        eprintln!("{atm} 个大气压：每秒 {v:.0} 米，每平方厘米口子每秒漏 {:.0} 克，每秒一公斤推 {v:.0} 牛", flow * 0.1);
        assert!((v / fast - 1.0f32).abs() < 0.08);
    }
    assert_eq!(puff.speed(ATM, 400.0), 0.0);
}
/// 同样的罐子：装得满的、罐小的先到同样的压力；壁厚的撑得更高才炸
#[test]
fn pressure_and_walls() {
    let mut s = world();
    let mut at = |name: &str, kg: f32, t: f32, x: f32| {
        let i = put(&mut s, name, vec3(x, 0.05, 0.0));
        charge(&mut s, i, "steam", kg, t);
        (s.pressure(i).unwrap(), i)
    };
    let ((full, bar), _) = at("t_boiler", 0.1, 100.0, 0.0);
    let ((empty, _), _) = at("t_empty", 0.1, 100.0, 3.0);
    let ((more, _), _) = at("t_empty", 0.2, 100.0, 6.0);
    let ((hot, _), _) = at("t_empty", 0.1, 300.0, 9.0);
    eprintln!("个大气压：装了水的 {:.1}，空的 {:.1}，气多一倍 {:.1}，更热 {:.1}；壁撑得住 {:.1}", full / ATM, empty / ATM, more / ATM, hot / ATM, bar / ATM);
    assert!(full > empty && more > empty * 1.3 && hot > empty * 1.4);
    for n in ["powder_keg", "oil_barrel", "empty_barrel", "acid_jar"] {
        let i = put(&mut s, n, vec3(0.0, 0.05, 6.0));
        eprintln!("{n} 撑得住 {:.1} 个大气压", s.pressure(i).unwrap().1 / ATM);
    }
}
/// 真的拿火烧一罐水：过一会儿自己炸开。薄的比厚的早，炸之前压力一路涨
#[test]
fn a_boiler_bursts() {
    let go = |w: f32| {
        let mut f = lulu::content::builtin();
        f.push(("测试.lulu".into(), KIT.replace("t_boiler \"铁罐\" (w = 0.02", &format!("t_boiler \"铁罐\" (w = {w}")).replace("kg = 40", "kg = 25")));
        let mut s = Sim::empty(Arc::new(lulu::content::compile(&f).unwrap()));
        s.focus = vec3(0.0, 1.0, 0.0);
        let i = put(&mut s, "t_boiler", vec3(0.0, 0.05, 0.0));
        let mut top = 0.0f32;
        for n in 0..3600 {
            // 一直往壁上添热，像架在大火里
            for (j, _) in s.parts[i].bonds.clone() {
                s.parts[j].t = (20.0 + n as f32 * 0.5).min(400.0);
            }
            s.step();
            match s.pressure(i) {
                Some(p) if s.parts[i].alive => {
                    if n % 240 == 0 { eprintln!("{:.0} 秒 {:.1} / {:.1} 个大气压 {:.0} 度", n as f32 / 60.0, p.0 / ATM, p.1 / ATM, s.parts[i].t); }
                    top = top.max(p.0);
                }
                _ => {
                    eprintln!("罐在 {} 敞着 {:?} 里头 {:?}", s.parts[i].alive, s.parts[i].mix.as_ref().map(|x| (x.open, x.gas)), s.parts[i].t);
                    eprintln!("壁厚 {:.0} 毫米：{:.1} 秒炸开，最高 {:.1} 个大气压", w * 1000.0, n as f32 / 60.0, top / ATM);
                    return (n, top);
                }
            }
        }
        panic!("壁厚 {w} 一分钟没炸，压力 {:.1}", top / ATM);
    };
    let (thin, thick) = (go(0.004), go(0.012));
    assert!(thin.0 < thick.0 && thin.1 < thick.1);
}
/// 留了口的往反方向跑，不炸；得到的动能不比气里原有的多；喷完就没劲。前面的薄板被吹开
#[test]
fn a_vent_drives_it_the_other_way() {
    let mut s = world();
    let i = put(&mut s, "t_rocket", vec3(0.0, 4.0, 0.0));
    let b = s.parts[i].body;
    let kg = s.body_mass(i);
    let sheet = { let e = s.spawn_asset("t_sheet", vec3(1.2, 3.9, 0.3), 0.0).unwrap(); s.parts.iter().position(|p| p.ent == e).unwrap() };
    let sheet_kg = s.body_mass(sheet);
    charge(&mut s, i, "steam", 0.06, 300.0);
    let h = s.cooped(i).unwrap();
    let have = h.puff.work(h.p, h.room);
    let (mut fast, mut pushed) = (0.0f32, 0.0f32);
    for _ in 0..40 {
        s.step();
        fast = fast.max(-s.phys.bodies[b].linvel().x);
        pushed = pushed.max(s.phys.bodies[s.parts[sheet].body].linvel().x);
    }
    let left = s.parts[i].mix.as_ref().unwrap().gas;
    eprintln!("{kg:.1} 公斤的罐子，开头 {:.1} 个大气压、能放 {have:.0} 焦：往后最快 {fast:.2} 米/秒（{:.0} 焦），剩 {left:.4} 公斤气，薄板被吹到 {pushed:.2} 米/秒", h.p / ATM, 0.5 * kg * fast * fast);
    assert!(fast > 0.5 && 0.5 * kg * fast * fast < have * 0.5);
    assert!(pushed > 0.5 && pushed * sheet_kg < fast * kg);
    s.run(3.0);
    assert!(s.jets().is_empty() && s.pressure(i).unwrap().0 < ATM * 1.6);
}
/// 氢气、火药的烟走同一条规律；冷下来的蒸汽变回水
#[test]
fn any_gas_and_cooling() {
    let mut s = world();
    let mut push = vec![];
    for (n, gas) in ["steam", "hydrogen", "smoke", "co2"].iter().enumerate() {
        let i = put(&mut s, "t_empty", vec3(n as f32 * 3.0, 0.05, 0.0));
        charge(&mut s, i, gas, 0.1, 150.0);
        let h = s.cooped(i).unwrap();
        push.push((h.p / ATM, h.puff.speed(3.0 * ATM, 423.0)));
    }
    eprintln!("各十分之一公斤：{push:.1?}");
    assert!(push[1].0 > push[0].0 * 4.0 && push[1].1 > push[0].1 * 2.0 && push[3].1 < push[0].1);
    let i = put(&mut s, "t_empty", vec3(0.0, 0.05, 5.0));
    charge(&mut s, i, "steam", 0.1, 60.0);
    s.run(20.0);
    let x = s.parts[i].mix.as_ref().unwrap();
    let water = x.items.iter().map(|q| q.1).sum::<f32>();
    eprintln!("凉了以后剩 {:.3} 公斤气，{water:.3} 公斤水，{:.0} 度", x.gas, s.parts[i].t);
    assert!((x.gas + water - 0.1).abs() < 0.003 && water > 0.05);
}

/// 火大的先炸；同样的火、同样装满，小罐比大罐撑得住更大的气
#[test]
fn fire_and_size() {
    let go = |name: &str, hot: f32| {
        let mut s = world();
        let i = put(&mut s, name, vec3(0.0, 0.05, 0.0));
        let bar = s.pressure(i).unwrap().1;
        for n in 0..3600 {
            for (j, _) in s.parts[i].bonds.clone() {
                s.parts[j].t = (20.0 + n as f32 * 0.5).min(hot);
            }
            s.step();
            if !s.parts[i].alive || s.pressure(i).is_none() {
                return (n, bar);
            }
        }
        (9999, bar)
    };
    let (big, small, slow) = (go("t_small", 500.0), go("t_small", 200.0), go("t_small", 90.0));
    let wide = go("t_boiler", 500.0);
    eprintln!("小罐：大火 {} 步、小火 {} 步、温火 {} 步炸；撑得住 {:.1} 个大气压，粗的那只 {:.1}", big.0, small.0, slow.0, big.1 / ATM, wide.1 / ATM);
    assert!(big.0 < small.0 && small.0 < 3600 && slow.0 == 9999);
}
/// 存下来再读，憋着的气和口子都还在，接着喷
#[test]
fn it_is_saved() {
    let mut s = world();
    let i = put(&mut s, "t_rocket", vec3(0.0, 1.0, 0.0));
    charge(&mut s, i, "steam", 0.06, 300.0);
    s.run(0.05);
    let mut bin = engine::world::store::Bin::writer();
    engine::world::store::world(&mut bin, &mut s, true);
    let mut l = Sim::vacant(s.pg.clone(), "");
    let mut read = engine::world::store::Bin::reader(bin.finish());
    engine::world::store::world(&mut read, &mut l, true);
    assert!(!read.bad);
    l.arrive(vec3(0.0, 1.0, 0.0));
    let k = l.parts.iter().position(|p| p.alive && p.mix.is_some()).unwrap();
    let (a, b) = (s.parts[i].mix.as_ref().unwrap(), l.parts[k].mix.as_ref().unwrap());
    eprintln!("存前 {:.4} 公斤 {} 个口，读回 {:.4} 公斤 {} 个口", a.gas, a.vents.len(), b.gas, b.vents.len());
    assert!((a.gas - b.gas).abs() < 1e-4 && b.vents.len() == 1 && a.gases.len() == b.gases.len());
    let was = b.gas;
    l.run(0.1);
    assert!(l.parts[k].mix.as_ref().unwrap().gas < was);
}
/// 开着口的水罐一直烧：压力涨到漏多少补多少就停住，不炸，一直有后劲；喷出去的动能远小于烧进去的热
#[test]
fn a_kettle_keeps_puffing() {
    let mut s = world();
    let i = put(&mut s, "t_kettle", vec3(0.0, 0.05, 0.0));
    let (mut push, mut out, mut last) = (vec![], 0.0, 0.0);
    let water = s.parts[i].mix.as_ref().unwrap().mass();
    // 压力越大水要越烫，热起来慢，多烧一会儿才停稳
    for n in 0..3600 {
        for (j, _) in s.parts[i].bonds.clone() {
            s.parts[j].t = (20.0 + n as f32 * 0.5).min(170.0);
        }
        s.step();
        let f = s.jets().iter().map(|j| j.force).sum::<f32>();
        out += s.jets().iter().map(|j| 0.5 * j.force * j.fast / 60.0).sum::<f32>();
        last = s.pressure(i).unwrap().0;
        push.push(f);
    }
    let gone = water - s.parts[i].mix.as_ref().unwrap().mass();
    eprintln!("最后 {:.2} 个大气压，后劲 {:.1} 牛；烧掉 {gone:.2} 公斤水，喷出去的动能 {:.1} 千焦，烧开这些水要 {:.0} 千焦", last / ATM, push[3599], out / 1000.0, gone * 2590.0);
    assert!(last > ATM * 1.02 && push[3599] > 1.0 && (push[3599] / push[3300] - 1.0).abs() < 0.5);
    assert!(out / 1000.0 < gone * 2590.0 * 0.2);
}
/// 0.23.0 的程序存下的几只正烤着的密封容器（gas23_*.sav）。那时的档只记了憋着几公斤气。
/// 读进来：总重、温度对得上，气认得出是哪种，壁撑得住的一点不少；撑不住的退回去还是水，撤了火不会炸
#[test]
fn saves_from_before_open() {
    let kit = r#"
asset old_boiler "铁罐" () { iron() pot(h = 0.6, r = 0.3, wall = 0.02, staves = 12, lid = true); inside() fill(water, kg = 40); }
asset old_tin "薄铁罐" () { iron() pot(h = 0.3, r = 0.15, wall = 0.004, staves = 12, lid = true); inside() fill(water, kg = 5); }
"#;
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), kit.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap());
    // 旧程序自己报的：气几公斤，里头的东西除了气有多重，多少度
    for (file, gas, rest, t) in [("boiler", 0.05979237, 39.94021, 99.99995f32), ("tin", 0.02236683, 4.977632, 99.99988), ("tight", 0.20408471, 4.795915, 99.99987), ("keg", 0.0, 25.0, 251.40869), ("jar", 0.14720872, 59.85279, 109.99996)] {
        let mut s = Sim::vacant(pg.clone(), "");
        let mut b = engine::world::store::Bin::reader(std::fs::read(format!("tests/data/gas23_{file}.sav")).unwrap());
        engine::world::store::world(&mut b, &mut s, true);
        assert!(!b.bad, "{file} 读坏了");
        s.arrive(vec3(0.0, 1.0, 0.0));
        let i = s.parts.iter().position(|p| p.alive && p.mix.is_some()).unwrap();
        let x = s.parts[i].mix.clone().unwrap();
        let (p, most) = s.pressure(i).unwrap();
        let what: Vec<_> = x.gases.iter().map(|g| s.lib().get(g.0).title.clone()).collect();
        eprintln!("{file}：气 {gas:.3} → {:.3} 公斤 {what:?}，一共 {:.3} 公斤，{:.1} 度，{:.1} / {:.1} 个大气压", x.gas, x.gas + x.mass(), s.parts[i].t, p / ATM, most / ATM);
        assert!((x.gas + x.mass() - gas - rest).abs() < 0.002 && (s.parts[i].t - t).abs() < 0.01 && p < most);
        assert_eq!(x.gases.len(), (gas > 0.0) as usize);
        if file == "tight" || file == "jar" {
            assert!(x.gas > 0.02 && x.gas < gas);
        } else {
            assert!((x.gas - gas).abs() < 1e-5);
        }
        for (j, _) in s.parts[i].bonds.clone() {
            // 玻璃壁一下子降温会炸裂，让它热着
            if file != "jar" {
                s.parts[j].t = s.parts[j].t.min(t);
            }
        }
        let end = (0..240).find(|_| {
            s.step();
            !s.parts[i].alive
        });
        if file == "keg" {
            // 桶壁已经烤着了，旧程序接着跑自己这份档也在第 79 步炸
            eprintln!("火药桶第 {end:?} 步炸");
            assert!(end.is_some_and(|n| (70..90).contains(&n)));
            continue;
        }
        assert!(s.parts[i].alive, "{file} 撤了火还是炸了");
        let x = s.parts[i].mix.as_ref().unwrap();
        assert!((x.gas + x.mass() - gas - rest).abs() < 0.02, "{file} 走着走着少了 {} 公斤", gas + rest - x.gas - x.mass());
    }
}
/// 压力越大越难烧开：水和课本上的蒸汽表对得上，别的液体走同一条规律；高山上少见，不管一个大气压以下的
#[test]
fn boiling_follows_the_pressure() {
    let s = world();
    let id = |n: &str| s.lib().find(n).unwrap();
    for (atm, t) in [(1.0, 100.0), (2.0, 120.6), (5.0, 152.4), (10.0, 180.4), (20.0, 213.0)] {
        let now = s.lib().boils_at(id("water"), atm * ATM);
        eprintln!("水 {atm} 个大气压 {now:.1} 度（{t}）");
        // 差不到百分之一点二（按开算）
        assert!((now - t).abs() < 0.012 * (t + 273.0));
    }
    let liquids = (0..s.lib().mats.len() as u16).map(MatId).filter(|m| s.lib().get(*m).phase == Phase::Liquid && s.lib().get(*m).boils.is_some());
    let mut seen = 0;
    for m in liquids {
        let (one, two, ten) = (s.lib().boils_at(m, ATM), s.lib().boils_at(m, 2.0 * ATM), s.lib().boils_at(m, 10.0 * ATM));
        eprintln!("{} {one:.0} {two:.0} {ten:.0}", s.lib().get(m).title);
        assert!((one - s.lib().get(m).boil).abs() < 0.1 && two >= one && ten >= two && ten < (one + 273.0) * 1.7 - 272.0);
        seen += (two > one + 3.0) as i32;
    }
    assert!(seen >= 5);
}
/// 闷着烧：水一直停在当时那个压力的沸点上，不会比它更烫；撤了火，汽凝回去，压力跟着降。分量不变
#[test]
fn sealed_water_sits_on_its_boiling_point() {
    let mut s = world();
    let i = put(&mut s, "t_small", vec3(0.0, 0.05, 0.0));
    let water = s.lib().find("water").unwrap();
    let all = |s: &Sim| s.parts[i].mix.as_ref().map(|x| x.gas + x.mass()).unwrap();
    let was = all(&s);
    let (mut top, mut off) = ((0.0f32, 0.0f32), 0.0f32);
    for n in 0..2400 {
        for (j, _) in s.parts[i].bonds.clone() {
            s.parts[j].t = if n < 1200 { (20.0 + n as f32 * 0.5).min(150.0) } else { 30.0 };
        }
        s.step();
        let (p, t) = (s.pressure(i).unwrap().0, s.parts[i].t);
        if n < 1200 && s.parts[i].mix.as_ref().unwrap().gas > 0.001 {
            off = off.max((t - s.lib().boils_at(water, p)).abs());
        }
        if p > top.0 { top = (p, t) }
    }
    let end = s.pressure(i).unwrap().0;
    eprintln!("最高 {:.1} 个大气压 {:.0} 度，离沸点最多 {off:.1} 度；凉了 {:.2} 个大气压；{was:.3} → {:.3} 公斤", top.0 / ATM, top.1, end / ATM, all(&s));
    assert!(top.1 > 120.0 && off < 3.0 && end < 1.3 * ATM && (all(&s) - was).abs() < 0.01);
}
