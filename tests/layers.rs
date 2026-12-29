//! 架构测试：谁能用谁。加了不该有的依赖，这里会失败。
//! 引擎用到游戏的代码根本编译不过，这里检查的是各自内部的层次。
use std::path::{Path, PathBuf};

/// 目录（连同子目录）里的所有文件
fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        p.read_dir().unwrap().for_each(|e| walk(&e.unwrap().path(), out));
    } else {
        out.push(p.to_path_buf());
    }
}
/// 目录或文件里出现的 `crate::x` 只能是列出来的这些
fn only(at: &str, allowed: &[&str], bad: &mut Vec<String>) {
    let mut files = vec![];
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join(at), &mut files);
    assert!(!files.is_empty(), "找不到 {at}");
    for f in files.iter().filter(|f| f.extension().is_some_and(|x| x == "rs")) {
        let s = std::fs::read_to_string(f).unwrap();
        for (n, line) in s.lines().enumerate().filter(|l| !l.1.trim_start().starts_with("//")) {
            for x in line.split("crate::").skip(1) {
                let to: String = x.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !allowed.contains(&to.as_str()) {
                    bad.push(format!("{}:{} 不该用 {to}", f.display(), n + 1));
                }
            }
        }
    }
}
#[test]
fn layers_point_down() {
    let mut bad = vec![];
    // 引擎
    only("engine/src/base", &["base"], &mut bad);
    only("engine/src/content", &["base", "content"], &mut bad);
    only("engine/src/world", &["base", "content", "world"], &mut bad);
    only("engine/src/view", &["base", "content", "world", "view"], &mut bad);
    only("engine/src/host", &["base", "host"], &mut bad);
    // 游戏
    only("src/content.rs", &[], &mut bad);
    only("src/bag.rs", &[], &mut bad);
    only("src/body.rs", &[], &mut bad);
    only("src/people.rs", &["body"], &mut bad);
    only("src/people", &["body"], &mut bad);
    only("src/wild.rs", &["body"], &mut bad);
    only("src/hero.rs", &[], &mut bad);
    only("src/hero", &[], &mut bad);
    only("src/story.rs", &["people"], &mut bad);
    only("src/save.rs", &["bag", "body", "people", "wild", "story"], &mut bad);
    only("src/game", &["bag", "body", "content", "people", "wild", "hero", "story", "save"], &mut bad);
    // 给 AI 用的门在最上面，游戏不知道有它
    only("src/ai.rs", &["content", "game", "home"], &mut bad);
    only("src/shade.rs", &["game"], &mut bad);
    only("src/ai", &["ai", "content", "game", "home", "people", "shade", "wild"], &mut bad);
    // 玩家不知道镜头，两者都不知道声音和界面
    for (f, no) in [("player", ["camera", "audio", "Story"]), ("camera", ["hands", "audio", "Story"])] {
        let s = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/game/{f}.rs"))).unwrap();
        for l in s.lines().filter(|l| l.starts_with("use ")) {
            bad.extend(no.iter().filter(|n| l.contains(*n)).map(|n| format!("{f}.rs 不该用 {n}")));
        }
    }
    // 音色只写在提示音和动作声两处，玩法用 Cue 说出了什么事
    let mut files = vec![];
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    for f in files.iter().filter(|f| !f.ends_with("cues.rs") && !f.ends_with("scene.rs")) {
        let s = std::fs::read_to_string(f).unwrap();
        if ["Voice {", "Knock {", "Crunch {", "Rumble {", "Puff {"].iter().any(|v| s.contains(v)) {
            bad.push(format!("{} 不该自己写音色，用 Cue", f.display()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
