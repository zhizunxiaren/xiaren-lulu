//! 没见过的材料：弹多高、压多扁，撞前的能量够不够。
use engine::base::math::*;
use engine::content::geom::{self, Shape};
use engine::world::heft::Heft;
use engine::world::sim::*;
use rapier3d::prelude::{ActiveHooks, Pose};
use std::sync::Arc;

const NEW: &str = r#"
material latex "乳胶" { density = 950; tough = 700; hard = 0.04; resin = 1; snap = -40; }
material steel "弹簧钢" { density = 7850; tough = 1200; hard = 1; break = ductile; metal = 1; }
material dough "面团" { density = 1200; tough = 160; hard = 0; water = 0.40; sugar = 0.47; protein = 0.09; fat = 0.02; fiber = 0.02; }
material clay "湿泥" { density = 1800; tough = 80; hard = 0; water = 0.25; rock = 0.75; }
material jelly "果冻" { density = 1050; tough = 120; hard = 0; water = 0.85; protein = 0.13; sugar = 0.02; stiff = 0.05; yields = 0.04; bounce = 0.17; }
material putty "弹力泥" { density = 1050; tough = 120; hard = 0.05; resin = 1; stiff = 0.25; yields = 0.02; bounce = 0.65; snap = -40; }
material cotton "棉包" { density = 60; tough = 60; hard = 0; fiber = 1; }
material shell "脆壳" { density = 1050; tough = 120; hard = 0.5; break = shatter; rock = 1; yields = 0.02; }
asset slab_test "石板" () { stone() anchor() translate([-2,-2,0]) cube([4,4,0.6]); }
asset anvil_test "钢板" () { steel() anchor() translate([-2,-2,0]) cube([4,4,0.6]); }
"#;
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), NEW.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::empty(pg);
    s.sky.hold = true;
    s.run(0.8);
    s
}
fn put(s: &mut Sim, name: &str, shape: Shape, half: Vec3, at: Vec3) -> usize {
    let m = s.lib().find(name).unwrap();
    let kg = s.lib().get(m).density * geom::measure(&shape, half).0;
    s.spawn_piece(m, shape, half, Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
}
fn base(s: &mut Sim, plate: &str) -> Vec3 {
    let at = vec3(1.25, s.ground(1.25, 1.75), 1.75);
    if plate.is_empty() {
        return at;
    }
    s.spawn_asset(plate, at, 0.0).unwrap();
    at + Vec3::Y * 0.6
}
const DROP: f32 = 2.0;
fn fall(name: &str, plate: &str, cold: bool) -> f32 {
    let mut s = world();
    let top = base(&mut s, plate);
    let r = 0.06;
    let i = put(&mut s, name, Shape::Sph, Vec3::splat(r), top + Vec3::Y * (DROP + r));
    let (body, col) = (s.parts[i].body, s.parts[i].col);
    let mut peaks = vec![DROP];
    // 量球心从最低点升了多少，压扁时球底缩上去的那截不算反弹
    let (mut low, mut last) = (s.pos(i).y, s.pos(i).y);
    for _ in 0..360 {
        if cold {
            s.parts[i].t = -90.0;
        }
        s.step();
        assert!(s.parts[i].alive);
        let y = s.pos(i).y;
        if y <= last {
            if last > low {
                peaks.push(last - low);
            }
            low = y;
        }
        last = y;
        if s.phys.bodies[body].is_sleeping() {
            break;
        }
    }
    let p = &s.parts[i];
    let on = if plate.is_empty() { "地面" } else { plate };
    eprintln!("{name} 落在 {on}，{:.1} ℃，历次高度 {peaks:.4?} m，半尺寸 {:.4?}", p.t, p.size);
    assert!(peaks.windows(2).all(|w| w[1] <= w[0]), "{name} 越弹越高");
    match name {
        "iron" | "steel" => assert_eq!(p.size, Vec3::splat(r)),
        "dough" => assert!(p.size.y < r * 0.8 && matches!(p.geo, Shape::Hull(_)) && s.happened.contains("squashed")),
        _ => {}
    }
    if cold {
        // 冻透了缩一点，碰撞体跟着重做过一次；不缩的不重做
        let k = s.girth(i).x / p.size.x;
        assert!((k - s.long(i)).abs() < 0.01 && k < 1.0);
    } else if s.girth(i) == p.size && p.size == Vec3::splat(r) {
        assert_eq!(col, p.col);
    }
    assert!((geom::measure(&p.geo, p.size).0 / p.vol - 1.0).abs() < 1e-4);
    peaks.get(1).copied().unwrap_or(0.0)
}
#[test]
fn bounces() {
    let [latex, steel, dough, clay, jelly] = ["latex", "steel", "dough", "clay", "jelly"].map(|n| fall(n, "slab_test", false));
    assert!(latex > 0.4 * DROP && latex > steel && steel > jelly && jelly > dough.max(clay));
    assert!(dough.max(clay) < 0.01 * DROP);
    let ground = fall("steel", "", false);
    let anvil = fall("steel", "anvil_test", false);
    assert!(ground < 0.01 * DROP && anvil > 0.15 * DROP);
    assert!(fall("latex", "slab_test", true) < 0.03 * DROP);
    fall("iron", "slab_test", false);
}
#[test]
fn temperature_changes_the_hook_in_place() {
    let mut s = world();
    let i = put(&mut s, "putty", Shape::Box, Vec3::splat(0.1), Vec3::Y * 3.0);
    let c = s.parts[i].col.unwrap();
    for t in [18.0, -90.0, 18.0] {
        s.parts[i].t = t;
        s.step();
        let e = s.lib().get(s.parts[i].mat).bounce_at(t);
        let k = &s.phys.colliders[c];
        eprintln!("弹力泥 {t} ℃，弹 {:.3}，钩子 {:?}", k.restitution(), k.active_hooks());
        assert_eq!(k.active_hooks().contains(ActiveHooks::MODIFY_SOLVER_CONTACTS), e >= 0.15);
        assert_eq!(k.restitution(), e);
    }
}
#[test]
fn under_weight() {
    for name in ["jelly", "dough"] {
        let mut s = world();
        let top = base(&mut s, "slab_test");
        let half = vec3(0.1, 0.06, 0.1);
        let i = put(&mut s, name, Shape::Box, half, top + Vec3::Y * half.y);
        let (kg, vol) = (s.parts[i].mass, s.parts[i].vol);
        let w = put(&mut s, "iron", Shape::Box, vec3(0.12, 0.06, 0.12), top + Vec3::Y * (2.0 * half.y + 0.06));
        let mut speed = 0.0f32;
        for _ in 0..360 {
            s.step();
            speed = speed.max(s.phys.bodies[s.parts[w].body].linvel().length());
            let d = s.girth(i);
            assert!((d.x * d.y * d.z * 8.0 / vol - 1.0).abs() < 1e-4);
            assert!((s.phys.bodies[s.parts[i].body].mass() / kg - 1.0).abs() < 1e-5);
        }
        let under = s.girth(i);
        let asleep = s.phys.bodies[s.parts[i].body].is_sleeping();
        s.remove(w);
        s.run(5.0);
        let after = s.girth(i);
        eprintln!("{name} 半尺寸 {half:.4?} → {under:.4?} → {after:.4?} m，重物最快 {speed:.3} m/s，睡着 {asleep}，{kg:.3} kg，{vol:.5} m³");
        assert!(under.y < half.y * 0.90 && under.x > half.x && under.z > half.z);
        assert!(speed < 1.0 && s.parts[i].alive);
        assert_eq!((s.parts[i].mass, s.parts[i].vol), (kg, vol));
        if name == "jelly" {
            assert!(asleep && (after.y / half.y - 1.0).abs() < 0.03);
            assert_eq!(s.parts[i].size, half);
            assert!(!s.happened.contains("squashed"));
        } else {
            assert!(after.y < half.y * 0.9 && after.y >= half.y * 0.15);
            assert!(s.happened.contains("squashed"));
        }
    }
}
#[test]
fn hot_forging() {
    let mut s = world();
    let tool = Heft { hard: 1.0, kg: 1.0, reach: 0.0, edge: 0.0 };
    for t in [18.0, 900.0] {
        let at = vec3(0.0, 2.0, t * 0.01);
        let half = vec3(0.1, 0.05, 0.05);
        let i = put(&mut s, "iron", Shape::Box, half, at);
        s.parts[i].t = t;
        for _ in 0..2 {
            let hit = s.wield(&tool, i, at, -Vec3::Y);
            eprintln!("{t} ℃ 的铁，打进 {:.2} J，高 {:.3} mm，耐久 {:.0}", hit.e, 2000.0 * s.parts[i].size.y, s.parts[i].hp);
        }
        assert!(s.parts[i].alive);
        if t > 400.0 {
            assert!(s.parts[i].size.y < half.y * 0.98);
        } else {
            assert_eq!(s.parts[i].size, half);
        }
    }
}
/// 草垛、棉包从半米高放下不会塌；原有的东西从一米高掉下来，压不出明显的扁
#[test]
fn everyday_drops_leave_no_dent() {
    let mut names: Vec<String> = vec!["cotton".into()];
    let s = world();
    names.extend(s.lib().mats.iter().filter(|m| m.phase == engine::content::matter::Phase::Solid && !m.soft).map(|m| m.name.clone()));
    let mut flat = vec![];
    for n in names {
        let mut s = world();
        let half = vec3(0.3, 0.25, 0.3);
        let at = vec3(0.0, s.ground(0.0, 0.0) + 1.0 + half.y, 0.0);
        let i = put(&mut s, &n, Shape::Box, half, at);
        s.run(1.5);
        let left = if s.parts[i].alive { s.parts[i].size.min_element() / half.y } else { 1.0 };
        if left < 0.97 {
            eprintln!("{n} 一米高掉下来剩 {left:.2}，屈服 {:.5} 兆帕", s.lib().get(s.parts[i].mat).yields);
            flat.push(n);
        }
    }
    eprintln!("会扁的：{flat:?}");
    assert!(!flat.iter().any(|n| ["cotton", "straw", "cloth", "wood", "iron", "cheese"].contains(&n.as_str())));
}
/// 布片不会被挤成长条；细长的顺着长边砸不会缩短；换着方向砸也摊不出多远
#[test]
fn nothing_stretches_away() {
    let mut s = world();
    let tool = Heft { kg: 0.1, hard: 1.0, ..Heft::HAMMER };
    let rod = vec3(0.03, 0.2, 0.03);
    for (name, half, at) in [("cloth", vec3(0.2, 0.01, 0.2), vec3(1.0, 2.0, 0.0)), ("putty", rod, vec3(2.0, 2.0, 0.0))] {
        let i = put(&mut s, name, Shape::Box, half, at);
        s.wield(&tool, i, at, -Vec3::Y);
        if s.parts[i].alive {
            assert_eq!(s.parts[i].size, half, "{name}");
        }
        assert!(name != "putty" || s.parts[i].alive);
    }
    let half = Vec3::splat(0.1);
    let i = put(&mut s, "putty", Shape::Box, half, vec3(3.0, 2.0, 0.0));
    for k in 0..30 {
        let at = s.pos(i);
        s.wield(&tool, i, at, -Vec3::AXES[k % 3]);
        let d = s.parts[i].size / half;
        assert!(s.parts[i].alive && d.min_element() > 0.149 && d.max_element() < 2.6, "第 {k} 下 {d}");
    }
    eprintln!("换着方向砸三十下，三边是原来的 {:.2?} 倍", s.parts[i].size / half);
}
/// 冻过的钢更脆，但不会一砸就扁
#[test]
fn cold_steel_is_not_softer() {
    let sizes = [18.0, -60.0].map(|t| {
        let mut s = world();
        let (at, half) = (vec3(0.0, 2.0, 0.0), Vec3::splat(0.035));
        let i = put(&mut s, "steel", Shape::Box, half, at);
        s.parts[i].t = t;
        s.wield(&Heft { hard: 1.0, kg: 1.0, reach: 0.0, edge: 0.0 }, i, at, -Vec3::Y);
        assert!(s.parts[i].alive);
        s.parts[i].size.y / half.y
    });
    eprintln!("同样一锤：常温剩 {:.4}，零下六十度剩 {:.4}", sizes[0], sizes[1]);
    assert!(sizes[1] >= sizes[0]);
}
#[test]
fn only_free_ductile_pieces_flatten() {
    let mut s = world();
    let tool = Heft { kg: 0.1, hard: 1.0, ..Heft::HAMMER };
    let half = Vec3::splat(0.1);
    for (name, held, x) in [("shell", false, 1.0), ("putty", true, 2.0), ("putty", false, 3.0)] {
        let at = vec3(x, 2.0, 0.0);
        let i = put(&mut s, name, Shape::Box, half, at);
        let h = s.parts[i].body;
        s.phys.bodies[h].set_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), true);
        s.hold(held.then_some(h));
        let hit = s.wield(&tool, i, at, -Vec3::Y);
        let d = s.parts[i].size;
        eprintln!("{name} 手持 {held}，{:.2} J，半尺寸 {d:.4?}", hit.e);
        assert!(s.parts[i].alive && hit.e > 80.0);
        if name == "putty" && !held {
            // 转过九十度，向下砸的是自身的 X 轴
            assert!(d.x == 0.05 && d.y > half.y && d.z > half.z);
        } else {
            assert_eq!(d, half);
            assert!(!s.happened.contains("squashed"));
        }
    }
}
/// 两球等重，迎面相撞。两边都没到单次上限，能分别核对各吃了多少能量
#[test]
fn energy_is_shared_once() {
    let mut s = world();
    s.phys.gravity = Vec3::ZERO;
    let r = 0.08;
    let ids = [("putty", -1.0), ("jelly", 1.0)].map(|(name, side)| {
        let i = put(&mut s, name, Shape::Sph, Vec3::splat(r), vec3(side * 0.32, 2.0, 0.0));
        s.phys.bodies[s.parts[i].body].set_linvel(-Vec3::X * (side * 3.0), true);
        i
    });
    let kinetic = |s: &Sim| ids.iter().map(|i| s.phys.bodies[s.parts[*i].body].kinetic_energy()).sum::<f32>();
    for _ in 0..20 {
        let before = kinetic(&s);
        s.step();
        let Some(hit) = s.signs.take_strikes().pop() else { continue };
        let after = kinetic(&s);
        let [a, b] = ids.map(|i| {
            let p = &s.parts[i];
            let fraction = 1.0 - p.size.x / r;
            assert!((0.01..0.5).contains(&fraction) && p.size.y > r && p.size.z > r);
            fraction * p.vol * s.lib().get(p.mat).yields_at(p.t) * 1e6
        });
        let e2 = (0.65f32.powi(2) * 0.05 + 0.17f32.powi(2) * 0.25) / 0.30;
        eprintln!("对撞 {before:.4} J，折合 {:.4} J，砸扁 {a:.4} + {b:.4} J，弹回 {after:.4} J，合计 {:.4} J", hit.e, a + b + after);
        assert!((a / b - 2.0).abs() < 0.001);
        assert!(((a + b) / hit.e - (1.0 - e2)).abs() < 0.001);
        assert!(after > 0.0 && a + b + after <= before);
        return;
    }
    panic!("没有撞上");
}
/// 冲量不到 2 的小球，虽然没有撞击声，仍应按撞掉的能量变形
#[test]
fn small_impact() {
    let mut s = world();
    s.phys.gravity = Vec3::ZERO;
    let top = base(&mut s, "slab_test");
    let r = 0.025;
    let i = put(&mut s, "putty", Shape::Sph, Vec3::splat(r), top + Vec3::Y * (0.2 + r));
    let body = s.parts[i].body;
    s.phys.bodies[body].set_linvel(-Vec3::Y * 3.0, true);
    for _ in 0..12 {
        let before = s.phys.bodies[body].kinetic_energy();
        s.step();
        let p = &s.parts[i];
        if p.size.y == r {
            continue;
        }
        let work = (1.0 - p.size.y / r) * p.vol * 2e4;
        let after = s.phys.bodies[body].kinetic_energy();
        eprintln!("{:.1} g 小球，撞前 {before:.5} J，砸扁 {work:.5} J，弹回 {after:.5} J", p.mass * 1000.0);
        assert!(s.signs.take_strikes().is_empty());
        assert!((work / before - (1.0 - 0.65f32.powi(2))).abs() < 0.001);
        assert!(work + after <= before);
        return;
    }
    panic!("轻的小球没有被砸扁");
}
#[test]
fn permanently_flat_after_loading() {
    use lulu::{people::People, save, story::Story, wild::Wild};
    let pg = world().pg;
    let mut s = Sim::vacant(pg.clone(), "island");
    let home = vec3(9.0, 0.0, -28.0);
    s.arrive(home);
    s.sky.hold = true;
    let bench = home.with_y(s.ground(home.x, home.z) + 2.0);
    s.spawn_asset("slab_test", bench, 0.0).unwrap();
    s.run(0.8);
    let j = put(&mut s, "jelly", Shape::Box, vec3(0.1, 0.06, 0.1), bench + Vec3::Y * 0.66);
    put(&mut s, "iron", Shape::Box, vec3(0.12, 0.06, 0.12), bench + Vec3::Y * 0.78);
    s.run(5.0);
    let (jelly, under) = (s.parts[j].mat, s.girth(j));
    assert!(under.y < 0.055);
    let at = bench + vec3(1.0, 1.0, 0.0);
    let r = 0.1;
    let i = put(&mut s, "dough", Shape::Cyl(1.0), Vec3::splat(r), at);
    let tool = Heft { kg: 0.1, ..Heft::HAMMER };
    s.wield(&tool, i, at, Vec3::X);
    let p = &s.parts[i];
    let (size, mat, kg, vol) = (p.size, p.mat, p.mass, p.vol);
    assert_eq!(size.x, 0.5 * r);
    let (mut pp, mut wd, mut st) = (People::new(&mut s), Wild::new(&s), Story::new(false));
    let data = save::pack(&mut s, &mut pp, &mut wd, &mut st, &mut save::Player { pos: home, ..Default::default() });
    let (mut s, ..) = save::unpack(pg, data).unwrap();
    let j = s.parts.iter().position(|p| p.alive && p.mat == jelly).unwrap();
    eprintln!("重物下的果冻，读档前后半尺寸 {under:.4?} → {:.4?}", s.girth(j));
    assert_eq!(s.girth(j), under);
    let i = s.parts.iter().position(|p| p.alive && p.mat == mat).unwrap();
    let p = &s.parts[i];
    assert!(matches!(p.geo, Shape::Hull(_)));
    assert_eq!((p.size, p.mass, p.vol), (size, kg, vol));
    assert!((geom::measure(&p.geo, size).0 / vol - 1.0).abs() < 1e-4);
    assert_eq!(p.area, geom::measure(&p.geo, size).1);
    for _ in 0..4 {
        s.wield(&tool, i, at, Vec3::X);
    }
    eprintln!("面团存档半尺寸 {size:.4?}，读档再砸 {:.4?}", s.parts[i].size);
    assert!(s.parts[i].alive && (s.parts[i].size.x / r - 0.15).abs() < 1e-5);
}
