//! 长时间自动玩：在各地走动、打砸、放火、浇水、搬东西、开关界面、存档读档，看玩得越久会不会越慢、越占内存、存档越大。
//! 用法：soak [游戏里多少分钟=120] [随机开头=1] [每多少步画一帧=90，0 不画] [在哪：0 岛上，1 实验场，每分钟复原一次、每五分钟重新读一遍内容]
//!
//! 每五分钟一行：内存、存档大小、每步多少毫秒、世界里有多少东西。中途出错会说清在哪一刻、正在做什么。
use engine::base::math::*;
use engine::view::render::{all, instance, shot_format, Renderer, Ui};
use lulu::game::{Game, Input, Mode, TOOLS};

const STEP: f32 = 1.0 / 60.0;
/// 去哪些地方：东、北（米）。每处待一阵，来回走很多遍
const STOPS: [(f32, f32); 26] = [
    (60., 384.), (108., 372.), (130., 405.), (146., 406.), (-20., 645.), (-17., 698.), (17., 684.), (40., 746.), (40., 790.), (556., 146.), (560., 121.), (627., 256.), (631., 300.),
    (632., 328.), (-496., 202.), (-527., 224.), (-545., 236.), (-604., 134.), (530., -495.), (595., -420.), (120., 180.), (62., 50.), (0., -6.), (-160., 462.), (-240., 454.), (-1., -60.),
];
/// 实验场里去哪些地方
const LAB: [(f32, f32); 8] = [(-39., -22.), (-39., -15.), (-21., -18.), (-8., -15.), (-2., -3.), (12., -8.), (-23., -3.), (-36., -6.)];
#[derive(Debug, Clone, Copy)]
enum Do {
    Walk,
    /// 用第几样工具
    Use(usize),
    Grab,
    Throw,
    Stow,
    Pages,
    Tie,
    Boom,
    Idle,
}
const DEEDS: [Do; 18] = [Do::Walk, Do::Walk, Do::Walk, Do::Walk, Do::Use(1), Do::Use(1), Do::Use(1), Do::Use(2), Do::Use(2), Do::Use(3), Do::Use(4), Do::Use(5), Do::Grab, Do::Throw, Do::Stow, Do::Pages, Do::Tie, Do::Boom];

fn memory() -> f32 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    s.split(' ').nth(1).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) * 4096.0 / 1048576.0
}
/// 转头看着一个点
fn face(g: &mut Game, p: Vec3) {
    for _ in 0..3 {
        g.aim_camera();
        let d = p - g.cam.at;
        g.me.yaw = (-d.x).atan2(-d.z);
        g.me.pitch = d.y.atan2(vec2(d.x, d.z).length());
    }
}
fn put(g: &mut Game, x: f32, y: f32) {
    for _ in 0..2 {
        g.me.pos = vec3(x, g.sim.ground(x, -y).max(0.0) + 0.95, -y);
        g.sim.arrive(g.me.pos);
    }
    g.me.vel = Vec3::ZERO;
}
/// 界面和画面也一起跑，东西堆在显卡那边也看得出来
fn paint(g: &mut Game, r: &mut Renderer, i: &Input) {
    let (w, h) = (320, 180);
    r.ui.size = vec2(w as f32, h as f32);
    let (v, l, fx) = g.render(r);
    let mut u = std::mem::replace(&mut r.ui, Ui::empty());
    g.ui(&mut u, i);
    r.ui = u;
    r.shot(&g.sim, &v, &l, &fx, w, h);
}

