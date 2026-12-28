//! 四道连环题，长度用米，温度用摄氏度。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use rapier3d::prelude::{RigidBody, RigidBodyType};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

const LIFT: &str = r#"
asset lifter "吊具" () {
  anchor() coil(turns = 1200) al_ingot() translate([-0.08,-0.08,0]) cube([0.16,0.16,0.24]);
  anchor() battery() al_ingot() {
    translate([-0.18,-0.04,0.06]) cube([0.10,0.08,0.05]);
    translate([0.08,-0.04,0.18]) cube([0.10,0.08,0.05]);
  }
  anchor() granite() translate([-0.08,-0.08,-0.01]) cube([0.16,0.16,0.01]);
}
"#;
fn setup() -> Sim {
    static PG: OnceLock<Arc<Program>> = OnceLock::new();
    let mut s = world(PG.get_or_init(|| compile(format!("{}\n{LIFT}", include_str!("exam/things.lulu")))));
    // 头四十步不算撞击。
    s.run(1.0);
    s
}
fn body(s: &Sim, i: usize) -> &RigidBody {
    &s.phys.bodies[s.parts[i].body]
}
fn block(s: &mut Sim, name: &str, size: Vec3, at: Vec3) -> usize {
    let id = s.lib().find(name).unwrap();
    let i = put_block(s, id, size, 18.0).unwrap();
    s.phys.bodies[s.parts[i].body].set_translation(at, true);
    i
}
fn slab(s: &mut Sim, name: &str, top: f32, w: f32) -> usize {
    let i = block(s, name, vec3(w, 0.15, w), Vec3::Y * (top - 0.075));
    s.phys.bodies[s.parts[i].body].set_body_type(RigidBodyType::Fixed, true);
    i
}

