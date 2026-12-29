//! 开放世界：远处的改变能留下，走动时没有长停顿，野生动物按世界的规则活动，新的身手管用。
use engine::base::math::*;
use lulu::game::{Game, Goal, Input, Mode};
use engine::view::audio::Tune;
use engine::view::render::{Text, Ui};
use lulu::game::settings::{Ease, Settings};
use lulu::wild::{Beast, Mood};

fn island(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-world-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    g.story.tools = [true, true, true, true, true, true, false];
    g.me.state = Default::default();
    g
}
fn put(g: &mut Game, x: f32, y: f32) {
    let at = |g: &Game| vec3(x, g.sim.ground(x, -y) + 0.95, -y);
    g.me.pos = at(g);
    g.sim.arrive(g.me.pos);
    g.me.pos = at(g);
    g.me.vel = Vec3::ZERO;
}
fn tick(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
/// 某处一圈里：地面平均高度、烧焦的比例、活着的树叶块数
fn look(g: &Game, x: f32, y: f32, r: f32) -> (f32, f32, usize) {
    let s = &g.sim;
    let c = s.field.around(vec2(x, -y), r);
    let n = c.len() as f32;
    let leaf = s.lib().find("leaf").unwrap();
    let trees = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == leaf && vec2(s.pos(*i).x, s.pos(*i).z).distance(vec2(x, -y)) < r).count();
    (c.iter().map(|i| s.field.h[*i]).sum::<f32>() / n, c.iter().filter(|i| s.field.soot[**i] > 0.4).count() as f32 / n, trees)
}

