//! 镜头和操作：转得多快、一帧最多动多少、帧率不同走出来的路一样不一样，以及设置里那几个开关。
use engine::base::math::*;
use lulu::game::{Game, Input};

const HZ: f32 = 1.0 / 60.0;

fn island(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-camera-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    let set = format!("{}.set", g.save_path);
    let _ = std::fs::remove_file(&set);
    g.load_settings(&set);
    g.start_new();
    g.story.tools = [true, true, true, true, true, true, false];
    run(&mut g, 6.0, &Input::default(), HZ, |_| {});
    g
}
/// 站到内容坐标 x、y，朝向和俯角用度
fn put(g: &mut Game, x: f32, y: f32, yaw: f32, pitch: f32) {
    for _ in 0..2 {
        g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
        g.sim.arrive(g.me.pos);
    }
    g.me.vel = Vec3::ZERO;
    (g.me.yaw, g.me.pitch) = (yaw.to_radians(), pitch.to_radians());
    run(g, 0.5, &Input::default(), HZ, |_| {});
    g.aim_camera();
}
fn run(g: &mut Game, s: f32, i: &Input, dt: f32, mut see: impl FnMut(&Game)) {
    let mut i = i.clone();
    for _ in 0..(s / dt).round() as usize {
        g.update(&i, dt);
        (i.lmb_down, i.rmb_down, i.tool, i.wheel) = (false, false, None, 0.0);
        see(g);
    }
}
fn go(fwd: f32, side: f32, run: bool) -> Input {
    Input { fwd, side, run, ..Default::default() }
}
fn flat(v: Vec3) -> f32 {
    vec2(v.x, v.z).length()
}

/// 横着跑：起得柔，最快每秒三十来度，停下就不转；关掉跟随就一点不转
#[test]
fn turns_gently() {
    let mut g = island("turn");
    for auto in [true, false] {
        g.settings.follow = auto;
        g.cam.auto = auto;
        put(&mut g, 0.0, -58.0, 0.0, -11.0);
        let first = g.me.yaw;
        let (mut last, mut rates) = (first, vec![]);
        run(&mut g, 4.0, &go(0.0, 1.0, true), HZ, |g| {
            rates.push((g.me.yaw - last).abs() / HZ);
            last = g.me.yaw;
        });
        let top = rates.iter().copied().fold(0.0, f32::max);
        if auto {
            assert!(top < 35f32.to_radians(), "每秒转了 {:.0} 度", top.to_degrees());
            assert!(rates[12] < 0.3 * top, "一横跑就猛转");
            assert!(rates.windows(2).all(|w| (w[1] - w[0]).abs() < 0.03), "转速忽快忽慢");
            assert!((last - first).abs() > 0.8, "跑了四秒镜头还没跟过来");
        } else {
            assert!(top < 1e-3, "关了自动跟随，镜头还在转");
        }
    }
}