#[test]
fn plate_on_sponge_and_stone() {
    for (degrees, x) in [(0.0f32, 0.0), (30.0, 0.0), (0.0, 0.09), (30.0, 0.09)] {
        for pad in ["foam_sponge", "granite"] {
            let mut s = setup();
            let top = s.ground(0.0, 0.0) + 0.15;
            // 斜着弹开也得落回垫上，不能摔到旁边的地面。
            let base = slab(&mut s, pad, top, 6.0);
            let turn = degrees.to_radians();
            let y = top + 3.0 + 0.1 * turn.sin() + 0.0025 * turn.cos();
            let i = block(&mut s, "porcelain", vec3(0.2, 0.005, 0.2), vec3(x, y, 0.0));
            s.phys.bodies[s.parts[i].body].set_rotation(Quat::from_rotation_z(turn), true);
            let mut speed = 0.0f32;
            for _ in 0..600 {
                speed = speed.max(-body(&s, i).linvel().y);
                s.step();
                if !s.parts[i].alive || body(&s, i).is_sleeping() { break }
            }
            let p = &s.parts[i];
            // 小件破碎后会合成一堆，不能数块数。
            let crumbs = s.parts.iter().filter(|q| q.alive && q.mat == p.mat && q.level > 0).fold(0.0, |kg, q| kg + q.mass);
            eprintln!("{pad} {degrees}° 偏 {x} 米，落速 {speed:.3}，耐久 {:.3} → {:.3}，碎瓷 {crumbs:.3} 公斤", p.hp0, p.hp);
            assert!(speed > 7.0 && s.parts[base].alive);
            if pad == "foam_sponge" {
                assert!(p.alive && crumbs == 0.0 && body(&s, i).is_sleeping() && s.gap(i, base) < 0.003);
            } else {
                assert!(!p.alive && (crumbs - p.mass).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn a_hundred_throws() {
    let mut s = setup();
    let top = s.ground(0.0, 0.0) + 0.15;
    let stone = slab(&mut s, "granite", top, 0.8);
    let id = s.lib().find("rubber_ball").unwrap();
    let r = 0.05f32;
    let mass = s.lib().get(id).density * 4.0 * PI * r.powi(3) / 3.0;
    // 用静放时的球心作零点，撞进去的那截不算反弹高度。
    let zero = top + r;
    let hand = Vec3::Y * (zero + 1.0);
    let i = s.spawn_piece(id, Shape::Sph, Vec3::splat(r), Pose::from_translation(hand), mass, Vec3::ZERO, 18.0);
    for down in [0.0f32, 2.0] {
        let limit = hand.y - zero + down.powi(2) / (-2.0 * s.phys.gravity.y);
        let mut best = (0, 0.0f32);
        for k in 0..100 {
            let at = hand + vec3((k % 10) as f32 - 4.5, 0.0, (k / 10) as f32 - 4.5) * 0.05;
            let b = &mut s.phys.bodies[s.parts[i].body];
            b.set_translation(at, true);
            b.set_linvel(-Vec3::Y * down, true);
            b.set_angvel(Vec3::ZERO, true);
            let (mut last, mut rising) = (at.y, false);
            let mut peaks = vec![];
            for _ in 0..600 {
                s.step();
                assert!(s.parts[i].alive && s.parts[stone].alive);
                let y = s.pos(i).y;
                assert!(y - zero <= limit, "第 {} 次，{down} 米/秒，高 {} > {limit}", k + 1, y - zero);
                if rising && y <= last {
                    peaks.push(last - zero);
                }
                rising = y > last;
                last = y;
                if body(&s, i).is_sleeping() { break }
            }
            if k == 0 { eprintln!("下抛 {down} 米/秒，历次峰高 {peaks:.6?} 米，末高 {:.6}", last - zero); }
            assert!(peaks.len() >= 3 && peaks[0] > 0.1 && peaks.windows(2).all(|w| w[1] < w[0]), "第 {} 次 {peaks:?}", k + 1);
            assert!(body(&s, i).is_sleeping() && (last - zero).abs() < 0.005);
            if peaks[0] > best.1 { best = (k + 1, peaks[0]); }
        }
        eprintln!("下抛 {down} 米/秒，100 次最高第 {} 次 {:.6} 米，上限 {limit:.6} 米", best.0, best.1);
    }
}

const MU: f32 = 4e-7 * PI;
fn potential(s: &Sim) -> f32 {
    let mut poles = s.poles();
    assert_eq!(poles.len(), 4);
    let a2 = 0.05 * 0.05 / TAU;
    for pair in poles.chunks_mut(2) {
        // 薄磁铁每头最多往里收厚度的一成。
        let d = pair[0].0 - pair[1].0;
        let inset = d.normalize() * (0.2 * a2.sqrt()).min(0.1 * d.length());
        pair[0].0 -= inset;
        pair[1].0 += inset;
    }
    let mut u = 0.0;
    for (x, q) in &poles[..2] {
        for (y, p) in &poles[2..] {
            let r = x.distance(*y);
            // 有理化，远处两个近似相等的距离直接相减会丢精度。
            u += (MU / TAU) * q * p / ((r * r + 2.0 * a2).sqrt() + r);
        }
    }
    u
}
#[test]
fn porcelain_between_like_poles() {
    // 最后两种是使劲按到底，磁铁陷进碰撞体里一点，落回来翻身时最容易凭空多出能量
    for (axis, supported, hard) in [(Vec3::Y, false, false), (Vec3::X, false, false), (Vec3::Y, true, false), (Vec3::X, true, false), (Vec3::Y, true, true), (Vec3::X, true, true)] {
        let mut s = setup();
        let at = Vec3::Y * (s.ground(0.0, 0.0) + 3.0);
        let size = |d| if axis == Vec3::Y { vec3(0.05, d, 0.05) } else { vec3(d, 0.05, 0.05) };
        let i = block(&mut s, "porcelain", size(0.005), at);
        // 薄片碰撞体比实物厚。手里压到实厚，台上按碰撞面贴紧。
        let chip = &s.phys.colliders[s.parts[i].col.unwrap()];
        let half = chip.shape().as_cuboid().unwrap().half_extents.dot(axis);
        let offset = axis * (0.01 + if supported && !hard { half } else { 0.0025 });
        let a = block(&mut s, "nd_magnet", size(0.02), at - offset);
        let b = block(&mut s, "nd_magnet", size(0.02), at + offset);
        s.phys.bodies[s.parts[b].body].set_rotation(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0), true);
        assert!(s.gap(a, i) < 1e-6 && s.gap(i, b) < 1e-6);
        if supported {
            let top = s.part_aabb(a).0.y;
            slab(&mut s, "granite", top, 3.0);
        }
        let energy = |s: &Sim| potential(s) + [a, b, i].into_iter().map(|j| {
            body(s, j).kinetic_energy() - s.parts[j].mass * s.phys.gravity.dot(s.pos(j) - at)
        }).sum::<f32>();
        let start = energy(&s);
        assert!(start > 0.0);
        let (mut last, mut high, mut rise, mut fast) = (start, f32::MIN, (0, f32::MIN), 0.0f32);
        let (mut opening, mut gap, mut first) = (true, 0.0f32, 0.0f32);
        // 空中跟到落地前，台上还要跟过上面那块掉回来。
        for k in 1..=if supported { 120 } else { 36 } {
            s.step();
            assert!([a, b, i].iter().all(|j| s.parts[*j].alive));
            let total = energy(&s);
            let v = body(&s, i).linvel();
            assert!(total.is_finite() && total <= start, "第 {k} 步总能 {total} J 超过松手时的 {start} J");
            assert_eq!(body(&s, i).user_force(), Vec3::ZERO);
            let d = (s.pos(b) - s.pos(a)).dot(axis);
            if opening {
                assert!(total <= last, "弹开第 {k} 步总能 {last} → {total} J");
                first = first.max(v.length());
            }
            if supported && axis == Vec3::Y && !opening {
                // 上磁铁回落能撞到瓷片。按重物弹性碰撞，至多给它两倍落速。
                assert!(v.length() <= 2.0 * (-2.0 * s.phys.gravity.y * gap).sqrt(), "回落第 {k} 步瓷片速度 {v}");
            } else {
                let free = if supported { Vec3::ZERO } else { s.phys.gravity * (k as f32 * DT) };
                assert!((v - free).length() < 0.1, "第 {k} 步瓷片速度 {v}");
            }
            if opening && supported && d <= gap {
                assert!(gap > 0.1, "只分开到 {gap} 米就停了");
                opening = false;
            }
            gap = gap.max(d);
            high = high.max(total);
            if total - last > rise.1 { rise = (k, total - last); }
            last = total;
            fast = fast.max(v.length());
        }
        let support = if supported { "台上" } else { "空中" };
        eprintln!("{support}沿 {axis} 最远 {gap:.4} 米，瓷片弹开时最快 {first:.4}，全程 {fast:.4} 米/秒，总能 {start:.6} → 最高 {high:.6} → {last:.6} J，第 {} 步增量最大 {:+.7} J", rise.0, rise.1);
        assert!(gap > 0.1);
    }
}

#[test]
fn steel_under_a_live_coil() {
    let mut s = setup();
    let top = s.ground(0.0, 0.0) + 1.0;
    let tray = slab(&mut s, "granite", top, 0.8);
    let lift = s.spawn_asset("lifter", Vec3::Y * (top + 0.05), 0.0).unwrap();
    let coil = s.parts.iter().position(|p| p.turns > 0.0).unwrap();
    let face = s.parts.iter().position(|p| p.ent == lift && p.mat == s.parts[tray].mat).unwrap();
    s.run(0.5);
    let poles = s.poles();
    assert_eq!(poles.len(), 2);
    // 空心线圈的极强为 圈数 × 电流 × 截面积 ÷ 长度。
    let size = s.girth(coil) * 2.0;
    let amps = poles[0].1.abs() * size.y / (size.x * size.z * s.parts[coil].turns);
    let i = block(&mut s, "spring_steel", vec3(0.2, 0.01, 0.2), Vec3::Y * (top + 0.005));
    let weight = -s.phys.gravity.y * s.parts[i].mass;
    let curie = s.lib().get(s.parts[i].mat).curie;
    let travel = s.gap(i, face);
    let height = |s: &Sim| s.pos(i).y - top - 0.005;
    let force = |s: &Sim| body(s, i).user_force().y;
    let hanging = |s: &Sim| s.gap(i, face) < 0.001 && (height(s) - travel).abs() < 0.002 && force(s) > weight;
    let down = |s: &Sim| s.gap(i, tray) < 0.001 && height(s).abs() < 0.002 && force(s) == 0.0;
    let live = |s: &Sim| s.parts[i].alive && s.parts[face].alive && s.parts[tray].alive && s.poles().len() == 2;
    s.step();
    eprintln!("线圈 {amps:.2} A，重 {weight:.2} N，行程 {travel:.4} 米，托板处拉力 {:.2} N", force(&s));
    assert!(travel > 0.02 && force(&s) > weight);
    s.run(2.0);
    eprintln!("吊起 {:.5} 米，拉力 {:.2} N", height(&s), force(&s));
    assert!(live(&s) && hanging(&s));
    let mut release = None;
    for _ in 0..600 {
        // 从侧面燎伸出来的板边，别把上方的电极也烧熔了。
        s.tool_fire(s.pos(i) + Vec3::Z * (0.09 + 0.45), DT);
        s.step();
        assert!(live(&s));
        if release.is_none() && height(&s) < travel - 0.001 { release = Some(s.parts[i].t); }
        if s.parts[i].t > curie + 80.0 { break }
    }
    s.run(0.5);
    let release = release.expect("烧红后没掉下来");
    eprintln!("脱离时 {release:.1} ℃，居里点 {curie:.1} ℃，落在托板上 {:.1} ℃，拉力 {:.2} N", s.parts[i].t, force(&s));
    assert!(release > 600.0 && live(&s) && s.parts[i].t > curie && down(&s));
    let mut pull = None;
    for _ in 0..1800 {
        // 力按步首的间隙算，升上去以后的吸力不能证明够得着。
        let (on_tray, t) = (s.gap(i, tray) < 0.001, s.parts[i].t);
        s.step();
        assert!(live(&s));
        if on_tray && force(&s) > weight { pull.get_or_insert((t, force(&s))); }
        if hanging(&s) { break }
    }
    let (t, pull) = pull.expect("托板处的吸力没有超过重力");
    for _ in 0..60 {
        s.step();
        assert!(live(&s) && hanging(&s));
    }
    eprintln!("自然冷到 {t:.1} ℃，托板处拉力 {pull:.2} N，回升 {:.5} 米", height(&s));
    assert!(t < curie && live(&s) && hanging(&s));
    for p in s.parts.iter_mut().filter(|p| p.ent == lift) { p.battery = false; }
    s.run(1.0);
    eprintln!("断电后高 {:.5} 米，拉力 {:.2} N", height(&s), force(&s));
    assert!(s.parts[i].alive && s.parts[i].t < curie && s.poles().is_empty() && down(&s));
}
