//! 没混匀的混合物的花纹：化着、凝住、切开、再烤化，花纹都接得上；混匀了就没有；混不开的分层。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use engine::view::render::vein::{clear, swirl, Veins};

const STUFF: &str = r#"
material red_goo "红膏" { color = [0.8, 0.1, 0.1]; density = 1000; tough = 40; hard = 0.05; fat = 0.4; protein = 0.2; water = 0.4; soften = 35; melt = 50; }
material blue_goo "蓝膏" { color = [0.1, 0.2, 0.8]; density = 1100; tough = 40; hard = 0.05; fat = 0.4; protein = 0.2; water = 0.4; soften = 35; melt = 50; }
material lard "猪油" { color = [0.97, 0.96, 0.92]; density = 900; tough = 20; hard = 0.02; fat = 1; soften = 28; melt = 40; }
"#;
fn id(pg: &Arc<Program>, n: &str) -> MatId {
    pg.lib.find(n).unwrap_or_else(|| panic!("没有 {n}"))
}
/// 浅坑里倒上红的和蓝的
fn poured(pg: &Arc<Program>, t: f32) -> Sim {
    let mut s = world(pg);
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, g, 0.0), 1.2, -0.15);
    for (n, x) in [("red_goo~melt", -0.2), ("blue_goo~melt", 0.2)] {
        s.field.add_liquid(&pg.lib, vec3(x, g, 0.0), id(pg, n), 9.0, t);
    }
    s
}
fn veined(s: &Sim) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.lib().get(s.parts[*i].mat).veined).collect()
}
/// 走到凝出带花纹的一块；返回凝住前一刻各处的花纹坐标
fn set(s: &mut Sim, v: &mut Veins) -> (usize, Vec<(Vec2, Vec2)>) {
    let mut was = vec![];
    for _ in 0..6000 {
        let now: Vec<_> = s.field.around(Vec2::ZERO, 1.5).into_iter().filter_map(|i| Some((s.field.pos(i), v.at(s.field.pos(i))?.0))).collect();
        if let [i, ..] = veined(s)[..] {
            return (i, was);
        }
        was = now;
        s.step();
        v.watch(s);
    }
    panic!("一直没凝住");
}
/// 世界里这一点在第 i 块上的花纹坐标
fn on(s: &Sim, v: &mut Veins, i: usize, p: Vec3) -> Vec3 {
    s.pose(i).inverse().transform_point(p) + v.grain(s, i).0
}
fn flat(p: Vec3) -> Vec2 {
    vec2(p.x, p.z)
}
#[test]
fn colours_come_from_what_is_in_it() {
    let pg = compile(STUFF.into());
    let (red, blue, lard, sugar) = (id(&pg, "red_goo~melt"), id(&pg, "blue_goo~melt"), id(&pg, "lard~melt"), id(&pg, "sugar_lump~melt"));
    // 混得开的：越混越匀，花纹越淡，最后没有；几种颜色从原料来，谁多谁占得多
    let show = |even| swirl(&pg.lib, &[(red, 0.03), (blue, 0.01)], even).unwrap();
    let v: Vec<f32> = [0.0, 0.2, 0.4, 0.6, 1.0].map(|e| show(e).show).to_vec();
    assert!(v[0] == 1.0 && v.windows(2).all(|w| w[0] >= w[1]) && v[1] > 0.7 && v[4] == 0.0, "{v:?}");
    let w = show(0.0);
    let (r, b) = if w.one.x > w.two.x { ((w.one, 1.0 - w.k), (w.two, w.k)) } else { ((w.two, w.k), (w.one, 1.0 - w.k)) };
    assert!(!w.apart && r.0.x > 0.5 && b.0.z > 0.5 && (r.1 - 0.75).abs() < 0.01 && (b.1 - 0.25).abs() < 0.01, "{w:?}");
    // 混不开的：轻的浮在上面，多了就盖满，搅多久都还是分开的
    let top = |d| swirl(&pg.lib, &[(sugar, 0.03), (lard, d)], 1.0).unwrap();
    assert!(top(0.004).apart && top(0.004).show == 1.0 && top(0.004).k < top(0.010).k && top(0.03).k == 1.0);
    assert!((top(0.03).two - Vec3::from_array(pg.lib.get(lard).color).powf(1.9)).length() < 1e-3);
    // 只有一样，没有花纹
    assert!(swirl(&pg.lib, &[(red, 0.03)], 1.0).is_none());
}
#[test]
fn the_pattern_carries_over_when_it_sets() {
    let pg = compile(STUFF.into());
    let mut s = poured(&pg, 56.0);
    let mut v = Veins::default();
    let (i, was) = set(&mut s, &mut v);
    assert!(was.len() > 2);
    let c = s.pos(i);
    let (near, at) = *was.iter().min_by(|a, b| a.0.distance(flat(c)).total_cmp(&b.0.distance(flat(c)))).unwrap();
    let got = flat(on(&s, &mut v, i, vec3(near.x, c.y, near.y)));
    assert!(got.distance(at) < 0.02, "化着时 {at}，凝住后 {got}");
    // 搬走、转个身，花纹跟着块走
    let (mark, b) = (Vec3::new(0.05, 0.0, 0.03), s.parts[i].body);
    let old = on(&s, &mut v, i, s.pose(i).transform_point(mark));
    s.phys.bodies.get_mut(b).unwrap().set_position(Pose::from_parts(vec3(2.0, 2.0, 1.0), Quat::from_rotation_y(1.0)), true);
    let new = on(&s, &mut v, i, s.pose(i).transform_point(mark));
    assert!(old.distance(new) < 1e-3, "{old} {new}");
}
/// 当中匀了、边上没匀的一摊，凝住以后还是当中淡、边上清楚，不会倒着分开
#[test]
fn what_was_even_stays_even() {
    let pg = compile(STUFF.into());
    let mut s = poured(&pg, 56.0);
    let mut v = Veins::default();
    let (mut was, mut kept) = (vec![], 0);
    for _ in 0..6000 {
        let now: Vec<_> = s.field.around(Vec2::ZERO, 1.5).into_iter().filter_map(|i| Some((s.field.pos(i), v.at(s.field.pos(i))?.1.show))).collect();
        if let [i, ..] = veined(&s)[..] {
            let (c, (_, show)) = (flat(s.pos(i)), v.grain(&s, i));
            for (p, x) in was.iter().filter(|x: &&(Vec2, f32)| (x.0 - c).abs().max_element() < 0.5) {
                let got = clear(&show, *p - c);
                assert!((got - x).abs() < 0.3, "{p}：化着时 {x:.2}，凝住后 {got:.2}；{show:?} {was:?}");
                kept += 1;
            }
            assert!(kept > 0);
            return;
        }
        was = now;
        s.step();
        v.watch(&s);
    }
    panic!("一直没凝住");
}
#[test]
fn pieces_keep_the_pattern_of_the_whole() {
    let pg = compile(STUFF.into());
    let mut s = poured(&pg, 56.0);
    let mut v = Veins::default();
    let (i, _) = set(&mut s, &mut v);
    let c = s.pos(i);
    let want = on(&s, &mut v, i, c);
    s.fracture(i, c);
    let bits = veined(&s);
    assert!(bits.len() > 1, "没碎开");
    for k in bits {
        let got = on(&s, &mut v, k, c);
        assert!(got.distance(want) < 0.02, "第 {k} 块 {got}，原来 {want}");
    }
}
#[test]
fn melting_it_again_keeps_the_pattern() {
    let pg = compile(STUFF.into());
    let mut s = poured(&pg, 56.0);
    let mut v = Veins::default();
    let (i, _) = set(&mut s, &mut v);
    let show = v.grain(&s, i).1;
    // 花纹：这一点在块上的坐标，化开以后还差不多
    let c = s.pos(i);
    let want = flat(on(&s, &mut v, i, c)) - flat(c);
    let kind = s.lib().get(s.parts[i].mat).melts.unwrap();
    for _ in 0..1200 {
        for k in veined(&s) {
            s.parts[k].t = s.parts[k].t.max(90.0);
            v.grain(&s, k);
        }
        s.step();
        v.watch(&s);
        let cells: Vec<usize> = s.field.around(flat(c), 1.0).into_iter().filter(|k| s.field.main_liquid(*k) == Some(kind)).collect();
        if let [k, ..] = cells[..] {
            let p = s.field.pos(k);
            let (at, how) = v.at(p).expect("化开的那格没有花纹");
            assert!((at - p).distance(want) < 0.25, "{} {want}", at - p);
            let show = clear(&show, p - flat(c));
            assert!((how.show - show).abs() < 0.2 && how.k > 0.05 && how.k < 0.95, "{how:?} {show}");
            return;
        }
    }
    panic!("没化开");
}
/// 浆往下坡流：花纹跟着浆走，流得有快有慢就拉长，但不会越绞越细没个头
#[test]
fn flowing_drags_the_pattern_along() {
    let pg = compile(STUFF.into());
    let mut s = world(&pg);
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(1.5, g, 0.0), 2.0, -0.5);
    for (n, z) in [("red_goo~melt", -0.2), ("blue_goo~melt", 0.2)] {
        s.field.add_liquid(&pg.lib, vec3(0.3, g, z), id(&pg, n), 60.0, 95.0);
    }
    let mut v = Veins::default();
    let (mut most, mut pull) = (0.0f32, 0.0f32);
    for _ in 0..400 {
        s.step();
        v.watch(&s);
        let off: Vec<(Vec2, Vec2)> = s.field.around(vec2(1.0, 0.0), 3.0).into_iter().filter_map(|i| Some((s.field.pos(i), v.at(s.field.pos(i))?.0 - s.field.pos(i)))).collect();
        for a in &off {
            for b in off.iter().filter(|b| a.0.distance(b.0) < 0.6) {
                most = most.max(a.1.distance(b.1));
            }
        }
        pull = pull.max(off.iter().map(|a| a.1.distance(off[0].1)).fold(0.0, f32::max));
    }
    assert!(pull > 0.1, "没被带着走：{pull}");
    assert!(most < 2.0, "绞断了：{most}");
}
/// 玩的时候材料表会变长：花纹、分层照样认得新添的，回到同一份世界也不乱
#[test]
fn a_longer_table_does_not_confuse_it() {
    let pg = compile(STUFF.into());
    let mut s = poured(&pg, 56.0);
    let mut v = Veins::default();
    let was = s.lib().mats.len();
    let (i, _) = set(&mut s, &mut v);
    assert!(s.lib().mats.len() > was && s.parts[i].mat.0 as usize >= was);
    assert!(engine::view::guise::veins(s.lib(), s.lib().get(s.parts[i].mat)) >= 1.0);
    for _ in 0..30 {
        s.step();
        v.watch(&s);
        v.grain(&s, i);
    }
    // 换了一个世界：老的花纹不留下
    let other = poured(&pg, 56.0);
    v.watch(&other);
    assert!(other.field.around(Vec2::ZERO, 1.0).into_iter().any(|i| v.at(other.field.pos(i)).is_some()));
}
