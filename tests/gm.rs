//! GM 控制台：每条指令真的起作用，每个任务都跳得到，用过以后不写存档
use engine::base::math::*;

use lulu::game::{Game, Goal, Input, Mode};
use lulu::story::Stage;

fn begin(name: &str) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu_gm_{name}.sav")).to_string_lossy().into();
    g.start_new();
    g
}
fn run(g: &mut Game, i: &Input, secs: f32) {
    (0..(secs * 60.0) as usize).for_each(|_| g.update(i, 1.0 / 60.0));
}
fn ok(g: &mut Game, c: &str) {
    assert!(g.gm_run(c), "{c}：{}", g.gm_said());
}
/// 每个任务都能直接跳过去：它正在做，人在该在的地方，有提示
#[test]
fn every_quest() {
    let mut g = begin("quest");
    let pg = g.sim.pg.clone();
    for q in pg.defs("quest") {
        ok(&mut g, &format!("quest {}", q.name));
        assert_eq!(g.story.stage(q), Stage::Active, "{}", q.name);
        run(&mut g, &Input::default(), 0.5);
        let to = if q.str("meet").is_empty() { q.str("at") } else { q.str("meet") };
        let to = if q.name == "a1" { "ash_dock" } else { to };
        let s = g.people.spot(to).unwrap().clone();
        let far = s.at.distance(vec2(g.me.pos.x, g.me.pos.z));
        assert!(far < s.r + 7.0, "{} 离 {to} {far:.0} 米", q.name);
        assert!(!g.guide().to_string().is_empty(), "{} 没有提示", q.name);
        assert!(g.cam.waking().is_none() && !g.me.hero.ail.down(), "{} 跳过来还躺着", q.name);
        if q.name == "q3" {
            assert!(g.me.pos.x > s.at.x, "落到铁栅里面去了：{}", g.me.pos);
        }
        // 前面的主线都算做完，后面的没有
        let done = pg.defs("quest").take_while(|x| x.name != q.name).filter(|x| x.num("side", 0.0) == 0.0).count();
        assert!(g.story.done.len() >= done && g.story.done.len() <= done + 1, "{}：{:?}", q.name, g.story.done);
    }
}
/// 跳过去的任务留下的东西都在：桥走得过去，矿口、山口开着，坩埚里有玻璃
#[test]
fn what_is_left() {
    let mut g = begin("left");
    let pg = g.sim.pg.clone();
    let all: Vec<_> = pg.defs("quest").collect();
    let mut n = 0;
    for (k, q) in all.iter().enumerate().filter(|(_, q)| !q.str("left").is_empty()) {
        ok(&mut g, &format!("quest {}", all[k + 1].name));
        // 到那儿去看，那一片才是醒着的
        let at = g.people.spot(q.str("at")).unwrap().at;
        g.me.pos = vec3(at.x, g.sim.ground(at.x, at.y) + 0.9, at.y);
        let to = g.me.pos;
        g.sim.arrive(to);
        // 路通没通隔一阵才看一回
        let was = q.str("when");
        let holds = (0..20).any(|_| {
            run(&mut g, &Input::default(), 0.5);
            lulu::story::holds(&mut g.sim, &mut g.people, was)
        });
        assert!(holds, "跳过 {} 以后不成立：{was}", q.name);
        n += 1;
    }
    assert!(n >= 4, "只有 {n} 个任务写了做完以后的样子");
}
/// 一路按“当前任务算做完”，能从头走到最后一个
#[test]
fn done_to_the_end() {
    let mut g = begin("done");
    let n = g.sim.pg.defs("quest").count();
    for _ in 0..n {
        if !g.gm_run("done") {
            break;
        }
        run(&mut g, &Input::default(), 0.2);
    }
    let left: Vec<_> = g.sim.pg.defs("quest").filter(|q| q.num("side", 0.0) == 0.0 && g.story.stage(q) != Stage::Done).map(|q| q.name.clone()).collect();
    assert!(left.is_empty(), "没做完：{left:?}");
    assert!(g.story.tools[2] && g.story.tools[4], "跳过的任务没给本事");
}
#[test]
fn never_saves_after() {
    let mut g = begin("save");
    g.save_now();
    let mine = std::fs::read(&g.save_path).unwrap();
    ok(&mut g, "tp snow");
    let had = std::fs::read(&g.save_path).unwrap();
    run(&mut g, &Input::default(), 1.0);
    g.save_now();
    g.to_title();
    assert_eq!(std::fs::read(&g.save_path).unwrap(), had, "用过指令还在写存档");
    assert!(!mine.is_empty());
    // 接着玩自己的进度，回到用指令以前，存档照常
    g.resume();
    assert!(!g.gm.used && g.me.pos.distance(vec3(-20.0, g.me.pos.y, -651.0)) > 300.0);
    g.save_now();
    assert!(g.mode == Mode::Island);
    let _ = std::fs::remove_file(&g.save_path);
}
#[test]
fn test_from_the_menu() {
    let mut g = begin("menu");
    let _ = std::fs::remove_file(&g.save_path);
    g.to_title_unsaved();
    g.begin(Goal::Test);
    for _ in 0..3000 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        g.update(&Input::default(), 1.0 / 60.0);
        if g.mode == Mode::Island {
            break;
        }
    }
    assert!(g.gm.open && g.gm.used && g.story.tools.iter().all(|t| *t));
    g.save_now();
    assert!(!g.has_save(), "功能测试写了存档");
    // 开着的时候敲字，关上以后又能走
    g.update(&Input { typed: "tp birc\u{8}ch\n".into(), ..Default::default() }, 0.016);
    let birch = g.people.spot("birch").unwrap().at;
    assert!(vec2(g.me.pos.x, g.me.pos.z).distance(birch) < 12.0, "{}", g.gm_said());
    g.update(&Input { gm: true, ..Default::default() }, 0.016);
    assert!(!g.gm.open && !g.free());
    let from = g.me.pos;
    run(&mut g, &Input { fwd: 1.0, ..Default::default() }, 1.0);
    assert!(g.me.pos.distance(from) > 1.0, "关上以后走不动");
}
#[test]
fn things_and_body() {
    let mut g = begin("things");
    ok(&mut g, "sky clear");
    ok(&mut g, "tp 30 -60");
    ok(&mut g, "sweep");
    let count = |g: &Game| g.sim.parts.iter().filter(|p| p.alive && g.sim.ents[p.ent].name == "crate").count();
    let had = count(&g);
    ok(&mut g, "item crate 3");
    assert!(count(&g) > had);
    run(&mut g, &Input::default(), 1.0);
    // 对准最近的箱子
    let near = |g: &Game| {
        let all = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "crate");
        all.min_by(|a, b| g.sim.pos(*a).distance(g.me.pos).total_cmp(&g.sim.pos(*b).distance(g.me.pos))).unwrap()
    };
    let c = near(&g);
    let d = g.sim.pos(c) - g.me.eye();
    (g.me.yaw, g.me.pitch) = ((-d.x).atan2(-d.z), (d.y / d.length()).asin());
    g.cam.third = false;
    g.aim_camera();
    ok(&mut g, "wet 100");
    assert!(g.sim.parts[c].wet > 0.0);
    ok(&mut g, "wet 0");
    assert!(g.sim.parts[c].wet == 0.0);
    ok(&mut g, "temp -40");
    assert!((g.sim.parts[c].t + 40.0).abs() < 0.1);
    ok(&mut g, "temp 20");
    ok(&mut g, "fire");
    ok(&mut g, "del");
    assert!(!g.sim.parts[c].alive);
    // 不受伤：炸在脚边也没事；关了就会疼
    ok(&mut g, "god");
    let at = g.me.pos;
    g.sim.explode_next(at, 3000.0);
    run(&mut g, &Input::default(), 0.5);
    assert!(g.me.state.hurt < 0.01 && g.me.life.down == 0.0, "开着不受伤还是伤了 {}", g.me.state.hurt);
    ok(&mut g, "god");
    let at = g.me.pos;
    g.sim.explode_next(at, 3000.0);
    run(&mut g, &Input::default(), 0.5);
    assert!(g.me.state.hurt > 0.01 || g.me.life.down > 0.0, "关了不受伤却不会伤：harm {} 倒 {} 从 {at} 到 {} blast {}", g.me.harm, g.me.life.down, g.me.pos, g.me.felt.blast);
    run(&mut g, &Input::default(), 6.0);
    ok(&mut g, "heal");
    assert!(g.me.state.hurt == 0.0);
    // 飞上去，关掉以后落回地面，不摔伤
    ok(&mut g, "fly");
    let y = g.me.pos.y;
    run(&mut g, &Input { jump: true, ..Default::default() }, 2.0);
    assert!(g.me.pos.y > y + 20.0);
    ok(&mut g, "fly");
    run(&mut g, &Input::default(), 0.5);
    assert!(g.me.pos.y < y + 6.0 && g.me.state.hurt < 0.01, "高 {} 伤 {}", g.me.pos.y - y, g.me.state.hurt);
    ok(&mut g, "time 20");
    assert!((g.sim.hour - 20.0).abs() < 0.01);
}
#[test]
fn bad_words_are_harmless() {
    let mut g = begin("bad");
    for c in ["xyz", "quest", "quest nope", "tp nowhere", "tp 1 x", "tp 99999 0", "item nope", "item crate x", "sky snowy", "time nan", "temp inf"] {
        assert!(!g.gm_run(c), "{c} 居然成了：{}", g.gm_said());
    }
    let mut g = Game::lab(false);
    assert!(!g.gm_run("done"));
    ok(&mut g, "item crate");
}
/// 各个页面都放得进屏幕，底是不透的；GM 面板不压着左上角的任务框；开着页面时工具栏收起来
#[test]
fn pages_do_not_cover_each_other() {
    use engine::view::render::{Text, Ui};
    let mut g = begin("pages");
    ok(&mut g, "quest d1");
    g.story.tools.fill(true);
    run(&mut g, &Input::default(), 1.0);
    let mut u = Ui { text: Text::new(), size: vec2(1920.0, 1080.0), scale: 1.2, ..Ui::empty() };
    let bar = |u: &Ui| u.q.iter().filter(|q| (q.r[3] / u.scale - 46.0).abs() < 0.1 && q.r[1] / u.scale > 800.0).count();
    g.ui(&mut u, &Input::default());
    assert!(bar(&u) >= 6, "平时该有工具栏");
    type Turn = fn(&mut Game, bool);
    let pages: [(&str, Turn); 7] = [
        ("GM 面板", |g, on| g.gm.open = on),
        ("物体清单", |g, on| g.front.menu = on),
        ("背包", |g, on| g.front.packing = on),
        ("见闻本", |g, on| (g.front.packing, g.front.reading) = (on, on)),
        ("地图", |g, on| g.front.map = on),
        ("操作", |g, on| g.front.help = on),
        ("暂停", |g, on| g.front.paused = on),
    ];
    for (name, turn) in pages {
        turn(&mut g, true);
        g.ui(&mut u, &Input::default());
        assert_eq!(bar(&u), 0, "{name}开着时工具栏还在");
        // 页面的底：不透的一大块。r 是左上角和宽高
        let area = |r: &[f32; 4]| r[2] * r[3];
        let page = u.q.iter().filter(|q| q.c[3] > 0.97 && q.k[0] > 1.0).map(|q| q.r).max_by(|a, b| area(a).total_cmp(&area(b))).unwrap();
        assert!(area(&page) > 100_000.0, "{name}没有不透的底：{page:?}");
        assert!(page[0] >= 0.0 && page[1] >= 0.0 && page[0] + page[2] <= 1920.0 && page[1] + page[3] <= 1080.0, "{name}超出屏幕：{page:?}");
        if name == "GM 面板" {
            assert!(page[0] > 308.0 * 1.2, "GM 面板压着任务框：{page:?}");
            assert!(u.q.iter().any(|q| (q.r[0] - 18.0 * 1.2).abs() < 0.5 && (q.r[2] - 290.0 * 1.2).abs() < 0.5), "开着 GM 面板时看不见任务框");
        }
        turn(&mut g, false);
    }
    let _ = std::fs::remove_file(&g.save_path);
}
