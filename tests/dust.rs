//! 扬粉的几个动作：抱着粉撒一把、摔破面粉桶、爆炸掀起粉堆。
use engine::base::math::*;
use engine::world::sim::Sim;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn game(name: &str) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-dust-{}-{name}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    // 南滩空地
    let (x, z) = (-9.0, 62.0);
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.me.yaw = 0.0;
    g.sim.run(1.0);
    g
}
fn spot(s: &Sim, x: f32, z: f32) -> Vec3 {
    vec3(x, s.ground(x, z), z)
}
fn of(s: &Sim, m: &str) -> Vec<usize> {
    let id = s.lib().find(m).unwrap();
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == id && s.pos(*i).distance(vec3(-9.0, 2.0, 60.0)) < 15.0).collect()
}
fn kg(s: &Sim, m: &str) -> f32 {
    of(s, m).iter().map(|i| s.parts[*i].mass).sum()
}
/// 离地三十厘米以上的有多少公斤
fn up(s: &Sim, m: &str) -> f32 {
    of(s, m).iter().filter(|i| s.pos(**i).y > s.ground(s.pos(**i).x, s.pos(**i).z) + 0.3 && s.parts[**i].mass <= 0.1).map(|i| s.parts[*i].mass).sum()
}
fn pile(s: &mut Sim, m: &str, kg: f32, at: Vec3) -> usize {
    let id = s.lib().find(m).unwrap();
    s.spawn_loose(id, kg, at + Vec3::Y * 0.1, Vec3::ZERO, 18.0)
}
/// 在 at 烧着火，走 secs 秒
fn flame(s: &mut Sim, at: Vec3, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        s.tool_fire(at, DT);
        s.step();
    }
}
/// 抱起面前的一堆 m，朝前撒一把
fn sprinkle(g: &mut Game, m: &str, kg: f32) {
    let at = spot(&g.sim, -9.0, 60.4);
    pile(&mut g.sim, m, kg, at);
    g.sim.run(0.5);
    g.update(&Input { tool: Some(0), ..Default::default() }, DT);
    for _ in 0..6 {
        g.aim_camera();
        let d = at + Vec3::Y * 0.1 - g.cam.at;
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.atan2(vec2(d.x, d.z).length()));
    }
    g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, DT);
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    assert!(g.holding().is_some(), "没抱起来 {m}");
    (g.me.yaw, g.me.pitch) = (0.0, 0.1);
    for _ in 0..40 {
        g.update(&Input::default(), DT);
    }
    g.update(&Input { rmb: true, rmb_down: true, ..Default::default() }, DT);
}
/// 抱着一堆粉按右键撒出一把，剩下的还抱着；分量不变，落地以后并回几堆。面粉见火一起炸，沙子不炸
#[test]
fn a_handful_flies() {
    for (m, fire, boom) in [("meal", false, false), ("meal", true, true), ("charcoal", true, true), ("sand", true, false)] {
        let mut g = game(&format!("{m}{fire}"));
        g.sim.happened.clear();
        let had = kg(&g.sim, m);
        if fire {
            // 前面三步远生着一堆火
            let at = spot(&g.sim, -9.0, 57.6);
            let e = g.sim.spawn_asset("fire_ring", at, 0.0).unwrap();
            g.sim.run(0.5);
            for i in (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].ent == e).collect::<Vec<_>>() {
                g.sim.parts[i].wet = 0.0;
                g.sim.parts[i].t = 450.0;
                g.sim.ignite_part(i);
            }
            g.sim.run(4.0);
        }
        sprinkle(&mut g, m, 6.0);
        let (n, flying) = (of(&g.sim, m).len(), up(&g.sim, m));
        assert!(flying > 1.0 && g.holding().is_some(), "{m} 扬起 {flying} 公斤，还抱着 {:?}", g.holding());
        assert!((kg(&g.sim, m) - had - 6.0).abs() < 0.02);
        for _ in 0..(8.0 / DT) as usize {
            g.update(&Input::default(), DT);
        }
        let left = of(&g.sim, m).len();
        println!("{m} 火 {fire}：散成 {n} 撮，扬起 {flying:.1} 公斤，八秒后 {left} 堆 {:.2} 公斤，人伤 {:.2}", kg(&g.sim, m), g.me.state.hurt);
        assert!(!g.fainted(), "离火三步撒一把，人不该昏");
        assert_eq!(g.sim.happened.contains("dust"), boom, "{m} 火 {fire}");
        if !fire {
            assert!((kg(&g.sim, m) - had - 6.0).abs() < 0.02 && left < 12, "{left} 堆，{:.2} 公斤", kg(&g.sim, m));
        }
    }
}
/// 火药颗粒粗，还是整堆扔出去
#[test]
fn gunpowder_goes_in_one_lump() {
    let mut g = game("lump");
    let had = of(&g.sim, "gunpowder").len();
    sprinkle(&mut g, "gunpowder", 5.0);
    assert!(g.holding().is_none() && of(&g.sim, "gunpowder").len() == had + 1);
}
/// 面粉桶摔破了，粉扬起来一些；旁边有火就炸，没有火就落回地上，一点不少
#[test]
fn a_broken_barrel_puffs() {
    // 粉末落成几堆每次差一点：换五个紧挨着的地方，看居中的那次
    let mut heaps = vec![];
    for (fire, off) in [(false, 0.0), (false, 0.1), (false, 0.2), (false, 0.3), (false, 0.4), (true, 0.0)] {
        let mut g = game(&format!("barrel{fire}{off}"));
        let s = &mut g.sim;
        let at = spot(s, -9.0 + off, 58.0);
        let e = s.spawn_asset("meal_barrel", at, 0.0).unwrap();
        s.run(1.0);
        assert!((kg(s, "meal") - 12.0).abs() < 0.01);
        s.happened.clear();
        let wall = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].ent == e && s.parts[*i].mix.is_none() && s.lib().get(s.parts[*i].mat).name == "wood").unwrap();
        let p = s.pos(wall);
        s.damage(wall, 1e6, p);
        s.step();
        let flying = up(s, "meal");
        assert!(flying > 1.0, "只扬起 {flying} 公斤");
        if fire {
            flame(s, at + vec3(0.0, 0.8, 0.0), 1.0);
        }
        s.run(8.0);
        println!("桶破，火 {fire}：扬起 {flying:.1} 公斤，剩 {} 堆 {:.2} 公斤", of(s, "meal").len(), kg(s, "meal"));
        assert_eq!(s.happened.contains("dust"), fire);
        assert!(fire || (kg(s, "meal") - 12.0).abs() < 0.05);
        if !fire {
            heaps.push(of(s, "meal").len());
        }
    }
    heaps.sort();
    assert!(heaps[2] < 14, "{heaps:?}");
}
/// 一声炸把近旁的粉堆掀起来，远处的不动。一声最多掀这么多，堆再多也不会满天都是
#[test]
fn a_blast_whips_up_piles() {
    let mut g = game("blast");
    let s = &mut g.sim;
    let at = spot(s, -9.0, 58.0);
    for k in 0..8 {
        let a = k as f32 * 0.785;
        let p = spot(s, at.x + a.cos() * 1.5, at.z + a.sin() * 1.5);
        pile(s, "sand", 8.0, p);
    }
    let p = spot(s, -9.0, 50.0);
    let far = pile(s, "meal", 5.0, p);
    s.run(1.0);
    let had = kg(s, "sand");
    s.explode(at + Vec3::Y * 0.4, 6000.0);
    let flying = up(s, "sand");
    println!("掀起 {flying:.1} 公斤，{} 件", of(s, "sand").len());
    assert!(flying > 1.5 && flying < 6.5 && of(s, "sand").len() < 140);
    assert!((s.parts[far].mass - 5.0).abs() < 1e-3);
    s.run(8.0);
    assert!((kg(s, "sand") - had).abs() < 0.05 && of(s, "sand").len() < 40, "{} 堆 {:.2}/{had:.2}", of(s, "sand").len(), kg(s, "sand"));
}