/// 一段路上镜头每一帧动了多少
#[derive(Default, Debug)]
struct Jolt {
    /// 镜头位置一帧最多移动多少米
    step: f32,
    /// 扣掉人自己走的路，一帧最多移动多少
    slip: f32,
    /// 朝向一帧最多转多少弧度
    turn: f32,
    /// 镜头和人之间隔着没藏起来的墙的帧数、镜头贴身看不见人的帧数，和总帧数
    walled: usize,
    close: usize,
    all: usize,
}
fn ride(g: &mut Game, legs: &[(f32, Input)]) -> Jolt {
    let mut j = Jolt::default();
    let (mut eye, mut me, mut dir) = (g.view().eye, g.me.pos, g.view().dir);
    for (s, i) in legs {
        run(g, *s, i, HZ, |g| {
            let v = g.view();
            let d = v.eye - eye;
            j.step = j.step.max(d.length());
            j.slip = j.slip.max((d - (g.me.pos - me)).length());
            j.turn = j.turn.max(v.dir.angle_between(dir));
            (eye, me, dir) = (v.eye, g.me.pos, v.dir);
            // 从肩上看向镜头，中间不该有墙
            let o = g.me.pos + Vec3::Y * 0.5;
            let to = v.eye - o;
            let hit = g.sim.ray(o, to.normalize(), to.length() - 0.05);
            let wall = hit.is_some_and(|h| h.0.is_none_or(|p| g.sim.is_fixed(p) && !g.sim.lib().get(g.sim.parts[p].mat).soft));
            j.walled += (wall && !g.cam.cuts()) as usize;
            j.close += (!g.cam.cuts() && g.cam.boom < 0.75 || to.length() < 0.8) as usize;
            j.all += 1;
        });
    }
    j
}
/// 跑、急停、反向、跳、进村贴墙、钻屋、爬山下坡、连用法杖：任何一帧都不跳，也不穿墙
#[test]
fn never_jumps() {
    let mut g = island("jolt");
    let jump = Input { jump: true, ..go(1.0, 0.0, true) };
    let spray = Input { tool: Some(4), lmb: true, lmb_down: true, ..Default::default() };
    let routes: Vec<(&str, [f32; 4], Vec<(f32, Input)>)> = vec![
        ("跑", [0.0, -28.0, 0.0, -2.0], vec![(3.0, go(1.0, 0.0, true)), (2.5, go(0.0, 1.0, true)), (1.5, go(0.0, -1.0, true)), (1.0, go(1.0, 0.0, false)), (0.7, jump.clone()), (1.0, go(0.0, 0.0, false))]),
        ("村子", [20.0, 14.0, 90.0, -3.0], vec![(3.0, go(1.0, 0.0, true)), (1.0, go(0.0, 1.0, false)), (2.0, go(1.0, 0.0, true)), (1.2, go(0.0, -1.0, true)), (2.0, go(1.0, 0.0, true))]),
        ("法杖", [-21.6, -12.0, 205.0, -8.0], vec![(0.5, go(0.0, 0.0, false)), (1.5, spray), (2.0, go(0.0, 0.0, false)), (1.5, go(0.0, 1.0, false)), (2.0, go(1.0, 0.0, false))]),
        ("爬山", [20.0, 640.0, 0.0, -3.0], vec![(5.0, go(1.0, 0.0, true)), (4.0, jump), (1.0, go(-1.0, 0.0, false)), (2.0, go(0.0, -1.0, false)), (3.0, go(-1.0, 0.0, true))]),
    ];
    for (name, [x, y, yaw, pitch], legs) in routes {
        put(&mut g, x, y, yaw, pitch);
        let j = ride(&mut g, &legs);
        println!("{name} {j:?}");
        assert!(j.step < 0.45, "{name}：镜头一帧动了 {:.2} 米", j.step);
        assert!(j.slip < 0.25, "{name}：除去人走的路，镜头一帧跳了 {:.2} 米", j.slip);
        assert!(j.turn < 0.022, "{name}：没碰鼠标，镜头一帧转了 {:.3} 弧度", j.turn);
        assert!(j.close * 50 < j.all, "{name}：{} 帧里有 {} 帧看不见人", j.all, j.close);
        assert!(j.walled * 50 < j.all, "{name}：{} 帧里有 {} 帧镜头和人隔着墙", j.all, j.walled);
    }
}