fn main() {
    let a: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let get = |k: usize, d| a.get(k).copied().unwrap_or(d);
    let (minutes, seed, every) = (get(0, 120), get(1, 1), get(2, 90));
    let dir = std::env::temp_dir().join(format!("lulu-soak-{}", std::process::id()));
    let lab = get(3, 0) == 1;
    let mut g = if lab { Game::lab(false) } else { Game::new(false) };
    g.save_path = dir.join("a.sav").to_string_lossy().into();
    if !lab {
        g.start_new();
    }
    g.gm_run("all");
    // 指令只用来给齐本事，这一局照常存档
    g.gm.used = false;
    g.me.state = Default::default();
    let mut r = (every > 0).then(|| Renderer::new(None, &instance(None, all()), Some(shot_format())).expect("开不了显卡"));
    let mut rng = Rng::new(seed as u32);
    let mut near = |n: usize| (rng.f() * n as f32) as usize % n;
    let (mut took, mut row) = (vec![], 0);
    let (mut act, mut left, mut stop, mut goal) = (Do::Idle, 0usize, near(STOPS.len()), Vec3::ZERO);
    let mut last = (0, Vec3::ZERO);
    let (mut downs, mut loads) = (0, 0);
    for n in 0..minutes * 3600 {
        // 出错时说得出是哪一刻
        if n % 60 == 0 {
            last = (n, g.me.pos);
            let _ = std::fs::write(dir.join("now.txt"), format!("第 {n} 步（{:.1} 分）{act:?} 在 {:?}", n as f32 / 3600.0, last.1));
        }
        if lab && n % (20 * 60) == 0 {
            let at = LAB[near(LAB.len())];
            put(&mut g, at.0, at.1);
        }
        if !lab && n % (45 * 60) == 0 {
            stop = (stop + 1 + near(4)) % STOPS.len();
            put(&mut g, STOPS[stop].0, STOPS[stop].1);
        }
        // 每六分钟存一次、回主菜单、再读回来
        if !lab && n % (6 * 3600) == 6 * 3600 - 1 {
            g.front.paused = false;
            g.to_title();
            g.resume();
            assert!(g.mode == Mode::Island, "存好的档读不回来");
            loads += 1;
        }
        let mut i = Input::default();
        if lab && n % 3600 >= 3598 {
            // 连按两下复原；第五回换成重新读内容
            i.reload = n % (5 * 3600) == 5 * 3600 - 1;
            i.reset = !i.reload;
            loads += n % 2;
        }
        if left == 0 {
            act = DEEDS[near(DEEDS.len())];
            left = 40 + near(200);
            i.esc = g.front.menu || g.front.packing || g.front.map || g.front.paused;
            let here = g.me.pos;
            // 要动手的话，挑一件近处的东西
            let close: Vec<usize> = (0..g.sim.parts.len()).filter(|k| g.sim.parts[*k].alive && g.sim.pos(*k).distance(here) < 5.0).collect();
            let far = here + vec3(near(41) as f32 - 20.0, 0.0, near(41) as f32 - 20.0);
            goal = if close.is_empty() || matches!(act, Do::Walk) { vec3(far.x, g.sim.ground(far.x, far.z), far.z) } else { g.sim.pos(close[near(close.len())]) };
            face(&mut g, goal);
            match act {
                Do::Use(k) => i.tool = Some(k.min(TOOLS.len() - 1)),
                Do::Grab => i.tool = Some(0),
                Do::Throw => i.rmb_down = true,
                Do::Stow => i.stow = true,
                Do::Tie => i.tie = true,
                Do::Pages => (i.bag, i.map, i.notes) = [(true, false, false), (false, true, false), (false, false, true)][near(3)],
                Do::Boom if near(3) == 0 => drop(g.sim.spawn_asset("powder_keg", goal + Vec3::Y * 0.3, 0.0)),
                _ => {}
            }
        }
        left -= 1;
        match act {
            Do::Walk => {
                (i.fwd, i.run, i.jump) = (1.0, near(3) > 0, near(90) == 0);
                if near(120) == 0 {
                    g.me.yaw += near(100) as f32 / 40.0 - 1.25;
                }
            }
            Do::Use(1 | 5) => (i.lmb, i.lmb_down) = (true, left % 40 == 0),
            Do::Use(_) => (i.lmb, i.lmb_down) = (true, left % 200 == 0),
            Do::Grab | Do::Boom => i.lmb_down = left % 60 == 30,
            Do::Tie => i.lmb_down = left % 90 == 45,
            _ => {}
        }
        // 桶放好了就一直烧到炸
        if matches!(act, Do::Boom) {
            g.sim.tool_fire(goal, STEP);
        }
        let t = std::time::Instant::now();
        g.update(&i, STEP);
        took.push(t.elapsed().as_secs_f32() * 1000.0);
        assert!(g.me.pos.is_finite() && g.me.pos.length() < 3000.0, "人跑到了 {:?}，前一秒在 {:?}", g.me.pos, last);
        if g.me.hero.ail.down() && left == 1 {
            downs += 1;
        }
        if let Some(r) = r.as_mut().filter(|_| n % every == 0) {
            paint(&mut g, r, &i);
        }
        if took.len() == 5 * 3600 {
            row += 5;
            took.sort_by(f32::total_cmp);
            let at = |k: f32| took[((took.len() - 1) as f32 * k) as usize];
            let (a, b, c) = (at(0.5), at(0.99), at(1.0));
            took.clear();
            let t = std::time::Instant::now();
            g.save_now();
            let save = t.elapsed().as_secs_f32() * 1000.0;
            let size = std::fs::metadata(&g.save_path).map_or(0.0, |m| m.len() as f32 / 1024.0);
            let s = &g.sim;
            println!(
                "{row:3} 分　内存 {:5.0} MB　存档 {size:6.0} KB {save:4.1} 毫秒　每步 中位 {a:.2} 99% {b:.2} 最长 {c:.1}　部件 {}/{} 组 {} 刚体 {} 形状 {} 气团 {} 效果 {}　倒下 {downs} 读档 {loads}",
                memory(), s.parts.iter().filter(|p| p.alive).count(), s.parts.len(), s.ents.len(), s.phys.bodies.len(), s.phys.colliders.len(), s.clouds.len(), s.fx.len()
            );
            if let Some(r) = &r {
                println!("        {}", r.stock());
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
