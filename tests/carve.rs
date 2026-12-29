//! 挖洞：什么形状上都能挖什么形状。看的、碰的、称的、碎的都得是同一个洞。
use engine::base::math::*;
use engine::content::geom::{Hull, Shape};
use engine::content::lang::{Built, PartSpec, Program};
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::f32::consts::PI;
use std::sync::Arc;

fn program(src: &str) -> Program {
    let mut f = lulu::content::builtin();
    f.push(("zz.lulu".into(), src.into()));
    lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]))
}
fn built(body: &str) -> Built {
    program(&format!("asset zz_t \"试\" () {{ {body} }}")).build("zz_t", 1).unwrap_or_else(|e| panic!("{e}"))
}
fn hull(p: &PartSpec) -> &Hull {
    &p.cut.as_ref().expect("没挖").hull
}
/// 只有这一件东西的空场地
fn lab(body: &str) -> (Sim, Vec<usize>) {
    let pg = program(&format!("asset zz_t \"试\" () {{ {body} }}"));
    let mut s = Sim::empty(Arc::new(pg));
    s.sky.hold = true;
    let g = s.ground(0.0, 0.0);
    let e = s.spawn_asset("zz_t", vec3(0.0, g, 0.0), 0.0).unwrap();
    let ids = (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect();
    (s, ids)
}
#[test]
fn sizes_match_the_formulas() {
    let (r, a) = (0.5f32, 0.2f32);
    let bead = 4.0 / 3.0 * PI * (r * r - a * a).powf(1.5);
    let ball = 4.0 / 3.0 * PI * 0.3f32.powi(3);
    let all = [
        ("管子", "difference() { wood() cylinder(h = 1, r = 0.5); translate([0, 0, -1]) wood() cylinder(h = 3, r = 0.4); }", PI * (0.25 - 0.16)),
        ("碗，口齐平", "difference() { wood() cylinder(h = 0.5, r = 0.5); translate([0, 0, 0.1]) wood() cylinder(h = 0.4, r = 0.4); }", PI * (0.25 * 0.5 - 0.16 * 0.4)),
        ("穿孔的珠子", "difference() { wood() sphere(r = 0.5); wood() cylinder(h = 3, r = 0.2, center = 1); }", bead),
        ("方块挖球", "difference() { wood() cube([1, 1, 1], center = 1); wood() sphere(r = 0.3); }", 1.0 - ball),
        ("方块挖方块", "difference() { wood() cube([1, 1, 1]); translate([0.25, 0.25, 0]) wood() cube([0.5, 0.5, 1]); }", 0.75),
        ("斜着挖", "difference() { wood() cube([1, 1, 1], center = 1); rotate([0, 0, 45]) wood() cube([0.5, 0.5, 2], center = 1); }", 0.75),
        ("挖一个中间带柱的环槽", "difference() { wood() cube([1, 1, 0.2]); translate([0.5, 0.5, 0.1]) difference() { wood() cylinder(h = 1, r = 0.4); wood() cylinder(h = 3, r = 0.2, center = 1); } }", 0.2 - PI * (0.16 - 0.04) * 0.1),
    ];
    for (name, src, want) in all {
        let b = built(src);
        assert_eq!(b.parts.len(), 1, "{name}");
        let c = b.parts[0].cut.as_ref().unwrap();
        let rough: f32 = c.hull.cells.iter().map(|c| c.measure().0).sum();
        println!("{name}：该 {want:.4}，算出 {:.4}，碰撞用的 {} 块共 {rough:.4}，表面 {} 个三角", c.vol, c.hull.cells.len(), c.hull.faces.len());
        assert!((c.vol / want - 1.0).abs() < 0.01, "{name} {} 该是 {want}", c.vol);
        assert!((rough / want - 1.0).abs() < 0.06, "{name} 碰撞的体积 {rough} 该是 {want}");
        // 朝向：法线和面同侧
        let h = &c.hull;
        let odd = h.faces.iter().filter(|f| h.normal(f).normalize_or_zero().dot(h.smooth[f[0] as usize]) < 0.5 && h.normal(f).length() > 1e-6).count();
        assert_eq!(odd, 0, "{name} 有面的法线反了");
    }
}
#[test]
fn a_ball_goes_through_only_if_it_fits() {
    let ring = "anchor() translate([0, 0, 1]) difference() { stone() cylinder(h = 0.2, r = 0.5); translate([0, 0, -1]) stone() cylinder(h = 3, r = 0.2); }";
    for (r, falls) in [(0.19, true), (0.21, false)] {
        let (mut s, ids) = lab(ring);
        let g = s.ground(0.0, 0.0);
        let iron = s.lib().find("iron").unwrap();
        let b = s.spawn_piece(iron, Shape::Sph, Vec3::splat(r), Pose::from_translation(vec3(0.0, g + 1.6, 0.0)), 5.0, Vec3::ZERO, 18.0);
        s.run(2.0);
        let y = s.pos(b).y - g;
        assert_eq!(y < 0.5, falls, "半径 {r} 的球停在 {y}");
        assert!(s.parts[ids[0]].alive);
    }
}
#[test]
fn cut_in_two_is_two() {
    let b = built("difference() { wood() cylinder(h = 1, r = 0.3); translate([-1, -1, 0.4]) wood() cube([2, 2, 0.2]); }");
    assert_eq!(b.parts.len(), 2);
    let mut v: Vec<(f32, f32)> = b.parts.iter().map(|p| (p.pos.y, p.cut.as_ref().unwrap().vol)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    for ((y, vol), want) in v.iter().zip([0.2, 0.8]) {
        assert!((y - want).abs() < 1e-3 && (vol - PI * 0.09 * 0.4).abs() < 0.002, "{y} {vol}");
    }
    // 空心的壳子有里外两层表面，还是一块
    assert_eq!(built("difference() { wood() sphere(r = 0.5); wood() sphere(r = 0.4); }").parts.len(), 1);
}
#[test]
fn misses_and_leftovers() {
    // 没碰着：还是原来那个圆柱；换了次序写也一样
    let b = built("difference() { wood() cylinder(h = 1, r = 0.3); translate([2, 0, 0]) wood() sphere(r = 0.5); }");
    assert!(b.parts.len() == 1 && b.parts[0].cut.is_none());
    // 只是贴着也不算
    let b = built("difference() { wood() cube([1, 1, 1]); translate([1, 0, 0]) wood() cube([1, 1, 1]); }");
    assert!(b.parts.len() == 1 && b.parts[0].cut.is_none());
    let b = built("wood() translate([3, 0, 0]) cube([1, 1, 1]); difference() { wood() sphere(r = 0.3); wood() cube([2, 2, 2], center = 1); }");
    assert!(b.parts.len() == 1 && b.warnings.iter().any(|w| w.contains("挖没了")), "{:?}", b.warnings);
}
/// 随便什么摆法都挖得动；两种算法得出的体积对得上，同样的写法结果一样
#[test]
fn anything_from_anything() {
    let mut r = Rng::new(5);
    let one = |r: &mut Rng, big: f32| {
        let mut g = |a: f32, b: f32| (r.r(a, b) * 20.0).round() / 20.0;
        let at = if big > 0.0 { [0.0; 3] } else { [g(-0.5, 0.5), g(-0.5, 0.5), g(-0.5, 0.5)] };
        let (a, b, c, t) = (g(0.1, 0.5) + big, g(0.1, 0.5) + big, g(0.1, 0.5) + big, g(0.0, 9.0) * 10.0);
        let s = match (g(0.0, 2.9) * 1.0) as usize {
            0 => format!("cube([{a}, {b}, {c}], center = 1)"),
            1 => format!("cylinder(h = {}, r1 = {a}, r2 = {b}, center = 1)", 2.0 * c),
            _ => format!("scale([1, 1, {}]) sphere(r = {b})", a / b),
        };
        let turn = if t > 45.0 { format!("rotate([{t}, 0, {t}])") } else { String::new() };
        format!("translate([{}, {}, {}]) {turn} wood() {s};", at[0], at[1], at[2])
    };
    let (mut src, n) = (String::new(), 150);
    for k in 0..n {
        let tools: String = (0..1 + k % 3).map(|_| one(&mut r, 0.0)).collect();
        src += &format!("asset zz_{k} () {{ difference() {{ {} {tools} }} }}\n", one(&mut r, 0.2));
    }
    let pg = program(&src);
    let t = std::time::Instant::now();
    let all: Vec<Built> = (0..n).map(|k| pg.build(&format!("zz_{k}"), 1).unwrap_or_else(|e| panic!("{k} {e}"))).collect();
    let took = t.elapsed().as_secs_f32() * 1000.0;
    let (mut cut, mut most) = (0, 0);
    for (k, b) in all.iter().enumerate() {
        for p in b.parts.iter().filter(|p| p.cut.is_some()) {
            let h = hull(p);
            let (fine, rough) = (h.measure().0, h.cells.iter().map(|c| c.measure().0).sum::<f32>());
            (cut, most) = (cut + 1, most.max(h.cells.len()));
            assert!((fine - rough).abs() < 0.06 * fine + 4e-3, "第 {k} 个：表面算出 {fine}，凸块加起来 {rough}\n{}", src.lines().nth(k).unwrap());
            assert!(h.verts.iter().all(|v| v.is_finite()) && h.verts.len() == h.smooth.len());
        }
    }
    println!("{n} 组挖出 {cut} 块，最多 {most} 个凸块，一共 {took:.0} 毫秒");
    assert!(cut > 100);
}
#[test]
fn it_breaks_around_the_hole() {
    let (mut s, ids) = lab("difference() { stone() cylinder(h = 0.3, r = 0.5); translate([0, 0, -1]) stone() cylinder(h = 3, r = 0.35); }");
    s.run(0.5);
    let (i, m) = (ids[0], s.parts[ids[0]].mat);
    let want = PI * (0.25 - 0.35f32.powi(2)) * 0.3 * s.lib().get(m).density;
    assert!((s.parts[i].mass / want - 1.0).abs() < 0.01, "{} 该 {want}", s.parts[i].mass);
    let at = s.pos(i);
    let kg = s.parts[i].mass;
    s.damage(i, 1e5, at + vec3(0.42, 0.1, 0.0));
    s.rebuild();
    let bits: Vec<usize> = (0..s.parts.len()).filter(|j| s.parts[*j].alive && s.parts[*j].mat == m).collect();
    assert!(bits.len() > 2, "没碎");
    let sum: f32 = bits.iter().map(|j| s.parts[*j].mass).sum();
    assert!((sum / kg - 1.0).abs() < 0.03, "{kg} 碎成 {sum}");
    // 洞里不会冒出石头来
    for j in &bits {
        let Shape::Hull(h) = &s.parts[*j].geo else { panic!() };
        let cells = if h.cells.is_empty() { std::slice::from_ref(&**h) } else { &h.cells[..] };
        for c in cells {
            let q = s.pose(*j).transform_point(c.measure().1) - at;
            assert!(q.x.hypot(q.z) > 0.34, "碎块在洞里：{q}");
        }
    }
    s.run(1.0);
}
#[test]
fn ice_with_a_hole_melts() {
    let (mut s, ids) = lab("difference() { ice() cube([0.6, 0.6, 0.6]); translate([0.3, 0.3, -1]) ice() cylinder(h = 3, r = 0.2); }");
    s.run(0.3);
    let kg = s.parts[ids[0]].mass;
    let p = s.pos(ids[0]) + vec3(0.25, 0.0, 0.25);
    for _ in 0..12 {
        s.tool_fire(p, 0.1);
        s.run(1.0 / 60.0);
    }
    let left = s.parts[ids[0]].mass;
    println!("{kg} 化剩 {left}");
    assert!(left > kg * 0.3 && left < kg * 0.999 && s.parts[ids[0]].lump.as_ref().is_some_and(|l| !l.holds(Vec3::ZERO)), "洞被填上了");
}
#[test]
fn saved_and_loaded_the_same() {
    let mut g = lulu::game::Game::lab(false);
    let pg = program("asset zz_t \"试\" () { difference() { iron() cylinder(h = 0.3, r = 0.3); translate([0, 0, 0.1]) iron() sphere(r = 0.25); } }");
    let b = pg.build("zz_t", 1).unwrap();
    let at = vec3(3.0, g.sim.ground(3.0, 3.0), 3.0);
    let mut put = |k: f32| {
        let e = g.sim.spawn("zz_t", &b, at + Vec3::X * k, 0.0);
        g.sim.parts.iter().position(|p| p.ent == e).unwrap()
    };
    let ids = [put(0.0), put(1.0)];
    g.sim.run(0.5);
    let (was, kg) = (g.sim.parts[ids[0]].geo.clone(), g.sim.parts[ids[0]].mass);
    let d = g.freeze().unwrap();
    g.thaw(&d).unwrap();
    let same: Vec<_> = g.sim.parts.iter().filter(|p| p.alive).filter_map(|p| match (&p.geo, &was) {
        (Shape::Hull(a), Shape::Hull(b)) if a == b && (p.mass - kg).abs() < 1e-4 => Some(a.clone()),
        _ => None,
    }).collect();
    assert!(same.len() == 2 && Arc::ptr_eq(&same[0], &same[1]), "读回来 {} 个", same.len());
}
/// 一堆碗滚在一起，每一步算得过来
#[test]
fn a_heap_of_bowls_is_cheap() {
    let (mut s, _) = lab("wood() difference() { sphere(r = 0.3); sphere(r = 0.25); translate([-1, -1, 0.05]) cube([2, 2, 2]); }");
    let g = s.ground(0.0, 0.0);
    for k in 0..24 {
        s.spawn_asset("zz_t", vec3((k % 3) as f32 * 0.4 - 0.4, g + 0.3 + k as f32 * 0.25, (k % 2) as f32 * 0.4), k as f32).unwrap();
    }
    let mut v: Vec<f32> = (0..240).map(|_| {
        let t = std::time::Instant::now();
        s.run(1.0 / 60.0);
        t.elapsed().as_secs_f32() * 1000.0
    }).collect();
    v.sort_by(f32::total_cmp);
    println!("25 只碗，一步中位 {:.2} 毫秒，最长 {:.2}", v[120], v[239]);
    assert!(v[120] < 6.0, "{}", v[120]);
}
/// 炸药在旁边炸，挖过的和没挖过的一样挨炸
#[test]
fn a_blast_moves_it_too() {
    let go = |body: &str, e: f32| {
        let (mut s, ids) = lab(body);
        s.run(0.5);
        let at = s.pos(ids[0]);
        s.explode(at + vec3(0.9, -0.1, 0.0), e);
        let hurt = (s.parts.iter().filter(|p| p.alive && p.level > 0).count(), s.parts[ids[0]].hp / s.parts[ids[0]].hp0);
        s.run(1.0);
        (hurt, if s.parts[ids[0]].alive { s.pos(ids[0]).distance(at) } else { 9.0 })
    };
    let whole = go("wood() cylinder(h = 0.4, r = 0.4);", 4000.0);
    let ring = go("wood() difference() { cylinder(h = 0.4, r = 0.4); cylinder(h = 3, r = 0.2, center = 1); }", 4000.0);
    println!("实心 {whole:?}，挖过 {ring:?}");
    assert!(ring.1 > whole.1 * 0.7 && ring.0 .1 < 0.9);
}