/// 同样的按键，60 赫兹和 144 赫兹走出来的路、镜头的位置和朝向一致；帧时间忽长忽短也一样
#[test]
fn same_at_any_rate() {
    let legs = [(1.0, go(1.0, 0.0, true)), (1.5, go(0.0, 1.0, true)), (0.5, go(0.0, 0.0, false)), (1.0, go(-1.0, -1.0, false)), (1.0, go(1.0, 0.0, true))];
    let mut end = vec![];
    for hz in [60.0, 144.0, 30.0] {
        let mut g = island(&format!("hz{hz}"));
        put(&mut g, 0.0, -58.0, 0.0, -11.0);
        end.push(legs.iter().map(|(s, i)| {
            run(&mut g, *s, i, 1.0 / hz, |_| {});
            (g.me.pos, g.cam.at, g.me.yaw)
        }).collect::<Vec<_>>());
    }
    for (k, a) in end[0].iter().enumerate() {
        for (n, far) in [(1, 0.12), (2, 0.25)] {
            let b = end[n][k];
            println!("{k} {n} 人差 {:.3} 镜头差 {:.3} 朝向差 {:.4}", flat(a.0 - b.0), a.1.distance(b.1), (a.2 - b.2).abs());
            assert!(flat(a.0 - b.0) < far, "第 {k} 段，人差了 {:.3} 米", flat(a.0 - b.0));
            assert!(a.1.distance(b.1) < far * 1.5, "第 {k} 段，镜头差了 {:.3} 米", a.1.distance(b.1));
            assert!((a.2 - b.2).abs() < 0.03, "第 {k} 段，朝向差了 {:.3}", (a.2 - b.2).abs());
        }
    }
}

/// 帧时间一长一短地抖时，匀速跑着的人在画面里不前后晃
#[test]
fn uneven_frames_stay_smooth() {
    let mut g = island("uneven");
    put(&mut g, 0.0, -58.0, 0.0, -11.0);
    let mut seen = vec![];
    for k in 0..140 {
        g.update(&go(1.0, 0.0, false), [0.010, 0.023][k % 2]);
        if k > 50 {
            seen.push((g.me.pos - g.cam.at).dot(g.me.dir()));
        }
    }
    let shake = seen.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(shake < 0.012, "人和镜头的距离一帧晃 {shake:.3} 米");
}

/// 滚轮调远近，存进设置；拿着东西时滚轮只推东西
#[test]
fn wheel_zooms() {
    let mut g = island("wheel");
    put(&mut g, 0.0, -58.0, 0.0, -11.0);
    let far = |g: &Game| g.cam.at.distance(g.me.pos);
    let (zoom, old) = (g.cam.zoom, far(&g));
    for _ in 0..4 {
        run(&mut g, 0.1, &Input { wheel: -1.0, ..Default::default() }, HZ, |_| {});
    }
    run(&mut g, 1.0, &Input::default(), HZ, |_| {});
    assert!(g.cam.zoom > zoom + 1.0 && far(&g) > old + 1.0, "滚轮没把镜头拉远");
    let mut again = Game::new(false);
    again.load_settings(&format!("{}.set", g.save_path));
    assert!((again.cam.zoom - g.cam.zoom).abs() < 0.01, "远近没记住");
    let zoom = g.cam.zoom;
    let p = g.me.pos;
    g.sim.spawn_asset("crate", p + vec3(0.0, -0.8, -2.0), 0.0).unwrap();
    run(&mut g, 0.8, &Input { tool: Some(0), ..Default::default() }, HZ, |_| {});
    let box_ = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive).min_by(|a, b| {
        let q = p + vec3(0.0, -0.5, -2.0);
        g.sim.pos(*a).distance(q).total_cmp(&g.sim.pos(*b).distance(q))
    }).unwrap();
    for _ in 0..6 {
        g.aim_camera();
        let d = g.sim.pos(box_) - g.cam.at;
        (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), d.y.atan2(vec2(d.x, d.z).length()));
    }
    run(&mut g, 0.1, &Input { lmb_down: true, ..Default::default() }, HZ, |_| {});
    assert!(g.holding().is_some(), "没抱起箱子");
    // 拿起后镜头平滑靠近，准星不漂
    let (o, mut last) = (g.cam.at, far(&g));
    let ray = (g.cam.origin(&g.me) - g.me.pos, g.me.dir());
    run(&mut g, 1.5, &Input::default(), HZ, |g| {
        assert!((far(g) - last).abs() < 0.45, "拿起东西时镜头跳了一下");
        last = far(g);
    });
    assert!(g.cam.at.distance(o) > 1.0 && last < 3.6, "拿着东西镜头没靠近：{last}");
    let off = g.cam.at - g.me.pos - ray.0;
    let slid = (off - ray.1 * off.dot(ray.1)).length();
    assert!(slid < 0.06, "拉近时准星漂了 {slid:.3} 米");
    run(&mut g, 0.3, &Input { wheel: 1.0, ..Default::default() }, HZ, |_| {});
    assert_eq!(g.cam.zoom, zoom, "拿着东西时滚轮不该动镜头");
    run(&mut g, 0.1, &Input { lmb_down: true, ..Default::default() }, HZ, |_| {});
    run(&mut g, 4.0, &Input::default(), HZ, |_| {});
    assert!(far(&g) > last + 1.0, "放下以后镜头没退回去");
}

