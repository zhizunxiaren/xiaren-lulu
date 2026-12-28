//! 新材料写得再怪，磁、弹性、胀缩和冷裂都不能算坏；失了磁的磁铁还是一块铁磁料。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use std::sync::OnceLock;

const NEW: &str = r#"
material strong "强磁铁块" { density = 7500; hard = 0.8; tough = 60; rock = 1; magnet = 1.2; curie = 310; }
material plastic_magnet "胶磁" { density = 3700; hard = 0.1; tough = 200; resin = 0.2; rock = 0.8; melt = 120; magnet = 0.2; curie = 450; }
"#;
fn book() -> &'static Arc<Program> {
    static PG: OnceLock<Arc<Program>> = OnceLock::new();
    PG.get_or_init(|| compile(NEW.into()))
}
fn piece(s: &mut Sim, name: &str, at: Vec3, w: f32, t: f32) -> usize {
    let id = s.lib().find(name).unwrap();
    let kg = s.lib().get(id).density * w * w * w;
    s.spawn_piece(id, Shape::Box, Vec3::splat(w / 2.0), Pose::from_translation(at), kg, Vec3::ZERO, t)
}
#[test]
fn a_dead_magnet_is_still_drawn() {
    let pull = |dead: bool, both: bool| {
        let mut s = world(book());
        s.phys.gravity = Vec3::ZERO;
        let a = piece(&mut s, "strong", vec3(0.0, 4.0, 0.0), 0.05, 20.0);
        let b = piece(&mut s, "strong", vec3(0.09, 4.0, 0.0), 0.05, 20.0);
        s.parts[b].faded = if dead { 1.0 } else { 0.0 };
        s.parts[a].faded = if both { 1.0 } else { 0.0 };
        s.step();
        let f = |i: usize| s.phys.bodies[s.parts[i].body].user_force();
        assert!((f(a) + f(b)).length() < 1e-4, "{} {}", f(a), f(b));
        f(b).x
    };
    let (one, none) = (pull(true, false), pull(true, true));
    eprintln!("失了磁的受 {one:.3} N，两块都失了磁 {none:.3} N");
    assert!(one < -0.05 && none == 0.0);
}
#[test]
fn a_melted_magnet_sets_without_poles() {
    let mut s = world(book());
    let g = s.ground(0.0, 0.0);
    let i = piece(&mut s, "plastic_magnet", vec3(0.0, g + 0.11, 0.0), 0.2, 20.0);
    s.run(0.2);
    assert_eq!(s.poles().len(), 2);
    for _ in 0..1200 {
        if s.parts[i].alive {
            s.heat_part(i, 20.0);
        }
        s.step();
    }
    s.run(120.0);
    let id = s.lib().find("plastic_magnet").unwrap();
    let kg: f32 = s.parts.iter().filter(|p| p.alive && p.mat == id).map(|p| p.mass).sum();
    eprintln!("化了又凝住 {kg:.1} 公斤，还有 {} 个磁极", s.poles().len());
    assert!(!s.parts[i].alive && kg > 1.0 && s.poles().is_empty());
}
/// 忙的时候热裂先欠着，不能每一步都重来一遍
#[test]
fn a_crack_that_must_wait_waits() {
    let mut s = world(book());
    s.phys.gravity = Vec3::ZERO;
    for k in 0..460 {
        let at = vec3((k % 23) as f32 * 0.4 - 4.4, 3.0 + (k / 23) as f32 * 0.4, 6.0);
        let i = piece(&mut s, "stone", at, 0.1, 20.0);
        s.parts[i].level = 1;
    }
    let i = piece(&mut s, "stone", vec3(0.0, 3.0, 0.0), 0.2, 700.0);
    let mut tries = 0;
    for _ in 0..60 {
        s.happened.remove("crack");
        s.parts[i].t = 700.0;
        s.tool_water(s.pos(i), -Vec3::Y, DT);
        tries += s.happened.contains("crack") as u32;
        s.step();
    }
    eprintln!("一秒里试着裂了 {tries} 次");
    assert!(s.parts[i].alive && tries <= 2);
}
#[test]
fn nonsense_is_refused() {
    for (key, bad) in [("swell", "-5"), ("swell", "90000"), ("tough", "-1"), ("hard", "-1"), ("k", "-1"), ("absorb", "-1"), ("friction", "-1"), ("stiff", "0"), ("magnet", "9")] {
        let mut f = lulu::content::builtin();
        f.push(("x.lulu".into(), format!("material x \"怪\" {{ density = 1000; rock = 1; {key} = {bad}; }}")));
        assert!(lulu::content::compile(&f).is_err(), "{key} = {bad} 居然收下了");
    }
}
/// 每一项都往两头写，烤、浇、冻、压、摔、挨着磁铁
#[test]
fn extremes_stay_sane() {
    let ends = |k: usize, n: u32, lo: &'static str, hi: &'static str| if k >> n & 1 == 0 { lo } else { hi };
    let text = (0..32).map(|k| {
        let (stiff, yields, bounce) = (ends(k, 0, "0.001", "900000"), ends(k, 1, "0.0001", "90000"), ends(k, 2, "0", "1"));
        let (swell, magnet, tough) = (ends(k, 3, "0", "300"), ends(k, 4, "0", "1.4"), ends(k, 0, "2", "5000"));
        let made = ["rock = 1", "metal = 1", "resin = 1", "resin = 0.5; rock = 0.5"][(k / 3) % 4];
        // 真有的磁铁都不轻，最强也就 1.4 特斯拉
        let density = if magnet == "1.4" { "5000" } else { ends(k, 1, "100", "9000") };
        format!("material odd{k} \"怪{k}\" {{ density = {density}; hard = 0.5; {made}; stiff = {stiff}; yields = {yields}; bounce = {bounce}; swell = {swell}; magnet = {magnet}; tough = {tough}; curie = 3000; }}\n")
    }).collect::<String>();
    let pg = compile(text);
    let run = |k: usize| {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        let id = s.lib().find(&format!("odd{k}")).unwrap();
        for n in 0..4 {
            piece(&mut s, &format!("odd{k}"), vec3(0.0, g + 0.3 + 0.35 * n as f32, 0.0), 0.2, 20.0);
        }
        piece(&mut s, "iron", vec3(0.05, g + 2.0, 0.0), 0.3, 20.0);
        let was: f32 = s.parts.iter().filter(|p| p.alive).map(|p| p.mass).sum();
        let m = s.lib().get(id);
        // 落下来的势能，加上磁铁里存着的磁能
        let most = was * 9.81 * 2.0 + m.magnet.powi(2) / (2.0 * 1.2566e-6) * 4.0 * 0.008;
        let (mut bad, mut fast) = (vec![], 0.0f32);
        for n in 0..900 {
            // 直接给热：先烧到几百度，再浇，再冻
            let all: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == id).collect();
            for i in all {
                match n {
                    200..400 => s.heat_part(i, s.parts[i].mass * 1.5),
                    400..500 if s.parts[i].alive => s.tool_water(s.pos(i) + Vec3::Y * 0.4, -Vec3::Y, DT),
                    600..700 => s.heat_part(i, -s.parts[i].mass),
                    _ => {}
                }
            }
            s.step();
            let e: f32 = s.phys.bodies.iter().map(|(_, b)| b.kinetic_energy()).sum();
            fast = fast.max(e / most);
            if n % 30 == 0 {
                bad.extend(sane(&s).filter(|e| !e.starts_with("碎成了")));
            }
        }
        let now: f32 = stock(&s).iter().zip(&s.lib().mats).filter(|(_, m)| m.phase != Phase::Gas && m.name != "water" && m.name != "ice").map(|x| x.0).sum();
        (k, bad, fast, was, now)
    };
    let out: Vec<_> = std::thread::scope(|t| {
        let run = &run;
        let v: Vec<_> = (0..4).map(|q| t.spawn(move || (q..32).step_by(4).map(run).collect::<Vec<_>>())).collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let mut wrong = vec![];
    for (k, bad, fast, was, now) in out {
        eprintln!("怪{k}：动能最多到该有的 {fast:.3}，{was:.1} → {now:.1} 公斤 {}", bad.first().cloned().unwrap_or_default());
        if !bad.is_empty() || fast > 1.0 || now > was * 1.01 {
            wrong.push(k);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
/// 掰碎的磁铁：每块的北极仍朝原来那头，存过再读也一样
#[test]
fn shards_keep_their_north() {
    let mut s = world(book());
    s.phys.gravity = Vec3::ZERO;
    let id = s.lib().find("strong").unwrap();
    let i = s.spawn_piece(id, Shape::Box, vec3(0.2, 0.08, 0.08), Pose::from_translation(vec3(0.0, 4.0, 0.0)), 76.8, Vec3::ZERO, 20.0);
    s.step();
    s.fracture(i, vec3(0.05, 4.0, 0.02));
    let along = |s: &Sim| s.poles().chunks(2).map(|p| (p[0].0 - p[1].0).normalize().x * p[0].1.signum()).collect::<Vec<_>>();
    let now = along(&s);
    eprintln!("碎成 {} 块，北极朝原来那头的 {now:.2?}", now.len());
    assert!(now.len() > 1 && now.iter().all(|x| *x > 0.99));
    let mut bin = engine::world::store::Bin::writer();
    engine::world::store::world(&mut bin, &mut s, true);
    let mut back = Sim::vacant(s.pg.clone(), "");
    let mut read = engine::world::store::Bin::reader(bin.finish());
    engine::world::store::world(&mut read, &mut back, true);
    assert!(!read.bad);
    back.arrive(vec3(0.0, 4.0, 0.0));
    let after = along(&back);
    assert!(after.len() == now.len() && after.iter().all(|x| *x > 0.99), "{after:?}");
}
/// 边飞边转的东西碎开：一共多重、冲量多大、动能多大都不变，不用等下一步才对
#[test]
fn breaking_in_flight_adds_nothing() {
    let mut s = world(book());
    s.phys.gravity = Vec3::ZERO;
    let id = s.lib().find("stone").unwrap();
    let i = s.spawn_piece(id, Shape::Box, vec3(0.3, 0.1, 0.1), Pose::from_translation(vec3(0.0, 4.0, 0.0)), 60.0, vec3(3.0, 0.0, 0.0), 20.0);
    s.step();
    s.phys.bodies[s.parts[i].body].set_angvel(vec3(0.5, 0.0, 6.0), true);
    let sum = |s: &Sim| s.phys.bodies.iter().filter(|(_, b)| b.is_dynamic()).fold((0.0, Vec3::ZERO, 0.0), |a, (_, b)| (a.0 + b.mass(), a.1 + b.linvel() * b.mass(), a.2 + b.kinetic_energy()));
    let was = sum(&s);
    s.fracture(i, vec3(0.1, 4.0, 0.0));
    s.rebuild();
    let now = sum(&s);
    let n = s.parts.iter().filter(|p| p.alive).count();
    eprintln!("碎成 {n} 块：{:.2} → {:.2} 公斤，冲量 {} → {}，动能 {:.1} → {:.1} 焦", was.0, now.0, was.1, now.1, was.2, now.2);
    assert!(n > 2 && (now.0 / was.0 - 1.0).abs() < 0.01 && (now.1 - was.1).length() < was.1.length() * 0.01 && (now.2 / was.2 - 1.0).abs() < 0.03);
}
