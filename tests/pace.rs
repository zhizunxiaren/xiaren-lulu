//! 村民每一步要算多久。玩家来回跑、村里有火、有人在找路，都不能哪一步突然慢下来。
//! 看数字：cargo test --release --test pace -- --nocapture
use engine::base::math::*;
use engine::base::meter;
use lulu::game::{Game, Input};

/// 跑两分半，每一步村民花了几毫秒、实地探了几次；窗口挪了几次
fn run() -> (Vec<f32>, Vec<usize>, usize) {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-pace-{}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.story.done.push("q1".into());
    g.story.tools = [true, true, true, true, true, true, false];
    g.sim.hour = 7.9;
    g.me.pos = vec3(0.0, 0.0, 8.0);
    g.sim.arrive(g.me.pos);
    g.me.pos.y = g.sim.ground(0.0, 8.0) + 0.95;
    // 每隔一阵地表窗口就要跟着人挪一次，认过的路全部重来
    let way = [(0.0, 60.0), (28.0, 75.0), (0.0, 0.0), (30.0, -5.0), (-30.0, 5.0), (0.0, 50.0), (45.0, 20.0), (0.0, -5.0)];
    let (mut ms, mut work, mut moves, mut k) = (vec![], vec![], 0, 0);
    for step in 0..60 * 150 {
        let d = vec2(way[k % way.len()].0 - g.me.pos.x, -way[k % way.len()].1 - g.me.pos.z);
        k += (d.length() < 2.0 || step % 1500 == 1499) as usize;
        g.me.yaw = (-d.x).atan2(-d.y);
        if step % 900 == 300 {
            let p = g.me.pos + g.me.dir().with_y(0.0) * 4.0;
            g.sim.tool_fire(vec3(p.x, g.sim.ground(p.x, p.z), p.z), 3.0);
        }
        g.me.state = Default::default();
        // 任务要看两处通不通，和断桥、矿口那两章一样
        (g.people.linked("south", "village"), g.people.linked("village", "mine"));
        let (was, at) = (g.sim.nav.probes, g.sim.field.at);
        meter::take();
        g.update(&Input { fwd: 1.0, run: true, jump: step % 90 < 10, ..Default::default() }, 1.0 / 60.0);
        ms.push(meter::take().iter().find(|s| s.0 == "·村民").map_or(0.0, |s| s.1));
        work.push(g.sim.nav.probes - was);
        moves += (g.sim.field.at != at) as usize;
    }
    (ms, work, moves)
}

#[test]
fn folk_never_stall() {
    // 同样的走法两遍，每一步取快的那遍：被系统打断的不算，真慢的两遍都慢
    let (a, work, moves) = run();
    let (b, again, _) = run();
    assert!(work == again, "两遍走得不一样");
    let ms: Vec<f32> = a.iter().zip(&b).map(|(a, b)| a.min(*b)).collect();
    let most = *work.iter().max().unwrap();
    let mut v = ms.clone();
    v.sort_by(f32::total_cmp);
    let n = v.len();
    eprintln!("村民：{n} 步，中位 {:.2}，99% {:.2}，最长 {:.2} 毫秒；一步最多探 {most} 次；窗口挪了 {moves} 次", v[n / 2], v[n * 99 / 100], v[n - 1]);
    assert!(moves > 10 && ms.len() > 1000, "没跑起来");
    assert!(most > 100, "没在找路");
    // 探多少次和机器快慢无关，原来是一万七千次
    assert!(most < 1000, "一步探了 {most} 次");
    // 时间放宽，慢机器也过得去，只拦成倍变慢
    assert!(v[n * 99 / 100] < 4.0 && v[n - 1] < 7.0);
}
