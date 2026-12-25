//! 砸到人、炸到人、摔下来有多重：引擎只说多少焦耳，伤成什么样由游戏定。
use engine::base::math::*;
use engine::world::sim::*;
use rapier3d::prelude::*;
use std::sync::Arc;

fn lab() -> Sim {
    let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
    s.sky.hold = true;
    s.field.grass.fill(0.0);
    // 刚摆好的世界头一会儿不算撞击
    s.run(0.8);
    s
}
/// 站着的人，脚在原点
fn man(s: &mut Sim) -> RigidBodyHandle {
    let h = s.phys.insert_body(RigidBodyBuilder::kinematic_position_based().translation(vec3(0.0, 0.87, 0.0)));
    let c = ColliderBuilder::capsule_y(0.57, 0.3).collision_groups(groups(G_PLAYER, u32::MAX)).user_data(NOT_PART + 7);
    s.phys.insert_collider(c, Some(h));
    h
}
fn worst(s: &mut Sim, secs: f32) -> (f32, f32, Vec3) {
    let mut w = (0.0f32, 0.0f32, Vec3::ZERO);
    for _ in 0..(secs / DT) as usize {
        s.step();
        let t = s.touch(Vec3::ZERO, 1.7);
        w = (w.0 + t.hit, w.1 + t.blast, w.2 + t.push);
    }
    w
}
/// 有碰撞体的（村民、动物）和没有的（玩家）都要算得出来，而且差不多
#[test]
fn thrown_and_falling_things_hit() {
    for solid in [true, false] {
        let mut s = lab();
        if solid {
            man(&mut s);
        }
        let stone = s.lib().find("stone").unwrap();
        s.spawn_loose(stone, 2.0, vec3(3.0, 1.2, 0.0), vec3(-12.0, 1.0, 0.0), 18.0);
        let (hit, _, push) = worst(&mut s, 1.0);
        eprintln!("两公斤石头扔过来 {hit:.0} J，推 {push:.2}");
        assert!((60.0..180.0).contains(&hit) && push.x < 0.0);
        // 躺在脚边不算
        let (rest, ..) = worst(&mut s, 2.0);
        assert!(rest < 5.0, "{rest}");
        s.spawn_loose(stone, 40.0, vec3(0.05, 4.0, 0.0), Vec3::ZERO, 18.0);
        let (hit, ..) = worst(&mut s, 2.0);
        eprintln!("四十公斤石头掉头上 {hit:.0} J");
        assert!((300.0..900.0).contains(&hit));
    }
}
#[test]
fn walking_into_things_is_not_a_blow() {
    let mut s = lab();
    let h = man(&mut s);
    s.spawn_asset("crate", vec3(1.0, 0.0, 0.0), 0.0).unwrap();
    s.run(0.8);
    for k in 0..90 {
        let p = vec3(k as f32 * 3.0 * DT, 0.87, 0.0);
        s.phys.bodies[h].set_next_kinematic_translation(p);
        s.step();
        let t = s.touch(p.with_y(0.0), 1.7);
        assert!(t.hit < 15.0, "第 {k} 步 {}", t.hit);
    }
}
#[test]
fn blasts_fade_and_walls_shelter() {
    let at = |d: f32, wall: bool| {
        let mut s = lab();
        if wall {
            s.spawn_asset("brick_wall", vec3(d * 0.5, 0.0, 0.0), 90.0f32.to_radians()).unwrap();
            s.run(0.2);
        }
        // 四公斤火药
        s.explode(vec3(d, 0.3, 0.0), 12000.0);
        s.touch(Vec3::ZERO, 1.7)
    };
    let (near, far, away, hid) = (at(1.5, false), at(3.5, false), at(12.0, false), at(3.5, true));
    eprintln!("近 {:.0} {:.1}，远 {:.0}，很远 {:.0}，墙后 {:.0}", near.blast, near.push, far.blast, away.blast, hid.blast);
    assert!(near.blast > far.blast * 2.0 && far.blast > 100.0 && away.blast == 0.0 && hid.blast < far.blast * 0.5 && near.push.x < -1.0);
}
#[test]
fn soft_landings() {
    let mut s = lab();
    let hard = s.landing(Vec3::ZERO, 10.0);
    s.spawn_asset("hay", vec3(3.0, 0.0, 0.0), 0.0).unwrap();
    s.run(0.5);
    let hay = s.landing(vec3(3.0, 0.65, 0.0), 10.0);
    let water = s.lib().find("water").unwrap();
    let k = s.field.slot(water).unwrap();
    s.field.liq[k].fill(2.0);
    let wet = s.landing(vec3(-3.0, 0.0, 0.0), 10.0);
    eprintln!("硬地 {hard:.0}，草垛 {hay:.0}，水 {wet:.0}");
    assert!(hard == 3500.0 && hay < hard * 0.3 && wet < hard * 0.1);
}
/// 赤砂那两根撑着石头的柱子：稳稳压着不会自己坏，走过来、碰醒了也不会
#[test]
fn a_loaded_post_stays_whole() {
    let pg = std::sync::Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut s = Sim::vacant(pg, "island");
    s.arrive(vec3(300.0, 0.0, -326.3));
    s.run(1.5);
    s.arrive(vec3(645.0, 0.0, -326.3));
    let posts = |s: &Sim| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "prop_post").collect::<Vec<_>>();
    for _ in 0..6 {
        s.run(2.0);
        for i in posts(&s) {
            s.phys.bodies[s.parts[i].body].wake_up(true);
        }
    }
    let v = posts(&s);
    eprintln!("两根柱子还剩 {:?}", v.iter().map(|i| s.parts[*i].hp / s.parts[*i].hp0).collect::<Vec<_>>());
    assert!(v.len() == 2 && v.iter().all(|i| s.parts[*i].hp > s.parts[*i].hp0 * 0.98 && s.parts[*i].level == 0));
}
/// 撑着石头的两根柱子，几锤子打断，上半截就滑开，石头跟着塌下来
#[test]
fn a_snapped_post_lets_go() {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island");
    s.arrive(vec3(645.0, 0.0, -327.0));
    s.sky.hold = true;
    s.run(2.0);
    let named = |s: &Sim, n: &str| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == n).collect::<Vec<_>>();
    let rocks = named(&s, "loose_rock");
    let high = |s: &Sim| rocks.iter().map(|i| s.pos(*i).y).fold(f32::MAX, f32::min);
    let (top, mut blows) = (high(&s), 0);
    for i in named(&s, "prop_post") {
        while s.parts[i].alive {
            let p = s.pos(i);
            s.wield(&engine::world::heft::Heft::HAMMER, i, p, Vec3::NEG_Z);
            s.run(0.4);
            blows += 1;
        }
    }
    s.run(1.5);
    eprintln!("两根一共 {blows} 锤，石头掉了 {:.1} 米", top - high(&s));
    assert!((4..=10).contains(&blows) && top - high(&s) > 2.0);
}
/// 树倒了，树干又没了，剩下的枝叶躺在地上，不会穿过地面往下掉
#[test]
fn leaves_rest_on_the_ground() {
    let mut s = lab();
    let e = s.spawn_asset("wild_pine", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
    s.run(1.0);
    let soft = |s: &Sim, i: usize| s.lib().get(s.parts[i].mat).soft;
    let of = |s: &Sim, leaf: bool| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].ent == e && soft(s, *i) == leaf).collect::<Vec<_>>();
    let low = |s: &Sim, leaf| of(s, leaf).into_iter().min_by(|a, b| s.pos(*a).y.total_cmp(&s.pos(*b).y)).unwrap();
    // 砍倒，再把树干一截截拿走
    while s.is_fixed(of(&s, true)[0]) {
        let i = low(&s, false);
        let p = s.pos(i);
        s.wield(&engine::world::heft::Heft::HAMMER, i, p, Vec3::NEG_Z);
        s.run(0.1);
    }
    s.run(1.0);
    of(&s, false).into_iter().for_each(|i| s.remove(i));
    s.run(8.0);
    let deep = of(&s, true).into_iter().map(|i| s.ground(s.pos(i).x, s.pos(i).z) - s.pos(i).y).fold(f32::MIN, f32::max);
    eprintln!("剩 {} 团枝叶，最低的比地面低 {deep:.2} 米", of(&s, true).len());
    assert!(!of(&s, true).is_empty() && deep < 0.3);
}
/// 碎石、方块、长木料散落在高低不平的坡地上：停得下来，不陷进去，也不悬着
#[test]
fn things_settle_on_rough_ground() {
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island");
    let mid = vec3(-147.0, 0.0, -302.0);
    s.arrive(mid);
    s.sky.hold = true;
    // 赶走这里原有的东西，只看新放下的
    let all: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive).collect();
    all.into_iter().for_each(|i| s.remove(i));
    // 坑坑洼洼
    for k in 0..12 {
        let p = mid + Quat::from_rotation_y(k as f32 * 2.4) * vec3(3.0 + k as f32, 0.0, 0.0);
        s.reshape(vec3(p.x, s.ground(p.x, p.z), p.z), 1.5, if k % 2 == 0 { -0.6 } else { 0.5 });
    }
    s.run(0.8);
    let stone = s.lib().find("stone").unwrap();
    for k in 0..48 {
        let p = mid + vec3((k % 8) as f32 * 3.2 - 11.0, 0.0, (k / 8) as f32 * 3.6 - 9.0);
        let half = [Vec3::splat(0.3), vec3(0.8, 0.12, 0.5), vec3(1.6, 0.08, 0.08), vec3(0.25, 0.5, 0.35)][k % 4];
        let turn = Quat::from_euler(rapier3d::glamx::EulerRot::XYZ, k as f32 * 0.7, k as f32 * 1.3, k as f32 * 0.4);
        let at = vec3(p.x, s.ground(p.x, p.z) + 1.6, p.z);
        let kg = 2400.0 * 8.0 * half.x * half.y * half.z;
        let i = s.spawn_piece(stone, engine::content::geom::Shape::Box, half, rapier3d::prelude::Pose::from_parts(at, turn), kg, Vec3::ZERO, 18.0);
        // 一半敲成碎块
        if k % 2 == 1 {
            s.damage(i, 1e6, at);
        }
    }
    s.run(10.0);
    let (mut n, mut deep, mut high, mut fast) = (0, 0.0f32, 0.0f32, 0.0f32);
    for i in (0..s.parts.len()).filter(|i| s.parts[*i].alive) {
        let (p, pose) = (&s.parts[i], s.pose(i));
        let he = engine::content::geom::half_extents(&p.geo, p.size * p.scale);
        let tips: Vec<Vec3> = match &p.geo {
            engine::content::geom::Shape::Hull(h) => h.verts.clone(),
            // 方块沿着表面密密地量，中间架在土坎上也看得出来
            _ => (0..11 * 11 * 11).map(|k| (vec3((k % 11) as f32, (k / 11 % 11) as f32, (k / 121) as f32) / 5.0 - 1.0) * he).collect(),
        };
        let low = tips.iter().map(|v| pose.transform_point(*v)).map(|v| v.y - s.ground(v.x, v.z)).fold(f32::MAX, f32::min);
        // 小碎屑按盒子算，不比
        if p.mass < 15.0 {
            continue;
        }
        n += 1;
        deep = deep.max(-low);
        // 架在别的石头上的可以离地，只挨着地的不许悬着
        let c = p.col.unwrap();
        let propped = s.phys.narrow_phase.contact_pairs_with(c).filter(|q| q.has_any_active_contact()).any(|q| {
            let other = if q.collider1 == c { q.collider2 } else { q.collider1 };
            s.phys.colliders[other].shape().as_heightfield().is_none()
        });
        if !propped {
            high = high.max(low);
        }
        fast = fast.max(s.phys.bodies[p.body].linvel().length());
    }
    eprintln!("{n} 块：最深陷 {deep:.3} 米，最高悬 {high:.3} 米，最快 {fast:.2} 米/秒");
    assert!(n > 40 && deep < 0.05 && high < 0.05 && fast < 0.1);
}
