//! 手感的数值从内容里读：content/feel.lulu 里的 feel 一组组对着 feel.rs 的结构体，名字一样的填进去。
//! 不认得的名字、写成别的东西，都报出在哪一行；内容换上时整份换掉，马上生效。
use engine::content::lang::{Error, Kept, Program, Val};
use serde_json::Value;

use super::feel::Feel;
use crate::content;

/// 编译内容，连手感一起查
pub fn compile(files: &[(String, String)], was: &Kept) -> Result<Program, Vec<Error>> {
    let pg = content::compile_after(files, was)?;
    read(&pg).map(|_| pg)
}
/// 有哪些组、哪些数，和程序里原来的值
fn plain() -> Value {
    serde_json::to_value(Feel::default()).unwrap_or_default()
}
fn keys(v: &Value) -> String {
    v.as_object().into_iter().flatten().map(|f| f.0.as_str()).collect::<Vec<_>>().join(" ")
}
/// 一个数。was 是原来的：原来不是负的就不能写成负的；写 0 当作小到几乎没有，免得算的时候拿 0 去除
fn one(v: &Val, was: &Value) -> Result<Value, &'static str> {
    let was = was.as_f64().unwrap_or(0.0);
    let n = v.num().filter(|n| n.is_finite()).ok_or("要写成数字")?;
    if n < 0.0 && was >= 0.0 {
        return Err("不能是负的");
    }
    Ok((if n == 0.0 { was * 1e-3 } else { n }).into())
}
pub fn read(pg: &Program) -> Result<Feel, Vec<Error>> {
    let mut all = plain();
    let mut bad = vec![];
    for d in pg.defs("feel") {
        let mut say = |line: u32, msg: String| bad.push(Error { file: d.file.clone(), line, msg });
        if all.get(&d.name).is_none() {
            say(d.line, format!("手感没有 `{}` 这一组，有：{}", d.name, keys(&all)));
            continue;
        }
        let group = &mut all[&d.name];
        for (k, v, line) in d.fields() {
            let new = match (group.get(k), v) {
                (None, _) => Err(format!("feel {} 没有 `{k}`，有：{}", d.name, keys(group))),
                (Some(Value::Array(was)), Val::List(l)) if l.len() == was.len() => l.iter().zip(was).map(|(v, w)| one(v, w)).collect::<Result<Vec<_>, _>>().map(Value::from).map_err(|e| format!("`{k}` 里的每个{e}")),
                (Some(Value::Array(was)), _) => Err(format!("`{k}` 要写成 {} 个数的一组", was.len())),
                (Some(was), v) => one(v, was).map_err(|e| format!("`{k}` {e}")),
            };
            match new {
                Ok(n) => group[k] = n,
                Err(e) => say(line, e),
            }
        }
    }
    if !bad.is_empty() {
        return Err(bad);
    }
    serde_json::from_value(all).map_err(|e| vec![Error { file: "feel.lulu".into(), line: 0, msg: e.to_string() }])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with(s: &str) -> Result<Feel, String> {
        let mut f: Vec<_> = content::builtin().into_iter().filter(|f| f.0 != "feel.lulu").collect();
        f.push(("feel.lulu".into(), s.into()));
        compile(&f, &Kept::default()).map(|pg| read(&pg).unwrap()).map_err(|e| e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
    }
    /// 写了的变，没写的照旧；错的说得出是哪一行
    #[test]
    fn numbers_reach_the_game() {
        let was = Feel::default();
        let f = with("feel walk { speed = 5.5; gravity = [1, 2, 3]; }\nfeel camera { turn = 0; }").unwrap();
        assert_eq!((f.walk.speed, f.walk.gravity, f.walk.run), (5.5, [1.0, 2.0, 3.0], was.walk.run));
        assert!(f.camera.turn > 0.0 && f.camera.turn < 0.01 && f.camera.rest == was.camera.rest);
        for (s, want) in [
            ("feel walk {\n  sped = 3;\n}", "feel.lulu:2 feel walk 没有 `sped`"),
            ("feel swim { a = 1; }", "没有 `swim` 这一组"),
            ("feel walk {\n\n  speed = -3;\n}", "feel.lulu:3 `speed` 不能是负的"),
            ("feel walk { gravity = 3; }", "3 个数"),
            ("feel walk { speed = \"快\"; }", "要写成数字"),
        ] {
            let e = with(s).unwrap_err();
            assert!(e.contains(want), "{e}");
        }
    }
    /// 表里每一个数都写在 feel.lulu 里，人和 AI 都看得见、改得着
    #[test]
    fn every_number_is_in_the_file() {
        let pg = content::compile(&content::builtin()).unwrap();
        read(&pg).unwrap_or_else(|e| panic!("{}", e[0]));
        for (g, v) in plain().as_object().unwrap() {
            let d = pg.defs("feel").find(|d| d.name == *g).unwrap_or_else(|| panic!("feel.lulu 少了 {g}"));
            for k in v.as_object().unwrap().keys() {
                assert!(d.fields().iter().any(|f| f.0 == k), "feel.lulu 的 {g} 少了 {k}");
            }
        }
    }
}