/// 在北岸挖坑、烧林子、留下一个箱子，走到沙漠再回来，存档再读回来，都还在
#[test]
fn far_changes_stay() {
    let mut g = island("far");
    let (x, y) = (-120.0, 470.0);
    put(&mut g, x, y);
    tick(&mut g, &Input::default(), 0.5);
    let fresh = look(&g, x, y, 14.0);
    assert!(fresh.2 > 10, "这里本来应该是树林：{fresh:?}");
    for k in 0..6 {
        g.sim.reshape(vec3(x + 5.0, 0.0, -y + (k % 3) as f32), 2.5, -0.5);
    }
    let p = vec3(x - 3.0, g.sim.ground(x - 3.0, -y) + 0.1, -y);
    g.sim.spawn_asset("crate", p, 0.4).unwrap();
    for k in 0..40 {
        let a = k as f32 * 2.4;
        let r = 1.0 + k as f32 * 0.3;
        let (px, pz) = (x + r * a.cos(), -y + r * a.sin());
        for dy in [0.1, 1.0, 2.5, 4.0] {
            let at = vec3(px, g.sim.ground(px, pz) + dy, pz);
            for _ in 0..6 {
                g.sim.tool_fire(at, 0.1);
            }
        }
    }
    // 站远一点等火烧完
    put(&mut g, x + 40.0, y);
    tick(&mut g, &Input::default(), 45.0);
    let burnt = look(&g, x, y, 14.0);
    assert!(burnt.2 + 6 < fresh.2, "树没怎么烧：{fresh:?} -> {burnt:?}");
    assert!(burnt.1 > 0.2 && burnt.0 < fresh.0 - 0.03, "地没有变：{fresh:?} -> {burnt:?}");
    let crates = |g: &Game| g.sim.parts.iter().filter(|p| p.alive && g.sim.ents[p.ent].name == "crate").count();
    // 出远门
    put(&mut g, 560.0, 142.0);
    tick(&mut g, &Input::default(), 2.0);
    g.save_now();
    let ash = g.sim.happened.len();
    g.to_title();
    g.resume();
    assert!(g.mode == Mode::Island && g.sim.happened.len() == ash);
    put(&mut g, x + 40.0, y);
    tick(&mut g, &Input::default(), 1.0);
    let back = look(&g, x, y, 14.0);
    assert!((back.0 - burnt.0).abs() < 0.03 && (back.1 - burnt.1).abs() < 0.08, "回来以后地不一样：{burnt:?} -> {back:?}");
    assert!(back.2 <= burnt.2 + 3, "烧掉的树又长回来了：{burnt:?} -> {back:?}");
    let near = (0..g.sim.parts.len()).any(|i| g.sim.parts[i].alive && g.sim.ents[g.sim.parts[i].ent].name == "crate" && g.sim.pos(i).distance(p) < 20.0);
    assert!(near || crates(&g) == 0 && burnt.1 > 0.5, "箱子不见了");
}
/// 第二阶段的存档还能接着玩
#[test]
fn old_save_opens() {
    match std::env::var("OLD_SAVE") {
        Ok(p) => reopen(&p, 100),
        // 第二阶段的存档停在村里，第三阶段的停在野外，身边的东西少一些；0.8 的停在营火边，0.12 的停在灯塔
        Err(_) => [("tests/data/stage2.sav", 500), ("tests/data/stage3.sav", 200), ("tests/data/stage8.sav", 200), ("tests/data/stage9.sav", 200), ("tests/data/stage12.sav", 200)].iter().for_each(|(p, n)| reopen(p, *n)),
    }
}
fn reopen(path: &str, least: usize) {
    let mut g = island("old");
    let _ = std::fs::remove_file(format!("{}.old", g.save_path));
    std::fs::copy(path, &g.save_path).unwrap();
    g.to_title_unsaved();
    g.resume();
    assert_eq!(g.mode, Mode::Island, "旧存档读不出来");
    assert!(std::path::Path::new(&format!("{}.old", g.save_path)).is_file(), "旧存档没有留底");
    let p = g.me.pos;
    tick(&mut g, &Input::default(), 2.0);
    assert!(g.me.pos.distance(p) < 1.5, "读回来以后位置变了 {p:?} -> {:?}", g.me.pos);
    let n = g.sim.parts.iter().filter(|p| p.alive).count();
    assert!(n > least, "{path} 读出来只有 {n} 个部件，人在 {p:?}");
    put(&mut g, 60.0, 384.0);
    tick(&mut g, &Input::default(), 1.0);
    assert!(g.sim.parts.iter().any(|p| p.alive && g.sim.ents[p.ent].name == "well"), "旧存档里没有新的村子");
    // 再存成新格式
    g.save_now();
    g.resume();
    assert_eq!(g.mode, Mode::Island);
}
/// 一路跑过桦林，世界每步都不能卡
#[test]
fn travel_is_smooth() {
    let mut g = island("trek");
    put(&mut g, 60.0, 380.0);
    let mut worst = vec![];
    let mut p = vec2(60.0, 380.0);
    for q in [vec2(-160.0, 470.0), vec2(-20.0, 655.0), vec2(260.0, 452.0)] {
        while p.distance(q) > 0.5 {
            p += (q - p).clamp_length_max(8.0 / 60.0);
            g.me.pos = vec3(p.x, g.sim.ground(p.x, -p.y).max(0.0) + 0.95, -p.y);
            let t = std::time::Instant::now();
            g.update(&Input::default(), 1.0 / 60.0);
            worst.push(t.elapsed().as_secs_f32() * 1000.0);
            if worst[worst.len() - 1] > 14.0 {
                println!("{:?} {:.1} 毫秒 第 {} 步", p, worst[worst.len() - 1], g.sim.ticks);
            }
        }
    }
    worst.sort_by(f32::total_cmp);
    let n = worst.len();
    println!("{n} 帧 中位 {:.1} 99% {:.1} 最长 {:.1} 毫秒", worst[n / 2], worst[n * 99 / 100], worst[n - 1]);
    // 电脑忙的时候会慢，留出余地
    assert!(worst[n * 99 / 100] < 16.0, "99% 的帧应该在 16 毫秒内：{:.1}", worst[n * 99 / 100]);
    assert!(worst[n - 1] < 80.0, "最长一帧 {:.1} 毫秒", worst[n - 1]);
}

