//! 人物动作：从画出来的身体上量，脚有没有打滑、落地有没有缓冲、手有没有够到东西。
use engine::base::math::*;
use engine::view::render::Extra;
use lulu::game::{Game, Input};
use lulu::hero::brick::{BOOT, HATS, PALM, SOLE, WEAR};
use lulu::hero::{Act, Beat, Deed, Hero, Look, Plight, Push};

const DT: f32 = 1.0 / 60.0;

fn lab() -> Game {
    let mut g = Game::lab(false);
    g.me.pos = vec3(4.0, g.sim.ground(4.0, 12.0) + 0.95, 12.0);
    g.cam.pivot = g.me.pos.y;
    for _ in 0..40 {
        g.update(&Input::default(), DT);
    }
    g
}
/// 画出来的两只靴子的前脚掌
fn soles(body: &[Extra]) -> Vec<Vec3> {
    let boots = body.iter().filter(|e| e.kind == 0 && (e.size - BOOT).length() < 1e-4);
    boots.map(|e| e.pos + e.rot * SOLE).collect()
}
fn go(fwd: f32, side: f32, run: bool) -> Input {
    Input { fwd, side, run, ..Default::default() }
}
#[test]
fn planted_feet_do_not_slide() {
    let script = [
        ("走", go(1.0, 0.0, false), 90),
        ("停", go(0.0, 0.0, false), 40),
        ("跑", go(1.0, 0.0, true), 90),
        ("急停", go(0.0, 0.0, false), 40),
        ("起跑", go(-1.0, 0.0, true), 40),
        ("掉头", go(1.0, 0.0, true), 40),
        ("横走", go(0.0, 1.0, false), 60),
        ("斜跑", go(1.0, -1.0, true), 60),
        ("站定", go(0.0, 0.0, false), 60),
    ];
    let mut g = lab();
    let mut last: Option<(Vec<Vec3>, [bool; 2])> = None;
    for (name, i, n) in script {
        let (mut slid, mut worst, mut stood, mut both) = (0.0f32, 0.0f32, 0, 0);
        let start = g.me.pos;
        for _ in 0..n {
            g.update(&i, DT);
            let s = soles(&g.me.body);
            assert_eq!(s.len(), 2);
            let down = g.me.hero.gait.feet.map(|f| f.down);
            if let Some((p, was)) = &last {
                for k in 0..2 {
                    if down[k] && was[k] {
                        let d = s[k] - p[k];
                        let d = vec2(d.x, d.z).length();
                        slid += d;
                        worst = worst.max(d);
                        stood += 1;
                    }
                }
            }
            both += (down == [true; 2]) as i32;
            for (k, p) in s.iter().enumerate() {
                let h = g.sim.ground(p.x, p.z);
                assert!(p.y > h - 0.05, "{name}：脚 {k} 陷进地里 {:.3}", h - p.y);
                assert!(!down[k] || p.y < h + 0.07, "{name}：踩着的脚 {k} 悬空 {:.3}", p.y - h);
            }
            last = Some((s, down));
        }
        let far = g.me.pos.distance(start);
        println!("{name}：走了 {far:.2} 米，踩住 {stood} 次，滑了 {:.1} 厘米，一帧最多 {:.2} 厘米，双脚着地 {both} 帧", slid * 100.0, worst * 100.0);
        assert!(slid < 0.02 * far + 0.10, "{name}：脚在打滑，一共 {slid:.2} 米");
    }
    let f = &g.me.hero.gait.feet;
    assert!(f[0].down && f[1].down, "站定以后脚还悬着");
    assert!(f[0].at.distance(f[1].at) < 0.45, "站定以后两脚还叉着");
}
/// 站在东西上，靴子在台面上，不陷进去；走下来以后回到地面
#[test]
fn boots_rest_on_things() {
    let mut g = lab();
    let at = vec3(4.0, 0.0, 8.0);
    let floor = g.sim.ground(at.x, at.z);
    g.sim.spawn_asset("crate", at + Vec3::Y * floor, 0.0).unwrap();
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    g.me.pos = at + Vec3::Y * (floor + 2.2);
    for _ in 0..120 {
        g.update(&Input::default(), DT);
    }
    let top = g.sim.ray(at + Vec3::Y * (floor + 1.8), Vec3::NEG_Y, 3.0).unwrap().1.y;
    let check = |g: &Game, want: f32, why: &str| {
        assert_eq!(soles(&g.me.body).len(), 2);
        for p in soles(&g.me.body) {
            println!("{why}：靴底 {:.3}，台面 {want:.3}", p.y);
            assert!((p.y - want).abs() < 0.04, "{why}：靴底离台面 {:.3} 米", p.y - want);
        }
    };
    assert!(top > floor + 0.2, "没站到东西上");
    check(&g, top, "站在箱子上");
    for _ in 0..50 {
        g.update(&go(1.0, 0.0, false), DT);
    }
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    for p in soles(&g.me.body) {
        let h = g.sim.ground(p.x, p.z);
        assert!((p.y - h).abs() < 0.05, "走下来以后靴底离地 {:.3} 米", p.y - h);
    }
}
#[test]
fn steps_take_turns() {
    let mut h = Hero::new();
    let (mut feet, mut hits) = (Vec3::ZERO, vec![]);
    for n in 0..240 {
        let v = 6.4 * (n as f32 / 12.0).min(1.0);
        feet.z -= v * DT;
        h.update(&act(feet, vec3(0.0, 0.0, -v)), DT);
        hits.extend(h.beats.drain(..).filter_map(|b| if let Beat::Step { foot, .. } = b { Some((n, foot)) } else { None }));
    }
    println!("{hits:?}");
    assert!(hits.windows(2).all(|w| w[0].1 != w[1].1), "同一只脚连踩两步");
    // 跑起来以后步子均匀
    let gaps: Vec<i32> = hits.windows(2).skip(4).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 2, "步子忽快忽慢 {gaps:?}");
}
fn act(feet: Vec3, vel: Vec3) -> Act {
    Act {
        feet,
        vel,
        grounded: true,
        swim: false,
        look_yaw: 0.0,
        pitch: 0.0,
        tool: 0,
        using: false,
        swing: 1.0,
        held: None,
        grip: None,
        wield: false,
        load: 0.0,
        target: vec3(0.0, 1.4, -3.0),
        glide: false,
        climb: false,
        wall: None,
        brake: None,
        push: None,
        plight: Plight::default(),
        deed: None,
    }
}
#[test]
fn landing_is_cushioned() {
    let drop = |fall: f32| {
        let mut h = Hero::new();
        for _ in 0..30 {
            h.update(&Act { grounded: false, ..act(Vec3::ZERO, vec3(0.0, -fall, 0.0)) }, DT);
        }
        let mut deep = vec![];
        for _ in 0..90 {
            h.update(&act(Vec3::ZERO, Vec3::ZERO), DT);
            deep.push(h.dip());
        }
        let at = (0..90).max_by(|a, b| deep[*a].total_cmp(&deep[*b])).unwrap();
        (deep[at], at, deep[89])
    };
    let (low, high) = (drop(5.0), drop(9.0));
    println!("从低处落下 {low:?}，从高处落下 {high:?}");
    assert!(low.0 > 0.08 && high.0 > low.0 * 1.4, "落得越快该蹲得越深");
    assert!((3..14).contains(&low.1), "该先压下去再站起来");
    assert!(low.2.abs() < 0.01 && high.2.abs() < 0.01, "没有站回来");
}
#[test]
fn hammer_goes_back_then_down() {
    let mut h = Hero::new();
    let flat = |_: f32, _: f32| 0.0;
    let rest = Act { tool: 1, ..act(Vec3::ZERO, Vec3::ZERO) };
    for _ in 0..30 {
        h.update(&rest, DT);
        h.build(&rest, flat, false);
    }
    let mut path = vec![];
    for n in 0..60 {
        let s = n as f32 * DT * 2.6;
        let a = Act { using: s < 1.0, swing: s.min(1.0), tool: 1, ..act(Vec3::ZERO, Vec3::ZERO) };
        h.update(&a, DT);
        h.build(&a, flat, false);
        path.push((s, h.tip));
    }
    let at = |t: f32| path.iter().min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())).unwrap().1;
    println!("举起 {:?} 砸中 {:?} 收回 {:?}", at(0.26), at(0.50), at(2.0));
    assert!(at(0.26).y > 1.7 && at(0.26).z > 0.1, "锤子没举到脑后");
    assert!(at(0.50).y < 1.4 && at(0.50).z < -0.7, "砸中的时刻锤头不在身前");
    // 锤头每帧都连着走，不瞬移
    for w in path.windows(2) {
        assert!(w[0].1.distance(w[1].1) < 0.75, "锤头跳了一下 {w:?}");
    }
}
#[test]
fn palms_touch_what_they_can_reach() {
    let flat = |_: f32, _: f32| 0.0;
    let hands = |z: f32| {
        let mut h = Hero::new();
        let (mid, half) = (vec3(0.0, 1.1, z), Vec3::splat(0.3));
        let a = Act { held: Some(vec3(0.0, 1.1, z + 0.3)), grip: Some((mid, Quat::IDENTITY, half)), load: 15.0, ..act(Vec3::ZERO, Vec3::ZERO) };
        let mut body = vec![];
        for _ in 0..90 {
            h.update(&a, DT);
            body = h.build(&a, flat, false);
        }
        let palms = body.iter().filter(|e| e.kind == 0 && (e.size - PALM).length() < 1e-5);
        palms.map(|e| ((e.pos - mid).abs() - half).max(Vec3::ZERO).length()).collect::<Vec<_>>()
    };
    let (near, far) = (hands(-0.70), hands(-1.6));
    println!("手到箱子的距离：近处 {near:?}，远处 {far:?}");
    assert!(near.len() == 2 && near.iter().all(|d| *d < 0.08), "够得着却没贴住");
    assert!(far.iter().all(|d| *d > 0.3), "远处的箱子不可能摸到");
}
/// 内容里每个人的长相都认得出来：词没写错，彼此不重样，零件不多到拖慢画面
#[test]
fn everyone_has_a_face() {
    let g = lab();
    let mut seen = vec![];
    let mut most = 0;
    for d in g.sim.pg.defs("npc").filter(|d| d.num("beast", 0.0) == 0.0) {
        let (hat, wear) = (d.str("hat"), d.str("wear"));
        assert!(HATS.contains(&hat), "{}：没有这种帽子 {hat}", d.title);
        assert!(!wear.is_empty(), "{}：没有写 wear", d.title);
        for w in wear.split_whitespace() {
            assert!(WEAR.contains(&w), "{}：没有这种打扮 {w}", d.title);
        }
        assert!(!seen.contains(&(hat, wear)), "{} 和别人长得一样", d.title);
        seen.push((hat, wear));
        let mut h = Hero::new();
        h.look = Look::of(d);
        let a = act(Vec3::ZERO, Vec3::ZERO);
        h.update(&a, DT);
        most = most.max(h.build(&a, |_, _| 0.0, false).len());
    }
    println!("{} 个人，零件最多 {most} 个", seen.len());
    assert!(seen.len() >= 12 && most < 140);
}
/// 每种动物拼出来都是积木：脚踩在地上，最高最低都对得上个头，每种长得不一样
#[test]
fn animals_are_bricks() {
    let g = lab();
    let feet = vec3(3.0, 1.0, 2.0);
    let mut seen: Vec<(String, usize)> = vec![];
    for k in &g.wild.kinds {
        let s = lulu::hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
        let make = |phase, speed, head, far| {
            let mut out = vec![];
            lulu::hero::beast(&s, feet, 0.7, phase, speed, head, 0.0, far, &mut out);
            out
        };
        // 零件最低的一点：方块按八个角算，圆柱按外接方块算
        let low = |v: &[Extra]| {
            let y = |e: &Extra| {
                let m = Mat3::from_quat(e.rot);
                e.pos.y - m.x_axis.y.abs() * e.size.x - m.y_axis.y.abs() * e.size.y - m.z_axis.y.abs() * e.size.z
            };
            v.iter().map(y).fold(f32::MAX, f32::min) - feet.y
        };
        let near = make(0.0, 0.0, 1.0, false);
        let sole = low(&near);
        println!("{} 零件 {}，远处 {}，脚底离地 {sole:.3}", k.name, near.len(), make(0.0, 0.0, 1.0, true).len());
        assert!(near.iter().all(|e| e.look == 11 && e.kind < 2 && e.pos.is_finite() && e.rot.is_finite()), "{} 有不是积木的零件", k.name);
        assert!(sole.abs() < 0.03, "{} 的脚没踩在地上 {sole}", k.name);
        assert!(near.len() <= 64 && make(0.0, 0.0, 1.0, true).len() * 2 < near.len(), "{} 零件太多", k.name);
        for i in 0..12 {
            for (speed, head) in [(1.0, 0.0), (7.0, 0.7)] {
                let l = low(&make(i as f32 / 12.0, speed, head, false));
                assert!(l > -0.09, "{} 动起来陷进地里 {l}", k.name);
            }
        }
        seen.push((k.name.clone(), near.len()));
    }
    assert!(seen.len() >= 7);
}
/// 屏幕比世界快的时候，飞着的东西每帧走得一样远；被搬走的不从半路划过去
#[test]
fn things_move_evenly_between_steps() {
    let mut g = lab();
    let wood = g.sim.lib().find("wood").unwrap();
    let at = g.me.pos + vec3(0.0, 30.0, 0.0);
    let i = g.sim.spawn_loose(wood, 2.0, at, vec3(4.0, 6.0, 0.0), 20.0);
    let (mut seen, mut real) = (vec![], vec![]);
    for _ in 0..144 {
        g.update(&Input::default(), 1.0 / 144.0);
        seen.push(g.sim.seen(i).translation.x);
        real.push(g.sim.pos(i).x);
    }
    let uneven = |v: &[f32]| {
        let d: Vec<f32> = v[10..].windows(2).map(|w| w[1] - w[0]).collect();
        let m = d.iter().sum::<f32>() / d.len() as f32;
        d.iter().map(|x| (x - m).abs() / m).fold(0.0, f32::max)
    };
    println!("每帧走的距离最多差：画出来的 {:.1}%，世界里的 {:.1}%", uneven(&seen) * 100.0, uneven(&real) * 100.0);
    assert!(uneven(&seen) < 0.03 && uneven(&real) > 0.9);
    // 画的位置最多落后一步
    assert!(seen.iter().zip(&real).all(|(s, r)| (s - r).abs() < 4.2 * DT));
    // 一帧就走满一步时，画的就是最新的位置
    g.update(&Input::default(), DT);
    assert_eq!(g.sim.seen(i).translation, g.sim.pos(i));
    let b = g.sim.parts[i].body;
    let far = g.sim.phys.bodies[b].translation() + vec3(20.0, 0.0, 0.0);
    for _ in 0..10 {
        g.sim.phys.bodies[b].set_translation(far, true);
        g.update(&Input::default(), 1.0 / 144.0);
        assert!(g.sim.seen(i).translation.distance(far) < 1.0, "从半路划过去了");
    }
}
/// 起跳先沉一下再蹬直，不等人：身体第一帧就离地；跑着跳两脚劈开，原地跳并着
#[test]
fn jumps_coil_and_stretch() {
    let jump = |v: f32| {
        let mut h = Hero::new();
        let mut at = Vec3::ZERO;
        let flat = |_: f32, _: f32| 0.0;
        for _ in 0..60 {
            at.z -= v * DT;
            h.update(&act(at, vec3(0.0, 0.0, -v)), DT);
        }
        // 腰带离脚底多高：最宽的那条皮带认得出来
        let tall = |b: &[Extra]| {
            let belt = b.iter().filter(|e| (e.size - vec3(0.190, 0.024, 0.117)).length() < 1e-4).map(|e| e.pos.y).next().unwrap();
            belt - soles(b).iter().map(|p| p.y).fold(f32::MAX, f32::min)
        };
        let a = act(at, vec3(0.0, 0.0, -v));
        let stand = tall(&h.build(&a, flat, false));
        let (mut up, mut path, mut wide) = (5.2f32, vec![], 0.0f32);
        while at.y >= 0.0 {
            up -= if up > 0.0 { 13.0 } else { 18.0 } * DT;
            at += vec3(0.0, up, -v) * DT;
            let a = Act { grounded: false, ..act(at, vec3(0.0, up, -v)) };
            h.update(&a, DT);
            let b = h.build(&a, flat, false);
            path.push(tall(&b));
            let s = soles(&b);
            wide = wide.max((s[0].z - s[1].z).abs());
        }
        (stand, path, wide)
    };
    let (stand, path, near) = jump(0.0);
    let (_, _, far) = jump(6.4);
    let low = path[..5].iter().fold(f32::MAX, |a, b| a.min(*b));
    let high = path[5..14].iter().fold(0.0f32, |a, b| a.max(*b));
    println!("站着 {stand:.2}，蹲到 {low:.2}，蹬直 {high:.2}，两脚前后：原地跳 {near:.2}，跑着跳 {far:.2}");
    assert!(low < stand - 0.05 && high > stand + 0.03, "没有先蹲再蹬");
    assert!(path[8..].iter().all(|t| *t > stand - 0.14), "空中缩着腿");
    assert!(near < 0.35 && far > 0.6, "原地跳和跑着跳没有区别");
}
/// 跑着往回拉：先刹住，半秒内转完；站着看别处：看一点只动头，看多了脚才跟
#[test]
fn turns_start_from_the_feet_up() {
    let mut h = Hero::new();
    let (mut at, mut v) = (Vec3::ZERO, -6.4f32);
    for _ in 0..60 {
        at.z += v * DT;
        h.update(&act(at, vec3(0.0, 0.0, v)), DT);
    }
    let mut yaw = vec![];
    for _ in 0..36 {
        v += (6.4 - v) * (1.0 - (-DT * 11.0).exp());
        at.z += v * DT;
        h.update(&act(at, vec3(0.0, 0.0, v)), DT);
        yaw.push(h.yaw.abs());
    }
    println!("掉头 {yaw:.1?}");
    assert!(yaw[7] < 0.6 && yaw[29] > 2.7, "没有先刹住，或者转得太慢");
    let look = |to: f32| {
        let mut h = Hero::new();
        let a = Act { look_yaw: to, ..act(Vec3::ZERO, Vec3::ZERO) };
        for _ in 0..90 {
            h.update(&a, DT);
        }
        h.yaw
    };
    println!("看偏 0.8 身子转 {:.2}，看偏 1.6 转 {:.2}", look(0.8), look(1.6));
    assert!(look(0.8).abs() < 0.01 && look(1.6) > 1.3);
}
/// 量画出来的零件：点 p 在哪块积木里（圆柱按圆算，球按球算）
fn filled(b: &[Extra], p: Vec3) -> bool {
    b.iter().any(|e| {
        let l = e.rot.inverse() * (p - e.pos) / e.size;
        match e.kind {
            0 => l.abs().max_element() <= 1.0,
            1 => l.y.abs() <= 1.0 && l.x.hypot(l.z) <= 1.0,
            _ => l.length() <= 1.0,
        }
    })
}
fn part(b: &[Extra], size: Vec3) -> &Extra {
    b.iter().find(|e| e.kind == 0 && (e.size - size).length() < 1e-4).unwrap()
}
const BELT: Vec3 = vec3(0.190, 0.024, 0.117);
const HIPS: Vec3 = vec3(0.176, 0.062, 0.100);
/// 从视线方向看过去，让 h 按 v 跑 n 帧，每帧把身体交给 see
fn play(h: &mut Hero, at: &mut Vec3, n: usize, mut a: impl FnMut(usize) -> Act, mut see: impl FnMut(&Hero, &[Extra], Vec3)) {
    for k in 0..n {
        let mut a = a(k);
        *at += a.vel * DT;
        a.feet = *at;
        a.target += *at;
        h.update(&a, DT);
        let b = h.build(&a, |_, _| 0.0, false);
        see(h, &b, *at);
    }
}
/// 跑着喷火：胯照样跟着步子扭，胸口和火杖是稳的；空手跑时肩膀才甩开
#[test]
fn hands_stay_steady_while_legs_run() {
    let run = |tool: usize, using: bool| {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        let (mut chest, mut hips, mut tip, mut head) = (vec![], vec![], vec![], vec![]);
        play(&mut h, &mut at, 150, |_| Act { tool, using, ..act(Vec3::ZERO, vec3(0.0, 0.0, -7.0)) }, |h, b, at| {
            let yaw = |e: &Extra| {
                let x = e.rot * Vec3::X;
                (-x.z).atan2(x.x)
            };
            chest.push(yaw(part(b, BELT)));
            hips.push(yaw(part(b, HIPS)));
            tip.push(h.tip.y);
            head.push(part(b, BELT).pos.y - at.y);
        });
        [chest, hips, tip, head].map(|v| {
            let v = &v[60..];
            v.iter().fold(f32::MIN, |a, b| a.max(*b)) - v.iter().fold(f32::MAX, |a, b| a.min(*b))
        })
    };
    let ([free, ..], [busy, hips, tip, bob]) = (run(0, false), run(2, true));
    println!("胸口左右扭：空手 {free:.2}，喷火 {busy:.2}；喷火时胯扭 {hips:.2}，身子颠 {bob:.3} 米，杖头颠 {tip:.3} 米");
    assert!(free > 0.7 && busy < free * 0.35, "手上有活时胸口还跟着步子甩");
    assert!(hips > 0.2, "腿和胯不动了");
    assert!(tip < bob * 0.75, "杖头跟着身子一起颠");
}
/// 跑着抡锤：两条腿照常一步接一步，锤子照样抡到位
#[test]
fn hammer_swings_on_the_run() {
    let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
    let v = vec3(0.0, 0.0, -7.0);
    play(&mut h, &mut at, 60, |_| Act { tool: 1, ..act(Vec3::ZERO, v) }, |_, _, _| {});
    h.beats.clear();
    let (mut top, mut low, mut path) = (0.0f32, 0.0f32, vec![]);
    play(&mut h, &mut at, 60, |n| {
        let s = n as f32 * DT * 2.6;
        Act { tool: 1, using: s < 0.6, swing: s.min(1.0), ..act(Vec3::ZERO, v) }
    }, |h, _, at| {
        let t = h.tip - at;
        (top, low) = (top.max(t.y), low.min(t.z));
        path.push(t);
    });
    let steps: Vec<usize> = h.beats.iter().filter_map(|b| if let Beat::Step { foot, .. } = b { Some(*foot) } else { None }).collect();
    println!("锤头最高 {top:.2}，最靠前 {low:.2}，这一秒迈了 {steps:?}");
    assert!(top > 1.7 && low < -0.7, "跑着抡不到位");
    assert!(steps.len() >= 4 && steps.windows(2).all(|w| w[0] != w[1]), "抡锤时步子乱了");
    assert!(path.windows(2).all(|w| w[0].distance(w[1]) < 0.75), "锤头跳了一下");
}
/// 高速掉头：刹住时一只脚伸在身子前面顶着，上身往后坐，踩住的脚不滑；刹完马上转身，不多等
#[test]
fn braking_leans_back_on_a_planted_foot() {
    for v0 in [5.5f32, 7.0, 8.4] {
        for start in 60..76 {
            let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
            play(&mut h, &mut at, start, |_| act(Vec3::ZERO, vec3(0.0, 0.0, -v0)), |_, _, _| {});
            let n = (v0 / 45.0 / DT) as usize;
            let (mut front, mut lean, mut slid, mut last) = (0.0f32, 0.0f32, 0.0f32, None);
            play(&mut h, &mut at, n, |k| {
                let v = v0 - 45.0 * DT * (k + 1) as f32;
                Act { brake: Some(1.0 - v / v0), ..act(Vec3::ZERO, vec3(0.0, 0.0, -v)) }
            }, |h, b, at| {
                let s = soles(b);
                let down = h.gait.feet.map(|f| f.down);
                if let Some((p, was)) = &last {
                    let (p, was): (&Vec<Vec3>, &[bool; 2]) = (p, was);
                    for k in 0..2 {
                        if down[k] && was[k] {
                            slid += vec2(s[k].x - p[k].x, s[k].z - p[k].z).length();
                        }
                    }
                }
                front = (0..2).filter(|k| down[*k]).map(|k| at.z - s[k].z).fold(-1.0, f32::max);
                lean = (part(b, BELT).rot * Vec3::Y).z;
                last = Some((s, down));
            });
            if start == 60 {
                println!("{v0} 米每秒：刹停时前脚在身前 {front:.2} 米，上身后仰 {lean:.2}，踩住的脚滑了 {:.1} 厘米", slid * 100.0);
            }
            assert!(front > 0.10, "{v0} 第 {start} 帧：没有脚顶在前面 {front:.2}");
            assert!(lean > 0.12, "{v0} 第 {start} 帧：身子没往后坐 {lean:.2}");
            assert!(slid < 0.05, "{v0} 第 {start} 帧：脚在滑 {slid:.2}");
            let (mut v, mut frames) = (0.0f32, 0);
            play(&mut h, &mut at, 40, |_| {
                v += (v0 - v) * (1.0 - (-DT * 11.0f32).exp());
                act(Vec3::ZERO, vec3(0.0, 0.0, v))
            }, |h, _, _| frames += (h.yaw.abs() < 2.8) as i32);
            assert!(frames <= 20, "{v0}：刹完以后转身太慢，用了 {frames} 帧");
        }
    }
}
/// 弯腰、迈腿、抡锤时，腰里填得满满的，看不到缝
#[test]
fn joints_have_no_gaps() {
    let mut worst = 0.0f32;
    for (v, tool) in [(0.0f32, 1usize), (4.2, 1), (7.0, 1), (7.0, 2), (0.0, 0)] {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        play(&mut h, &mut at, 160, |n| {
            let s = ((n % 60) as f32 * DT * 2.6).min(1.0);
            let up = if tool == 0 && n > 60 { -6.0 } else { 0.0 };
            Act { tool, using: tool > 0 && n > 40, swing: if tool == 1 && n > 60 { s } else { 1.0 }, grounded: up == 0.0 || n > 80, ..act(Vec3::ZERO, vec3(0.0, 0.0, -v)) }
        }, |_, b, _| {
            let (belt, hips) = (part(b, BELT), part(b, HIPS));
            // 后腰、前腰、两侧各找几个点：皮带底边和胯顶边之间的中点
            for (x, z) in [(0.0, 0.8), (0.7, 0.8), (-0.7, 0.8), (0.0, -0.8), (0.7, -0.8), (-0.7, -0.8), (0.8, 0.0), (-0.8, 0.0)] {
                let a = belt.pos + belt.rot * (BELT * vec3(x, -1.0, z));
                let c = hips.pos + hips.rot * (HIPS * vec3(x, 1.0, z));
                worst = worst.max(a.distance(c));
                for t in [0.25, 0.5, 0.75] {
                    // 往里两厘米半还是空的，才看得出是缝
                    let p = a.lerp(c, t);
                    let deep = (hips.pos - p).normalize() * 0.025;
                    assert!(filled(b, p + deep), "速度 {v} 工具 {tool}：腰里有缝，张开 {:.3} 米，{x} {z} 在胯的 {}", a.distance(c), hips.rot.inverse() * (p - hips.pos));
                }
            }
        });
    }
    println!("皮带和胯最多张开 {worst:.3} 米，中间都填满了");
}
/// 村民用的是同一套身体，高矮不同，走起来踩住的脚一样不滑，停下来站得稳
#[test]
fn villagers_walk_without_sliding() {
    let g = lab();
    for d in g.sim.pg.defs("npc").filter(|d| d.num("beast", 0.0) == 0.0) {
        let mut h = Hero::new();
        h.look = Look::of(d);
        let k = h.look.size;
        let (mut at, mut slid, mut last) = (Vec3::ZERO, 0.0f32, None::<([bool; 2], Vec<Vec3>)>);
        play(&mut h, &mut at, 200, |n| act(Vec3::ZERO, vec3(0.0, 0.0, if n < 130 { -1.6 } else { 0.0 })), |h, b, _| {
            let boots = b.iter().filter(|e| e.kind == 0 && (e.size - BOOT * k).length() < 1e-4);
            let s: Vec<Vec3> = boots.map(|e| e.pos + e.rot * SOLE * k).collect();
            let down = h.gait.feet.map(|f| f.down);
            assert!(s.len() == 2 && s.iter().all(|p| p.y > -0.05), "{}：脚陷进地里", d.title);
            if let Some((was, p)) = &last {
                for i in 0..2 {
                    if down[i] && was[i] {
                        slid += vec2(s[i].x - p[i].x, s[i].z - p[i].z).length();
                    }
                }
            }
            last = Some((down, s));
        });
        let (down, s) = last.unwrap();
        assert!(slid < 0.05, "{}：脚滑了 {slid:.2} 米", d.title);
        assert!(down == [true; 2] && s[0].distance(s[1]) < 0.45, "{}：没站稳", d.title);
    }
}
/// 站着，身上是这种状况
fn sick(p: Plight) -> Act {
    Act { plight: p, ..act(Vec3::ZERO, Vec3::ZERO) }
}
fn plights() -> [(&'static str, Plight); 8] {
    let o = Plight::default();
    [
        ("着火", Plight { burn: 1.0, ..o }),
        ("湿", Plight { wet: 1.0, ..o }),
        ("冷", Plight { cold: 1.0, ..o }),
        ("热", Plight { hot: 1.0, ..o }),
        ("触电", Plight { shock: 1.0, ..o }),
        ("呛烟", Plight { choke: 1.0, ..o }),
        ("受伤", Plight { hurt: 0.9, ..o }),
        ("全都有", Plight { burn: 1.0, wet: 1.0, cold: 1.0, hot: 1.0, shock: 1.0, choke: 1.0, hurt: 0.9 }),
    ]
}
/// 每种状况都有自己的样子和声音；没事的时候和从前一模一样；好了以后恢复原样
#[test]
fn plights_show_and_go_away() {
    let look = |p: Plight, h: &mut Hero, n: usize| {
        let (mut at, mut last, mut beats) = (Vec3::ZERO, vec![], vec![]);
        play(h, &mut at, n, |_| sick(p), |_, b, _| last = b.to_vec());
        beats.append(&mut h.beats);
        (last, beats)
    };
    let (well, quiet) = look(Plight::default(), &mut Hero::new(), 120);
    assert!(!quiet.iter().any(Beat::ailing), "没事也出声");
    assert!(well.iter().all(|e| e.wet == 0.0 && e.char == 0.0 && e.look < 32 && e.t == 20.0));
    let arms = |b: &[Extra]| b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos).collect::<Vec<_>>();
    for (name, p) in plights() {
        let mut h = Hero::new();
        let (b, beats) = look(p, &mut h, 200);
        assert!(b.iter().all(|e| e.pos.is_finite() && e.rot.is_finite() && e.size.is_finite()), "{name}：身体算坏了");
        let heard = beats.iter().filter(|b| b.ailing()).count();
        let moved = arms(&b).iter().zip(arms(&well)).map(|(a, b)| a.distance(b)).fold(0.0, f32::max);
        let feet = soles(&b).iter().zip(soles(&well)).map(|(a, b)| a.distance(b)).fold(0.0, f32::max);
        println!("{name}：出声 {heard} 次，手挪了 {moved:.2} 米，脚挪了 {feet:.3} 米，多了 {} 件", b.len() - well.len());
        assert!(heard > 0, "{name}：听不见");
        assert!(feet < 0.02, "{name}：脚跟着抖，人会显得在滑");
        assert!(moved > 0.05 || name == "热", "{name}：看不出动作");
        // 好了：一分钟后和没事的人一样
        let (b, _) = look(Plight::default(), &mut h, 3600);
        assert_eq!(b.len(), well.len(), "{name}：好了以后身上还留着东西");
        assert!(b.iter().all(|e| e.wet < 0.01 && e.char < 0.05 && e.look < 32 && e.t > 19.5), "{name}：好不干净");
    }
}
/// 手上有活时，身上再难受也不影响准头：杖头几乎不动，锤子照样抡到位
#[test]
fn plights_do_not_spoil_the_aim() {
    let tip = |p: Plight| {
        let (mut h, mut at, mut v) = (Hero::new(), Vec3::ZERO, vec![]);
        play(&mut h, &mut at, 120, |_| Act { tool: 2, using: true, ..sick(p) }, |h, _, _| v.push(h.tip));
        v.split_off(60)
    };
    let well = tip(Plight::default());
    for (name, p) in plights() {
        let off = tip(p).iter().zip(&well).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
        println!("{name}：杖头偏了 {off:.3} 米");
        assert!(off < 0.10, "{name}：举着火杖抖得太厉害");
    }
}
/// 难受着走、跑，身子只比平常多抖一点，没有哪一帧突然跳一下
#[test]
fn plights_move_smoothly() {
    let jump = |p: Plight, v: f32| {
        let (mut h, mut at, mut last, mut worst, mut n) = (Hero::new(), Vec3::ZERO, None::<Vec3>, 0.0f32, 0);
        play(&mut h, &mut at, 260, |_| Act { plight: p, ..act(Vec3::ZERO, vec3(0.0, 0.0, -v)) }, |_, b, at| {
            let belt = part(b, BELT).pos - at;
            n += 1;
            if let (Some(l), true) = (last, n > 60) {
                worst = worst.max(l.distance(belt));
            }
            last = Some(belt);
        });
        worst
    };
    for v in [0.0f32, 2.4, 7.0] {
        let well = jump(Plight::default(), v);
        for (name, p) in plights() {
            let sick = jump(p, v);
            println!("{name} 速度 {v}：腰一帧最多挪 {sick:.3} 米，平常 {well:.3}");
            assert!(sick < well + 0.025, "{name}：身子一跳一跳");
        }
    }
}
/// 身体最低的地方离地多高
fn lowest(b: &[Extra]) -> f32 {
    b.iter().map(|e| {
        let m = Mat3::from_quat(e.rot);
        e.pos.y - (m.x_axis.y * e.size.x).abs() - (m.y_axis.y * e.size.y).abs() - (m.z_axis.y * e.size.z).abs()
    }).fold(f32::MAX, f32::min)
}
/// 手上的六件事：手真的动了，出了该出的声，不穿到地里，做完恢复原样；空手和拿着工具都行
#[test]
fn deeds_show_and_end() {
    let arms = |b: &[Extra]| b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos).collect::<Vec<_>>();
    for tool in [0usize, 1, 2] {
        let plain = |d: Option<(Deed, f32)>| Act { tool, deed: d, ..act(Vec3::ZERO, Vec3::ZERO) };
        let mut h = Hero::new();
        let mut at = Vec3::ZERO;
        let (mut well, mut steps) = (vec![], 60);
        play(&mut h, &mut at, steps, |_| plain(None), |_, b, _| well = arms(b));
        for d in [Deed::Pick, Deed::Bag, Deed::Lash, Deed::Eat, Deed::Drink, Deed::Rest, Deed::Talk, Deed::Wave] {
            h.beats.clear();
            let (mut far, mut deep, mut jump, mut last) = (0.0f32, 0.0f32, 0.0f32, None::<Vec3>);
            play(&mut h, &mut at, 90, |n| plain(Some((d, n as f32 / 89.0))), |_, b, _| {
                assert!(b.iter().all(|e| e.pos.is_finite() && e.rot.is_finite() && e.size.is_finite()), "{d:?}：身体算坏了");
                far = arms(b).iter().zip(&well).map(|(a, b)| a.distance(*b)).fold(far, f32::max);
                deep = deep.min(lowest(b));
                let belt = part(b, BELT).pos;
                jump = jump.max(last.map_or(0.0, |l| l.distance(belt)));
                last = Some(belt);
            });
            let heard = h.beats.iter().filter(|b| matches!(b, Beat::Chore { deed, .. } if *deed == d)).count();
            println!("工具 {tool} {d:?}：手挪了 {far:.2} 米，出声 {heard} 次，最低 {deep:.3} 米，腰一帧最多挪 {jump:.3} 米");
            assert!(far > 0.15, "{d:?}：看不出动作");
            // 打手势、招手不出声，别的都要听得见
            let mute = matches!(d, Deed::Talk | Deed::Wave);
            assert_eq!(heard == 0, mute, "{d:?}：该出声的没出声，或者不该出声的出了声");
            assert!(deep > -0.10, "{d:?}：身子穿进地里");
            assert!(jump < 0.05, "{d:?}：身子突然跳一下");
            let (mut now, mut well) = (vec![], vec![]);
            play(&mut h, &mut at, 180, |_| plain(None), |_, b, _| now = arms(b));
            // 和一直闲着的人在同一时刻比，站着本来就会轻轻晃
            steps += 270;
            play(&mut Hero::new(), &mut at, steps, |_| plain(None), |_, b, _| well = arms(b));
            let off = now.iter().zip(&well).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
            assert!(off < 0.06, "{d:?}：做完手没放回去，差 {off:.2} 米");
        }
    }
}
/// 轻伤什么都不显；伤重了眼前暗下来；到 1 昏倒躺平，眼前全黑；好转就醒来站起，眼前恢复
#[test]
fn hurt_faint_and_wake() {
    let hurt = |x: f32| sick(Plight { hurt: x, ..Default::default() });
    let mut at = Vec3::ZERO;
    let (mut well, mut graze) = (vec![], vec![]);
    play(&mut Hero::new(), &mut at, 90, |_| sick(Plight::default()), |_, b, _| well = b.to_vec());
    let mut h = Hero::new();
    play(&mut h, &mut at, 90, |_| hurt(0.2), |_, b, _| graze = b.to_vec());
    assert_eq!(well.len(), graze.len());
    assert!(well.iter().zip(&graze).all(|(a, b)| a.pos.distance(b.pos) < 0.001), "轻伤也碍眼");
    assert_eq!(h.ail.dim(), 0.0);
    play(&mut h, &mut at, 90, |_| hurt(0.85), |_, _, _| {});
    let dim = h.ail.dim();
    assert!((0.1..0.5).contains(&dim), "伤重时画面边缘该暗一点，现在 {dim}");
    h.beats.clear();
    let top = |b: &[Extra]| b.iter().map(|e| e.pos.y).fold(0.0, f32::max);
    let (mut high, mut deep) = (0.0, 0.0f32);
    play(&mut h, &mut at, 150, |_| hurt(1.0), |_, b, _| (high, deep) = (top(b), deep.min(lowest(b))));
    println!("躺下后最高 {high:.2} 米，最低 {deep:.3} 米");
    assert!(high < 0.75 && deep > -0.12, "没有好好躺在地上");
    assert!(h.ail.dim() > 0.99 && h.ail.down() && h.beats.contains(&Beat::Fall));
    play(&mut h, &mut at, 240, |_| hurt(0.2), |_, b, _| high = top(b));
    assert!(high > 1.4 && !h.ail.down() && h.beats.contains(&Beat::Wake), "醒来没站起来：{high:.2}");
    assert_eq!(h.ail.dim(), 0.0);
}
/// 自制工具像锤子一样单手拿着挥：柄一直在右手里，抡起来过头顶，砸下去朝前，重的抡得慢
#[test]
fn own_tool_swings_like_the_hammer() {
    let run = |own: bool, rate: f32| {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        let thing = Some(vec3(0.0, 1.0, -1.0));
        let a = |s: f32| Act { wield: own, tool: if own { 0 } else { 1 }, held: if own { thing } else { None }, load: 5.0, swing: (s * rate).min(1.0), ..act(Vec3::ZERO, Vec3::ZERO) };
        play(&mut h, &mut at, 60, |_| a(9.0), |_, _, _| {});
        let mut v = vec![];
        play(&mut h, &mut at, 100, |n| a(n as f32 * DT), |h, _, _| v.push((h.tip, h.hilt)));
        v
    };
    let (mine, iron, slow) = (run(true, 2.6), run(false, 2.6), run(true, 1.3));
    assert!(iron.iter().all(|v| v.1.is_none()));
    for (m, i) in mine.iter().zip(&iron) {
        let (at, q) = m.1.expect("柄要一直握着");
        assert!((at + q * Vec3::Y * 0.47).distance(m.0) < 1e-3 && m.0.distance(i.0) < 0.03, "{} {}", m.0, i.0);
    }
    let top = |v: &[(Vec3, Option<(Vec3, Quat)>)]| (0..v.len()).max_by(|a, b| v[*a].0.y.total_cmp(&v[*b].0.y)).unwrap();
    assert!(mine[top(&mine)].0.y > 1.9);
    assert!(top(&slow) > top(&mine) * 3 / 2, "{} {}", top(&slow), top(&mine));
    // 朝下砸的那一面在前面
    let (_, q) = mine[59].1.unwrap();
    assert!((q * Vec3::NEG_Z).dot(Vec3::NEG_Z) > 0.3);
}