/// 走、跑、越跑越快，急停不滑，跳得过一人高的坎
#[test]
fn moves_crisply() {
    let mut g = island("move");
    put(&mut g, 0.0, -58.0, 90.0, -11.0);
    let pace = |g: &Game| flat(g.me.vel);
    run(&mut g, 0.35, &go(1.0, 0.0, true), HZ, |_| {});
    assert!(pace(&g) > 6.0, "起步太慢：{}", pace(&g));
    let from = g.me.pos;
    run(&mut g, 0.6, &go(0.0, 0.0, false), HZ, |_| {});
    assert!(pace(&g) < 0.1 && flat(g.me.pos - from) < 0.7, "停下还滑了 {}", flat(g.me.pos - from));
    let floor = g.me.pos.y;
    let mut top = 0.0f32;
    run(&mut g, 0.45, &Input { jump: true, ..Default::default() }, HZ, |g| top = top.max(g.me.pos.y - floor));
    run(&mut g, 0.6, &Input::default(), HZ, |g| top = top.max(g.me.pos.y - floor));
    assert!(top > 0.9 && top < 1.3, "跳了 {top} 米");
}

/// 设置里的两个开关：切换奔跑时按一下就一直跑，停步为止；反转后鼠标往上推是往下看
#[test]
fn switches() {
    let mut g = island("switch");
    put(&mut g, 0.0, -58.0, 90.0, -11.0);
    let pace = |g: &Game| flat(g.me.vel);
    g.settings.toggle_run = true;
    run(&mut g, 0.1, &go(1.0, 0.0, true), HZ, |_| {});
    run(&mut g, 0.8, &go(1.0, 0.0, false), HZ, |_| {});
    assert!(pace(&g) > 6.0, "按一下以后没有一直跑：{}", pace(&g));
    run(&mut g, 0.5, &go(0.0, 0.0, false), HZ, |_| {});
    run(&mut g, 0.8, &go(1.0, 0.0, false), HZ, |_| {});
    assert!(pace(&g) < 4.6, "停过步还在跑：{}", pace(&g));
    let up = Input { look: vec2(0.0, 0.1), ..Default::default() };
    let was = g.me.pitch;
    run(&mut g, HZ, &up, HZ, |_| {});
    let one = g.me.pitch - was;
    g.settings.invert = true;
    let was = g.me.pitch;
    run(&mut g, HZ, &up, HZ, |_| {});
    let two = g.me.pitch - was;
    assert!(one.abs() > 0.05 && (one + two).abs() < 0.02, "反转上下没起作用：{one} {two}");
}

