//! 磁极、吸铁、退磁和电磁铁。尺寸都用米，力用牛顿。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::world::{sim::*, store};
use rapier3d::prelude::{Pose, RigidBody, RigidBodyType};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

const MU: f32 = 4e-7 * PI;
const NEW: &str = r#"
material ferrite "铁氧体" { density = 5000; hard = 0.8; tough = 30; rock = 1; magnet = 0.4; curie = 450; }
material neo "钕磁铁" { density = 7500; hard = 0.9; tough = 70; metal = 1; magnet = 1.2; curie = 310; }
material lodestone "磁石" { density = 5200; hard = 0.7; tough = 20; rock = 1; magnet = 0.15; curie = 585; }
material nickel "镍" { density = 8900; hard = 0.8; tough = 700; metal = 1; magnetic = 0.6; curie = 358; }
material aluminium "铝块" { density = 2700; hard = 0.5; tough = 400; metal = 1; }
asset winding "绕组" () { anchor() coil(turns = 50) copper() translate([-0.42, -0.045, -0.045]) cube([0.84, 0.09, 0.09]); }
asset joined "连成一块" () {
  neo() cube([0.1, 0.04, 0.04]);
  iron() translate([0.1, 0.01, 0]) cube([0.1, 0.04, 0.04]);
}
"#;
fn world() -> Sim {
    static PG: OnceLock<Arc<engine::content::lang::Program>> = OnceLock::new();
    let pg = PG.get_or_init(|| {
        let mut f = lulu::content::builtin();
        f.push(("t.lulu".into(), NEW.into()));
        Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])))
    });
    let mut s = Sim::empty(pg.clone());
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    s.field.grass.fill(0.0);
    s.phys.gravity = Vec3::ZERO;
    s
}
const AT: Vec3 = Vec3::new(0.0, 3.0, 0.0);
const BAR: Vec3 = Vec3::new(0.05, 0.02, 0.02);
const AREA: f32 = 0.04 * 0.04;
fn put(s: &mut Sim, name: &str, at: Vec3, h: Vec3) -> usize {
    let m = s.lib().find(name).unwrap();
    let kg = s.lib().get(m).density * h.x * h.y * h.z * 8.0;
    s.spawn_piece(m, Shape::Box, h, Pose::from_translation(at), kg, Vec3::ZERO, 20.0)
}
fn body(s: &Sim, i: usize) -> &RigidBody {
    &s.phys.bodies[s.parts[i].body]
}
fn fix(s: &mut Sim, i: usize) {
    s.phys.bodies[s.parts[i].body].set_body_type(RigidBodyType::Fixed, true);
}
fn field(s: &Sim, i: usize) -> f32 {
    let p = &s.parts[i];
    let m = s.lib().get(p.mat);
    m.magnet * m.lure(p.t)
}
#[test]
fn poles_follow_local_axes() {
    let mut s = world();
    let i = put(&mut s, "neo", AT, BAR);
    let j = put(&mut s, "ferrite", AT + Vec3::Y, vec3(0.08, 0.05, 0.01));
    s.phys.bodies[s.parts[i].body].set_rotation(Quat::from_rotation_z(PI * 0.5), true);
    s.parts[j].faded = 0.25;
    let poles = s.poles();
    eprintln!("长条和扁片的磁极 {poles:?}");
    assert_eq!(poles.len(), 4);
    for (k, c, r, q) in [(0, AT, Vec3::Y * 0.05, field(&s, i) * AREA / MU),
                         (2, AT + Vec3::Y, Vec3::Z * 0.01, field(&s, j) * 0.016 * 0.75 / MU)] {
        assert!(poles[k].0.distance(c + r) < 1e-6 && poles[k + 1].0.distance(c - r) < 1e-6);
        assert!((poles[k].1 / q - 1.0).abs() < 1e-5 && poles[k + 1].1 == -poles[k].1);
    }
}
#[test]
fn only_magnetic_materials_move() {
    for name in ["ferrite", "neo", "lodestone"] {
        let force = |material: &str, gap: f32| {
            let mut s = world();
            let i = put(&mut s, name, AT, BAR);
            let j = put(&mut s, material, AT + Vec3::X * (0.1 + gap), BAR);
            s.step();
            let f = body(&s, i).user_force();
            assert!((f + body(&s, j).user_force()).length() < 1e-5);
            if gap > 0.0 && f.x > 0.0 {
                assert!(body(&s, j).linvel().x < 0.0);
            }
            f.x
        };
        let (iron, nickel, far) = (force("iron", 0.04), force("nickel", 0.04), force("iron", 0.08));
        let touch = force("iron", 0.0);
        let mut s = world();
        let i = put(&mut s, name, AT, BAR);
        let ideal = field(&s, i).powi(2) * AREA / (2.0 * MU);
        eprintln!("{name}：4 厘米铁 {iron:.5} 镍 {nickel:.5}，8 厘米铁 {far:.5}，贴住 {touch:.2}，理论 {ideal:.2} N");
        assert!(iron > 0.0 && (0.5..0.65).contains(&(nickel / iron)) && far > 0.0 && far < iron * 0.25);
        assert!((touch / ideal - 1.0).abs() < 0.3);
        for other in ["aluminium", "copper", "stone", "wood"] {
            assert_eq!(force(other, 0.01), 0.0, "{other}");
        }
        assert_eq!(force("iron", 3.01), 0.0);
    }
}
#[test]
fn repel_attract_and_turn() {
    for angle in [0.0, PI, 0.6] {
        let mut s = world();
        let i = put(&mut s, "ferrite", AT, BAR);
        let j = put(&mut s, "ferrite", AT + Vec3::X * 0.17, BAR);
        fix(&mut s, i);
        s.phys.bodies[s.parts[j].body].set_rotation(Quat::from_rotation_z(angle), true);
        s.hold(Some(s.parts[j].body));
        s.run(0.1);
        let x = s.pos(j).x;
        let tilt = (s.pose(j).rotation * Vec3::X).angle_between(Vec3::X);
        eprintln!("起初 {angle:.3} 弧度，0.1 秒后间距 {x:.4} 米，夹角 {tilt:.3}");
        assert_eq!(s.pos(i), AT);
        if angle == PI {
            assert!(x > 0.17);
        } else {
            assert!(x < 0.17 && tilt < 0.5);
        }
    }
}
#[test]
fn two_kilos_hang_and_sleep() {
    let mut s = world();
    s.phys.gravity = -9.81 * Vec3::Y;
    let i = put(&mut s, "neo", AT, vec3(0.02, 0.05, 0.02));
    fix(&mut s, i);
    let h = 1.0 / (7870.0 * 0.08 * 0.08);
    let at = AT - Vec3::Y * (0.05 + h);
    let j = put(&mut s, "iron", at, vec3(0.04, h, 0.04));
    let mut drift = 0.0f32;
    for _ in 0..1800 {
        s.step();
        drift = drift.max(s.pos(j).distance(at));
    }
    eprintln!("挂了 30 秒，{:.3} 公斤，最大偏移 {:.3} 毫米，睡着 {}", s.parts[j].mass, drift * 1000.0, body(&s, j).is_sleeping());
    assert!((s.parts[j].mass - 2.0).abs() < 0.001 && drift < 0.01 && body(&s, j).is_sleeping());
    s.parts[i].faded = 0.03;
    s.step();
    assert!(body(&s, j).is_sleeping());
    s.parts[i].faded = 0.06;
    s.step();
    assert!(!body(&s, j).is_sleeping());
    s.run(3.0);
    assert!(body(&s, j).is_sleeping());
    s.phys.bodies[s.parts[i].body].set_translation(AT + Vec3::Y * 4.0, true);
    s.run(0.3);
    assert!(s.pos(j).y < at.y - 0.1);
}

