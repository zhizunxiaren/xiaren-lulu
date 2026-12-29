//! 出了意外还能接着玩：显卡掉线、存档坏了、存不进去。
use engine::view::render::{all, instance, shot_format, Renderer};
use lulu::game::{Game, Input, Mode};

fn island(name: &str) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-mend-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    g.save_path = d.join("a.sav").to_string_lossy().into();
    g.start_new();
    g
}
fn tick(g: &mut Game, n: usize) {
    (0..n).for_each(|_| g.update(&Input::default(), 1.0 / 60.0));
}
/// 显卡掉线以后重新开一个，画出来的和一直没掉过的一样：地形、树、踩倒的草都重新传了
#[test]
fn a_new_card_draws_the_same() {
    let mut g = island("card");
    tick(&mut g, 90);
    let open = || Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
    let shot = |g: &mut Game, r: &mut Renderer| {
        let (v, l, fx) = g.render(r);
        r.shot(&g.sim, &v, &l, &fx, 320, 180)
    };
    let mut r = open();
    let was = shot(&mut g, &mut r);
    assert!(r.fault().is_none());
    r.dev.destroy();
    let _ = r.dev.poll(wgpu::PollType::Poll);
    assert!(r.fault().is_some(), "掉线了没有人知道");
    drop(r);
    let now = shot(&mut g, &mut open());
    let off = was.iter().zip(&now).filter(|(a, b)| a.abs_diff(**b) > 3).count();
    assert!(off < was.len() / 500, "重新打开以后有 {off} 处不一样");
}
/// 最近的存档坏了，用上一份；两份都坏了，说清楚，不进去
#[test]
fn a_broken_save_falls_back() {
    let mut g = island("broken");
    tick(&mut g, 5);
    let first = g.me.pos;
    g.save_now();
    g.me.pos.x += 3.0;
    g.save_now();
    let (path, bak) = (g.save_path.clone(), format!("{}.bak", g.save_path));
    let spoil = |p: &str| {
        let mut d = std::fs::read(p).unwrap();
        let n = d.len() / 2;
        d[n] ^= 0x55;
        std::fs::write(p, d).unwrap();
    };
    spoil(&path);
    g.to_title_unsaved();
    g.resume();
    assert!(g.mode == Mode::Island && g.said("上一份"), "没有用上一份存档");
    assert!((g.me.pos.x - first.x).abs() < 0.5);
    assert!(std::path::Path::new(&format!("{path}.bad")).is_file(), "坏的那份没有留着");
    // 断电留下的空文件也一样
    g.to_title_unsaved();
    std::fs::write(&path, b"").unwrap();
    g.resume();
    assert_eq!(g.mode, Mode::Island);
    // 坏了的存档不会顶掉好的上一份
    spoil(&path);
    let good = std::fs::read(&bak).unwrap();
    g.save_now();
    assert!(std::fs::read(&bak).unwrap() == good);
    spoil(&path);
    spoil(&bak);
    g.to_title_unsaved();
    g.resume();
    assert!(g.mode == Mode::Title && g.said("存档已损坏"));
}
/// 存不进去：说原因，要走的时候先拦一次；能写了就接着存
#[test]
fn a_full_disk_is_told_before_leaving() {
    let mut g = island("full");
    let good = g.save_path.clone();
    let wall = std::env::temp_dir().join(format!("lulu-mend-wall-{}", std::process::id()));
    std::fs::write(&wall, b"x").unwrap();
    g.save_path = wall.join("a.sav").to_string_lossy().into();
    assert!(!g.leave() && g.front.paused && g.said("存档没写成"), "没存成就让人走了");
    assert!(g.leave(), "第二次还拦着");
    g.save_path = good;
    g.save_now();
    assert!(g.has_save() && g.leave());
    // 主菜单里没有要存的
    g.to_title_unsaved();
    assert!(g.leave());
    std::fs::remove_file(wall).unwrap();
}
