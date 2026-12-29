//! 游戏内容：读 content 文件夹，并告诉引擎这个游戏有哪些自己的定义种类。
use engine::content::lang::{Error, Kept, Program, Schema};

pub const SCHEMA: Schema = Schema {
    kinds: &[
        ("place", &["at", "r", "way", "item", "lure", "den"]),
        ("npc", &["home", "work", "eve", "coat", "hair", "hat", "wear", "size", "beast", "lines", "day", "now", "sad"]),
        ("quest", &["who", "after", "hint", "when", "say", "done", "gift", "begin", "finish", "side", "at", "wait", "stock", "open", "before", "guide", "early", "aside", "also", "hold", "meet", "fork", "left"]),
        (
            "animal",
            &["size", "coat", "pale", "legs", "neck", "horn", "hump", "curl", "ear", "tail", "walk", "run", "shy", "hunter", "zone", "herd", "chance", "tough", "kg"],
        ),
        // 动作片段，写法见 moves.lulu 开头
        ("clip", &["len", "cycle", "fade", "when", "hips", "chest", "head", "tail", "face", "right", "left"]),
        // 凑到一起时聊的闲话：after 和 until 是做完哪个任务以后开始说、不再说；每句写成“谁 话”
        ("chat", &["who", "after", "until", "lines"]),
        ("experiment", &["hint", "when"]),
        // 选章节时从哪开始：start 是这一章头一个任务，它前面的主线都算做完；pos 是人站在哪，way 是亮了的路碑，gear 是到手的穿戴
        ("chapter", &["start", "pos", "way", "gear"]),
        // 见闻本里的一条：on 是世界里发生的事，text 是记下的话
        ("note", &["on", "text", "clue"]),
        // 能穿戴的东西，和同名的 asset 是一回事。slot 是穿在哪，warm 多暖和（度），其余 0..1 是挡掉几成；climb 爬得省几成力，hold 多背多少公斤
        ("gear", &["slot", "warm", "shock", "smoke", "fire", "climb", "hold"]),
        // 手感的数值。能写哪些由 game/feel.rs 里的结构体定，在 game/tune.rs 里查
        ("feel", &["*"]),
    ],
    links: &[("home", "place"), ("work", "place"), ("eve", "place"), ("at", "place"), ("who", "npc"), ("after", "quest"), ("start", "quest"), ("until", "quest")],
};
pub fn compile(files: &[(String, String)]) -> Result<Program, Vec<Error>> {
    compile_after(files, &Kept::default())
}
/// was 是正在玩的世界用的材料，见 `Program::compile_after`
pub fn compile_after(files: &[(String, String)], was: &Kept) -> Result<Program, Vec<Error>> {
    let pg = Program::compile_after(files, &SCHEMA, was)?;
    let lost = pg.defs("npc").filter(|d| d.str("home").is_empty() && d.str("work").is_empty());
    let bad: Vec<Error> = lost.map(|d| Error { file: d.file.clone(), line: d.line, msg: format!("人物 `{}` 没有写住在哪，要有 home", d.name) }).collect();
    if bad.is_empty() { Ok(pg) } else { Err(bad) }
}

/// 内容放在程序旁边的这个文件夹里
pub const DIR: &str = "content";
/// 内容文件的后缀
pub const EXT: &str = "lulu";

static AT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
/// 内容文件夹在哪。没说过就在当前目录下
pub fn dir() -> &'static std::path::Path {
    AT.get().map_or(DIR.as_ref(), |p| p)
}
/// 存档放在别处时，内容仍然从程序旁边读。启动时说一次
pub fn at(p: std::path::PathBuf) {
    let _ = AT.set(p);
}
/// 画面程序在源码里的这个文件夹
pub const PAINTS: &str = "engine/src/view";
static PAINTS_AT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
/// 画面程序在哪。没说过就和内容放在一起
pub fn paints() -> &'static std::path::Path {
    PAINTS_AT.get().map_or(dir(), |p| p)
}
pub fn paints_at(p: std::path::PathBuf) {
    let _ = PAINTS_AT.set(p);
}
/// 内置内容。程序旁边有 content 文件夹时优先读那里的文件，方便直接改。
pub fn sources() -> Vec<(String, String)> {
    let v = engine::host::watch::read(dir(), EXT);
    if !v.is_empty() {
        return v;
    }
    builtin()
}
pub fn builtin() -> Vec<(String, String)> {
    [
        ("assets.lulu", include_str!("../content/assets.lulu")),
        ("island.lulu", include_str!("../content/island.lulu")),
        ("story.lulu", include_str!("../content/story.lulu")),
        ("lab.lulu", include_str!("../content/lab.lulu")),
        ("materials.lulu", include_str!("../content/materials.lulu")),
        ("reactions.lulu", include_str!("../content/reactions.lulu")),
        ("ores.lulu", include_str!("../content/ores.lulu")),
        ("wilds.lulu", include_str!("../content/wilds.lulu")),
        ("places.lulu", include_str!("../content/places.lulu")),
        ("notes.lulu", include_str!("../content/notes.lulu")),
        ("moves.lulu", include_str!("../content/moves.lulu")),
        ("feel.lulu", include_str!("../content/feel.lulu")),
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec()
}
