//! 有哪些工具、各要什么参数，和给 AI 读的说明。说明写在这里，和做法放在一起改。
use serde_json::{json, Value};

/// 连上来先读这个
pub const GUIDE: &str = "\
灰湾岛是一个开放世界游戏，引擎按成分和物理规律推演世界。你经过这些工具看世界、动手、改内容、验证，走的是和玩家同一套按键与规则。

坐标一律是 [东, 北, 高]，单位米，和内容文件里写的一样；角度用度，朝向 0 是北、90 是东。东西的编号像 #12.3456，东西没了或读过时刻以后就作废，要重新看。

有两个世界可以操作，用 world 切换：live 是玩家正开着、正看着的游戏，own 是只有你自己的一个不带窗口的世界（时间只在你 act 的时候走，走得比真实快，随便折腾，不碰玩家的进度）。拿不准的先在 own 里试好，再到 live 里做。没点名用哪个时，有游戏开着就是 live；中途才打开的，问一次 health 就换过去。

改游戏的正路是 content：资产、材料、反应、地形、任务、动作、手感数值都写在 .lulu 文件里，写好约一秒内就在正在玩的世界里原地换上，写错了一个字也不会动，能 undo。第一次写之前先看 catalog 的 language，再 read 同一个文件里相近的写法照着写；catalog 也能查有哪些材料和资产。两个世界读的是同一个内容文件夹。画面程序（WGSL）也这样改：scene.wgsl 是场景里各种东西的画法，post.wgsl 是后期。

改完要验证：picture 看样子，act 按键试手感（record 能把位置、速度、镜头逐帧记下来），look 查数值。moment save 存下一刻，试完 moment back 回去再试，前后好比较。

command 和 change 直接动世界，不留在内容里；在 live 里用过以后玩家这一局不再写存档，moment back 到“动手前”就恢复。玩家碰到键鼠时，你的操作会马上停下，还给玩家。";