/// 高速掉头：先沿原方向滑一小步刹停，再加速往回跑。不同帧率下滑多远、用多久一致，镜头不抖
#[test]
fn turns_back_with_a_skid() {
    let mut seen = vec![];
    for hz in [30.0, 60.0, 144.0] {
        let mut g = island(&format!("skid{hz}"));
        put(&mut g, 0.0, -62.0, 90.0, -11.0);
        run(&mut g, 1.0, &go(1.0, 0.0, true), 1.0 / hz, |_| {});
        let (from, dir) = (g.me.pos, g.me.dir().with_y(0.0).normalize());
        let (mut far, mut stop, mut back, mut t) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut eye, mut pos, mut slip, mut shake) = (g.cam.at, g.me.pos, None::<Vec3>, 0.0f32);
        run(&mut g, 1.0, &go(-1.0, 0.0, true), 1.0 / hz, |g| {
            t += 1.0 / hz;
            let v = g.me.vel.dot(dir);
            far = far.max((g.me.pos - from).dot(dir));
            if v > 0.0 { stop = t }
            if v > -6.0 { back = t }
            // 镜头相对人的移动应当一点点变，不能一帧往前一帧往后
            let s = (g.cam.at - eye) - (g.me.pos - pos);
            shake = shake.max(slip.map_or(0.0, |l| (s - l).length()));
            (eye, pos, slip) = (g.cam.at, g.me.pos, Some(s));
        });
        println!("{hz} 赫兹：滑 {far:.3} 米，{stop:.3} 秒刹停，{back:.3} 秒跑回 6 米每秒，镜头一帧变 {shake:.3}");
        assert!((0.35..0.85).contains(&far), "滑了 {far} 米");
        assert!(stop > 0.1 && back < 0.5, "刹得太急或掉头太慢");
        if hz >= 60.0 {
            assert!(shake < 0.08, "刹步时镜头抖了 {shake}");
        }
        seen.push((far, stop, back, (g.me.pos - from).dot(dir), 1.0 / hz));
    }
    let b = seen[1];
    for a in &seen {
        assert!((a.0 - b.0).abs() < 0.03 && (a.3 - b.3).abs() < 0.12, "滑的距离随帧率变：{seen:?}");
        assert!((a.1 - b.1).abs() < a.4 + b.4 && (a.2 - b.2).abs() < a.4 + b.4, "用的时间随帧率变：{seen:?}");
    }
}
/// 走路往回、跑着拐直角弯、停下都不刹步；刹到一半能跳，也能改主意
#[test]
fn skids_only_when_it_should() {
    let mut g = island("noskid");
    let mut braked = |a: Input, b: Input, gap: f32| {
        put(&mut g, 0.0, -62.0, 90.0, -11.0);
        run(&mut g, 1.0, &a, HZ, |_| {});
        if gap > 0.0 {
            run(&mut g, gap, &go(0.0, 0.0, false), HZ, |_| {});
        }
        let mut n = 0;
        run(&mut g, 0.6, &b, HZ, |g| n += g.me.act(&g.sim, Vec3::ZERO).brake.is_some() as i32);
        n
    };
    assert_eq!(braked(go(1.0, 0.0, false), go(-1.0, 0.0, false), 0.0), 0, "慢走往回也刹步");
    assert_eq!(braked(go(1.0, 0.0, true), go(0.0, 1.0, true), 0.0), 0, "拐直角弯也刹步");
    assert_eq!(braked(go(1.0, 0.0, true), go(0.0, 0.0, false), 0.0), 0, "停下也算掉头");
    assert!(braked(go(1.0, 0.0, true), go(-1.0, 0.0, true), 0.0) > 5);
    assert!(braked(go(1.0, 0.0, true), go(-1.0, 1.0, true), 0.0) > 5, "斜着往回没刹步");
    assert!(braked(go(1.0, 0.0, true), go(-1.0, 0.0, true), 0.034) > 1, "换键时松开两帧就不刹步了");
    // 刹到一半
    for (i, what) in [(Input { jump: true, ..go(-1.0, 0.0, true) }, "跳"), (go(1.0, 0.0, true), "继续往前跑")] {
        put(&mut g, 0.0, -62.0, 90.0, -11.0);
        run(&mut g, 1.0, &go(1.0, 0.0, true), HZ, |_| {});
        run(&mut g, 0.06, &go(-1.0, 0.0, true), HZ, |_| {});
        assert!(g.me.act(&g.sim, Vec3::ZERO).brake.is_some_and(|p| p > 0.2 && p < 0.8));
        run(&mut g, HZ, &i, HZ, |_| {});
        assert!(g.me.act(&g.sim, Vec3::ZERO).brake.is_none(), "刹步时想{what}，没有马上听");
        assert!(what != "跳" || g.me.vel.y > 3.0, "刹步时跳不起来");
    }
}

