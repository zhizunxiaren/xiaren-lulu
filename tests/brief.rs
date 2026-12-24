//! 现场说明：写出来的和世界里真有的对得上，写一次不碰这个世界。
use engine::base::math::*;
use lulu::game::{Game, Input};

fn play(g: &mut Game, i: &Input, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        g.update(i, 1.0 / 60.0);
    }
}
fn part<'a>(s: &'a str, title: &str) -> &'a str {
    let from = s.split_once(&format!("【{title}")).unwrap_or_else(|| panic!("没有这一段：{title}\n{s}")).1;
    from.split("\n【").next().unwrap()
}
#[test]
fn says_what_is_there() {
    let mut g = Game::lab(false);
    let at = vec3(0.0, 0.0, 14.0);
    let y = g.sim.ground(at.x, at.z);
    g.me.pos = at.with_y(y + 0.95);
    g.sim.arrive(g.me.pos);
    let put = |g: &mut Game, n: &str, d: Vec3| {
        let k = g.sim.parts.len();
        g.sim.spawn_asset(n, at.with_y(y) + d, 0.0).unwrap();
        k
    };
    put(&mut g, "plank", vec3(5.0, 0.0, 0.0));
    put(&mut g, "plank", vec3(8.0, 0.0, 0.0));
    let fire = put(&mut g, "crate", vec3(0.0, 0.0, -6.0));
    play(&mut g, &Input::default(), 1.0);
    let own = fire..g.sim.parts.len();
    own.for_each(|i| g.sim.heat_part(i, 2e6));
    g.me.state.wet = 0.5;
    g.say("试一试");
    g.say("试一试");
    play(&mut g, &Input::default(), 0.5);
    let n = g.sim.parts.len();
    let s = g.brief();
    println!("{s}");
    let things = part(&s, "周围 20 米内的东西");
    assert!(things.contains("（plank） (5.") && things.contains("东边") && things.contains("同样的还有 1 件"), "{things}");
    let line = things.lines().find(|l| l.contains("（crate）")).unwrap();
    assert!(line.contains(" 北边") && line.contains("在烧"), "{line}");
    assert!(part(&s, "玩家").contains("，湿 ") && part(&s, "玩家").contains("(0.0 -14.0)"));
    assert!(part(&s, "最近发生的事").contains("试一试 ×2"));
    assert!(g.sim.parts.len() == n && g.brief() == s, "写一次就把世界改了");
}
#[test]
fn island_brief_is_short_and_quick() {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-brief-{}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    play(&mut g, &Input::default(), 2.0);
    let t = std::time::Instant::now();
    let s = g.brief();
    println!("{s}\n{:.2} 毫秒，{} 字", t.elapsed().as_secs_f32() * 1000.0, s.chars().count());
    assert!(part(&s, "任务").contains("（q1）") && part(&s, "周围 60 米内的人和动物").contains("（ahe）"));
    assert!(s.chars().count() < 8000);
}
