//! 第一章的歪办法：不在提示里，但玩家多半会试的，结果要合情合理。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
fn isle(x: f32, y: f32) -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(vec3(x, 0.0, -y));
    s.sky.hold = true;
    s.run(1.0);
    s
}
fn at(s: &Sim, x: f32, y: f32, up: f32) -> Vec3 {
    vec3(x, s.ground(x, -y) + up, -y)
}
fn pick(s: &Sim, p: Vec3, r: f32, m: &str, n: &str) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| { let q = &s.parts[*i]; q.alive && s.pos(*i).distance(p) < r && (m.is_empty() || s.lib().get(q.mat).name == m) && (n.is_empty() || s.ents[q.ent].name == n) }).collect()
}
fn lump(s: &mut Sim, mat: &str, he: Vec3, at: Vec3) -> usize {
    let m = s.lib().find(mat).unwrap();
    let kg = s.lib().get(m).density * he.x * he.y * he.z * 8.0;
    s.spawn_piece(m, Shape::Box, he, Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
}
fn fixed(s: &Sim, v: &[usize]) -> usize {
    v.iter().filter(|i| s.parts[**i].alive && s.is_fixed(**i)).count()
}
fn first(s: &Sim, e: usize) -> usize {
    (0..s.parts.len()).find(|i| s.parts[*i].ent == e).unwrap()
}
fn way(s: &mut Sim, a: (f32, f32), b: (f32, f32)) -> bool {
    let from = at(s, a.0, a.1, 0.05);
    s.path(from, vec2(b.0, -b.1), 1.5).ok
}
const GATE: (f32, f32) = (-36.4, 12.2);

#[test]
fn a_home_made_iron_hammer_opens_the_gate() {
    for (m, name) in [("wood", "木槌"), ("stone", "石锤"), ("copper", "铜锤"), ("iron", "铁锤")] {
        let mut s = isle(-31.0, 10.0);
        let g = at(&s, GATE.0, GATE.1, 1.3);
        let v = pick(&s, g, 2.4, "iron", "mine_gate");
        let o = at(&s, -31.0, 10.0, 0.06);
        let a = lump(&mut s, "wood", vec3(0.5, 0.022, 0.022), o);
        let b = lump(&mut s, m, vec3(0.05, 0.045, 0.05), o + vec3(0.42, 0.072, 0.0));
        s.lash(a, b).unwrap();
        let h = s.heft(a);
        let mut n = 0;
        while !way(&mut s, (-32.0, 10.5), (-50.0, 20.0)) && n < 80 {
            let Some(i) = v.iter().copied().filter(|i| s.parts[*i].alive && s.is_fixed(*i) && s.parts[*i].mass < 12.0).min_by(|a, b| s.pos(*a).distance(g).total_cmp(&s.pos(*b).distance(g))) else { break };
            let p = s.pos(i);
            s.strike(a, i, p, vec3(-1.0, 0.0, 0.4).normalize());
            s.run(0.4);
            n += 1;
        }
        let open = way(&mut s, (-32.0, 10.5), (-50.0, 20.0));
        eprintln!("{name}（{:.1} 公斤，硬 {:.2}）{n} 下，通了 {}，头还在 {}", h.kg, h.hard, open, s.parts[b].alive);
        assert_eq!(open, matches!(m, "copper" | "iron"), "{name}");
    }
}
#[test]
fn thermite_and_lime_open_the_gate() {
    // 铝热堆在栅栏脚下
    let mut s = isle(-31.0, 10.0);
    let g = at(&s, GATE.0, GATE.1, 1.3);
    let v = pick(&s, g, 2.4, "iron", "mine_gate");
    let n = fixed(&s, &v);
    let f = at(&s, GATE.0, GATE.1, 0.1);
    s.spawn_asset("rust_pile", f, 0.0).unwrap();
    s.spawn_asset("aluminum_pile", f + Vec3::Y * 0.35, 0.0).unwrap();
    s.run(1.0);
    for _ in 0..600 {
        if s.happened.contains("thermite") { break; }
        s.tool_fire(f + Vec3::Y * 0.1, DT);
        s.step();
    }
    s.run(20.0);
    let mut n2 = 0;
    while !way(&mut s, (-32.0, 10.5), (-50.0, 20.0)) && n2 < 60 {
        let Some(i) = v.iter().copied().filter(|i| s.parts[*i].alive && s.is_fixed(*i) && s.parts[*i].mass < 12.0).max_by(|a, b| s.parts[*a].t.total_cmp(&s.parts[*b].t)) else { break };
        let p = s.pos(i);
        s.tool_hit(i, p, vec3(-1.0, 0.0, 0.4).normalize());
        s.run(0.4);
        n2 += 1;
    }
    let open = way(&mut s, (-32.0, 10.5), (-50.0, 20.0));
    assert!(s.happened.contains("thermite") && open && n2 <= 10, "烧红的铁条几锤就断：{n2}");
    eprintln!("再砸 {n2} 锤");
    eprintln!("铝热烧栅栏：{n} -> {} 根，通了 {}，{:?}", fixed(&s, &v), open, s.happened);
    // 烧门柱成生石灰再泼水
    let mut s = isle(-31.0, 10.0);
    let p = pick(&s, g, 4.0, "limestone", "mine_gate");
    let i = p.iter().copied().max_by(|a, b| s.pos(*a).z.total_cmp(&s.pos(*b).z)).unwrap();
    let was = s.parts[i].mass;
    let q = s.pos(i);
    for k in 1..=6 {
        (0..600).for_each(|_| { s.tool_fire(q, DT); s.step() });
        eprint!(" 烧门柱{}秒 {:.0}度 {:.0}/{was:.0}公斤", k * 10, s.parts[i].t, if s.parts[i].alive { s.parts[i].mass } else { 0.0 });
    }
    eprintln!(" {:?}", s.happened);
}
#[test]
fn any_iron_will_do() {
    // 砸下来的铁栅、陨铁，算不算铁
    let mut s = isle(30.0, 0.0);
    let p = at(&s, 30.0, 0.0, 0.4);
    let e = s.spawn_asset("meteor", p, 0.0).unwrap();
    s.run(1.0);
    let i = first(&s, e);
    eprintln!("陨铁 {:.1} 公斤 {:.0} 度 {:?}", s.parts[i].mass, s.parts[i].t, s.lib().get(s.parts[i].mat).name);
    assert_eq!(s.lib().get(s.parts[i].mat).name, "iron");
    // 铁矿石敲碎，和木炭一起进锅
    let c = at(&s, 26.4, 5.2, 0.8);
    s.run(0.1);
    let pot = (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mix.is_some() && s.pos(*i).distance(c) < 1.2).unwrap();
    let q = s.pos(pot);
    for (n, k) in [("rust_pile", 2), ("charcoal_pile", 2)] {
        for j in 0..k {
            s.spawn_asset(n, q + vec3(0.0, 0.7 + 0.35 * j as f32, 0.0), 0.0).unwrap();
        }
        s.run(1.5);
    }
    let name = |s: &Sim, m| s.lib().get(m).name.clone();
    let show = |s: &Sim| s.parts[pot].mix.as_ref().unwrap().items.iter().map(|(m, k)| format!("{}{k:.1}", name(s, *m))).collect::<Vec<_>>();
    eprintln!("锅里 {:?}", show(&s));
    (0..1500).for_each(|_| { s.tool_fire(q, DT); s.step() });
    eprintln!("烧 25 秒：{:.0} 度 {:?}", s.parts[pot].t, show(&s));
    // 玩家怎么把铁取出来：砸锅
    let wall = s.parts[pot].bonds.iter().map(|b| b.0).find(|j| s.lib().get(s.parts[*j].mat).name == "iron" && s.parts[*j].alive).unwrap();
    let mut n = 0;
    while s.parts[wall].alive && n < 40 { let w = s.pos(wall); s.tool_hit(wall, w, Vec3::X); s.run(0.4); n += 1; }
    s.run(3.0);
    eprintln!("{:?}", s.happened);
    eprintln!("{:?} 锅里 {:?}", pick(&s, q, 3.0, "", "").iter().map(|i| (s.ents[s.parts[*i].ent].name.clone(), name(&s, s.parts[*i].mat), s.parts[*i].mass, s.parts[*i].t as i32)).collect::<Vec<_>>(), show(&s));
    let v: Vec<_> = pick(&s, q, 3.0, "iron", "").into_iter().filter(|i| s.ents[s.parts[*i].ent].name != "cauldron").map(|i| (s.ents[s.parts[i].ent].name.clone(), s.parts[i].mass)).collect();
    assert!(n <= 4 && v.iter().any(|x| x.1 > 50.0), "砸开烧红的锅，铁要掉在外面");
    eprintln!("旧锤砸锅 {n} 下，锅破 {}，铁块 {v:?}", !s.parts[pot].alive);
}
#[test]
fn ways_over_the_water() {
    let cross = |s: &mut Sim| way(s, (0.0, -47.0), (0.0, -20.0));
    let mut s = isle(0.0, -40.0);
    assert!(!cross(&mut s));
    // 冻出一条冰路
    for k in 0..30 {
        let p = vec3(3.6, 0.0, 45.5 - k as f32 * 0.6);
        if s.field.ground(p.x, p.z) < 0.1 { (0..120).for_each(|_| { s.tool_cold(p, DT); s.step() }); }
    }
    eprintln!("冻出冰路 {}", cross(&mut s));
    assert!(cross(&mut s), "冰面能走");
    let mut s = isle(0.0, -40.0);
    // 冰块往缺口里扔
    for k in 0..24 {
        let p = vec3(-0.5 + (k % 2) as f32, 1.2 + (k / 10) as f32 * 0.9, 35.2 + (k / 2 % 5) as f32 * 0.92);
        s.spawn_asset("ice_block", p, 0.0).unwrap();
        s.run(0.3);
    }
    for t in [2.0, 20.0, 60.0] { s.run(t); eprint!(" 冰块填缺口 {t} 秒后 {}", cross(&mut s)); }
    eprintln!();
    // 船横在缺口里；再冻一下
    let mut s = isle(0.0, -40.0);
    for k in 0..2 { s.spawn_asset("boat", vec3(0.0, 0.4, 35.7 + 2.8 * k as f32), std::f32::consts::FRAC_PI_2).unwrap(); }
    s.run(5.0);
    eprintln!("两条船 {}", cross(&mut s));
    // 吊桥一头的绳子烧断
    let mut s = isle(-120.0, 470.0);
    let p = at(&s, -120.0, 470.0, 3.0);
    let e = s.spawn_asset("bridge", p, 0.0).unwrap();
    s.run(2.0);
    let deck: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].ent == e && !s.parts[*i].anchor).collect();
    let low = |s: &Sim| deck.iter().filter(|i| s.parts[**i].alive).map(|i| s.pos(*i).y - p.y).fold(9.0, f32::min);
    eprint!("吊桥板最低 {:.2}", low(&s));
    let mut t = 0.0;
    while s.strands().len() == 4 && t < 20.0 {
        for y in [-0.75, 0.75] { s.tool_fire(p + vec3(-3.0, 0.3, y), DT); }
        s.step();
        t += DT;
    }
    s.run(3.0);
    eprintln!("，烧 {t:.1} 秒绳断，最低 {:.2}，绳子 {}", low(&s), s.strands().len());
    assert!(t < 20.0 && low(&s) < -1.0, "绳子烧断，桥板要垂下去");
}
#[test]
fn odd_ways_to_light_the_beacon() {
    let lamp = |s: &Sim| (0..s.parts.len()).find(|i| s.parts[*i].lamp).unwrap();
    let gaps = [(12.8, 67.0), (10.2, 67.0)];
    for what in ["水", "冰", "铜块", "湿木板", "干木板", "石头"] {
        let mut s = isle(11.0, 63.0);
        let l = lamp(&s);
        for (x, y) in gaps {
            let p = at(&s, x, y, 0.5);
            match what {
                "水" => for k in 0..5 {
                    let p = at(&s, x - 0.6 + 0.3 * k as f32, y, 0.1);
                    (0..90).for_each(|_| { s.tool_water(p, -Vec3::Y, DT); s.step() });
                },
                "冰" => { (0..240).for_each(|_| { s.tool_water(p, -Vec3::Y, DT); s.step() }); (0..180).for_each(|_| { s.tool_cold(p, DT); s.step() }) }
                "铜块" => { lump(&mut s, "copper", vec3(0.7, 0.1, 0.05), p); }
                "石头" => { lump(&mut s, "stone", vec3(0.7, 0.1, 0.05), p); }
                _ => {
                    let i = lump(&mut s, "wood", vec3(0.7, 0.1, 0.04), p);
                    if what == "湿木板" { s.parts[i].wet = 1.5 }
                }
            }
        }
        s.run(1.0);
        eprintln!("缺口上放{what}：灯 {}", s.parts[l].power > 0.0);
        assert_eq!(s.parts[l].power > 0.0, matches!(what, "水" | "铜块" | "湿木板"), "{what}");
    }
    // 下雨不会自己把缺口接通
    let mut s = isle(11.0, 63.0);
    let l = lamp(&s);
    s.set_sky(engine::world::weather::Sky::Rain, true);
    for _ in 0..12 { s.run(10.0); assert!(s.parts[l].power <= 0.0, "雨水不该替玩家接线"); }
    // 塔顶点油桶、木炭
    for n in ["oil_barrel", "charcoal_pile"] {
        let mut s = isle(5.0, 64.0);
        s.set_sky(engine::world::weather::Sky::Storm, true);
        let top = 4.6 + s.ground(5.0, -71.0);
        let e = s.spawn_asset(n, vec3(3.9, top, -71.6), 0.0).unwrap();
        s.run(3.0);
        let q = s.pos(first(&s, e));
        for _ in 0..480 { s.tool_fire(q, DT); s.step() }
        for t in [2.0, 10.0, 30.0] {
            s.run(t);
            let hot = s.parts.iter().enumerate().filter(|(i, p)| p.alive && p.burning && s.pos(*i).y > top - 0.4).count();
            eprint!(" 塔顶烧{n} {t} 秒后 {hot} 处火，灯室塌没塌 {}", s.happened.contains("collapse"));
        }
        eprintln!();
    }
}