/// 崖边、板头、水边：滑出去没有地面就不滑，立刻反向，和没有刹步时一样近
#[test]
fn no_skid_over_an_edge() {
    // 没有刹步时，从速度 v 反向加速到 u，沿原方向最多冲出多远
    let least = |v: f32, u: f32| {
        let t = (1.0 + v / u).ln() / 11.0;
        (v + u) * (1.0 - (-11.0 * t).exp()) / 11.0 - u * t
    };
    let mut g = island("edge");
    // 起点、跑的方向、到边有多远。栈桥和断桥都由木板拼成，中间有缝
    let turn = 78f32.to_radians();
    let (px, pz) = (turn.cos(), -turn.sin());
    let pier = if g.sim.ground(-26.0 + px * 7.0, 25.5 + pz * 7.0) < g.sim.ground(-26.0 - px * 7.0, 25.5 - pz * 7.0) { 1.0 } else { -1.0 };
    let spots = [
        ("断桥头", vec3(0.0, 0.0, 44.8), vec3(0.0, 0.0, -1.0), 44.8 - 39.2),
        ("栈桥头", vec3(-26.0 - px * pier * 1.2, 0.0, 25.5 - pz * pier * 1.2), vec3(px, 0.0, pz) * pier, if pier > 0.0 { 6.12 } else { 6.0 }),
        ("石崖边", vec3(-35.0, 0.0, -21.8), vec3(0.0, 0.0, 1.0), 6.3),
    ];
    for (name, at, d, long) in spots {
        for (left, slides) in [(1.4, true), (0.6, false), (0.4, false)] {
            put(&mut g, at.x, -at.z, 0.0, -11.0);
            g.me.yaw = (-d.x).atan2(-d.z);
            // 从高处落到桥面上
            let deck = g.sim.ray(at.with_y(g.sim.ground(at.x, at.z) + 6.0), Vec3::NEG_Y, 9.0).unwrap().1.y;
            g.me.pos = at.with_y(deck + 0.95);
            run(&mut g, 0.4, &go(0.0, 0.0, false), HZ, |_| {});
            let gone = |g: &Game| (g.me.pos - at).dot(d);
            for _ in 0..180 {
                if gone(&g) > long - left - 0.12 {
                    break;
                }
                run(&mut g, HZ, &go(1.0, 0.0, true), HZ, |_| {});
            }
            let (from, v, floor) = (gone(&g), flat(g.me.vel), g.me.pos.y);
            assert!(v > 6.5 && g.me.grounded, "{name}：没跑起来 {v}，走了 {from}");
            let (mut far, mut braked, mut low) = (0.0f32, false, floor);
            run(&mut g, 0.4, &go(-1.0, 0.0, true), HZ, |g| {
                far = far.max(gone(g) - from);
                low = low.min(g.me.pos.y);
                braked |= g.me.act(&g.sim, Vec3::ZERO).brake.is_some();
            });
            println!("{name} 离边 {:.2} 米，速度 {v:.1}：冲出 {far:.2}，不刹步时 {:.2}，低了 {:.2}", long - from, least(v, 7.0), floor - low);
            assert_eq!(braked, slides, "{name}：离边 {left} 米");
            assert!(slides || far < least(v, 8.4) + 0.05 && far < 0.35, "{name}：掉头多滑了 {far}");
            assert!(floor - low < 0.6, "{name}：掉下去了");
        }
    }
}
