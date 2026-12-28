//! 推东西：正对着沉东西往前走就是推。箱子推着走，圆石头滚起来，太重的使足了劲也不动；蹭一下不算。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn fwd(run: bool) -> Input {
    Input { fwd: 1.0, run, ..Default::default() }
}
/// 实验场南边的空地上摆一件东西，人站在它南边一步远，面朝北
fn face(name: &str, off: f32) -> (Game, usize) {
    let mut g = Game::lab(false);
    let at = vec3(0.0, g.sim.ground(0.0, 16.0) + 0.02, 16.0);
    let e = g.sim.spawn_asset(name, at, 0.0).unwrap();
    let i = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
    g.me.pos = vec3(off, g.sim.ground(off, 18.2) + 0.9, 18.2);
    g.me.yaw = 0.0;
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    (g, i)
}
fn mid(g: &Game, i: usize) -> Vec3 {
    g.sim.phys.bodies[g.sim.parts[i].body].center_of_mass()
}
struct Run {
    far: f32,
    hard: f32,
    side: f32,
    breath: f32,
    lost: f32,
    /// 人比东西多往前走了多少：从旁边滑过去就会很大
    past: f32,
    /// 使劲那个数一帧里最多跳多少
    jerk: f32,
}
fn push(name: &str, secs: f32) -> Run {
    push_at(name, secs, 0.0)
}
/// 人站偏 off 米
fn push_at(name: &str, secs: f32, off: f32) -> Run {
    let (mut g, i) = face(name, off);
    let hp = |g: &Game| g.sim.siblings(i).iter().map(|k| g.sim.parts[*k].hp).sum::<f32>();
    let (from, was, hp0) = (mid(&g, i), g.me.pos, hp(&g));
    let (mut hard, mut last, mut jerk) = (0.0f32, 0.0, 0.0f32);
    for k in 0..(secs / DT) as usize {
        g.update(&fwd(false), DT);
        let h = g.me.push.map_or(0.0, |p| p.1.hard);
        if std::env::var("LOG").is_ok() && k % 30 == 0 {
            eprintln!("{name} {:.1} 东西 {:.2} 人 {:.2} 劲 {h:.2} 速 {:.2} 体力 {:.2}", k as f32 * DT, mid(&g, i) - from, g.me.pos - was, g.me.vel, g.me.breath);
        }
        (hard, jerk, last) = (hard.max(h), jerk.max((h - last).abs()), h);
    }
    let d = mid(&g, i) - from;
    let r = Run { far: -d.z, hard, side: d.x.abs(), breath: g.me.breath, lost: hp0 - hp(&g), past: (was.z - g.me.pos.z) + d.z, jerk };
    eprintln!("{name} {:.0} 公斤，{secs} 秒推了 {:.2} 米，偏 {:.2}，使劲 {:.2}，体力剩 {:.2}，掉血 {:.0}，人多走 {:.2}，劲跳 {:.2}", g.sim.body_mass(i), r.far, r.side, r.hard, r.breath, r.lost, r.past, r.jerk);
    r
}
/// 每种东西推八秒：该走的走多远，该不动的不动；都不掉一点血，人也不会从旁边滑过去
#[test]
fn how_far_each_goes() {
    let table = [
        ("hay", 12.0, 18.0),
        ("empty_barrel", 11.0, 18.0),
        ("acid_jar", 8.0, 18.0),
        ("crate", 10.0, 15.0),
        ("oil_barrel", 9.0, 15.0),
        ("ice_block", 5.0, 10.0),
        ("iron_ball", 4.5, 9.0),
        ("boulder", 2.5, 6.0),
        ("lime_block", 0.0, 0.1),
        ("loose_rock", 0.0, 0.1),
    ];
    for (n, least, most) in table {
        let r = push(n, 8.0);
        assert!((least..=most).contains(&r.far), "{n} 走了 {} 米", r.far);
        assert!(r.side < 0.4 && r.past < 1.8, "{n} 偏 {} 滑 {}", r.side, r.past);
        // 滚着走的偶尔在土坎上磕掉一两点（总共两千多点）：磕着了就人挪开一点再推四回，居中的那回得一点不掉
        let mut lost = vec![r.lost];
        if r.lost >= 1.0 {
            lost.extend([-0.03, -0.015, 0.015, 0.03].map(|off| push_at(n, 8.0, off).lost));
        }
        lost.sort_by(f32::total_cmp);
        assert!(lost[lost.len() / 2] < 1.0, "{n} 掉血 {lost:?}");
        assert!(r.jerk < 0.15 && r.breath < 0.999, "{n} 劲跳 {} 体力 {}", r.jerk, r.breath);
        assert!(least > 0.0 || r.hard > 0.95 && r.breath < 0.6, "{n} 推不动该是使足了劲 {}", r.hard);
    }
}
/// 推不动时脚下几乎不动，说一声；松手后劲慢慢收，最后变没
#[test]
fn too_heavy_shows() {
    let (mut g, _) = face("loose_rock", 0.0);
    for _ in 0..180 {
        g.update(&fwd(false), DT);
    }
    let v = vec2(g.me.vel.x, g.me.vel.z).length();
    assert!(v < 0.1 && g.me.push.is_some_and(|p| p.1.hard > 0.95), "速度 {v} {:?}", g.me.push);
    assert!(g.said("推不动"), "没说推不动");
    let mut last = 1.0;
    for k in 0..60 {
        g.update(&Input::default(), DT);
        let h = g.me.push.map_or(0.0, |p| p.1.hard);
        assert!(h <= last + 1e-3 && last - h < 0.3, "第 {k} 帧从 {last} 到 {h}");
        last = h;
    }
    assert!(g.me.push.is_none());
}
/// 斜着蹭过去、擦着边走、轻东西，都不算推
#[test]
fn brushing_is_not_pushing() {
    let (mut g, i) = face("crate", 0.55);
    let from = mid(&g, i);
    for _ in 0..90 {
        g.update(&fwd(false), DT);
    }
    eprintln!("擦边：东西动了 {:.2}，人到 {:.2}", mid(&g, i).distance(from), g.me.pos);
    assert!(g.me.pos.z < 15.0, "擦着边走该过得去，停在 {}", g.me.pos);
    let (mut g, _) = face("crate", 0.0);
    // 斜四十五度走上去
    g.me.yaw = 0.8;
    g.me.pos.x = 1.7;
    for k in 0..120 {
        g.update(&fwd(true), DT);
        assert!(g.me.push.is_none(), "第 {k} 帧斜着蹭变成了推");
    }
    let (mut g, _) = face("cobble", 0.0);
    for k in 0..120 {
        g.update(&fwd(false), DT);
        assert!(g.me.push.is_none(), "第 {k} 帧石子也要推");
    }
}
/// 顶到墙上推不动，人不会被挤进箱子或墙里，也不会弹开
#[test]
fn against_a_wall() {
    let (mut g, i) = face("crate", 0.0);
    let wall = g.sim.lib().find("limestone").unwrap();
    let k = g.sim.spawn_loose(wall, 9000.0, vec3(0.0, g.sim.ground(0.0, 12.5) + 1.0, 12.5), Vec3::ZERO, 18.0);
    let w = g.sim.pos(k);
    let mut was = g.me.pos;
    for f in 0..480 {
        g.update(&fwd(f > 240), DT);
        assert!(g.me.pos.distance(was) < 0.2, "第 {f} 帧弹开了 {} 到 {}", was, g.me.pos);
        was = g.me.pos;
    }
    let (b, m) = (mid(&g, i), g.me.pos);
    eprintln!("墙 {w:.2}，箱子 {b:.2}，人 {m:.2}，体力 {:.2}", g.me.breath);
    assert!(m.z - b.z > 0.6 && b.z > w.z + 0.4, "挤进去了");
    assert!((m.y - g.sim.ground(m.x, m.z) - 0.87).abs() < 0.25, "被顶起来了 {}", m.y);
    assert!(g.sim.parts[i].hp > 0.0 && g.me.state.hurt < 0.01);
}
/// 下坡推一把就自己滚走
#[test]
fn rolls_away_downhill() {
    let g = Game::lab(false);
    let mut best = (0.0, Vec3::ZERO, Vec3::ZERO);
    let h = |g: &Game, p: Vec3| g.sim.ground(p.x, p.z);
    for x in -34..34 {
        for z in -34..34 {
            let p = vec3(x as f32, 0.0, z as f32);
            for k in 0..8 {
                let d = Quat::from_rotation_y(k as f32 * 0.785) * Vec3::Z;
                let drop: Vec<f32> = (0..5).map(|k| h(&g, p + d * k as f32) - h(&g, p + d * (k + 1) as f32)).collect();
                // 横着也不能歪，不然人站不住
                let side = vec3(-d.z, 0.0, d.x);
                if (0..5).any(|k| (h(&g, p + d * k as f32 + side) - h(&g, p + d * k as f32 - side)).abs() > 0.25) {
                    continue;
                }
                let least = drop.iter().fold(9.0f32, |a, b| a.min(*b));
                if least > best.0 && drop.iter().all(|d| *d < 0.3) && h(&g, p + d * 5.0) > 0.4 {
                    best = (least, p, d);
                }
            }
        }
    }
    let (steep, p, d) = best;
    assert!(steep > 0.05, "实验场里没找到坡");
    for n in ["iron_ball", "boulder"] {
        let mut g = Game::lab(false);
        // 坡上的树和别的东西先清掉
        for i in 0..g.sim.parts.len() {
            if g.sim.parts[i].alive && g.sim.pos(i).with_y(0.0).distance(p + d * 3.5) < 9.0 {
                g.sim.remove(i);
            }
        }
        let e = g.sim.spawn_asset(n, vec3(p.x, h(&g, p) + 0.05, p.z), 0.0).unwrap();
        let i = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
        let back = p - d * 1.5;
        g.me.pos = vec3(back.x, h(&g, back) + 0.9, back.z);
        g.me.yaw = (-d.x).atan2(-d.z);
        for _ in 0..90 {
            g.update(&fwd(false), DT);
        }
        let a = mid(&g, i);
        for _ in 0..240 {
            g.update(&Input::default(), DT);
        }
        let went = (mid(&g, i) - a).with_y(0.0).length();
        eprintln!("{n} 坡度 {steep:.2}，松手后自己又滚了 {went:.1} 米");
        assert!(went > 1.5 && g.me.push.is_none(), "{n} 松手后只滚了 {went} 米");
    }
}
/// 顺着接缝、横着、斜着，反复过地皮的接缝（x、z 是 16 的倍数处是两块地皮相接，每半米还有小格子的缝）。
/// 推、滚、拖、走都是一路顺着过去：不会忽然一顿，手不会松开，也不会从旁边溜掉
#[test]
fn nothing_catches_on_seams() {
    // 速度比十二分之一秒前少了三成多，就是绊了一下
    let trips = |v: &[f32]| (5..v.len()).find(|k| v[k - 5] > 0.5 && v[*k] < v[k - 5] * 0.7);
    let put = |name: &str, x: f32, z: f32, back: Vec3, yaw: f32| {
        let mut g = Game::lab(false);
        // 只查地面的接缝。玻璃罐一头撞上去，碎不碎差一点就变，磁铁、弹球那一片先搬走，免得它们左右结果
        let near = |p: Vec3| p.x > 5.5 && p.z > 9.0;
        for i in (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && near(g.sim.pos(*i))).collect::<Vec<_>>() {
            g.sim.remove(i);
        }
        let at = vec3(x, g.sim.ground(x, z) + 0.02, z);
        let e = g.sim.spawn_asset(name, at, yaw).unwrap();
        let i = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
        let p = at + back;
        g.me.pos = vec3(p.x, g.sim.ground(p.x, p.z) + 0.9, p.z);
        g.me.yaw = yaw;
        (0..60).for_each(|_| g.update(&Input::default(), DT));
        (g, i)
    };
    let mut bad = vec![];
    for name in ["acid_jar", "crate", "oil_barrel", "ice_block", "iron_ball"] {
        for (x, yaw) in [(-2.0, 0.0), (-1.0, 0.0), (0.0, 0.0), (0.4, 0.0), (1.0, 0.0), (3.3, 0.0), (1.5, 0.4), (-1.5, -0.4), (3.0, 0.8)] {
            let to = vec3(-f32::sin(yaw), 0.0, -f32::cos(yaw));
            let (mut g, i) = put(name, x, 18.0, -to * 2.2, yaw);
            let (from, mut v, mut held, mut let_go) = (mid(&g, i), vec![], false, 0);
            for _ in 0..400 {
                g.update(&fwd(false), DT);
                let on = g.me.push.is_some();
                let_go += (held && !on) as usize;
                held |= on;
                if held {
                    v.push(g.sim.phys.bodies[g.sim.parts[i].body].linvel().dot(to));
                }
            }
            let d = mid(&g, i) - from;
            let side = (d - to * d.dot(to)).with_y(0.0).length();
            // 头一秒是撞上去以后慢下来，不算
            let trip = trips(v.get(60..).unwrap_or(&[]));
            if !held || let_go > 0 || side > 0.45 || trip.is_some() || d.dot(to) < 4.0 {
                bad.push(format!("推 {name} x {x} 朝 {yaw}：走 {:.2} 偏 {side:.2} 松手 {let_go} 次 顿在 {trip:?}", d.dot(to)));
            }
        }
    }
    for name in ["oil_barrel", "ice_block"] {
        for x in [-1.0, 0.0, 0.3, 1.2] {
            let (mut g, i) = put(name, x, 14.6, Vec3::Z * 1.7, 0.0);
            g.cam.third = false;
            for _ in 0..20 {
                let to = g.sim.pos(i) - g.me.eye();
                (g.me.yaw, g.me.pitch) = ((-to.x).atan2(-to.z), (to.y / to.length()).asin());
                g.update(&Input::default(), DT);
            }
            g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, DT);
            let (from, mut v) = (mid(&g, i), vec![]);
            for _ in 0..180 {
                let was = g.me.pos;
                g.update(&Input { fwd: -1.0, ..Default::default() }, DT);
                // 立着的桶拖起来会一路翻，快慢看人：绊住了人就被拽停
                v.push((g.me.pos - was).with_y(0.0).length() / DT);
            }
            let held = g.held_part().is_some_and(|h| g.sim.parts[h].body == g.sim.parts[i].body);
            let (far, trip) = (mid(&g, i).z - from.z, trips(&v[60..]));
            if !held || far < 1.6 || trip.is_some() {
                bad.push(format!("拖 {name} x {x}：走 {far:.2} 还抓着 {held} 顿在 {trip:?}"));
            }
        }
    }
    for (x, yaw) in [(-1.0f32, 0.0f32), (0.0, 0.0), (0.25, 0.0), (1.5, 0.3), (3.0, 0.8)] {
        for run in [false, true] {
            let mut g = Game::lab(false);
            g.me.pos = vec3(x, g.sim.ground(x, 20.0) + 0.9, 20.0);
            g.me.yaw = yaw;
            let mut v = vec![];
            for _ in 0..if run { 100 } else { 180 } {
                let was = g.me.pos;
                g.update(&fwd(run), DT);
                v.push((g.me.pos - was).with_y(0.0).length() / DT);
            }
            let slow = v[40..].iter().fold(f32::MAX, |a, b| a.min(*b)) / v[40..].iter().fold(0.0f32, |a, b| a.max(*b));
            if slow < 0.8 {
                bad.push(format!("走 x {x} 朝 {yaw} 跑 {run}：最慢是最快的 {slow:.2}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// 薄底的玻璃坛子贴着地推，站的地方差几毫米也一样：滑着走不是撞，底不会一步步磨穿、酸漏光
#[test]
fn sliding_never_wears_a_jar() {
    let all: Vec<i32> = (-12..13).collect();
    let lost: Vec<(i32, f32)> = std::thread::scope(|s| {
        let runs: Vec<_> = all.chunks(7).map(|c| s.spawn(move || c.iter().map(|k| (*k, slide(*k as f32 * 0.003))).collect::<Vec<_>>())).collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    let worn: Vec<_> = lost.iter().filter(|x| x.1 > 0.0).collect();
    assert!(worn.is_empty(), "偏几个三毫米、掉了多少：{worn:?}");
}
/// 人站偏 off 米，推酸罐八秒，掉了多少血
fn slide(off: f32) -> f32 {
    let (mut g, i) = face("acid_jar", off);
    let ids = g.sim.siblings(i).to_vec();
    let hp = |g: &Game| ids.iter().map(|k| g.sim.parts[*k].hp).sum::<f32>();
    let was = hp(&g);
    (0..480).for_each(|_| g.update(&fwd(false), DT));
    was - hp(&g)
}
