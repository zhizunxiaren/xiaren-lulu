//! 给 AI 的门：从外面连进来，看、动、改内容、回到某一刻，都和说明里写的一样。
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use engine::host::link::Call;
use lulu::ai::room::Room;
use lulu::ai::{Mind, Reply};
use lulu::game::Game;
use serde_json::{json, Value};

/// 内容抄一份到别处，别动仓库里的
fn place() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("lulu-ai-{}", std::process::id()));
        std::fs::create_dir_all(d.join("content")).unwrap();
        for f in std::fs::read_dir("content").unwrap().flatten() {
            std::fs::copy(f.path(), d.join("content").join(f.file_name())).unwrap();
        }
        lulu::content::at(d.join("content"));
        // 备份、存档写在当前目录
        std::env::set_current_dir(&d).unwrap();
        d
    })
}
/// 开一间，另一头照着 talk 一句句问
fn with(name: &str, talk: impl FnOnce(&mut dyn FnMut(&str, Value) -> Reply) + Send + 'static) {
    let door = place().join(name);
    let mut g = Game::new(false);
    g.save_path = place().join(format!("{name}.sav")).to_string_lossy().into();
    g.watch(lulu::content::dir());
    let mut m = Mind::open(door.to_str().unwrap(), true).unwrap();
    let mut w = Room::new();
    let t = std::thread::spawn(move || {
        let mut c = Call::dial(&door).expect("连不上");
        talk(&mut |tool, args| Reply::read(&c.ask(&json!({ "tool": tool, "args": args }).to_string()).unwrap()));
    });
    while !t.is_finished() {
        if !w.tick(&mut g, &mut m) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    t.join().unwrap();
}
fn ok(r: Reply) -> String {
    assert!(!r.bad, "{}", r.text);
    r.text
}
fn id(s: &str) -> String {
    s.split_whitespace().find(|w| w.starts_with('#')).unwrap_or_else(|| panic!("没有编号：{s}")).to_string()
}

#[test]
fn sees_acts_and_goes_back() {
    with("one", |ask| {
        // 还在主菜单时说得清为什么不行
        let r = ask("act", json!({ "steps": [{ "secs": 1 }] }));
        assert!(r.bad && r.text.contains("begin"), "{}", r.text);
        ok(ask("begin", json!({ "where": "lab" })));
        assert!(ok(ask("health", json!({}))).contains("实验场"));
        // 摆一只箱子，点着，走一会儿真的在烧
        let s = ok(ask("change", json!({ "list": [{ "add": "crate", "at": [6, 6] }] })));
        let c = id(&s);
        ok(ask("time", json!({ "do": "step", "secs": 1 })));
        assert!(ok(ask("look", json!({ "what": "things", "find": "crate", "near": [6, 6], "radius": 2 }))).contains(&c));
        ok(ask("moment", json!({ "do": "save", "name": "箱子好好的" })));
        ok(ask("change", json!({ "list": [{ "id": c, "fire": true }] })));
        ok(ask("time", json!({ "do": "step", "secs": 2 })));
        let s = ok(ask("look", json!({ "what": "thing", "id": c })));
        assert!(s.contains("在烧"), "{s}");
        // 回到点火以前：编号作废，箱子没烧
        ok(ask("moment", json!({ "do": "back", "name": "箱子好好的" })));
        let s = ok(ask("look", json!({ "what": "things", "find": "crate", "near": [6, 6], "radius": 2 })));
        assert!(!s.contains("在烧") && s.contains("#"), "{s}");
        // 走过去、对准、记数
        let r = ok(ask("act", json!({ "steps": [{ "go": [3, 3] }, { "aim": [6, 6, 0.5] }, { "turn": [90, 0], "secs": 0.5 }], "record": { "every": 0.2 } })));
        assert!(r.contains("水平速度"), "{r}");
        let s = ok(ask("look", json!({ "what": "player" })));
        let p: Vec<f32> = s.split(['(', ')']).nth(1).unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
        assert!((p[0] - 3.0).abs() < 1.0 && (p[1] - 3.0).abs() < 1.0, "{s}");
        // 写错的说得出错在哪，一步也不做
        let r = ask("act", json!({ "steps": [{ "secs": 1 }, { "hold": ["fly"] }] }));
        assert!(r.bad && r.text.contains("第 2 步") && r.text.contains("jump"), "{}", r.text);
        let r = ask("change", json!({ "list": [{ "add": "crate", "at": [1, 1] }, { "id": "#1.99999", "temp": 5 }] }));
        assert!(r.bad && r.text.contains("一件也没有改"), "{}", r.text);
        assert!(ask("nope", json!({})).bad);
        // 每一类都查得出东西
        for w in ["language", "making", "commands", "assets", "materials", "reactions", "defs", "fields"] {
            assert!(ok(ask("catalog", json!({ "what": w }))).lines().count() > 5, "{w}");
        }
        assert!(ok(ask("catalog", json!({ "what": "materials", "find": "iron" }))).contains("materials.lulu:"));
        // 岛上也存得下、回得去；用过指令的记号跟着那一刻走
        ok(ask("begin", json!({ "where": "chapter", "chapter": 2 })));
        ok(ask("moment", json!({ "do": "save", "name": "岛上" })));
        let was = ok(ask("look", json!({ "what": "player" })));
        ok(ask("command", json!({ "lines": ["tp 0 60"] })));
        ok(ask("time", json!({ "do": "step", "secs": 3 })));
        let r = ok(ask("moment", json!({ "do": "back", "name": "岛上" })));
        assert!(r.ends_with(&was), "{r}\n{was}");
        // 世界停着不走，不管外面过了多久
        let a = ok(ask("health", json!({})));
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert_eq!(a, ok(ask("health", json!({}))));
    });
}

#[test]
fn edits_land_in_the_running_world() {
    with("two", |ask| {
        ok(ask("begin", json!({ "where": "lab" })));
        let file = lulu::content::dir().join("assets.lulu");
        let read = || std::fs::read_to_string(&file).unwrap();
        let was = read();
        // 写错：说在哪一行，文件一个字没动
        let r = ask("content", json!({ "do": "write", "file": "cheese.lulu", "text": "material cheese \"奶酪\" {\n  density = = 3\n}\n" }));
        assert!(r.bad && r.text.contains("cheese.lulu:2"), "{}", r.text);
        assert!(!lulu::content::dir().join("cheese.lulu").exists());
        // 新建一种东西，马上摆得出来
        let text = "asset ai_block \"AI 的方块\" (s = 0.4) { wood() cube([s, s, s]); }\n";
        ok(ask("content", json!({ "do": "write", "file": "cheese.lulu", "text": text })));
        let c = id(&ok(ask("change", json!({ "list": [{ "add": "ai_block", "at": [5, 5] }] }))));
        assert!(ok(ask("look", json!({ "what": "thing", "id": c }))).contains("AI 的方块"));
        // 只出现一次才改
        let r = ask("content", json!({ "do": "edit", "file": "assets", "old": "asset ", "new": "x" }));
        assert!(r.bad && r.text.contains("处一样"), "{}", r.text);
        ok(ask("content", json!({ "do": "edit", "file": "cheese", "old": "AI 的方块", "new": "改过的方块" })));
        assert!(ok(ask("catalog", json!({ "what": "assets", "find": "ai_block" }))).contains("改过的方块"));
        // 一步步退回：先是名字，再是整个文件
        ok(ask("content", json!({ "do": "undo" })));
        assert!(ok(ask("catalog", json!({ "what": "assets", "find": "ai_block" }))).contains("AI 的方块"));
        ok(ask("content", json!({ "do": "undo" })));
        assert!(!lulu::content::dir().join("cheese.lulu").exists());
        assert!(ask("content", json!({ "do": "undo" })).bad);
        assert_eq!(read(), was);
        // 新材料写在排得最前的文件里也换得上，已经摆着的东西材料不乱
        let c = id(&ok(ask("change", json!({ "list": [{ "add": "crate", "at": [5, 5] }] }))));
        let jelly = "material aa_jelly \"果冻\" { color = [0.9, 0.2, 0.3]; density = 1100; tough = 80; hard = 0.01; water = 0.8; sugar = 0.17; protein = 0.03; melt = 40; }\nasset aa_cube \"果冻块\" () { aa_jelly() cube([0.3, 0.3, 0.3]); }\n";
        ok(ask("content", json!({ "do": "write", "file": "aaa.lulu", "text": jelly })));
        assert!(ok(ask("look", json!({ "what": "thing", "id": c }))).contains("木头（wood）"));
        // 退回去也行：已经摆着的那块还是果冻
        let j = id(&ok(ask("change", json!({ "list": [{ "add": "aa_cube", "at": [4, 5] }] }))));
        ok(ask("content", json!({ "do": "undo" })));
        assert!(ok(ask("look", json!({ "what": "thing", "id": j }))).contains("果冻（aa_jelly）"));
        ok(ask("content", json!({ "do": "write", "file": "aaa.lulu", "text": jelly })));
        let j = id(&ok(ask("change", json!({ "list": [{ "add": "aa_cube", "at": [4, 4] }] }))));
        assert!(ok(ask("look", json!({ "what": "thing", "id": j }))).contains("果冻（aa_jelly）"));
        // 走快一点，量出来真的快了；写错名字说得出是哪一行，一个数也不变
        let mut pace = || {
            let r = ok(ask("act", json!({ "steps": [{ "turn": [0, 0], "hold": ["fwd"], "secs": 1.5 }], "record": { "every": 1.2 } })));
            r.lines().last().unwrap().split(' ').nth(4).unwrap().parse::<f32>().unwrap()
        };
        let slow = pace();
        // 原来多快照文件里写的算，别人调过手感也不用改这里
        let feel = std::fs::read_to_string(lulu::content::dir().join("feel.lulu")).unwrap();
        let old = feel.lines().find(|l| l.starts_with("  speed = ")).unwrap().split_inclusive(';').next().unwrap().to_string();
        let was: f32 = old[10..old.len() - 1].parse().unwrap();
        let new = format!("  speed = {:.1};", was * 1.5);
        ok(ask("content", json!({ "do": "edit", "file": "feel.lulu", "old": old, "new": new })));
        let mut pace = || {
            let r = ok(ask("act", json!({ "steps": [{ "hold": ["back"], "secs": 1.5 }], "record": { "every": 1.2 } })));
            r.lines().last().unwrap().split(' ').nth(4).unwrap().parse::<f32>().unwrap()
        };
        let fast = pace();
        assert!((slow / was - 1.0).abs() < 0.08 && (fast / was - 1.5).abs() < 0.1, "{was} {slow} {fast}");
        let r = ask("content", json!({ "do": "edit", "file": "feel.lulu", "old": new, "new": "  sped = 6.3;" }));
        assert!(r.bad && r.text.contains("feel.lulu:") && r.text.contains("`sped`"), "{}", r.text);
        // 出不了内容文件夹
        for f in ["../x", "/etc/passwd", "a/b"] {
            assert!(ask("content", json!({ "do": "write", "file": f, "text": "" })).bad, "{f}");
        }
    });
}

/// 先接的是自己的世界，后来玩家打开了游戏：问情况时换过去，别的时候不乱换
#[test]
fn moves_over_when_the_game_opens() {
    use engine::host::link::Link;
    let room = place().join(lulu::ai::room::ROOM);
    std::fs::create_dir_all(&room).unwrap();
    let own = Link::open(&room.join(lulu::ai::DOOR)).unwrap();
    let host = std::thread::spawn(move || {
        let answer = |l: &Link, who: &str| loop {
            if let Some(a) = l.take() {
                break a.back.send(json!({ "text": who }).to_string()).unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        answer(&own, "自己的");
        // 游戏在两句之间打开
        let live = Link::open(&place().join(lulu::ai::DOOR)).unwrap();
        answer(&own, "自己的");
        answer(&live, "玩家的");
        answer(&live, "玩家的");
        // 话还在路上，门先别关
        (own, live)
    });
    let ask = |t: &str| json!({ "jsonrpc": "2.0", "id": t, "method": "tools/call", "params": { "name": t } }).to_string() + "\n";
    let mut out = vec![];
    lulu::ai::mcp::serve(["health", "look", "health", "look"].map(ask).concat().as_bytes(), &mut out).unwrap();
    let _doors = host.join().unwrap();
    let said: Vec<String> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["result"]["content"][0]["text"].as_str().unwrap().into()).collect();
    assert_eq!(said, ["自己的", "自己的", "玩家的", "玩家的"]);
}