/// 推东西：两只手掌贴在那一面上，越使劲身子越往前倾；推不动时脚一下下往后滑，声音跟着；松手后恢复原样
#[test]
fn pushing_leans_and_slips() {
    let palms = |b: &[Extra]| b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos).collect::<Vec<_>>();
    // 头比腰靠前多少
    let ahead = |b: &[Extra]| part(b, BELT).pos.z - b.iter().max_by(|a, b| a.pos.y.total_cmp(&b.pos.y)).unwrap().pos.z;
    let face = -0.34;
    let run = |hard: f32, v: f32, tall: f32, tool: usize| {
        let (mut h, mut feet) = (Hero::new(), Vec3::ZERO);
        let (mut slid, mut slips, mut last) = (0.0f32, 0, None::<[Vec3; 2]>);
        let mut body = vec![];
        for k in 0..180 {
            feet.z -= v * DT;
            let push = Some(Push { hard, at: vec3(feet.x, tall, feet.z + face), out: Vec3::Z });
            let a = Act { tool, push, ..act(feet, vec3(0.0, 0.0, -v)) };
            h.update(&a, DT);
            body = h.build(&a, |_, _| 0.0, false);
            assert!(body.iter().all(|e| e.pos.is_finite() && e.rot.is_finite()), "身体算坏了");
            slips += h.beats.drain(..).filter(|b| matches!(b, Beat::Slip { .. })).count();
            let f = h.gait.feet;
            if let (Some(l), true) = (last, k > 60) {
                (0..2).filter(|i| f[*i].down).for_each(|i| slid += (f[i].at.z - l[i].z).max(0.0));
            }
            last = Some([f[0].at, f[1].at]);
        }
        for p in palms(&body) {
            let gap = (p.z - (feet.z + face)).abs();
            assert!(gap < 0.09, "使 {hard} 成劲、高 {tall}：手离那一面 {gap:.2} 米");
        }
        // 第一人称身子不弯，手也得按在上面
        let a = Act { tool, push: Some(Push { hard, at: vec3(feet.x, tall, feet.z + face), out: Vec3::Z }), ..act(feet, vec3(0.0, 0.0, -v)) };
        for p in palms(&h.build(&a, |_, _| 0.0, true)) {
            let gap = (p - vec3(p.x, tall.min(p.y), feet.z + face)).length();
            assert!(gap < 0.12 && p.y < tall + 0.10, "第一人称使 {hard} 成劲、高 {tall}：手在 {p}");
        }
        (h, feet, ahead(&body), slid, slips)
    };
    let (_, _, light, s0, n0) = run(0.3, 1.4, 1.2, 0);
    let (_, _, heavy, _, _) = run(0.8, 0.6, 1.2, 1);
    let (mut h, feet, stuck, slid, slips) = run(1.0, 0.0, 1.2, 1);
    run(0.6, 1.0, 0.5, 2);
    println!("往前倾：轻 {light:.2} 重 {heavy:.2} 推不动 {stuck:.2} 米；推不动时两秒滑了 {slid:.2} 米，{slips} 下");
    assert!(heavy > light + 0.03 && stuck > heavy, "看不出越来越使劲");
    assert!(n0 == 0 && s0 < 0.02, "推得动时脚不该打滑");
    assert!(slips >= 3 && slid > 0.3, "推不动时看不出打滑");
    let a = act(feet, Vec3::ZERO);
    for _ in 0..120 {
        h.update(&a, DT);
        h.build(&a, |_, _| 0.0, false);
    }
    let mut calm = Hero::new();
    (0..300).for_each(|_| calm.update(&a, DT));
    let (b, c) = (palms(&h.build(&a, |_, _| 0.0, false)), palms(&calm.build(&a, |_, _| 0.0, false)));
    assert!(b.iter().zip(&c).all(|(p, q)| (p.y - q.y).abs() < 0.08), "松手后胳膊没放下来");
}

