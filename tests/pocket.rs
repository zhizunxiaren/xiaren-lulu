//! 背包：收起来再拿出来还是那件东西，冰在包里也会化，拿走的不会再长出来。
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::store::Bin;
use engine::world::stream::pocket::Pocketed;
use std::sync::Arc;

fn lab() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s
}
fn put(s: &mut Sim, name: &str, x: f32) -> usize {
    let n = s.parts.len();
    let y = s.ground(x, 0.0);
    s.spawn_asset(name, vec3(x, y, 0.0), 0.0).unwrap();
    s.run(0.5);
    n
}
fn kg(s: &Sim) -> f32 {
    s.parts.iter().filter(|p| p.alive).map(|p| p.mass).sum()
}
#[test]
fn comes_out_as_it_went_in() {
    let mut s = lab();
    let i = put(&mut s, "crate", 0.0);
    s.parts[i].char = 0.3;
    s.parts[i].wet = 0.2;
    let (mass, n) = (kg(&s), s.parts.iter().filter(|p| p.alive).count());
    let p = s.pocket(i).ok().unwrap();
    assert!((p.kg - mass).abs() < 0.01 && kg(&s) == 0.0 && p.title == "木箱", "{} {}", p.kg, p.title);
    // 存档里走一趟
    let (mut p, mut w) = (p, Bin::writer());
    p.keep(&mut w);
    let mut q = Pocketed::default();
    q.keep(&mut Bin::reader(w.d));
    let ids = s.unpocket(q, vec3(4.0, 1.5, 1.0));
    assert_eq!(ids.len(), n);
    assert!((kg(&s) - mass).abs() < 0.05 && ids.iter().any(|i| s.parts[*i].char == 0.3));
    let mid = ids.iter().map(|i| s.pos(*i)).sum::<Vec3>() / n as f32;
    assert!(mid.distance(vec3(4.0, 1.5, 1.0)) < 0.1, "{mid}");
    s.run(1.0);
    assert!((s.pos(ids[0]).y) < 1.5);
}
#[test]
fn ice_melts_in_the_bag() {
    let mut s = lab();
    let m = s.lib().find("ice").unwrap();
    let i = s.spawn_loose(m, 10.0, vec3(0.0, 0.5, 0.0), Vec3::ZERO, -2.0);
    let p = s.pocket(i).ok().unwrap();
    s.time += 60.0;
    let ids = s.unpocket(p, vec3(0.0, 0.5, 0.0));
    let left = kg(&s);
    assert!(ids.len() == 1 && left > 2.0 && left < 9.5, "剩 {left}");
}
#[test]
fn what_is_tied_goes_together_and_fixed_things_stay() {
    let mut s = lab();
    let (a, b) = (put(&mut s, "plank", 0.0), put(&mut s, "iron_bar", 0.0 + 1.0));
    let (pa, pb) = (s.pos(a), s.pos(b));
    let k = |i: usize, at: Vec3| engine::world::soft::Knot { part: Some(i), at };
    s.tie(k(a, pa), k(b, pb), pa.distance(pb) + 0.3).unwrap();
    let all = kg(&s);
    let p = s.pocket(a).ok().unwrap();
    assert!((p.kg - all).abs() < 0.01 && s.strands().is_empty());
    s.unpocket(p, vec3(6.0, 1.0, 0.0));
    assert!(s.strands().len() == 1 && s.strands()[0].pts.iter().all(|p| p.x > 3.0));
    let i = put(&mut s, "rock", -5.0);
    let n = kg(&s);
    assert!(s.pocket(i).is_err() && kg(&s) == n);
}
#[test]
fn taken_things_do_not_grow_back() {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island");
    let at = vec3(-2.9, 0.0, 49.5);
    s.arrive(at);
    s.sky.hold = true;
    let near = |s: &Sim| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "plank" && s.pos(*i).with_y(0.0).distance(at) < 4.0).collect::<Vec<_>>();
    let was = near(&s);
    s.pocket(was[0]).ok().unwrap();
    s.arrive(vec3(600.0, 0.0, -600.0));
    s.arrive(at);
    assert_eq!(near(&s).len(), was.len() - 1);
}
