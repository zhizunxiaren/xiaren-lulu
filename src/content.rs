//! 游戏内容：读 content 文件夹，并告诉引擎这个游戏有哪些自己的定义种类。
use engine::content::lang::{Error, Program, Schema};

pub const SCHEMA: Schema = Schema {
    kinds: &[
        ("place", &["at", "r", "way", "item"]),
        ("npc", &["home", "work", "eve", "coat", "hair", "hat", "wear", "size", "beast", "lines", "sad"]),
        ("quest", &["who", "after", "hint", "when", "say", "done", "gift", "begin", "finish", "side", "at", "wait", "stock", "open", "guide", "early", "aside"]),
        (
            "animal",
            &["size", "coat", "pale", "legs", "neck", "horn", "hump", "curl", "ear", "tail", "walk", "run", "shy", "hunter", "zone", "herd", "chance", "tough", "kg"],
        ),
        ("experiment", &["hint", "when"]),
    ],
    links: &[("home", "place"), ("work", "place"), ("eve", "place"), ("at", "place"), ("who", "npc"), ("after", "quest")],
};
pub fn compile(files: &[(String, String)]) -> Result<Program, Vec<Error>> {
    let pg = Program::compile(files, &SCHEMA)?;
    let lost = pg.defs("npc").filter(|d| d.str("home").is_empty() && d.str("work").is_empty());
    let bad: Vec<Error> = lost.map(|d| Error { file: d.file.clone(), line: d.line, msg: format!("人物 `{}` 没有写住在哪，要有 home", d.name) }).collect();
    if bad.is_empty() { Ok(pg) } else { Err(bad) }
}

/// 内容放在程序旁边的这个文件夹里
pub const DIR: &str = "content";
/// 内容文件的后缀
pub const EXT: &str = "lulu";

/// 内置内容。程序旁边有 content 文件夹时优先读那里的文件，方便直接改。
pub fn sources() -> Vec<(String, String)> {
    let v = engine::host::watch::read(DIR.as_ref(), EXT);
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
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec()
}
