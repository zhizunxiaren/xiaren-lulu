//! 走远：窗口跟着人挪的那一帧不能卡，挪完画出来的和从头画的一样。
use engine::base::math::*;
use engine::base::meter;
use engine::view::render::{all, instance, shot_format, Renderer, View};
use lulu::game::{Game, Input};

/// 从草坡斜着跑进林子，再斜着跑出来，两个方向都要换窗口
const WAY: [Vec2; 4] = [vec2(230.0, -441.0), vec2(300.0, -441.0), vec2(380.0, -420.0), vec2(450.0, -350.0)];
/// 机器跑得正常时 yard 要多少毫秒
const YARD: f32 = 1.05;
/// 飞奔，米每秒
const RUN: f32 = 8.4;

fn start(name: &str) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-stride-{name}-{}", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.me.state = Default::default();
    put(&mut g, WAY[0]);
    g.sim.arrive(g.me.pos);
    g
}
fn put(g: &mut Game, p: Vec2) {
    g.me.pos = vec3(p.x, g.sim.ground(p.x, p.y).max(0.0) + 0.95, p.y);
    g.me.vel = Vec3::ZERO;
}
fn renderer() -> Renderer {
    let mut r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
    (r.steady, r.every) = (false, 0);
    r
}
/// 沿着 WAY 跑，每一帧先摆好人再调用 f
fn run(g: &mut Game, mut f: impl FnMut(&mut Game)) {
    let mut p = WAY[0];
    for to in &WAY[1..] {
        while p.distance(*to) > 0.01 {
            p += (*to - p).normalize() * (RUN / 60.0).min(p.distance(*to));
            put(g, p);
            f(g);
        }
    }
}
/// 每一帧的毫秒数，那一帧窗口挪没挪，时间花在哪
fn clock() -> Vec<(f32, bool, String)> {
    let mut g = start("clock");
    let mut r = renderer();
    // 只准备，不真的画：这里没有显卡
    r.dry = true;
    let size = wgpu::Extent3d { width: 320, height: 180, depth_or_array_layers: 1 };
    let to = r.dev.create_texture(&wgpu::TextureDescriptor {
        label: None,
        view_formats: &[],
        texture_binding_view_dimension: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: shot_format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
    });
    let to = to.create_view(&Default::default());
    let mut out = vec![];
    run(&mut g, |g| {
        meter::take();
        let (at, t) = (g.sim.field.at, std::time::Instant::now());
        g.update(&Input::default(), 1.0 / 60.0);
        let (view, lights, fx) = g.render(&mut r);
        r.draw(&g.sim, &view, &lights, &fx, &to, size.width, size.height);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let parts: Vec<String> = meter::take().iter().filter(|x| x.1 > 0.3).map(|x| format!("{} {:.1}", x.0, x.1)).collect();
        out.push((ms, g.sim.field.at != at, parts.join(" ")));
        r.settle();
    });
    out
}
/// 这台机器现在有多快：搬一堆数、算一堆数，取最快的一次，毫秒
fn yard() -> f32 {
    let from: Vec<f32> = (0..1 << 21).map(|k| k as f32).collect();
    let mut to = vec![0.0f32; from.len()];
    (0..30)
        .map(|_| {
            let t = std::time::Instant::now();
            to.copy_from_slice(&from);
            to.iter_mut().for_each(|x| *x = (*x * 0.5 + 1.0).sqrt());
            std::hint::black_box(&to);
            t.elapsed().as_secs_f32() * 1000.0
        })
        .fold(f32::MAX, f32::min)
}
/// 用户的机器比这里快三成：他那边 7 毫秒以内，这里就是 9 毫秒以内。
/// 同一台机器有时会整个慢下来三四成，所以先量它现在有多快，慢了就按比例放宽，最多放宽一半。
/// 同一条路跑两遍，做的事一模一样，每一帧取快的那次，免得把别的程序抢走的时间算进来
#[test]
fn running_far_is_smooth() {
    let before = yard();
    let (a, b) = (clock(), clock());
    let slow = (before.max(yard()) / YARD).clamp(1.0, 1.5);
    let most = 9.0 * slow;
    assert_eq!(a.len(), b.len());
    let all: Vec<&(f32, bool, String)> = a.iter().zip(&b).map(|(a, b)| if a.0 < b.0 { a } else { b }).collect();
    let moves: Vec<usize> = (60..all.len()).filter(|k| all[*k].1).collect();
    assert!(moves.len() > 10, "窗口只挪了 {} 次", moves.len());
    // 刚挪完的几帧还要接着种树、传剩下的地表，也算在内
    let worst = |r: std::ops::Range<usize>| {
        let x = moves.iter().flat_map(|k| &all[k + r.start..(k + r.end).min(all.len())]).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        println!("{:.1} 毫秒：{}", x.0, x.2);
        x.0
    };
    let (now, after) = (worst(0..1), worst(1..30));
    println!("窗口挪了 {} 次，那一帧最长 {now:.1} 毫秒，之后半秒里最长 {after:.1} 毫秒。机器比平时慢 {slow:.2} 倍（{before:.2}），线画在 {most:.1}", moves.len());
    assert!(now < most && after < most, "挪窗口卡了一下：{now:.1}、{after:.1} 毫秒");
}
/// 地表是一段段补进显存的。一路跑过去、边跑边画，停下来以后和从头画的一模一样
#[test]
fn the_ground_drawn_piecemeal_is_whole() {
    let mut g = start("whole");
    let mut r = renderer();
    let look = |g: &Game| View { eye: g.me.pos + Vec3::Y * 30.0, dir: vec3(0.6, -0.5, 0.4).normalize(), fov: 80.0, hour: 12.0, time: 0.0 };
    let mut n = 0;
    run(&mut g, |g| {
        let at = g.sim.field.at;
        g.update(&Input::default(), 1.0 / 60.0);
        n += 1;
        if g.sim.field.at != at || n % 40 == 0 {
            r.shot(&g.sim, &look(g), &[], &[], 96, 54);
        }
    });
    let v = look(&g);
    // 剩下没传的，再画几帧就补齐
    (0..60).for_each(|_| drop(r.shot(&g.sim, &v, &[], &[], 96, 54)));
    for dir in [v.dir, vec3(-0.6, -0.5, 0.4), vec3(0.1, -1.0, -0.4)] {
        let v = View { dir: dir.normalize(), ..v };
        let (a, b) = (r.shot(&g.sim, &v, &[], &[], 320, 180), renderer().shot(&g.sim, &v, &[], &[], 320, 180));
        let off = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 6)).count();
        assert!(off < 60, "有 {off} 个点和从头画的不一样");
    }
}
/// 林子分几步种：一棵树要么是画出来的，要么是真的，没有哪一步两样都不是，也没有哪一步两样都是
#[test]
fn a_wood_half_planted_has_no_holes() {
    let mut g = start("wood");
    let painted = |g: &Game| {
        let (x, z) = ((g.me.pos.x / 16.0).floor() as i32, (g.me.pos.z / 16.0).floor() as i32);
        let mut out = vec![];
        (-3..=3).for_each(|a| (-3..=3).for_each(|b| g.sim.ghosts((x + a, z + b), false, &mut out)));
        out.iter().map(|o| o.pos).collect::<Vec<_>>()
    };
    // 远处那些树的每一块，后来都该有真的部件在同一个地方
    let (mut was, mut turned, mut half) = (painted(&g), 0, 0);
    run(&mut g, |g| {
        g.sim.focus = g.me.pos;
        g.sim.step();
        let now = painted(g);
        let key = |p: &Vec3| (p.x.to_bits(), p.y.to_bits(), p.z.to_bits());
        let left: std::collections::HashSet<_> = now.iter().map(key).collect();
        let near = |p: &Vec3| ((p.x - g.me.pos.x).abs()).max((p.z - g.me.pos.z).abs()) < 40.0;
        let gone: Vec<Vec3> = was.iter().filter(|p| near(p) && !left.contains(&key(p))).copied().collect();
        if !gone.is_empty() {
            let real: Vec<Vec3> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive).map(|i| g.sim.pos(i)).collect();
            let lost = gone.iter().filter(|p| !real.iter().any(|q| q.distance(**p) < 0.3)).count();
            assert_eq!(lost, 0, "{} 块树不见了", lost);
            turned += gone.len();
            half += 1;
        }
        was = now;
    });
    println!("{turned} 块树在 {half} 步里变成真的");
    assert!(turned > 200 && half > 30, "没怎么遇上林子：{turned} 块、{half} 步");
}
