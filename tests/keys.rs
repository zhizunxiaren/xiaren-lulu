//! 换键：换了以后真的管用，画面上写的键名跟着变，两个动作不抢一个键。
use std::collections::HashSet;

use engine::base::math::*;
use engine::view::render::{Text, Ui};
use lulu::game::keys::{cap, Keys};
use lulu::game::{Game, Input, Mode};

const LEFT: [&str; 30] = [
    "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Numpad0", "ControlRight", "KeyP", "KeyO", "KeyL", "KeyK", "KeyU", "KeyI", "KeyY", "Slash", "Backslash", "Quote",
    "KeyZ", "Semicolon", "Insert", "Delete", "Home", "End", "PageUp", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6", "Numpad7",
];
const ACTS: [&str; 30] = [
    "fwd", "back", "left", "right", "jump", "run", "use", "alt", "take", "stow", "tie", "bag", "notes", "map", "next", "camera", "center", "reach", "slow", "hide", "tab", "later",
    "reset", "tool1", "tool2", "tool3", "tool4", "tool5", "tool6", "tool7",
];
fn moved() -> Keys {
    let mut k = Keys::default();
    for (a, n) in ACTS.iter().zip(LEFT) {
        assert_eq!(k.bind(a, n), None, "{a}");
    }
    k
}
fn down(l: &[&str]) -> HashSet<String> {
    l.iter().map(|s| s.to_string()).collect()
}
#[test]
fn keys_swap_and_never_clash() {
    let mut k = Keys::default();
    // 用别人的键：对调
    assert_eq!(k.bind("take", "KeyF"), Some("收进背包"));
    assert_eq!((k.of("take"), k.of("stow")), ("KeyF", "KeyE"));
    // 原样再按一次不算抢；认不出的键不收
    assert_eq!(k.bind("take", "KeyF"), None);
    assert_eq!(k.bind("take", "MediaPlay"), None);
    assert_eq!(k.of("take"), "KeyF");
    let mut i = Input::default();
    k.press(&mut i, "KeyF");
    assert!(i.take && !i.stow);
    // 左右手对调鼠标键
    k.bind("use", "MouseRight");
    let mut i = Input::default();
    k.hold(&mut i, &down(&["MouseRight", "KeyW"]));
    k.press(&mut i, "MouseRight");
    assert!(i.lmb && i.lmb_down && !i.rmb && !i.rmb_down && i.fwd == 1.0);
    // 方向键给了走路，就不再转镜头
    let mut k = Keys::default();
    assert_eq!(k.turn(&down(&["ArrowLeft"])), vec2(-1.0, 0.0));
    k.bind("fwd", "ArrowUp");
    let mut i = Input::default();
    k.hold(&mut i, &down(&["ArrowUp"]));
    assert_eq!((i.fwd, k.turn(&down(&["ArrowUp"]))), (1.0, Vec2::ZERO));
}
#[test]
fn hints_name_the_new_keys() {
    let k = moved();
    for (old, new) in [
        ("按 E 说话", "按 L 说话"),
        ("按 W A S D 走动，移动鼠标看看四周", "按 上方向键 左方向键 下方向键 右方向键 走动，移动鼠标看看四周"),
        ("先按 4 拿出水，还差 4 公斤", "先按 小键盘 4 拿出水，还差 4 公斤"),
        ("对准它按左键抱起来", "对准它按 P 抱起来"),
        ("面朝山坡按住空格往上爬", "面朝山坡按住小键盘 0往上爬"),
        ("坩埚 1000 ℃，F1 看帮助，按 M 看地图", "坩埚 1000 ℃，F1 看帮助，按 斜杠 看地图"),
        ("G　系在这里", "U　系在这里"),
        ("数字键换工具", "工具键换工具"),
    ] {
        assert_eq!(k.tell(old, true), new.replace("0往", "0 往"), "{old}");
        assert_eq!(Keys::default().tell(old, true), old);
    }
    // 打开着页面时点的就是鼠标
    assert_eq!(k.tell("左键拿到手里　B 或 Esc 关上", false), "左键拿到手里　I 或 Esc 关上");
}
/// 内容和代码里写着的每一句：没换键时一个字不动，全换掉以后找不到旧键名
#[test]
fn no_old_key_is_left() {
    let k = moved();
    let mut n = 0;
    let mut files = vec!["content/story.lulu".to_string(), "content/wilds.lulu".into(), "content/lab.lulu".into()];
    files.extend(std::fs::read_dir("src/game").unwrap().map(|e| e.unwrap().path().to_string_lossy().to_string()));
    for f in files {
        for line in std::fs::read_to_string(&f).unwrap().lines().filter(|l| !l.trim_start().starts_with("//")) {
            for s in line.split('"').skip(1).step_by(2).filter(|s| !s.is_ascii()) {
                assert_eq!(Keys::default().tell(s, true), s);
                let t = k.tell(s, true);
                n += (t != s) as i32;
                for old in ["按 1", "按 2", "按 3", "按 4", "按 5", "按 E", "按 B", "按 M", "按 J", "按 G", "按 F ", "按住 W", "左键", "右键", "空格", "Shift"] {
                    // 键帽名字那张表本身不算
                    if !f.ends_with("keys.rs") {
                        assert!(!t.contains(old), "{f}：{s} 换成 {t}");
                    }
                }
            }
        }
    }
    assert!(n > 150, "只换了 {n} 句");
}
fn click(g: &mut Game, u: &mut Ui, x: f32, y: f32) {
    g.ui(u, &Input { mouse: vec2(x, y), lmb: true, lmb_down: true, ..Default::default() });
    g.ui(u, &Input { mouse: vec2(x, y), ..Default::default() });
}
fn hit(g: &mut Game, u: &mut Ui, key: &str) {
    assert!(g.asking_key());
    g.ui(u, &Input { key: Some(key.into()), ..Default::default() });
    assert!(!g.asking_key());
}
#[test]
fn keys_page_changes_and_remembers() {
    let dir = std::env::temp_dir().join(format!("lulu-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.txt").to_string_lossy().to_string();
    let mut g = Game::new(false);
    g.save_path = dir.join("k.sav").to_string_lossy().into();
    g.start_new();
    assert!(g.mode == Mode::Island);
    g.load_settings(&path);
    let mut u = Ui { text: Text::new(), size: vec2(1600.0, 900.0), ..Ui::empty() };
    g.update(&Input { esc: true, ..Default::default() }, 0.017);
    click(&mut g, &mut u, 700.0, 370.0);
    // 设置页左下角是“按键”
    click(&mut g, &mut u, 600.0, 760.0);
    let row = |k: usize| (430.0 + 24.0 + (k / 15) as f32 * 352.0 + 100.0, 70.0 + 90.0 + (k % 15) as f32 * 37.0 + 15.0);
    click(&mut g, &mut u, row(8).0, row(8).1);
    hit(&mut g, &mut u, "KeyF");
    assert_eq!((g.settings.keys.of("take"), g.settings.keys.of("stow")), ("KeyF", "KeyE"));
    // Esc 是不换，认不出的键也不换
    for key in ["Escape", "MediaPlay"] {
        click(&mut g, &mut u, row(14).0, row(14).1);
        hit(&mut g, &mut u, key);
        assert_eq!(g.settings.keys.of("next"), "KeyJ");
    }
    click(&mut g, &mut u, row(14).0, row(14).1);
    hit(&mut g, &mut u, "MouseBack");
    assert_eq!(cap(g.settings.keys.of("next")).unwrap(), "侧后键");
    // 重开还在
    let want = g.settings.clone();
    let mut h = Game::new(false);
    h.load_settings(&path);
    assert_eq!(h.settings, want);
    // 全部还原
    click(&mut g, &mut u, 600.0, 770.0);
    assert_eq!(g.settings.keys, Keys::default());
    // Esc 一层一层退：按键、设置、暂停
    for paused in [true, true, false] {
        g.update(&Input { esc: true, ..Default::default() }, 0.017);
        assert_eq!(g.front.paused, paused);
    }
    // 设置文件被改坏：不认得的跳过，重复的对调，不会有动作没有键
    std::fs::write(&path, "key.take = 乱写\nkey.nothing = KeyP\nkey.stow = KeyE\nkey.bag = KeyE").unwrap();
    g.load_settings(&path);
    let all: HashSet<_> = ACTS.iter().map(|a| g.settings.keys.of(a).to_string()).collect();
    assert_eq!(all.len(), ACTS.len());
    let _ = std::fs::remove_dir_all(&dir);
}