fn herd<'a>(g: &'a Game, name: &str) -> Vec<&'a Beast> {
    g.wild.beasts.iter().filter(|b| g.wild.kinds[b.kind].name == name).collect()
}
/// 找到一处有某种动物的地方，返回它的位置
fn find(g: &mut Game, name: &str, spots: &[(f32, f32)]) -> Vec3 {
    for (x, y) in spots {
        put(g, *x, *y);
        tick(g, &Input::default(), 1.0);
        if let Some(b) = herd(g, name).first() {
            return b.pos;
        }
    }
    panic!("找不到 {name}")
}
const WOODS: [(f32, f32); 7] = [(60.0, 384.0), (-160.0, 470.0), (150.0, 520.0), (-60.0, 520.0), (240.0, 480.0), (0.0, 420.0), (400.0, 400.0)];

#[test]
fn deer_flee_fire_and_people() {
    let mut g = island("deer");
    let p = find(&mut g, "deer", &WOODS);
    // 站到旁边：它们跑开
    put(&mut g, p.x + 6.0, -p.z);
    let near = |g: &Game| herd(g, "deer").iter().map(|b| b.pos.distance(g.me.pos)).fold(999.0, f32::min);
    let a = near(&g);
    tick(&mut g, &Input { fwd: 0.6, ..Default::default() }, 4.0);
    assert!(near(&g) > a + 4.0, "鹿没有躲人 {a} -> {}", near(&g));
    // 远处看着，在鹿旁边点火
    let p = herd(&g, "deer")[0].pos;
    put(&mut g, p.x + 45.0, -p.z);
    let p = herd(&g, "deer").iter().min_by(|a, b| a.pos.distance(p).total_cmp(&b.pos.distance(p))).unwrap().pos;
    let at = vec3(p.x + 2.0, g.sim.ground(p.x + 2.0, p.z), p.z);
    let _ = g.sim.spawn_asset("hay", at, 0.0);
    let i = (0..g.sim.parts.len()).rev().find(|i| g.sim.parts[*i].alive).unwrap();
    for _ in 0..20 {
        g.sim.heat_part(i, 400.0);
    }
    g.sim.ignite_part(i);
    let mut ran = false;
    for _ in 0..12 {
        tick(&mut g, &Input::default(), 0.5);
        ran |= herd(&g, "deer").iter().any(|b| b.mood == Mood::Flee);
    }
    assert!(ran, "鹿不怕火；火点 {:?}", g.sim.nav.fires.len());
}
#[test]
fn wolves_hunt_and_fear_torch() {
    let mut g = island("wolf");
    let p = find(&mut g, "wolf", &WOODS);
    g.sim.hour = 23.0;
    // 夜里靠近狼，不拿火会被扑
    put(&mut g, p.x + 9.0, -p.z);
    let mut bitten = false;
    for _ in 0..60 {
        g.sim.hour = 23.0;
        tick(&mut g, &Input::default(), 0.5);
        bitten |= g.fx.shake > 0.3;
        if bitten {
            break;
        }
    }
    // 举着火杖，狼离得远远的
    let q = herd(&g, "wolf").iter().map(|b| b.pos).min_by(|a, b| a.distance(g.me.pos).total_cmp(&b.distance(g.me.pos))).unwrap();
    put(&mut g, q.x + 7.0, -q.z);
    g.me.tool = 2;
    tick(&mut g, &Input { tool: Some(2), ..Default::default() }, 6.0);
    let d = herd(&g, "wolf").iter().map(|b| b.pos.distance(g.me.pos)).fold(999.0, f32::min);
    assert!(d > 9.0, "狼不怕火把，还在 {d} 米");
    println!("被扑到 {bitten}");
}
#[test]
fn game_becomes_meat_and_cooks() {
    let mut g = island("meat");
    let p = find(&mut g, "deer", &WOODS);
    put(&mut g, p.x + 12.0, -p.z);
    tick(&mut g, &Input::default(), 1.0);
    let n = herd(&g, "deer").len();
    let at = herd(&g, "deer")[0].pos;
    g.wild.hurt(at + Vec3::Y * 0.5, 0.8, 900.0);
    tick(&mut g, &Input::default(), 1.0);
    assert!(herd(&g, "deer").len() < n);
    let of = |g: &Game, m: &str| {
        let m = g.sim.lib().find(m).unwrap();
        (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.parts[*i].mat == m).collect::<Vec<_>>()
    };
    let meat = of(&g, "meat");
    assert!(!meat.is_empty(), "没有留下肉");
    for _ in 0..240 {
        for i in &meat {
            if g.sim.parts[*i].alive && g.sim.parts[*i].t < 160.0 {
                g.sim.heat_part(*i, 25.0);
            }
        }
        tick(&mut g, &Input::default(), 0.1);
        if !of(&g, "roast").is_empty() {
            break;
        }
    }
    let r = of(&g, "roast");
    assert!(!r.is_empty(), "肉没烤熟 {:?}", meat.iter().map(|i| (g.sim.parts[*i].t, g.sim.parts[*i].mass)).collect::<Vec<_>>());
    // 死掉的记在存档里
    let lost = g.wild.lost.clone();
    g.save_now();
    g.resume();
    assert_eq!(g.wild.lost, lost);
}
#[test]
fn climb_and_glide() {
    let mut g = island("climb");
    // 赤砂山口旁的崖壁：底下 8 米，上面二十多米
    put(&mut g, 631.0, 297.0);
    g.me.yaw = -std::f32::consts::FRAC_PI_2;
    let (y0, mut top, mut used) = (g.me.pos.y, 0.0f32, 1.0f32);
    for _ in 0..60 * 14 {
        g.me.yaw = -std::f32::consts::FRAC_PI_2;
        g.update(&Input { fwd: 1.0, jump: true, ..Default::default() }, 1.0 / 60.0);
        top = top.max(g.me.pos.y);
        used = used.min(g.me.breath);
    }
    assert!(top > y0 + 6.0, "没爬上去：{y0} -> {top}，停在 {:?} 站地 {} 体力 {used}", g.me.pos, g.me.grounded);
    assert!(used < 0.6, "攀爬没有花体力");
    // 从 30 米高处落下：没有滑翔布很快落地，有就飘出去
    let fall = |g: &mut Game| {
        put(g, 60.0, 384.0);
        // 上一次摔昏过去了，重新站起来
        (g.me.state, g.me.life) = Default::default();
        g.me.pos.y += 30.0;
        g.me.grounded = false;
        g.me.yaw = std::f32::consts::PI;
        let from = g.me.pos;
        let mut t = 0.0;
        while !g.me.grounded && t < 40.0 {
            // 掉下来一会儿，按一下空格
            g.update(&Input { fwd: 1.0, jump: (0.3..0.33).contains(&t), ..Default::default() }, 1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        (t, vec2(g.me.pos.x - from.x, g.me.pos.z - from.z).length())
    };
    let a = fall(&mut g);
    g.sim.happened.insert(lulu::story::GLIDE.into());
    let b = fall(&mut g);
    assert!(a.0 < 4.0 && b.0 > 10.0 && b.1 > 60.0, "滑翔不对：{a:?} {b:?}");
}
#[test]
fn travel_lands_on_ground() {
    let mut g = island("way");
    let ways: Vec<_> = g.people.spots.iter().filter(|s| s.way).cloned().collect();
    assert!(ways.len() > 8);
    for s in ways {
        g.travel(&s);
        tick(&mut g, &Input::default(), 1.0);
        let d = vec2(g.me.pos.x, g.me.pos.z).distance(s.at);
        let h = g.me.pos.y - g.sim.ground(g.me.pos.x, g.me.pos.z);
        assert!(d < 10.0 && h > 0.6 && h < 1.8 && g.me.grounded && !g.me.swim, "{} 落点不对：离 {d}，高 {h}", s.title);
        assert!(g.known(&s.name), "{} 没有记下来", s.title);
    }
}
/// 走远以后还在烧的草火看得见：有火舌、火光和烟，烧完就没有了
#[test]
fn far_fire_shows() {
    let mut g = island("glow");
    put(&mut g, 60.0, 384.0);
    tick(&mut g, &Input::default(), 0.5);
    for p in [vec3(66.0, 0.0, -372.0), vec3(74.0, 0.0, -366.0), vec3(52.0, 0.0, -370.0)] {
        for i in g.sim.field.around(vec2(p.x, p.z), 1.6) {
            g.sim.field.ignite(i);
        }
    }
    tick(&mut g, &Input::default(), 12.0);
    assert!(g.sim.far_fires().is_empty(), "还在眼前的火不该算远处的");
    put(&mut g, 60.0, 200.0);
    tick(&mut g, &Input::default(), 1.0);
    let fires = g.sim.far_fires();
    assert!(!fires.is_empty(), "离开以后火不见了");
    assert!(fires.iter().all(|f| f.0.distance(vec3(63.0, f.0.y, -370.0)) < 60.0 && f.1 > 0.0 && f.1 <= 1.0), "火的位置不对：{fires:?}");
    let eye = vec3(60.0, 12.0, -230.0);
    let fx = g.fx.instances(&g.sim, eye, Vec3::NEG_Z);
    for (kind, what) in [(0.0, "火舌"), (1.0, "烟"), (2.0, "火光")] {
        assert!(fx.iter().any(|f| f.k[0] == kind && f.ps[2] < -300.0), "远处没有{what}");
    }
}

/// 点一下或拖一下设置页，坐标是页面上的
fn poke(g: &mut Game, u: &mut Ui, x: f32, y: f32, down: bool) {
    let i = Input { mouse: vec2(x, y), lmb: true, lmb_down: down, ..Default::default() };
    g.ui(u, &i);
    g.ui(u, &Input { mouse: vec2(x, y), ..Default::default() });
}
#[test]
fn settings_page_changes_and_remembers() {
    let dir = std::env::temp_dir().join(format!("lulu-set-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.txt").to_string_lossy().to_string();
    // 以前的版本只有鼠标灵敏度，要接过来
    std::fs::write(dir.join("mouse.txt"), "1.7").unwrap();
    let mut g = island("set");
    g.load_settings(&path);
    assert_eq!(g.settings.sense, 1.7);
    let mut u = Ui { text: Text::new(), size: vec2(1600.0, 900.0), ..Ui::empty() };
    tick(&mut g, &Input { esc: true, ..Default::default() }, 0.017);
    assert!(g.front.paused);
    // 暂停菜单第二个按钮进设置
    poke(&mut g, &mut u, 700.0, 216.0 + 76.0 + 58.0 + 20.0, true);
    let (x, y) = (480.0, 72.0);
    // 音乐拖到最左，音效点在中间
    poke(&mut g, &mut u, x + 160.0, y + 94.0, true);
    poke(&mut g, &mut u, x + 170.0 + 170.0, y + 144.0, true);
    // 画质选最后一档，难度选最后一档
    poke(&mut g, &mut u, x + 170.0 + 360.0, y + 250.0, true);
    poke(&mut g, &mut u, x + 170.0 + 360.0, y + 300.0, true);
    // 镜头跟随关掉，上下反转，奔跑改成切换
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 410.0, true);
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 456.0, true);
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 502.0, true);
    // 从全屏换成窗口
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 548.0, true);
    // 抗锯齿换成单帧
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 594.0, true);
    // 界面字号调大：整页跟着放大，点别处的坐标就变了，所以放在最后
    poke(&mut g, &mut u, x + 170.0 + 100.0, y + 640.0, true);
    assert_eq!(u.scale, 1.0);
    g.settings.zoom = 6.0;
    g.keep_settings();
    let want = Settings { music: 0.0, sound: 0.5, sense: 1.7, quality: 3, ease: Ease::Hard, zoom: 6.0, follow: false, invert: true, toggle_run: true, full: false, steady: false, keys: Default::default(), large: true };
    assert_eq!(g.settings, want);
    // Esc 先回暂停菜单，再按才回到游戏
    tick(&mut g, &Input { esc: true, ..Default::default() }, 0.017);
    assert!(g.front.paused);
    tick(&mut g, &Input { esc: true, ..Default::default() }, 0.017);
    assert!(!g.front.paused);
    // 换一局、重开程序都还在
    g.start_new();
    assert_eq!(g.settings, want);
    let mut g = island("set2");
    g.load_settings(&path);
    assert_eq!(g.settings, want);
    // 被改坏的文件不会让游戏打不开，也不会给出离谱的值
    std::fs::write(&path, "music = 9\nsound = 很响\nmouse = NaN\nquality = 77\nease = -3\n乱写").unwrap();
    g.load_settings(&path);
    assert_eq!(g.settings, Settings { music: 1.0, quality: 3, ease: Ease::Easy, ..Default::default() });
    let _ = std::fs::remove_dir_all(&dir);
}
/// 字号调大以后，各页都还在屏幕里，字确实大了；窗口很矮时不硬放大
#[test]
fn large_interface_stays_on_screen() {
    let press = |g: &mut Game, i: Input| tick(g, &i, 0.017);
    for size in [vec2(1920.0, 1080.0), vec2(1280.0, 720.0), vec2(1024.0, 768.0)] {
        let mut tall = vec![];
        for large in [false, true] {
            let mut g = island("large");
            g.settings.large = large;
            for q in ["q1", "q2", "q3"] {
                g.story.done.push(q.into());
            }
            for q in ["q4", "s1", "s2"] {
                g.story.active.insert(q.into(), 0.0);
            }
            let mut u = Ui { text: Text::new(), size, scale: size.y / 900.0, ..Ui::empty() };
            let mut look = |g: &mut Game, what: &str| {
                g.ui(&mut u, &Input::default());
                assert_eq!(u.scale, size.y / 900.0);
                let out = u.q.iter().find(|r| r.r[0] < -3.0 || r.r[1] < -3.0 || r.r[0] + r.r[2] > size.x + 3.0 || r.r[1] + r.r[3] > size.y + 3.0);
                assert!(out.is_none(), "{what} 出了屏幕 {size}：{:?}", out.map(|r| r.r));
                // 最大的字（页面标题）有多高
                u.q.iter().filter(|r| r.k[1] == 1.0).map(|r| r.r[3]).fold(0.0, f32::max)
            };
            look(&mut g, "平时");
            for (what, i) in [("地图", Input { map: true, ..Default::default() }), ("背包", Input { bag: true, ..Default::default() }), ("操作", Input { help: true, ..Default::default() })] {
                press(&mut g, i.clone());
                look(&mut g, what);
                press(&mut g, i);
            }
            press(&mut g, Input { esc: true, ..Default::default() });
            // 暂停页的字最固定，拿它比高矮
            tall.push(look(&mut g, "暂停"));
        }
        assert!(tall[1] > tall[0] * 1.05, "{size} 没有变大 {tall:?}");
    }
}
/// 难度只改狼找不找人、爬山多累
#[test]
fn difficulty_changes_wolves_and_stamina() {
    let mut near = vec![];
    for ease in Ease::ALL {
        let mut g = island("ease");
        g.settings.ease = ease;
        g.keep_settings();
        let p = find(&mut g, "wolf", &WOODS);
        g.sim.hour = 23.0;
        put(&mut g, p.x + 12.0, -p.z);
        let me = vec2(g.me.pos.x, g.me.pos.z);
        g.wild.beasts.retain(|b| g.wild.kinds[b.kind].name == "wolf");
        let mut hunted = false;
        for _ in 0..40 {
            g.sim.hour = 23.0;
            tick(&mut g, &Input::default(), 0.25);
            hunted |= g.wild.stalks(me);
        }
        near.push(hunted);
    }
    assert_eq!(near, [false, true, true], "轻松时狼不找人，另外两档会");
    let spend = |ease: Ease| {
        let mut g = island("tire");
        g.settings.ease = ease;
        g.keep_settings();
        g.me.tire
    };
    assert!(spend(Ease::Easy) < spend(Ease::Normal) && spend(Ease::Normal) < spend(Ease::Hard));
}
/// 白天平静，夜里换一段，有危险时紧张，过去几秒才缓下来，结局有自己的曲子
#[test]
fn music_follows_the_mood() {
    let mut g = island("tune");
    let idle = Input::default();
    tick(&mut g, &idle, 1.0);
    assert_eq!(g.tune(), Tune::Calm);
    g.sim.hour = 23.0;
    tick(&mut g, &idle, 0.1);
    assert_eq!(g.tune(), Tune::Night);
    // 站在营火边不算危险
    g.sim.hour = 12.0;
    let camp = g.sim.ground(4.0, 61.0);
    g.me.pos = vec3(4.0, camp + 0.95, 63.0);
    for _ in 0..180 {
        g.sim.tool_fire(vec3(4.0, camp + 0.2, 61.0), 1.0 / 60.0);
    }
    tick(&mut g, &idle, 2.0);
    assert_eq!(g.tune(), Tune::Calm, "营火不该让人紧张");
    // 被爆炸推开
    g.fx.push = vec3(4.0, 2.0, 0.0);
    tick(&mut g, &idle, 0.1);
    assert_eq!(g.tune(), Tune::Danger);
    tick(&mut g, &idle, 4.0);
    assert_eq!(g.tune(), Tune::Danger, "危险刚过就换回去了");
    tick(&mut g, &idle, 3.0);
    assert_eq!(g.tune(), Tune::Calm);
    // 草火烧到身边
    let (x, z) = (g.me.pos.x, g.me.pos.z);
    let near = g.sim.field.around(vec2(x, z), 5.0);
    for c in near {
        g.sim.field.fire[c] = 1.0;
    }
    let mut seen = false;
    for _ in 0..12 {
        tick(&mut g, &idle, 0.1);
        seen |= g.tune() == Tune::Danger;
    }
    assert!(seen, "草火烧到身边也不紧张");
    g.story.ending = Some(3.0);
    tick(&mut g, &idle, 0.1);
    assert_eq!(g.tune(), Tune::Ending);
}
/// 等后台建完
fn land(g: &mut Game) -> usize {
    for k in 0..4000 {
        if g.going().is_none() {
            return k;
        }
        // 时间停着，换进来以后还是刚建好的样子
        g.update(&Input::default(), 0.0);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("一直没有载入完");
}
/// 这一局的全部内容：存档，加上存档里不写的每件东西的位置和温度
fn all_of(g: &mut Game) -> (Vec<u8>, String) {
    let mut p = lulu::save::Player { pos: g.me.pos, yaw: g.me.yaw, pitch: g.me.pitch, tool: g.me.tool, state: g.me.state, ..Default::default() };
    let d = lulu::save::pack(&mut g.sim, &mut g.people, &mut g.wild, &mut g.story, &mut p);
    let s = &g.sim;
    let parts = (0..s.parts.len()).map(|i| format!("{:?} {:?} {} {} {}\n", s.pose(i), s.parts[i].mat, s.parts[i].mass, s.parts[i].t, s.parts[i].alive)).collect();
    (d, parts)
}
/// 后台建的世界和当场建的逐项相同，接着玩也一直相同
#[test]
fn background_world_is_the_same() {
    let (mut a, mut b) = (Game::new(false), Game::new(false));
    let path = std::env::temp_dir().join(format!("lulu-later-{}.sav", std::process::id())).to_string_lossy().to_string();
    (a.save_path, b.save_path) = (path.clone(), path.clone());
    for goal in [Goal::New, Goal::Resume, Goal::Lab, Goal::Title, Goal::Chapter(4)] {
        match goal {
            Goal::New => a.start_new(),
            Goal::Resume => a.resume(),
            Goal::Lab => a.start_lab(),
            Goal::Title => a.to_title_unsaved(),
            Goal::Chapter(k) => a.start_chapter(k),
            Goal::Again | Goal::Test => unreachable!(),
        }
        if goal == Goal::Resume {
            b.to_title_unsaved();
        }
        b.begin(goal);
        assert!(b.going() == Some(goal) && land(&mut b) > 0);
        assert!(a.mode == b.mode && a.me.pos == b.me.pos && a.sim.land == b.sim.land, "{goal:?}");
        assert_eq!(a.sim.ticks, b.sim.ticks, "{goal:?}");
        assert!(all_of(&mut a) == all_of(&mut b), "{goal:?}：刚建好就不一样");
        // 主菜单会把视野挪到海上，从同一处接着走
        b.sim.focus = a.sim.focus;
        for g in [&mut a, &mut b] {
            g.sim.run(3.0);
        }
        assert!(all_of(&mut a) == all_of(&mut b), "{goal:?}：走了 3 秒以后不一样");
        if goal == Goal::New {
            a.save_now();
        }
    }
    let _ = std::fs::remove_file(path);
}
/// 等的时候改主意：以最后点的为准，旧的不会晚到；读档失败留在主菜单，文件原样
#[test]
fn changing_your_mind_while_loading() {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-mind-{}.sav", std::process::id())).to_string_lossy().into();
    // 重复点不会从头再来
    g.begin(Goal::New);
    g.begin(Goal::New);
    // 改点别的
    g.begin(Goal::Lab);
    land(&mut g);
    assert!(g.mode == Mode::Lab && g.sim.land == "lab");
    let wait = |g: &mut Game| {
        for _ in 0..400 {
            g.update(&Input::default(), 1.0 / 144.0);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    wait(&mut g);
    assert!(g.mode == Mode::Lab && g.sim.land == "lab", "旧的结果晚到了");
    // 不去了
    g.to_title_unsaved();
    g.begin(Goal::New);
    g.stay();
    wait(&mut g);
    assert!(g.mode == Mode::Title);
    // 当场进另一个，也要盖过正在载入的
    g.begin(Goal::Lab);
    g.start_new();
    wait(&mut g);
    assert!(g.mode == Mode::Island);
    g.to_title_unsaved();
    for bad in [&b"broken"[..], b""] {
        std::fs::write(&g.save_path, bad).unwrap();
        g.begin(Goal::Resume);
        land(&mut g);
        assert!(g.mode == Mode::Title && std::fs::read(&g.save_path).unwrap() == bad);
        assert!(g.said("存档读不出来"));
    }
    let _ = std::fs::remove_file(&g.save_path);
    // 正在载入时关掉游戏
    g.begin(Goal::New);
    drop(g);
}
/// 液体再多，地表也存得进、读得回。以前一格只记得下十五种
#[test]
fn many_liquids_are_kept() {
    use engine::world::{sim::Sim, store};
    let mut f = lulu::content::builtin();
    let more: String = (0..70).map(|k| format!("material brew{k} \"第{k}种水\" {{ density = {}; phase = liquid; water = 1; }}\n", 900 + k)).collect();
    f.push(("t.lulu".into(), more));
    let pg = std::sync::Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let mut s = Sim::empty(pg.clone());
    s.sky.hold = true;
    let names = ["brew0", "brew7", "brew31", "brew32", "brew69", "water"];
    for (k, n) in names.iter().enumerate() {
        s.field.add_liquid(&pg.lib, vec3(k as f32 * 4.0 - 10.0, 0.0, 0.0), pg.lib.find(n).unwrap(), 20.0, 18.0);
    }
    let sum = |s: &Sim, n: &str| s.field.liq[s.field.slot(pg.lib.find(n).unwrap()).unwrap()].iter().sum::<f32>();
    let was: Vec<f32> = names.iter().map(|n| sum(&s, n)).collect();
    let mut bin = store::Bin::writer();
    store::world(&mut bin, &mut s, true);
    let mut t = Sim::vacant(pg.clone(), "");
    let mut read = store::Bin::reader(bin.finish());
    store::world(&mut read, &mut t, true);
    assert!(!read.bad && s.field.liq.len() > 80);
    t.arrive(Vec3::ZERO);
    for (n, a) in names.iter().zip(was) {
        let b = sum(&t, n);
        assert!(a > 0.0 && (a - b).abs() < a * 1e-3, "{n}：存了 {a}，读回 {b}");
    }
}
