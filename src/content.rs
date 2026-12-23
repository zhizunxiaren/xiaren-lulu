//! 游戏内容：读 content 文件夹，并告诉引擎这个游戏有哪些自己的定义种类。
use engine::content::lang::{Error, Program, Schema};

pub const SCHEMA: Schema = Schema {
    kinds: &[
        ("place", &["at", "r", "way"]),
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
    Program::compile(files, &SCHEMA)
}

/// 内置内容。程序旁边有 content 文件夹时优先读那里的文件，方便直接改。
pub fn sources() -> Vec<(String, String)> {
    let dir = std::path::Path::new("content");
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut v: Vec<_> = rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "lulu"))
            .filter_map(|e| {
                Some((e.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).ok()?))
            })
            .collect();
        v.sort();
        if !v.is_empty() {
            return v;
        }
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
        ("wilds.lulu", include_str!("../content/wilds.lulu")),
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec()
}