/// 铁沿轴线靠近的势能，独立地从三米外把吸力积到当前位置
fn induced(s: &Sim, i: usize, j: usize) -> f32 {
    let a2 = AREA / TAU;
    let c = &s.phys.colliders[s.parts[j].col.unwrap()];
    let m = s.lib().get(s.parts[j].mat);
    let scale = field(s, i).powi(2) * AREA * m.magnetic * m.lure(s.parts[j].t) / (2.0 * MU);
    let b = |d: f32| a2 / (d * d + a2);
    let step = 0.00025;
    let mut sum = 0.0;
    for (x, _) in s.poles() {
        let start = c.shape().distance_to_point(&s.pose(j), x, true);
        let mut d = start + step * 0.5;
        while d < 3.0 {
            sum += (b(d) - b(d + 0.1)).powi(2);
            d += step;
        }
    }
    -scale * sum * step
}
fn potential(s: &Sim) -> f32 {
    let mut poles = s.poles();
    let wide = (AREA / TAU).sqrt();
    // 两头的极各往里收一点
    for m in poles.chunks_mut(2) {
        let n = (m[0].0 - m[1].0).normalize() * 0.2 * wide;
        (m[0].0, m[1].0) = (m[0].0 - n, m[1].0 + n);
    }
    let mut u = 0.0;
    for (x, q) in &poles[..2] {
        for (y, p) in &poles[2..] {
            let r = x.distance(*y);
            u += MU * q * p / (4.0 * PI * wide * wide) * ((r * r + 2.0 * wide * wide).sqrt() - r);
        }
    }
    u
}
#[test]
fn work_and_momentum() {
    for (name, other, flip) in [("ferrite", "ferrite", true), ("ferrite", "ferrite", false), ("ferrite", "iron", false), ("neo", "neo", true), ("neo", "neo", false), ("neo", "iron", false)] {
        let mut s = world();
        let i = put(&mut s, name, AT, BAR);
        let j = put(&mut s, other, AT + Vec3::X * 0.13, BAR);
        if flip {
            s.phys.bodies[s.parts[j].body].set_rotation(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0), true);
        }
        for k in [i, j] {
            s.phys.colliders[s.parts[k].col.unwrap()].set_friction(0.0);
            let b = &mut s.phys.bodies[s.parts[k].body];
            b.set_linear_damping(0.0);
            b.set_angular_damping(0.0);
        }
        let energy = |s: &Sim| {
            let u = if other == "iron" { induced(s, i, j) } else { potential(s) };
            u + body(s, i).kinetic_energy() + body(s, j).kinetic_energy()
        };
        let start = energy(&s);
        let (mut high, mut momentum, mut travel) = (f32::MIN, 0.0f32, 0.0f32);
        // 慢了十二步以上的，引擎会各自让它停下（只减不加），那以后只核对能量
        let mut slow = 0;
        for _ in 0..180 {
            s.step();
            let (a, b) = (body(&s, i), body(&s, j));
            let total = energy(&s);
            assert!(total.is_finite());
            high = high.max(total);
            travel = travel.max(s.pos(i).distance(AT));
            slow = if a.linvel().length().min(b.linvel().length()) < 0.35 { slow + 1 } else { 0 };
            if slow <= 12 {
                momentum = momentum.max((a.linvel() * a.mass() + b.linvel() * b.mass()).length());
            }
        }
        eprintln!("{name} 与 {other} 反向 {flip}：初始 {start:.7} J，最高 {high:.7} J，最大动量 {momentum:.7}，移动 {travel:.4} 米");
        assert!(travel > 0.005 && high <= start + start.abs() * 0.02 && momentum < 1e-3);
    }
}
#[test]
fn no_flying_through() {
    for name in ["iron", "neo"] {
        let mut s = world();
        let i = put(&mut s, "neo", AT, BAR);
        let j = put(&mut s, name, AT + Vec3::X * 0.18, BAR);
        s.phys.bodies[s.parts[j].body].set_linvel(-Vec3::X * 15.0, true);
        s.step();
        let gap = s.pos(j).x - s.pos(i).x - 0.1;
        let v = body(&s, i).linvel() - body(&s, j).linvel();
        eprintln!("{name} 以 15 米/秒飞来，一步后还隔 {gap:.6} 米，相对速度 {:.4}", v.x);
        assert!(gap >= 0.0 && gap < 0.08 && v.length() <= 15.0);
    }
}
#[test]
fn heat_and_reload() {
    let mut s = world();
    let i = put(&mut s, "ferrite", AT, BAR);
    let j = put(&mut s, "iron", AT + Vec3::X * 0.14, BAR);
    s.parts[j].t = 900.0;
    s.step();
    let hot = body(&s, j).user_force().x;
    s.parts[j].t = 20.0;
    s.step();
    let cool = body(&s, j).user_force().x;
    s.parts[i].t = 470.0;
    s.step();
    s.parts[i].t = 20.0;
    s.step();
    assert!(s.happened.contains("demagnetized") && s.parts[i].faded == 1.0);
    assert!(hot == 0.0 && cool < 0.0 && s.poles().is_empty() && body(&s, j).user_force() == Vec3::ZERO);
    let mut bin = store::Bin::writer();
    store::world(&mut bin, &mut s, true);
    let mut loaded = Sim::vacant(s.pg.clone(), "");
    let mut read = store::Bin::reader(bin.finish());
    store::world(&mut read, &mut loaded, true);
    assert!(!read.bad);
    loaded.arrive(AT);
    loaded.step();
    let find = |name: &str| loaded.parts.iter().position(|p| p.alive && p.mat == loaded.lib().find(name).unwrap()).unwrap();
    let lost = loaded.parts[find("ferrite")].faded;
    let now = body(&loaded, find("iron")).user_force().length();
    eprintln!("铁烧红 {hot:.4} N，冷却 {cool:.4} N，磁铁烧过后读档 faded={lost}，吸力 {now:.4} N");
    assert!(lost == 1.0 && loaded.poles().is_empty() && now == 0.0);
}
#[test]
fn one_body_and_a_short_heat_pulse() {
    let mut s = world();
    s.spawn_asset("joined", AT, 0.0).unwrap();
    s.step();
    assert_eq!(s.parts[0].body, s.parts[1].body);
    let b = body(&s, 0);
    assert_eq!((b.user_force(), b.user_torque()), (Vec3::ZERO, Vec3::ZERO));
    let q = s.parts[0].mass * s.lib().get(s.parts[0].mat).cp * 350.0;
    assert_eq!(s.poles().len(), 2);
    s.heat_part(0, q);
    let hot = s.parts[0].t;
    s.heat_part(0, -q);
    eprintln!("同一刚体内力为零，一步内升到 {hot:.1} 度再降到 {:.1} 度，剩 {} 个极", s.parts[0].t, s.poles().len());
    assert!(hot > 310.0 && s.parts[0].t < 310.0 && s.poles().is_empty() && s.parts[0].faded == 1.0);
}