fn tool(name: &str, title: &str, text: &str, props: Value, need: &[&str], read: bool) -> Value {
    json!({
        "name": name, "title": title, "description": text,
        "inputSchema": { "type": "object", "properties": props, "required": need, "additionalProperties": false },
        "annotations": { "readOnlyHint": read, "destructiveHint": false, "openWorldHint": false }
    })
}
fn say(kind: &str, text: &str) -> Value {
    json!({ "type": kind, "description": text })
}
fn choice(all: &[&str], text: &str) -> Value {
    json!({ "type": "string", "enum": all, "description": text })
}
fn group(n: usize, text: &str) -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": n, "maxItems": n, "description": text })
}
/// 只写东、北两个数就放在地面上
fn spot(text: &str) -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 3, "description": format!("{text}。[东, 北] 就在地面上，[东, 北, 高] 是指定高度") })
}
pub fn list() -> Value {
    let act = json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "secs": say("number", "这一步做多久。go 不写就是最多 20 秒，aim 不写就是对准为止"),
            "hold": { "type": "array", "items": { "type": "string", "enum": ["fwd", "back", "left", "right", "jump", "run", "use", "alt"] }, "description": "按住的键。use 是鼠标左键（用工具、抓起、放下），alt 是右键。走着顶住墙会贴上去爬，再按 jump 蹿一截；空中按住 jump 是滑翔；run 是冲刺，费体力" },
            "press": { "type": "array", "items": { "type": "string", "enum": ["take", "stow", "tie", "bag", "notes", "map", "next", "camera", "center", "slow", "hide", "tab", "esc", "later", "reset"] }, "description": "按一下的键。center 把镜头转回身后，爬墙时 take 是松手，take 是说话、取用，stow 收进背包，tie 系绳子，esc 暂停页" },
            "turn": group(2, "转多少度：[往右, 往上]，在这一步的时间里均匀转完"),
            "aim": { "description": "一直看着哪里：[东, 北, 高]，或者东西的编号", "type": ["array", "string"], "items": { "type": "number" } },
            "go": group(2, "朝 [东, 北] 直着走过去，到了就算做完。不会绕路；要跑就 hold run"),
            "tool": choice(&crate::game::TOOLS.map(|t| t.0), "换成这件工具"),
            "wheel": say("number", "滚轮，正的往前"),
            "click": group(2, "在打开的页面上点一下：占画面宽、高的几成，0 到 1")
        }
    });
    json!([
        tool("health", "情况", "现在连着哪个世界、版本、内容有没有错、画面快慢。连上来先看这个", json!({}), &[], true),
        tool("look", "看世界", "把世界写成文字。scene：现场说明，玩家身上、周围 20 米的东西、人和动物、任务、最近发生的事；player：玩家一行；things：带编号的东西清单；thing：一件东西的每一块（材料、温度、含水、结实、速度、里面装着什么）；people：人和动物", json!({
            "what": choice(&["scene", "player", "things", "thing", "people"], "看什么，不写就是 scene"),
            "id": say("string", "thing 要看哪件"),
            "near": group(2, "以哪里为中心 [东, 北]，不写就是玩家"),
            "radius": say("number", "多远以内（米）。things 不写是 20"),
            "find": say("string", "名字里有这几个字的"),
            "limit": say("number", "最多写几条")
        }), &[], true),
        tool("picture", "看画面", "拍一张图。什么都不写就是玩家此刻看到的画面；写 eye 和 at 从别处看；只写 at 就在它四米外看。玩家周围一百米以外不会有东西", json!({
            "eye": group(3, "镜头在哪 [东, 北, 高]"),
            "at": group(3, "看向哪 [东, 北, 高]"),
            "fov": say("number", "视角（度），不写是 60"),
            "width": say("number", "不写是 960"),
            "height": say("number", "不写是 540"),
            "ui": say("boolean", "要不要连界面一起拍")
        }), &[], true),
        tool("act", "操作玩家", "像玩家一样按键：走、跑、跳、滑翔、攀爬、用工具、说话、点页面。一步步依次做完才回话，说做完以后人在哪、期间发生了什么。写 record 会按间隔记下时间、位置、速度、朝向、镜头，用来量手感。在 live 里一次最多 50 秒，在 own 里最多 600 秒", json!({
            "steps": { "type": "array", "items": act, "minItems": 1, "description": "依次做的几步，例：[{\"go\":[10,42]},{\"aim\":\"#12.345\"},{\"tool\":\"火\",\"hold\":[\"use\"],\"secs\":2}]" },
            "record": { "type": "object", "additionalProperties": false, "properties": { "every": say("number", "隔几秒记一行，0 是每帧，不写是 0.1"), "things": { "type": "array", "items": { "type": "string" }, "description": "顺便记哪几件东西的位置，写编号" } } }
        }), &["steps"], false),
        tool("change", "直接改世界", "直接动世界里的东西，依次做。每件是下面几种之一：改 {id, temp?, wet?, vel?, pos?, fire?, remove?}；摆上新的 {add, at, yaw?, count?}；爆炸 {boom, at}；把玩家挪过去 {me}", json!({
            "list": { "type": "array", "minItems": 1, "items": { "type": "object", "additionalProperties": false, "properties": {
                "id": say("string", "要改哪件"), "temp": say("number", "变成几度（℃）"), "wet": say("number", "湿几成，0 到 1"), "vel": group(3, "速度 [东, 北, 上]，米每秒"),
                "pos": spot("把它的中心挪到哪"), "fire": say("boolean", "点着它"), "remove": say("boolean", "拿掉"),
                "add": say("string", "摆上哪个资产，写英文名"), "at": spot("在哪"), "yaw": say("number", "转多少度"), "count": say("number", "几件"),
                "boom": say("number", "放热多少千焦"), "me": spot("玩家站到哪")
            } } }
        }), &["list"], false),
        tool("command", "GM 指令", "测试指令：跳任务、传送、改时间天气、给能力。有哪些见 catalog 的 commands", json!({
            "lines": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "一条条依次执行，例：[\"tp snow\", \"time 20\"]" }
        }), &["lines"], false),
        tool("content", "改内容", "读写内容文件，改了马上在正在玩的世界里换上。list 列出文件；read 读一段（带行号）；search 搜全部文件；edit 把 old 换成 new（old 要在文件里只出现一次；edits 能一次改好几处，要么全改要么都不改）；write 写整个文件，也用来新建；undo 退回上一次；check 看现在有什么错", json!({
            "do": choice(&["list", "read", "search", "edit", "write", "undo", "check"], "做什么"),
            "file": say("string", "文件名，如 assets.lulu；画面程序是 scene.wgsl、post.wgsl"),
            "from": say("number", "read 从第几行"), "lines": say("number", "read 几行，不写是 200"),
            "find": say("string", "search 找什么"),
            "old": say("string", "edit 要换掉的原文"), "new": say("string", "edit 换成什么"),
            "edits": { "type": "array", "items": { "type": "object", "properties": { "file": say("string", ""), "old": say("string", ""), "new": say("string", "") }, "required": ["file", "old", "new"] } },
            "text": say("string", "write 的全文")
        }), &["do"], false),
        tool("catalog", "查定义", "查内容里有什么、怎么写：language 内容文件的写法（写新内容之前先读）；making 绳子、布和材料的特性怎么写；commands GM 指令；assets 能摆的资产；materials 材料（写了 find 就给全部性质）；reactions 化学反应；defs 其余定义（人、地点、任务、动物、动作……）和写在哪一行；fields 每种定义能写哪些字段", json!({
            "what": choice(&["language", "making", "commands", "assets", "materials", "reactions", "defs", "fields"], "查哪一类"),
            "find": say("string", "名字里有这几个字的"),
            "limit": say("number", "最多写几条")
        }), &["what"], true),
        tool("time", "停住和走", "stop 让世界停住，慢慢看；run 接着走；step 走这么多秒", json!({
            "do": choice(&["stop", "run", "step"], "做什么"), "secs": say("number", "step 走几秒")
        }), &["do"], false),
        tool("moment", "存下一刻、回到一刻", "save 把整个世界此刻的样子存下来；back 回到那一刻，内容改过也能回，按现在的内容重演；list 列出存了哪些。用来反复试同一个场面", json!({
            "do": choice(&["save", "back", "list"], "做什么"), "name": say("string", "叫什么，不写是 1")
        }), &["do"], false),
        tool("begin", "去哪玩", "lab 实验场；test 功能测试（能力全给）；chapter 从第几章开头；resume 接着存档；new 新开一局（只能在 own 里）；title 主菜单", json!({
            "where": choice(&["lab", "test", "chapter", "resume", "new", "title"], "去哪"), "chapter": say("number", "第几章，从 1 数")
        }), &["where"], false)
    ])
}
/// 换世界是桥自己管的，不归哪个世界
pub fn world() -> Value {
    tool("world", "换一个世界操作", "live：玩家正开着的游戏；own：只有你自己的、不带窗口的世界，第一次用要等几秒打开。不写就说说现在连着哪个", json!({
        "use": choice(&["live", "own"], "换到哪个")
    }), &[], false)
}
#[cfg(test)]
mod tests {
    /// 说明里的每一段例子都真能编过，放在一起也不打架
    #[test]
    fn examples_in_the_guide_compile() {
        let mut files = crate::content::builtin();
        for (k, s) in include_str!("writing.md").split("```").skip(1).step_by(2).enumerate() {
            files.push((format!("example{k}.lulu"), s.to_string()));
        }
        assert!(files.len() > 14);
        let bad = crate::content::compile(&files).err().unwrap_or_default();
        assert!(bad.is_empty(), "{}", bad.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"));
    }
    /// 名字不重，写了必填的都真有
    #[test]
    fn schemas_hold_together() {
        let l = super::list();
        let mut names: Vec<&str> = l.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        for t in l.as_array().unwrap() {
            for r in t["inputSchema"]["required"].as_array().unwrap() {
                assert!(t["inputSchema"]["properties"].get(r.as_str().unwrap()).is_some(), "{} 少了 {r}", t["name"]);
            }
        }
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(n, names.len());
    }
}
