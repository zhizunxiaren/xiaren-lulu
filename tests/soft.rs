//! 绳子和布：吊得住、拖得动、烧得断、淋得湿、撕得开，收起来再放出来还是原样。
use engine::{base::math::*, world::sim::*, world::soft::Knot};
use std::sync::Arc;

const KIT: &str = r#"
asset t_gallows "架子" () {
  wood() anchor() for (x = [-1.5, 1.5]) translate([x - 0.08, -0.08, 0]) cube([0.16, 0.16, 3]);
  wood() translate([-1.7, -0.08, 3]) cube([3.4, 0.16, 0.16]);
}
asset t_frame "空架" (h = 1.6) {
  wood() anchor() for (x = [-1, 1]) for (y = [-1, 1]) translate([x - 0.05, y - 0.05, 0]) cube([0.1, 0.1, h]);
  wood() for (x = [-1, 1]) translate([x - 0.05, -0.95, h - 0.1]) cube([0.1, 1.9, 0.1]);
  wood() for (y = [-1, 1]) translate([-0.95, y - 0.05, h - 0.1]) cube([1.9, 0.1, 0.1]);
  cloth() translate([-1, -1, h]) drape(u = [2, 0, 0], v = [0, 2, 0], step = 0.2);
}
asset t_swing_bridge "吊桥" () {
  wood() anchor() for (x = [-4, 4]) for (y = [-0.6, 0.6]) translate([x - 0.1, y - 0.1, 0]) cube([0.2, 0.2, 2.4]);
  rope() for (y = [-0.6, 0.6]) cord(from = [-4, y, 2.3], to = [4, y, 2.3], r = 0.02, len = 8.15, hold = 1);
  wood() for (i = [0:14]) translate([-3.6 + i * 0.5, -0.65, 2.0]) cube([0.4, 1.3, 0.06]);
}
asset t_lantern "吊灯" () {
  wood() anchor() translate([-0.08, -0.08, 0]) cube([0.16, 0.16, 2.6]);
  wood() translate([0, -0.05, 2.5]) cube([0.9, 0.1, 0.1]);
  rope() cord(from = [0.8, 0, 2.5], to = [0.8, 0, 1.8]);
  iron() translate([0.65, -0.15, 1.5]) cube([0.3, 0.3, 0.3]);
}
asset t_flag "旗" () {
  wood() anchor() translate([-0.05, -0.05, 0]) cube([0.1, 0.1, 3]);
  cloth() translate([0, 0, 2]) drape(u = [0, 0, 0.9], v = [1.4, 0, 0], r = 0.001);
}
asset t_tent "帐篷" () {
  wood() anchor() for (y = [-1, 1]) translate([-0.05, y - 0.05, 0]) cube([0.1, 0.1, 1.6]);
  wood() translate([-0.05, -0.95, 1.5]) cube([0.1, 1.9, 0.1]);
  for (x = [-1.2, 1.2]) cloth() translate([0, -1, 1.6]) drape(u = [0, 2, 0], v = [x, 0, -1.55], peg = 1);
  rope() cord(from = [0, 1, 1.5], to = [0, 2.5, 0.02]);
}
asset t_chain "铁链" () {
  wood() anchor() translate([-0.08, -0.08, 0]) cube([0.16, 0.16, 2.6]);
  wood() anchor() translate([0, -0.05, 2.5]) cube([0.9, 0.1, 0.1]);
  iron() cord(from = [0.8, 0, 2.5], to = [0.8, 0, 1.8]);
  iron() translate([0.65, -0.15, 1.5]) cube([0.3, 0.3, 0.3]);
}
"#;
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
    s.field.grass.fill(0.0);
    s.focus = vec3(6.0, 1.0, 6.0);
    s
}
fn put(s: &mut Sim, n: &str, x: f32, y: f32, z: f32) -> Vec<usize> {
    let g = s.ground(x, z);
    let e = s.spawn_asset(n, vec3(x, g + y, z), 0.0).unwrap();
    (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect()
}
fn top(s: &Sim, i: usize) -> Vec3 {
    let (lo, hi) = s.part_aabb(i);
    vec3((lo.x + hi.x) / 2.0, hi.y, (lo.z + hi.z) / 2.0)
}
/// 用绳子把一件东西吊在架子上
fn hung(s: &mut Sim, what: &str) -> (usize, usize) {
    let beam = *put(s, "t_gallows", 0.0, 0.0, 0.0).last().unwrap();
    let i = put(s, what, 0.0, 1.2, 0.0)[0];
    s.step();
    let (a, b) = (s.pos(beam) - Vec3::Y * 0.08, top(s, i));
    let id = s.tie(Knot { part: Some(beam), at: a }, Knot { part: Some(i), at: b }, a.distance(b) + 0.1).expect("系不上");
    (id, i)
}
#[test]
fn rope_holds_then_burns_through() {
    let mut s = world();
    let (id, i) = hung(&mut s, "crate");
    s.run(6.0);
    let y = s.pos(i).y - s.ground(0.0, 0.0);
    let v = s.phys.bodies[s.parts[i].body].linvel().length();
    eprintln!("吊着：离地 {y:.2} 米，还在晃 {v:.3} 米/秒，绷紧 {:.3}", s.taut(id));
    assert!(y > 1.0 && v < 0.3 && (0.97..1.03).contains(&s.taut(id)));
    let mid = s.strands()[0].pts[6];
    let mut t = 0.0;
    while s.strands().len() == 1 && t < 12.0 {
        s.tool_fire(mid, DT);
        s.step();
        t += DT;
    }
    s.run(2.0);
    eprintln!("烧了 {t:.1} 秒断开，木箱离地 {:.2}", s.pos(i).y - s.ground(0.0, 0.0));
    assert!((0.3..12.0).contains(&t));
    assert!(s.pos(i).y - s.ground(0.0, 0.0) < 0.8);
}
#[test]
fn wet_rope_does_not_burn() {
    let mut s = world();
    let (id, _) = hung(&mut s, "crate");
    s.run(0.5);
    let mid = s.strands()[0].pts[6];
    for _ in 0..60 {
        s.tool_water(mid, Vec3::ZERO, DT);
        s.step();
    }
    assert!(s.strands()[0].wet[6] > 0.8);
    for _ in 0..60 {
        s.tool_fire(mid, DT);
        s.step();
    }
    s.run(3.0);
    assert!(s.strands().len() == 1 && s.taut(id) > 0.9);
}
#[test]
fn cut_untie_and_overload() {
    let mut s = world();
    let (id, i) = hung(&mut s, "crate");
    s.run(1.0);
    let r = s.strands()[0].clone();
    let eye = r.pts[4] + vec3(3.0, 0.1, 0.4);
    let (hit, at) = s.strand_at(eye, (r.pts[4] - eye).normalize(), 6.0).expect("瞄不到绳子");
    assert_eq!(hit, id);
    assert!(at.distance(r.pts[4]) < 0.1);
    assert!(s.cut(id, at));
    s.run(1.5);
    assert_eq!(s.strands().len(), 2, "砍断以后两截都还在");
    assert!(s.pos(i).y - s.ground(0.0, 0.0) < 0.8);
    assert!(s.untie(id) && !s.untie(id));
    // 太远系不上
    assert!(s.tie(Knot { part: None, at: s.pos(i) + Vec3::X * 2.0 }, Knot { part: Some(i), at: s.pos(i) }, 1.0).is_none());
    // 重得离谱的东西把绳子拉断
    let mut s = world();
    let (_, i) = hung(&mut s, "iron_ball");
    let m = s.body_mass(i);
    s.run(3.0);
    eprintln!("铁球 {m:.0} 公斤，绳子 {} 截", s.strands().len());
    s.phys.bodies[s.parts[i].body].set_additional_mass(4000.0, true);
    s.run(1.0);
    assert!(s.strands().len() == 2);
}
/// 拽着绳头走，木箱跟着来；太重的拽不动
#[test]
fn haul_drags_a_crate() {
    for (what, moves) in [("crate", true), ("iron_ball", true), ("boulder", false)] {
        let mut s = world();
        let i = put(&mut s, what, 0.0, 0.0, 0.0)[0];
        s.run(1.0);
        let at = s.part_aabb(i).1 * vec3(1.0, 0.5, 0.0) + s.part_aabb(i).0 * vec3(0.0, 0.5, 0.5) + vec3(0.0, 0.0, s.part_aabb(i).1.z * 0.5);
        let mut hand = at + vec3(1.0, 0.5, 0.0);
        let id = s.tie(Knot { part: Some(i), at }, Knot { part: None, at: hand }, 1.2).unwrap();
        let from = s.pos(i);
        let m = s.body_mass(i);
        for _ in 0..300 {
            hand.x += 1.2 * DT;
            assert!(s.haul(id, 1, hand));
            s.step();
        }
        let d = s.pos(i).x - from.x;
        eprintln!("{what} {m:.0} 公斤（后来 {:.0}），手走了 6 米，它走了 {d:.2} 米", s.body_mass(i));
        assert_eq!(d > 3.0, moves);
    }
}
#[test]
fn sheet_catches_light_and_tears_under_heavy() {
    let mut s = world();
    let v = put(&mut s, "t_frame", 0.0, 0.0, 0.0);
    s.run(3.0);
    let y0 = s.ground(0.0, 0.0);
    let low = s.sheets()[0].pts.iter().map(|p| p.y - y0).fold(9.0, f32::min);
    eprintln!("空着最低 {low:.2} 米");
    assert!(low > 1.2 && !s.open_sky(vec3(0.0, y0 + 0.5, 0.0)));
    let i = put(&mut s, "crate", 0.0, 2.2, 0.0)[0];
    s.run(6.0);
    let y = s.pos(i).y - y0;
    eprintln!("兜着 {:.0} 公斤的木箱，离地 {y:.2} 米，破了 {} 格", s.body_mass(i), s.sheets()[0].gone.iter().filter(|g| **g).count());
    assert!(y > 1.0 && s.phys.bodies[s.parts[i].body].linvel().length() < 0.3);
    s.remove(i);
    let i = put(&mut s, "iron_ball", 0.0, 4.0, 0.0)[0];
    s.run(4.0);
    eprintln!("铁球 {:.0} 公斤落到离地 {:.2} 米", s.body_mass(i), s.pos(i).y - y0);
    assert!(s.pos(i).y - y0 < 1.0 && s.sheets()[0].gone.iter().any(|g| *g));
    let _ = v;
}
#[test]
fn cloth_burns_off_its_frame() {
    let mut s = world();
    let v = put(&mut s, "t_frame", 0.0, 0.0, 0.0);
    s.run(1.0);
    let p = s.sheets()[0].pts[60];
    for _ in 0..90 {
        s.tool_fire(p, DT);
        s.step();
    }
    let mut t = 1.5;
    let mut most = 0;
    while !s.sheets().is_empty() && t < 90.0 {
        s.step();
        t += DT;
        most = most.max(s.sheets().first().map_or(0, |x| x.t.iter().filter(|t| **t > 400.0).count()));
    }
    let hot = v.iter().map(|i| s.parts[*i].t).fold(0.0, f32::max);
    eprintln!("{t:.0} 秒烧光，最多 {most} 点同时在烧；架子最烫 {hot:.0} ℃");
    assert!((4.0..60.0).contains(&t));
    assert!(hot > 60.0, "布在架子上烧光了，架子却没热");
}
#[test]
fn bridge_carries_until_a_rope_burns() {
    let mut s = world();
    let v = put(&mut s, "t_swing_bridge", 0.0, 0.0, 0.0);
    s.run(4.0);
    let y0 = s.ground(0.0, 0.0);
    let plank = |s: &Sim, n: usize| s.pos(v[4 + n]).y - y0;
    let a = plank(&s, 7);
    let c: Vec<usize> = (0..3).map(|k| put(&mut s, "crate", k as f32 - 1.0, 3.2, 0.0)[0]).collect();
    s.run(5.0);
    let b = plank(&s, 7);
    eprintln!("中间的桥板 {a:.2} -> {b:.2} 米，箱子 {:?}", c.iter().map(|i| s.pos(*i).y - y0).collect::<Vec<_>>());
    assert!(a > 1.4 && b > 1.0 && c.iter().all(|i| s.pos(*i).y - y0 > 1.0));
    for id in s.strands().iter().map(|r| (r.id, r.pts[3])).collect::<Vec<_>>() {
        s.cut(id.0, id.1);
    }
    s.run(3.0);
    eprintln!("一头砍断后 {:.2}", plank(&s, 7));
    assert!(plank(&s, 7) < 1.0);
}
#[test]
fn flag_flies_downwind_and_lantern_swings() {
    let mut s = world();
    put(&mut s, "t_flag", 0.0, 0.0, 0.0);
    let l = *put(&mut s, "t_lantern", 4.0, 0.0, 0.0).last().unwrap();
    s.sky.hold = true;
    s.field.wind = vec2(5.0, 0.0);
    for _ in 0..240 {
        s.field.wind = vec2(5.0, 0.0);
        s.step();
    }
    let tip = |s: &Sim| s.sheets()[0].pts.last().unwrap().y - s.ground(0.0, 0.0);
    let windy = tip(&s);
    for _ in 0..240 {
        s.field.wind = Vec2::ZERO;
        s.step();
    }
    eprintln!("旗角：有风 {windy:.2}，没风 {:.2}", tip(&s));
    assert!(windy > tip(&s) + 0.3);
    let y = s.pos(l).y - s.ground(4.0, 0.0);
    assert!((1.5..1.75).contains(&y), "吊灯离地 {y}");
    assert!(!s.is_fixed(l));
}
/// 走远再回来：吊着的还吊着，断的还断着，地上的断绳也在
#[test]
fn ropes_survive_going_away() {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let here = vec3(560.0, 0.0, -142.0);
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(here);
    let v = put(&mut s, "t_gallows", here.x, 0.0, here.z);
    let i = put(&mut s, "crate", here.x, 1.2, here.z)[0];
    s.step();
    let beam = *v.last().unwrap();
    let (a, b) = (s.pos(beam) - Vec3::Y * 0.08, top(&s, i));
    s.tie(Knot { part: Some(beam), at: a }, Knot { part: Some(i), at: b }, a.distance(b) + 0.1).unwrap();
    let g = |s: &Sim, x: f32, z: f32| Knot { part: None, at: vec3(x, s.ground(x, z) + 0.05, z) };
    let (p, q) = (g(&s, here.x + 3.0, here.z), g(&s, here.x + 5.0, here.z));
    s.tie(p, q, 2.5).unwrap();
    s.run(3.0);
    let high = |s: &Sim| s.parts.iter().enumerate().filter(|(i, p)| p.alive && s.ents[p.ent].name == "crate" && s.pos(*i).distance(vec3(here.x, s.pos(*i).y, here.z)) < 1.0).map(|(i, _)| s.pos(i).y - s.ground(here.x, here.z)).next();
    let y = high(&s).unwrap();
    let mine = |s: &Sim| s.strands().iter().filter(|r| r.pts[0].distance(vec3(here.x, r.pts[0].y, here.z)) < 9.0).count();
    assert_eq!(mine(&s), 2);
    s.arrive(vec3(-300.0, 0.0, -400.0));
    s.run(2.0);
    assert_eq!(mine(&s), 0);
    s.arrive(here);
    s.run(3.0);
    eprintln!("走之前离地 {y:.2}，回来 {:?}", high(&s));
    assert_eq!(mine(&s), 2);
    assert!((high(&s).unwrap() - y).abs() < 0.1);
}
#[test]
fn same_ropes_twice() {
    let go = || {
        let mut s = world();
        put(&mut s, "t_swing_bridge", 0.0, 0.0, 0.0);
        put(&mut s, "t_frame", 0.0, 0.0, 3.0);
        put(&mut s, "crate", 0.0, 3.0, 3.0);
        (0..30).for_each(|_| s.tool_fire(vec3(0.0, s.ground(0.0, 3.0) + 1.6, 3.2), 0.05));
        s.run(8.0);
        let a: Vec<Vec<Vec3>> = s.strands().into_iter().map(|r| r.pts).chain(s.sheets().into_iter().map(|r| r.pts)).collect();
        (a, s.parts.iter().map(|p| p.t).collect::<Vec<_>>())
    };
    assert!(go() == go());
}
/// 帐篷两边钉在地上，站得住；铁链烧不断
#[test]
fn tent_stands_and_chain_does_not_burn() {
    let mut s = world();
    put(&mut s, "t_tent", 0.0, 0.0, 0.0);
    let v = put(&mut s, "t_chain", 6.0, 0.0, 0.0);
    s.field.wind = vec2(6.0, 0.0);
    s.run(4.0);
    let g = s.ground(0.0, 0.0);
    for c in s.sheets() {
        assert!(!c.gone.iter().any(|g| *g));
        let (lo, hi) = c.pts.iter().fold((9.0f32, -9.0f32), |a, p| (a.0.min(p.y - g), a.1.max(p.y - g)));
        let wide = c.pts.iter().map(|p| p.x.abs()).fold(0.0, f32::max);
        eprintln!("帐篷布：最低 {lo:.2}，最高 {hi:.2}，伸出 {wide:.2} 米");
        assert!(lo > -0.05 && hi > 1.4 && (1.0..1.5).contains(&wide));
    }
    assert_eq!((s.sheets().len(), s.strands().len()), (2, 2));
    let ball = *v.last().unwrap();
    let y = s.pos(ball).y;
    for _ in 0..600 {
        s.tool_fire(vec3(6.8, s.ground(6.8, 0.0) + 2.1, 0.0), DT);
        s.step();
    }
    assert!((s.pos(ball).y - y).abs() < 0.1, "铁链断了");
}
/// 存下来再读进一个新世界，绳子和布还是那个样子，接着算也一样
#[test]
fn ropes_and_cloth_are_saved() {
    use engine::world::store::{world as store, Bin};
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let world = || Sim::vacant(pg.clone(), "");
    let mut s = world();
    s.arrive(Vec3::ZERO);
    hung(&mut s, "crate");
    put(&mut s, "t_frame", 5.0, 0.0, 0.0);
    let loose = s.sheets()[0].pts[60];
    s.run(2.0);
    let id = s.sheets()[0].id;
    assert!(s.cut(id, loose));
    s.run(1.0);
    let shape = |s: &Sim| {
        let v: Vec<Vec3> = s.strands().iter().flat_map(|r| r.pts.clone()).chain(s.sheets().iter().flat_map(|c| c.pts.clone())).collect();
        (v, s.sheets().iter().map(|c| c.gone.iter().filter(|g| **g).count()).sum::<usize>())
    };
    let was = shape(&s);
    let mut b = Bin::writer();
    store(&mut b, &mut s, true);
    let mut t = world();
    let mut b = Bin::reader(std::mem::take(&mut b.d));
    store(&mut b, &mut t, true);
    assert!(!b.bad && !b.more());
    t.arrive(Vec3::ZERO);
    t.run(1.0);
    let now = shape(&t);
    assert_eq!((was.0.len(), was.1), (now.0.len(), now.1));
    let far = was.0.iter().map(|a| now.0.iter().map(|b| a.distance(*b)).fold(9.0, f32::min)).fold(0.0, f32::max);
    eprintln!("{} 个点，破 {} 格，读回来最多差 {far:.3} 米", was.0.len(), was.1);
    assert!(was.1 > 0 && far < 0.15);
}