/// 搭在电池两边的铜板上，绕组伸出石座，轴向右
fn circuit() -> (Sim, usize, usize) {
    let mut s = world();
    let battery = s.spawn_asset("battery_box", AT, 0.0).unwrap();
    let i = s.parts.iter().position(|p| p.ent == battery && p.battery).unwrap();
    fix(&mut s, i);
    s.spawn_asset("winding", AT + vec3(0.0, 0.12, 0.36), 0.0).unwrap();
    let j = s.parts.iter().position(|p| p.turns == 50.0).unwrap();
    for _ in 0..16 {
        s.step();
    }
    assert_eq!(s.poles().len(), 2);
    (s, i, j)
}
#[test]
fn winding_and_core() {
    let (mut s, battery, coil) = circuit();
    let at = s.pos(coil) + Vec3::X * 0.42;
    let tesla = |s: &Sim| s.poles()[0].1.abs() * MU / 0.09f32.powi(2);
    let bare = tesla(&s);
    let i = put(&mut s, "iron", at + Vec3::X * 0.04, vec3(0.04, 0.03, 0.03));
    s.step();
    let core = tesla(&s);
    eprintln!("线圈空心 {bare:.4} T，插芯 {core:.4} T，吸力 {:.2} N", -body(&s, i).user_force().x);
    let resistance = 0.017e-6 * 50.0 * 0.36 / (0.09 * 0.09 / 50.0);
    let expected = MU * 50.0 * 24.0 / (resistance + 0.00102) / 0.84;
    assert!((bare / expected - 1.0).abs() < 0.05 && (core - (bare * 20.0).min(1.6)).abs() < 0.01);
    assert!(body(&s, i).user_force().x < -20.0);
    s.phys.gravity = Vec3::X * 9.81;
    s.run(3.0);
    assert!(s.pos(i).distance(at) < 0.06 && body(&s, i).is_sleeping());
    s.phys.bodies[s.parts[battery].body].set_translation(AT - Vec3::Y, true);
    let mut off = 0;
    for k in 1..=30 {
        s.step();
        if off == 0 && s.poles().is_empty() {
            off = k;
        }
    }
    eprintln!("断开第 {off} 步磁力消失，半秒后掉落 {:.3} 米", s.pos(i).x - at.x);
    assert!((1..=16).contains(&off) && s.poles().is_empty() && s.pos(i).x - at.x > 0.2);
}
#[test]
fn reversing_the_battery() {
    let (mut s, battery, coil) = circuit();
    let at = s.pos(coil) + Vec3::X * 0.65;
    let i = put(&mut s, "lodestone", at, BAR);
    let h = s.parts[i].body;
    s.phys.bodies[h].set_rotation(Quat::from_xyzw(0.0, 1.0, 0.0, 0.0), true);
    let before = s.poles()[0].1;
    s.step();
    let pull = body(&s, i).user_force().x;
    s.phys.bodies[s.parts[battery].body].set_rotation(Quat::from_xyzw(0.0, 1.0, 0.0, 0.0), true);
    for _ in 0..16 {
        s.step();
    }
    let (after, push) = (s.poles()[0].1, body(&s, i).user_force().x);
    eprintln!("电池反接，极强 {before:.1} → {after:.1}，受力 {pull:.4} → {push:.4} N");
    assert!(before < 0.0 && after > 0.0 && pull < 0.0 && push > 0.0);
}
#[test]
fn a_core_on_the_axis_and_no_battery_left() {
    let (mut s, _, coil) = circuit();
    let at = s.pos(coil);
    let j = put(&mut s, "iron", at - Vec3::X * 0.54, BAR);
    s.step();
    let bare = body(&s, j).user_force().x;
    let i = put(&mut s, "iron", at, vec3(0.3, 0.02, 0.02));
    fix(&mut s, i);
    s.step();
    let core = body(&s, j).user_force().x;
    assert!(core > bare * 2.0 && bare > 0.0);
    for p in &mut s.parts {
        p.battery = false;
    }
    s.run(0.4);
    eprintln!("另插铁芯，另一端吸力 {bare:.3} → {core:.3} N，撤掉全部电源后剩 {} 个极", s.poles().len());
    assert!(s.poles().is_empty() && body(&s, j).user_force() == Vec3::ZERO);
}
/// 长条、扁片，面对面贴住、隔一点：同极总是推、异极总是拉，贴住时和 B²A/2μ₀ 差不多，越远越小
#[test]
fn close_faces_push_and_pull() {
    for (name, h) in [("neo", BAR), ("ferrite", BAR), ("neo", vec3(0.06, 0.025, 0.06)), ("ferrite", vec3(0.05, 0.05, 0.05))] {
        let k = if h.y < h.z * 0.5 { 1 } else { 0 };
        let axis = Vec3::AXES[k];
        let force = |flip: bool, gap: f32| {
            let mut s = world();
            let i = put(&mut s, name, AT, h);
            let j = put(&mut s, name, AT + axis * (2.0 * h[k] + gap), h);
            if flip {
                let turn = if k == 0 { Quat::from_rotation_y(PI) } else { Quat::from_rotation_x(PI) };
                s.phys.bodies[s.parts[j].body].set_rotation(turn, true);
            }
            // 一个钉住，另一个很沉，量的就是这一刻的力
            fix(&mut s, i);
            let b = &mut s.phys.bodies[s.parts[j].body];
            b.set_additional_mass(1e6, true);
            b.recompute_mass_properties_from_colliders(&s.phys.colliders);
            s.step();
            body(&s, j).user_force().dot(axis)
        };
        let mut s = world();
        let i = put(&mut s, name, AT, h);
        let area = 4.0 * h.element_product() / h[k];
        let ideal = field(&s, i).powi(2) * area / (2.0 * MU);
        // 扁片背面的极离得近，抵掉一部分：两片圆盘隔 d 时剩 1 − d/√(d² + R²)
        let left = |d: f32| 1.0 - d / (d * d + area / PI).sqrt();
        let ideal = ideal * (1.0 - 2.0 * left(2.0 * h[k]) + left(4.0 * h[k]));
        let gaps = [0.001, 0.01, 0.03, 0.08, 0.2];
        let (push, pull) = (gaps.map(|g| force(true, g)), gaps.map(|g| force(false, g)));
        eprintln!("{name} {h:.3?}：同极 {push:.1?}，异极 {pull:.1?}，理论贴住 {ideal:.0} N");
        assert!(push.iter().all(|f| *f > 0.0) && pull.iter().all(|f| *f < 0.0));
        assert!(push.windows(2).all(|w| w[1] < w[0]) && pull.windows(2).all(|w| w[1] > w[0]));
        assert!((0.5..1.1).contains(&(push[0] / ideal)));
    }
}
/// 磁铁太多时先算玩家身边的，后放下的也照样吸
#[test]
fn the_nearest_magnets_count() {
    let mut s = world();
    for k in 0..40 {
        put(&mut s, "ferrite", vec3(20.0 + k as f32 * 0.5, 3.0, 0.0), BAR);
    }
    s.focus = AT;
    let i = put(&mut s, "neo", AT, BAR);
    let j = put(&mut s, "iron", AT + Vec3::X * 0.14, BAR);
    s.run(0.2);
    let v = body(&s, j).linvel().x;
    eprintln!("四十块磁铁在远处，脚边第四十一块吸着铁，铁的速度 {v:.4}，间距 {:.4}", s.pos(j).x - s.pos(i).x);
    assert!(s.poles().len() == 64 && s.pos(j).x - s.pos(i).x < 0.139);
}
#[test]
fn a_pile_settles() {
    let mut s = world();
    s.phys.gravity = -9.81 * Vec3::Y;
    let y = s.ground(0.0, 0.0);
    for k in 0..100 {
        let at = vec3((k % 5) as f32 * 0.11, y + 0.09 + (k / 25) as f32 * 0.07, (k / 5 % 5) as f32 * 0.055);
        put(&mut s, if k % 5 < 2 { "ferrite" } else { "iron" }, at, BAR);
    }
    let mut times = vec![];
    let mut peak = 0.0f32;
    for k in 0..600 {
        let start = std::time::Instant::now();
        s.step();
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        if k >= 540 {
            for j in 0..100 {
                let b = body(&s, j);
                peak = peak.max(b.linvel().length() + b.angvel().length() * 0.05);
            }
        }
    }
    times.sort_by(f32::total_cmp);
    let p99 = times[times.len() * 99 / 100 - 1];
    let sleeping = (0..100).filter(|j| body(&s, *j).is_sleeping()).count();
    eprintln!("40 块磁铁、60 块铁，P99 {p99:.3} 毫秒，睡着 {sleeping}，末秒最大速度 {peak:.4} 米/秒");
    assert_eq!(s.poles().len(), 64);
    assert!(p99 <= 6.0 && peak < 0.1 && sleeping == 100);
}