/// 第一人称看得见自己的手：握着哪样工具都至少有一只手在画面里，抱着箱子时两只手扶在左右两边
#[test]
fn hands_show_in_first_person() {
    // 眼睛离地 1.59 米，上下视角 60 度，画面 16 比 9。下面留出工具栏
    let seen = |p: Vec3| {
        let d = p - vec3(0.0, 1.59, 0.0);
        let k = -d.z * 0.577;
        d.z < -0.15 && d.x.abs() < k * 1.77 && d.y.abs() < k
    };
    let body = |a: &Act| {
        let mut h = Hero::new();
        (0..90).for_each(|_| h.update(a, DT));
        let b = h.build(a, |_, _| 0.0, true);
        b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos).collect::<Vec<_>>()
    };
    for tool in 1..=5 {
        let p = body(&Act { tool, target: vec3(0.0, 1.0, -6.0), ..act(Vec3::ZERO, Vec3::ZERO) });
        assert!(p.iter().any(|p| seen(*p)), "工具 {tool}：手在 {p:?}");
    }
    for half in [0.18, 0.27] {
        let mid = vec3(0.0, 1.25, -0.75);
        let p = body(&Act { held: Some(mid), grip: Some((mid, Quat::IDENTITY, Vec3::splat(half))), load: 15.0, ..act(Vec3::ZERO, Vec3::ZERO) });
        assert!(p.len() == 2 && p.iter().all(|p| seen(*p)), "抱着 {half} 米的箱子：手在 {p:?}");
        assert!(p.iter().all(|p| p.x.abs() > half - 0.02 && p.x.abs() < half + 0.12), "手没扶在两边：{p:?}");
        assert!(p[0].x * p[1].x < 0.0, "两只手在同一边：{p:?}");
    }
}
/// 头顶有多高
fn crown(b: &[Extra]) -> f32 {
    b.iter().map(|e| e.pos.y + e.size.y).fold(0.0, f32::max)
}
/// 离这一点最近的零件有多远
fn touch(b: &[Extra], p: Vec3) -> f32 {
    b.iter().map(|e| e.pos.distance(p)).fold(9.0, f32::min)
}
/// 从地上拿起一样东西，返回（弯得最低时头有多高，几秒后重新站直）
fn pick(kg: f32) -> (f32, f32) {
    let mut h = Hero::new();
    let idle = act(Vec3::ZERO, Vec3::ZERO);
    (0..60).for_each(|_| h.update(&idle, DT));
    let tall = crown(&h.build(&idle, |_, _| 0.0, false));
    let (mut low, mut up) = (tall, 0.0);
    for k in 0..240 {
        // 东西半秒从地上提到腰前面，轻重一样，差别只在身体上
        let y = 0.2 + 0.8 * (k as f32 / 30.0).min(1.0);
        let p = vec3(0.0, y, -0.55);
        let a = Act { held: Some(p), grip: Some((p, Quat::IDENTITY, Vec3::splat(0.14))), load: kg, ..idle };
        h.update(&a, DT);
        let c = crown(&h.build(&a, |_, _| 0.0, false));
        low = low.min(c);
        if c < tall - 0.12 {
            up = k as f32 * DT;
        }
    }
    (low, up)
}
/// 重的弯得深、起得慢，轻的一下就直起来了
#[test]
fn heavy_things_bend_the_back() {
    let (light, heavy) = (pick(1.0), pick(60.0));
    println!("一公斤：头最低 {:.2}，{:.2} 秒站直；六十公斤：{:.2}，{:.2} 秒", light.0, light.1, heavy.0, heavy.1);
    assert!(heavy.0 < light.0 - 0.05, "重东西没有弯得更深");
    assert!(heavy.1 > light.1 + 0.1, "重东西没有起得更慢");
    assert!(light.1 < 0.8, "轻东西也磨蹭");
}
/// 放手以后东西还在往地上送，两只手要跟着它下去，送到了再收回来
#[test]
fn hands_go_down_with_what_is_laid() {
    let mut h = Hero::new();
    let p = vec3(0.0, 1.0, -0.5);
    let size = Vec3::splat(0.16);
    let hold = Act { held: Some(p), grip: Some((p, Quat::IDENTITY, size)), load: 12.0, ..act(Vec3::ZERO, Vec3::ZERO) };
    (0..90).for_each(|_| h.update(&hold, DT));
    let free = act(Vec3::ZERO, Vec3::ZERO);
    let mut far = 0.0f32;
    for k in 0..24 {
        let at = vec3(0.0, 1.0 - 0.8 * k as f32 / 24.0, -0.5);
        h.heft.lay = Some((at, Quat::IDENTITY, size));
        h.update(&free, DT);
        if k > 8 {
            far = far.max(touch(&h.build(&free, |_, _| 0.0, false), at));
        }
    }
    h.heft.lay = None;
    (0..60).for_each(|_| h.update(&free, DT));
    let after = touch(&h.build(&free, |_, _| 0.0, false), vec3(0.0, 0.2, -0.5));
    println!("送下去时手离东西中心最远 {far:.2} 米，松开后 {after:.2} 米");
    assert!(far < 0.38, "手没有跟着东西下去");
    assert!(after > 0.45, "送到了手还不收回来");
}
/// 按住不放连着抡，上一下没收完就起下一下，头和身子不能跳
#[test]
fn chained_swings_join() {
    let mut h = Hero::new();
    let (mut s, mut last, mut most, mut joint) = (0.0f32, None::<Vec3>, 0.0f32, 0.0f32);
    for k in 0..240 {
        let from = s;
        s += 2.6 * DT;
        if s >= 0.8 {
            s = 0.0;
        }
        let a = Act { using: true, swing: s, tool: 1, ..act(Vec3::ZERO, Vec3::ZERO) };
        h.update(&a, DT);
        h.build(&a, |_, _| 0.0, false);
        let c = h.mouth.0;
        if let Some(l) = last.filter(|_| k > 60) {
            let d = c.distance(l);
            if s < from || s < 0.1 { joint = joint.max(d) } else { most = most.max(d) }
        }
        last = Some(c);
    }
    println!("接上那几帧头一帧动 {:.1} 厘米，抡的时候最多 {:.1} 厘米", joint * 100.0, most * 100.0);
    assert!(joint < most.max(0.02) * 1.5, "连着抡时身子跳了一下");
}
/// 动物的蹄子踩在地上那一段不打滑：身子往前走多少，蹄子就往后退多少
#[test]
fn hooves_do_not_slide() {
    let g = lab();
    for k in &g.wild.kinds {
        let s = lulu::hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
        for v in [0.6, 1.4, 3.0, 7.0] {
            let stride = s.steps(v).stride;
            let make = |phase: f32| {
                let mut out = vec![];
                lulu::hero::beast(&s, Vec3::ZERO, 0.0, phase, v, 0.8, 0.0, false, &mut out);
                out
            };
            let (mut worst, mut seen, mut aloft) = (0.0f32, 0, 0);
            for i in 0..40 {
                let p = i as f32 / 40.0;
                let (a, b) = (make(p), make(p + 0.01));
                let down = |e: &Extra| e.pos.y < 0.0355 * k.size;
                let n = a.iter().zip(&b).filter(|(x, y)| down(x) && down(y)).map(|(x, y)| worst = worst.max((y.pos.z - x.pos.z - stride * 0.01).abs())).count();
                seen += n;
                aloft += (n == 0) as usize;
            }
            println!("{} 每秒 {v} 米：一圈走 {stride:.2} 米，踩地 {seen}，四脚离地 {aloft}/40，每百分之一圈最多滑 {:.1} 毫米", k.name, worst * 1000.0);
            assert!(seen >= 20 && worst < 0.12 * stride * 0.01 + 0.002, "{} 的蹄子在打滑", k.name);
        }
    }
}
/// 每种神气的脸都画得不一样；吓着时抱头缩下去，高兴时两手举过头顶
#[test]
fn faces_and_bodies_show_the_mood() {
    use lulu::hero::Mien;
    let shape = |mien, fear, deed| {
        let mut h = Hero::new();
        let a = Act { deed, ..act(Vec3::ZERO, Vec3::ZERO) };
        for _ in 0..90 {
            (h.mood.mien, h.mood.fear) = (mien, fear);
            h.update(&a, DT);
        }
        h.build(&a, |_, _| 0.0, false)
    };
    let all: Vec<_> = [Mien::Calm, Mien::Work, Mien::Glad, Mien::Fright, Mien::Worry].into_iter().map(|m| shape(m, 0.0, None)).collect();
    for i in 0..all.len() {
        for j in 0..i {
            let same = all[i].len() == all[j].len() && all[i].iter().zip(&all[j]).all(|(a, b)| a.pos.distance(b.pos) < 0.003 && (a.size - b.size).length() < 0.003 && a.rot.dot(b.rot).abs() > 0.999);
            assert!(!same, "第 {i} 种和第 {j} 种神气画得一样");
        }
    }
    let palms = |b: &[Extra]| {
        let y: Vec<f32> = b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos.y).collect();
        assert!(!y.is_empty(), "没找到手");
        y.into_iter().fold(9.0, f32::min)
    };
    let (calm, duck, cheer) = (shape(Mien::Calm, 0.0, None), shape(Mien::Fright, 1.0, None), shape(Mien::Glad, 0.0, Some((Deed::Cheer, 0.5))));
    println!("手的高度：平常 {:.2}，抱头 {:.2}，欢呼 {:.2}", palms(&calm), palms(&duck), palms(&cheer));
    assert!(palms(&duck) > palms(&calm) + 0.4 && palms(&cheer) > 1.4);
    let top = |b: &[Extra]| b.iter().map(|e| e.pos.y).filter(|y| *y < 1.9).fold(0.0, f32::max);
    assert!(top(&duck) < top(&calm) - 0.05, "吓着了没有缩下去");
}
/// 动作片段叠在走路上：手真的举起来，脚下和没挥手时一模一样；进出、中途打断都不会一跳
#[test]
fn clips_blend_over_the_walk() {
    let walk = |deed: &dyn Fn(usize) -> Option<(Deed, f32)>| {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        let (mut feet, mut palms) = (vec![], vec![]);
        play(&mut h, &mut at, 300, |n| Act { deed: deed(n), ..act(Vec3::ZERO, vec3(0.0, 0.0, -1.6)) }, |_, b, at| {
            feet.push(soles(b).into_iter().map(|p| p - at).collect::<Vec<_>>());
            let mut p: Vec<_> = b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos - at).collect();
            p.sort_by(|a, b| a.x.total_cmp(&b.x));
            palms.push(p);
        });
        (feet, palms)
    };
    let top = |p: &[Vec<Vec3>]| p.iter().flatten().map(|p| p.y).fold(0.0, f32::max);
    let quick = |p: &[Vec<Vec3>]| p.windows(2).skip(60).flat_map(|w| w[0].iter().zip(&w[1]).map(|(a, b)| a.distance(*b)).collect::<Vec<_>>()).fold(0.0, f32::max);
    let plain = walk(&|_| None);
    // 挥到一半改成欢呼，再改成说话，最后停下
    let mixed = walk(&|n| match n {
        80..130 => Some((Deed::Wave, 0.5)),
        130..171 => Some((Deed::Cheer, 0.5)),
        171..220 => Some((Deed::Talk, 0.5)),
        _ => None,
    });
    println!("手最高 {:.2} 米，平常 {:.2}；一帧最多挪 {:.3} 米，平常 {:.3}", top(&mixed.1), top(&plain.1), quick(&mixed.1), quick(&plain.1));
    assert!(top(&mixed.1) > top(&plain.1) + 0.5);
    assert!(quick(&mixed.1) < 0.16, "手一帧跳了 {:.3} 米", quick(&mixed.1));
    let slip = |r: std::ops::Range<usize>| r.flat_map(|n| mixed.0[n].iter().zip(&plain.0[n]).map(|(a, b)| a.distance(*b)).collect::<Vec<_>>()).fold(0.0, f32::max);
    // 挥手、说话不动脚；欢呼本来就要蹦，不算在内
    assert!(slip(80..130) < 0.03 && slip(270..300) < 0.03, "上身的动作带歪了脚：{:.3} {:.3}", slip(80..130), slip(270..300));
    let off = mixed.1[299].iter().zip(&plain.1[299]).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
    assert!(off < 0.03, "停下后手没回来，差 {off:.3} 米");
}
/// 同一条片段，羊和野兽也能用：前蹄离地再落回原处，后蹄不动，不穿地
#[test]
fn animals_share_the_clips() {
    let (mut h, mut c) = (Hero::new(), lulu::hero::clip::Playing::default());
    let s = lulu::hero::Shape { coat: [0.5; 3], pale: [0.8; 3], size: 1.0, legs: 0.6, neck: 0.4, horn: true, curl: false, hump: false, fierce: false, ear: 1.0, tail: 0.3 };
    let look = |h: &mut Hero, c: &mut lulu::hero::clip::Playing| {
        h.pace(Vec3::ZERO, DT);
        c.update(DT);
        let mut out = vec![];
        lulu::hero::animal::posed(&s, Vec3::ZERO, 0.0, 0.0, 0.0, 1.0, 0.0, false, &c.pose(false), &mut out);
        [h.sheep(Vec3::ZERO, 0.0, true), out]
    };
    let calm = look(&mut h, &mut c);
    h.clips.play("startle");
    c.play("startle");
    let mut most = [0.0f32; 2];
    let mut last = calm.clone();
    for _ in 0..90 {
        last = look(&mut h, &mut c);
        for (m, (a, b)) in most.iter_mut().zip(last.iter().zip(&calm)) {
            assert_eq!(a.len(), b.len());
            assert!(lowest(a) > -0.03, "穿到地里 {:.3}", lowest(a));
            *m = a.iter().zip(b).map(|(a, b)| a.pos.y - b.pos.y).fold(*m, f32::max);
        }
    }
    println!("羊和鹿惊起来，身上最多抬高 {most:?} 米");
    assert!(most.iter().all(|m| *m > 0.12));
    for (a, b) in last.iter().zip(&calm) {
        assert!(a.iter().zip(b).all(|(a, b)| a.pos.distance(b.pos) < 0.02), "惊完没回到原样");
    }
}
/// 一件事做到一半改做另一件，手和身子不能一下子跳过去：比单做这两件时最快的一帧快不了多少
#[test]
fn deeds_change_without_a_jump() {
    let all = [Deed::Pick, Deed::Bag, Deed::Lash, Deed::Eat, Deed::Drink, Deed::Rest, Deed::Talk, Deed::Wave, Deed::Cheer];
    let quick = |deed: &dyn Fn(usize) -> Option<(Deed, f32)>| {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        let (mut last, mut most) = (None::<(Vec<Vec3>, f32)>, [0.0f32; 2]);
        play(&mut h, &mut at, 110, |n| Act { deed: deed(n), ..act(Vec3::ZERO, Vec3::ZERO) }, |_, b, at| {
            let mut p: Vec<_> = b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos - at).collect();
            p.sort_by(|a, b| a.x.total_cmp(&b.x));
            let now = (p, crown(b) - at.y);
            if let Some(l) = &last {
                most[0] = l.0.iter().zip(&now.0).map(|(a, b)| a.distance(*b)).fold(most[0], f32::max);
                most[1] = most[1].max((l.1 - now.1).abs());
            }
            last = Some(now);
        });
        most
    };
    let k = |n: usize, from: usize| (n - from) as f32 / 80.0;
    let mut worst = [(0.0f32, String::new()), (0.0, String::new())];
    let mut bad = vec![];
    for cut in [42usize, 60] {
        let alone = all.map(|d| {
            let (a, b) = (quick(&|n| (20..cut).contains(&n).then(|| (d, k(n, 20)))), quick(&|n| (n >= cut).then(|| (d, k(n, cut)))));
            [a[0].max(b[0]), a[1].max(b[1])]
        });
        for (i, a) in all.into_iter().enumerate() {
            for (j, b) in all.into_iter().enumerate().filter(|b| b.0 != i) {
                let q = quick(&|n| if n < 20 { None } else if n < cut { Some((a, k(n, 20))) } else { Some((b, k(n, cut))) });
                for m in 0..2 {
                    let more = q[m] - alone[i][m].max(alone[j][m]);
                    if more > worst[m].0 {
                        worst[m] = (more, format!("{a:?} 换 {b:?}（第 {cut} 帧）"));
                    }
                    if more > [0.07, 0.03][m] {
                        bad.push(format!("{a:?} 换 {b:?}（第 {cut} 帧）：{}快了 {more:.3}", ["手", "头"][m]));
                    }
                }
            }
        }
    }
    println!("比单做一件时一帧最多多挪：手 {:.3} 米，{}；头 {:.3} 米，{}", worst[0].0, worst[0].1, worst[1].0, worst[1].1);
    assert!(bad.is_empty(), "换动作时跳了：\n{}", bad.join("\n"));
}
/// 站久了自己做点小动作，一走就收住；每个动作的手都不会一帧甩出去太远，做完回到原样
#[test]
fn standing_still_is_not_frozen() {
    let palms = |b: &[Extra], at: Vec3| {
        let mut p: Vec<_> = b.iter().filter(|e| (e.size - PALM).length() < 1e-4).map(|e| e.pos - at).collect();
        p.sort_by(|a, b| a.x.total_cmp(&b.x));
        p
    };
    let names = ["around", "scratch", "stretch", "dust", "refuse", "hips", "think", "neck", "shade", "fan", "palm", "cover", "brace", "huddle", "breath", "swat", "yawn", "stars", "point", "count", "shrug", "laugh", "fold", "clap", "pump"];
    for name in names {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        let (mut rest, mut last, mut quick, mut far) = (vec![], vec![], 0.0f32, 0.0f32);
        play(&mut h, &mut at, 60, |_| act(Vec3::ZERO, Vec3::ZERO), |_, b, at| rest = palms(b, at));
        h.clips.play(name);
        play(&mut h, &mut at, 370, |_| act(Vec3::ZERO, Vec3::ZERO), |_, b, at| {
            let p = palms(b, at);
            if last.len() == 2 {
                quick = p.iter().zip(&last).map(|(a, b): (&Vec3, &Vec3)| a.distance(*b)).fold(quick, f32::max);
            }
            far = p.iter().zip(&rest).map(|(a, b)| a.distance(*b)).fold(far, f32::max);
            last = p;
        });
        // 和一直闲着的人在同一时刻比，站着本来就会轻轻晃
        play(&mut Hero::new(), &mut at, 430, |_| act(Vec3::ZERO, Vec3::ZERO), |_, b, at| rest = palms(b, at));
        let off = last.iter().zip(&rest).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
        println!("{name}：手最远挪 {far:.2} 米，一帧最多 {quick:.3}，做完差 {off:.3}");
        assert!(quick < 0.16 && off < 0.02, "{name}：一帧 {quick:.3}，做完差 {off:.3}");
        assert!(name == "around" || far > if name == "neck" || name == "hips" { 0.1 } else { 0.3 }, "{name} 看不出来");
    }
    // 站在地上的人带着往下压的速度，和游戏里一样
    let doing = |h: &Hero| h.clips.sparing();
    let (mut h, mut at, mut seen) = (Hero::new(), Vec3::ZERO, 0);
    h.lively = true;
    play(&mut h, &mut at, 6 * 60, |_| act(Vec3::ZERO, vec3(0.0, -1.3, 0.0)), |h, _, _| assert!(!doing(h), "才站住就动"));
    play(&mut h, &mut at, 60 * 60, |_| act(Vec3::ZERO, vec3(0.0, -1.3, 0.0)), |h, _, _| seen += doing(h) as i32);
    println!("站一分钟，有 {:.0} 秒在做小动作", seen as f32 / 60.0);
    assert!((300..1500).contains(&seen), "一分钟里动了 {seen} 帧");
    h.clips.play("stretch");
    play(&mut h, &mut at, 40, |_| act(Vec3::ZERO, vec3(0.0, 0.0, -2.0)), |_, _, _| {});
    assert!(!doing(&h), "走起来了还在伸懒腰");
}
/// 闲下来做什么看天气和地方；说话时换着手势；一群人不会一齐做同一个
#[test]
fn spare_moves_suit_the_place() {
    use lulu::hero::clip::Around;
    let still = |_: usize| act(Vec3::ZERO, vec3(0.0, -1.3, 0.0));
    let seen = |around: Around, tool: usize, wet: f32| {
        let (mut h, mut at, mut all) = (Hero::new(), Vec3::ZERO, std::collections::BTreeSet::new());
        (h.lively, h.around) = (true, around);
        play(&mut h, &mut at, 110 * 60, |n| Act { tool, plight: Plight { wet, ..Default::default() }, ..still(n) }, |h, _, _| if h.clips.sparing() { all.extend(h.clips.names()) });
        all
    };
    let none = seen(Around::default(), 0, 0.0);
    println!("平常：{none:?}");
    assert!(none.len() >= 4 && ["palm", "cover", "brace", "huddle", "stars", "yawn", "shade", "swat"].iter().all(|n| !none.contains(*n)));
    for (say, a, wet, want) in [
        ("下雨", Around { rain: true, ..Default::default() }, 0.5, ["palm", "cover"]),
        ("雪地", Around { snow: true, ..Default::default() }, 0.0, ["huddle", "breath"]),
        ("夜里", Around { night: true, ..Default::default() }, 0.0, ["yawn", "stars"]),
        ("大太阳", Around { sun: true, ..Default::default() }, 0.0, ["shade", "fan"]),
    ] {
        let got = seen(a, 0, wet);
        println!("{say}：{got:?}");
        assert!(want.iter().all(|n| got.contains(*n)), "{say}时没有做 {want:?}");
        assert!(got.iter().any(|n| none.contains(n)), "{say}时平常的动作都不做了");
    }
    // 右手拿着工具，只做一只手就够的
    let busy = seen(Around { rain: true, snow: true, ..Default::default() }, 1, 0.0);
    println!("拿着工具：{busy:?}");
    assert!(busy.contains("palm") && !busy.contains("cover") && !busy.contains("stretch") && !busy.contains("huddle"));
    // 一直说下去，手势会换；停下来就收住
    let (mut h, mut at, mut said) = (Hero::new(), Vec3::ZERO, vec![]);
    play(&mut h, &mut at, 24 * 60, |n| Act { deed: Some((Deed::Talk, 0.5)), ..still(n) }, |h, _, _| {
        for n in h.clips.names() {
            if said.last() != Some(&n) {
                said.push(n);
            }
        }
    });
    println!("说话：{said:?}");
    assert!(said.iter().collect::<std::collections::BTreeSet<_>>().len() >= 4 && said[0] == "talk");
    play(&mut h, &mut at, 60, still, |_, _, _| {});
    assert!(h.clips.names().is_empty(), "说完了还在比划 {:?}", h.clips.names());
    // 长得不一样的人，同时听人说话，做的不全一样
    let folk: std::collections::BTreeSet<_> = (0..6).map(|k| {
        let (mut h, mut at) = (Hero::new(), Vec3::ZERO);
        h.look.coat[0] = 0.1 + 0.13 * k as f32;
        (h.lively, h.heed) = (true, true);
        play(&mut h, &mut at, 60, still, |_, _, _| {});
        h.clips.names()
    }).collect();
    println!("听着：{folk:?}");
    assert!(folk.len() > 1);
}
