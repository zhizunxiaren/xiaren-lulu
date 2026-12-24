//! 绑死的东西：是一件，分量不变，收得进背包，绳子断了就散开；当工具用时有轻重长短。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

fn lab() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s
}
/// 半长宽高为 he 的一块
fn lump(s: &mut Sim, mat: &str, he: Vec3, at: Vec3) -> usize {
    let m = s.lib().find(mat).unwrap();
    let kg = s.lib().get(m).density * he.x * he.y * he.z * 8.0;
    s.spawn_piece(m, Shape::Box, he, Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
}
/// 一根木棍，头上压着一块石头，两样隔着两厘米
fn stick_and(s: &mut Sim, mat: &str, x: f32) -> (usize, usize) {
    let a = lump(s, "wood", vec3(0.5, 0.022, 0.022), vec3(x, 1.0, 0.0));
    let b = lump(s, mat, vec3(0.07, 0.06, 0.09), vec3(x + 0.42, 1.102, 0.0));
    (a, b)
}
fn kg(s: &Sim) -> f32 {
    s.parts.iter().filter(|p| p.alive).map(|p| p.mass).sum()
}
#[test]
fn two_become_one() {
    let mut s = lab();
    let (a, b) = stick_and(&mut s, "stone", 0.0);
    let all = kg(&s);
    assert_eq!(s.lash(a, b), Ok(a));
    assert_eq!(s.parts[a].body, s.parts[b].body);
    assert!(s.gap(a, b) < 0.005 && s.strands().len() == 1, "{}", s.gap(a, b));
    assert!(s.lash(a, b).is_err());
    let rel = |s: &Sim| (s.pose(a).inverse() * s.pose(b)).translation;
    let was = rel(&s);
    s.run(3.0);
    assert!(rel(&s).distance(was) < 1e-4 && (kg(&s) - all).abs() < 1e-3);
    // 绳子一直贴在上面
    let r = &s.strands()[0];
    eprintln!("{} 个点", r.pts.len());
    assert!(r.pts.iter().all(|p| s.surface_dist(a, *p).min(s.surface_dist(b, *p)) < 0.12));
}
#[test]
fn comes_apart_when_the_cord_goes() {
    // 烧断、砍断、解开、砸断
    for how in ["burn", "cut", "untie", "smash"] {
        let mut s = lab();
        let (a, b) = stick_and(&mut s, "stone", 0.0);
        s.lash(a, b).unwrap();
        s.run(1.0);
        let all = kg(&s);
        let (id, at) = (s.strands()[0].id, s.strands()[0].pts[4]);
        match how {
            "burn" => {
                for _ in 0..600 {
                    let at = s.pos(b);
                    if s.parts[a].body != s.parts[b].body { break; }
                    if !s.strands()[0].char.iter().any(|c| *c > 0.0) { s.tool_fire(at, DT); }
                    s.step();
                }
            }
            "cut" => assert!(s.cut(id, at)),
            "untie" => assert!(s.untie(id)),
            _ => {
                for _ in 0..4 {
                    let at = s.pos(b);
                    if s.parts[b].alive { s.tool_hit(b, at, Vec3::X); }
                }
            }
        }
        s.run(0.5);
        assert!(!s.parts[a].alive || !s.parts[b].alive || s.parts[a].body != s.parts[b].body, "{how}");
        assert!(s.strands().iter().all(|r| r.pts.len() < 80), "{how}");
        assert_eq!(s.strands().is_empty(), how == "untie", "{how}");
        if how == "cut" || how == "untie" {
            assert!((kg(&s) - all).abs() < 1e-3);
        }
    }
}
#[test]
fn goes_in_the_bag_and_comes_out_lashed() {
    let mut s = lab();
    let (a, b) = stick_and(&mut s, "iron", 0.0);
    s.lash(a, b).unwrap();
    s.run(1.0);
    let all = kg(&s);
    let p = s.pocket(a).ok().unwrap();
    assert!((p.kg - all).abs() < 1e-3 && kg(&s) == 0.0 && s.strands().is_empty());
    let ids = s.unpocket(p, vec3(5.0, 1.0, 0.0));
    s.run(1.0);
    assert!(ids.len() == 2 && s.parts[ids[0]].body == s.parts[ids[1]].body && s.strands().len() == 1);
    // 拿出来以后绳子还管用
    let id = s.strands()[0].id;
    s.untie(id);
    assert!(s.parts[ids[0]].body != s.parts[ids[1]].body);
}
#[test]
fn what_cannot_be_lashed() {
    let mut s = lab();
    let (a, b) = stick_and(&mut s, "stone", 0.0);
    let far = lump(&mut s, "stone", Vec3::splat(0.05), vec3(3.0, 1.0, 0.0));
    let leaf = lump(&mut s, "leaf", Vec3::splat(0.05), vec3(0.0, 1.1, 0.0));
    let coal = lump(&mut s, "charcoal", Vec3::splat(0.05), vec3(0.0, 1.1, 0.0));
    let n = s.phys.bodies.len();
    assert!(s.lash(a, far).is_err() && s.lash(a, leaf).is_err() && s.lash(a, coal).is_err() && s.lash(a, a).is_err());
    assert!(s.phys.bodies.len() == n && s.strands().is_empty());
    s.hold(Some(s.parts[b].body));
    let at = s.pos(b);
    s.lash(b, a).unwrap();
    assert!(s.held == Some(s.parts[a].body) && s.pos(b).distance(at) < 1e-4);
}
#[test]
fn heft_goes_by_shape_and_matter() {
    let mut s = lab();
    let (a, b) = stick_and(&mut s, "stone", 0.0);
    let (stick, rock) = (s.heft(a), s.heft(b));
    s.lash(a, b).unwrap();
    let hammer = s.heft(b);
    let (c, d) = stick_and(&mut s, "iron", 3.0);
    s.lash(c, d).unwrap();
    let iron = s.heft(c);
    // 一片薄铁
    let (e, f) = (lump(&mut s, "wood", vec3(0.5, 0.022, 0.022), vec3(6.0, 1.0, 0.0)), lump(&mut s, "iron", vec3(0.06, 0.12, 0.006), vec3(6.4, 1.0, 0.03)));
    s.lash(e, f).unwrap();
    let axe = s.heft(e);
    eprintln!("棍 {stick:.2?}\n石 {rock:.2?}\n石锤 {hammer:.2?}\n铁锤 {iron:.2?}\n铁斧 {axe:.2?}");
    assert!(rock.reach == 0.0 && hammer.reach > 0.7 && hammer.reach < 1.0 && hammer.hard == 0.6 && hammer.edge == 0.0);
    assert!(hammer.blow() > rock.blow() * 2.0 && hammer.blow() > stick.blow() && iron.blow() > rock.blow() * 2.0);
    assert!(iron.hard == 1.0 && axe.edge > 0.6 && stick.edge == 0.0 && s.heft(a) == hammer);
}
/// 打几下才碎。工具先碎了就是 None
fn blows(tool: &str, he: Vec3, on: &str) -> Option<usize> {
    let mut s = lab();
    let a = lump(&mut s, "wood", vec3(0.5, 0.022, 0.022), vec3(0.0, 1.5, 0.0));
    let b = lump(&mut s, tool, he, vec3(0.42, 1.5 + 0.03 + he.y, 0.0));
    s.lash(a, b).unwrap();
    s.hold(Some(s.parts[a].body));
    let i = lump(&mut s, on, vec3(0.2, 0.2, 0.2), vec3(3.0, 0.2, 0.0));
    s.run(0.2);
    for n in 1..60 {
        let at = s.pos(i);
        let hit = s.strike(a, i, at, Vec3::X);
        if !s.parts[i].alive { return Some(n); }
        if hit.broke { return None; }
        s.step();
    }
    Some(99)
}
#[test]
fn hard_heads_and_edges_matter() {
    let head = vec3(0.07, 0.06, 0.09);
    let n = [("wood", "stone"), ("stone", "stone"), ("iron", "stone"), ("stone", "wood"), ("stone", "iron"), ("iron", "iron")].map(|(t, on)| {
        let n = blows(t, head, on);
        eprintln!("{t} 打 {on}：{n:?}");
        n
    });
    let axe = blows("iron", vec3(0.09, 0.14, 0.005), "wood");
    let maul = blows("iron", vec3(0.045, 0.05, 0.056), "wood");
    eprintln!("铁斧劈木头 {axe:?}，同样重的铁锤 {maul:?}");
    assert!(n[0] >= Some(20) && n[1] < Some(10) && n[2] <= n[1] && n[4].is_none() && n[5].is_some());
    assert!(axe < maul);
}
