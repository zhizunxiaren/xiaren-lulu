//! 改内容文件。改之前先在后台把全部内容编译一遍，有错一个字也不写；写好以后等游戏换上，
//! 把换上了多少、哪里没换成告诉 AI。每次改之前的样子都留着，能一步步退回。
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{num, word, Said};
use crate::content;
use crate::game::{tune, Game};
use crate::shade;
use engine::view::render::{proof, SHADERS};

/// 改之前的文件抄一份放在这里，和存档在一起
const BACK: &str = "ai-backup";
/// 等编译、等游戏换上最多多久
const PATIENCE: Duration = Duration::from_secs(30);
/// 一次最多读多少行
const LINES: usize = 600;

/// 改之前各个文件是什么样；没有的文件是 None
pub struct Undo {
    pub what: String,
    pub files: Vec<(String, Option<String>)>,
}
pub struct Edit {
    /// (文件, 原来的, 新的)
    files: Vec<(String, Option<String>, Option<String>)>,
    /// 正在后台编译
    check: Option<Receiver<Result<(), Vec<String>>>>,
    turns: u32,
    since: Instant,
    /// 这一次是不是在退回
    back: bool,
}
type Files = Vec<(String, String)>;
fn all() -> Files {
    let mut v = engine::host::watch::read(content::dir(), content::EXT);
    // 画面程序没有单独放出来时，也读得到编进程序里的那份
    if !v.is_empty() {
        v.extend(SHADERS.map(String::from).into_iter().zip(shade::pick(engine::host::watch::read(content::paints(), shade::EXT))));
    }
    v
}
/// 这个文件放在哪个文件夹
fn home(n: &str) -> &'static Path {
    if SHADERS.contains(&n) { content::paints() } else { content::dir() }
}
/// 只认内容文件夹里这一层的 .lulu 文件，和两份画面程序
fn name(s: &str) -> Result<String, String> {
    if SHADERS.contains(&s) {
        return Ok(s.into());
    }
    let stem = s.strip_suffix(".lulu").unwrap_or(s);
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("文件名 `{s}` 不行，只能是内容文件夹里的 .lulu 文件（用字母、数字、_ 和 -），或者 scene.wgsl、post.wgsl"));
    }
    Ok(format!("{stem}.lulu"))
}
fn read(files: &Files, n: &str) -> Result<String, String> {
    files.iter().find(|f| f.0 == n).map(|f| f.1.clone()).ok_or_else(|| format!("没有 {n}，有：{}", files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>().join(" ")))
}
/// 马上答得出的给文字，要写文件的给 Edit
pub fn content(g: &Game, a: &Value, undo: &mut Vec<Undo>) -> Result<Result<String, Edit>, String> {
    let files = all();
    if files.is_empty() {
        return Err(format!("内容文件夹 {} 里没有文件，游戏用的是编进程序里的那份，改不了", content::dir().display()));
    }
    let mut new: Vec<(String, Option<String>, Option<String>)> = vec![];
    match word(a, "do")? {
        "list" => {
            let l = files.iter().map(|(n, s)| format!("{n} {} 行　{}", s.lines().count(), s.lines().next().unwrap_or("").trim_start_matches(['#', '/', ' '])));
            return Ok(Ok(l.collect::<Vec<_>>().join("\n")));
        }
        "read" => {
            let s = read(&files, &name(word(a, "file")?)?)?;
            let from = num(a, "from")?.unwrap_or(1.0).max(1.0) as usize;
            let n = num(a, "lines")?.unwrap_or(200.0).clamp(1.0, LINES as f32) as usize;
            let all = s.lines().count();
            let l: Vec<String> = s.lines().enumerate().skip(from - 1).take(n).map(|(k, l)| format!("{}\t{l}", k + 1)).collect();
            return Ok(Ok(format!("一共 {all} 行\n{}", l.join("\n"))));
        }
        "search" => {
            let f = word(a, "find")?.to_lowercase();
            let only = a["file"].as_str().map(name).transpose()?;
            let hits = files.iter().filter(|x| only.as_ref().is_none_or(|o| *o == x.0)).flat_map(|(n, s)| s.lines().enumerate().map(move |(k, l)| (n, k, l)));
            let l: Vec<String> = hits.filter(|h| h.2.to_lowercase().contains(&f)).map(|(n, k, l)| format!("{n}:{}\t{l}", k + 1)).collect();
            let n = l.len();
            let more = if n > 120 { format!("\n还有 {} 处没写", n - 120) } else { String::new() };
            return Ok(Ok(if n == 0 { "没有找到".into() } else { l.into_iter().take(120).collect::<Vec<_>>().join("\n") + &more }));
        }
        "edit" => {
            let one = [a.clone()];
            let l = a["edits"].as_array().map_or(&one[..], |l| l);
            for (k, e) in l.iter().enumerate() {
                let say = |s: String| if l.len() > 1 { format!("第 {} 处：{s}。一处也没有改", k + 1) } else { s };
                let n = name(word(e, "file").map_err(say)?).map_err(say)?;
                let (old, to) = (word(e, "old").map_err(say)?, word(e, "new").map_err(say)?);
                let at = match new.iter().position(|x| x.0 == n) {
                    Some(p) => p,
                    None => {
                        let s = read(&files, &n).map_err(say)?;
                        new.push((n.clone(), Some(s.clone()), Some(s)));
                        new.len() - 1
                    }
                };
                let s = new[at].2.as_ref().unwrap();
                // 文件里是 Windows 的换行时，AI 写的 \n 也认
                let (old, to) = if s.contains("\r\n") && !old.contains('\r') { (old.replace('\n', "\r\n"), to.replace("\r\n", "\n").replace('\n', "\r\n")) } else { (old.into(), to.into()) };
                match s.matches(&old).count() {
                    _ if old.is_empty() => return Err(say("`old` 是空的".into())),
                    0 => return Err(say(format!("{n} 里没有这段 `old`，要一字不差"))),
                    1 => new[at].2 = Some(s.replacen(&old, &to, 1)),
                    m => return Err(say(format!("{n} 里有 {m} 处一样的 `old`，多抄几个字好认准是哪处"))),
                }
            }
        }
        "write" => {
            let n = name(word(a, "file")?)?;
            new.push((n.clone(), files.iter().find(|f| f.0 == n).map(|f| f.1.clone()), Some(word(a, "text")?.into())));
        }
        "undo" => {
            let u = undo.last().ok_or("没有可以退回的")?;
            for (n, was) in &u.files {
                new.push((n.clone(), files.iter().find(|f| f.0 == *n).map(|f| f.1.clone()), was.clone()));
            }
            return Ok(Err(Edit::new(g, files, new, true)?));
        }
        "check" => return if g.errors().is_empty() && g.shades.1.is_empty() { Ok(Ok("没有错".into())) } else { Err([g.errors(), &g.shades.1].concat().join("\n")) },
        x => return Err(format!("没有 {x} 这个做法，只有 list、read、search、edit、write、undo、check")),
    }
    Ok(Err(Edit::new(g, files, new, false)?))
}
impl Edit {
    fn new(g: &Game, mut files: Files, new: Vec<(String, Option<String>, Option<String>)>, back: bool) -> Result<Edit, String> {
        let (on, turns) = g.renewed();
        if !on {
            return Err("游戏没在盯着内容文件夹，改了也换不上".into());
        }
        if new.iter().all(|f| f.1 == f.2) {
            return Err("和现在的一模一样，没有要改的".into());
        }
        let paint = |f: &(String, Option<String>, Option<String>)| SHADERS.contains(&f.0.as_str());
        let paints = new.iter().any(paint);
        if paints && !new.iter().all(paint) {
            return Err("画面程序和内容分两次改".into());
        }
        let turns = if paints { g.shades.0 } else { turns };
        if !paints {
            files.retain(|f| f.0.ends_with(".lulu"));
        }
        for (n, _, s) in &new {
            files.retain(|f| f.0 != *n);
            files.extend(s.clone().map(|s| (n.clone(), s)));
        }
        files.sort();
        let kept = g.sim.pg.kept.clone();
        let (tx, rx) = channel();
        let job = move || {
            engine::base::os::later();
            let r = if paints {
                files.iter().filter(|f| SHADERS.contains(&f.0.as_str())).try_for_each(|(n, s)| proof(n, s)).map_err(|e| vec![e])
            } else {
                tune::compile(&files, &kept).map(|_| ()).map_err(|v| v.iter().map(|e| e.to_string()).collect())
            };
            let _ = tx.send(r);
        };
        // 名字和盯文件的那个一样：编译时出的错不算游戏出错
        std::thread::Builder::new().name("watch".into()).stack_size(16 << 20).spawn(job).map_err(|e| e.to_string())?;
        Ok(Edit { files: new, check: Some(rx), turns, since: Instant::now(), back })
    }
    pub fn paints(&self) -> bool {
        self.files.iter().any(|f| SHADERS.contains(&f.0.as_str()))
    }
    pub fn step(&mut self, g: &Game, undo: &mut Vec<Undo>) -> Option<Said> {
        if let Some(rx) = &self.check {
            match rx.try_recv() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Some(Err(format!("没有改，因为这样写有错：\n{}", e.join("\n")))),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Err("没有改：写法太怪，读不下去".into())),
            }
            self.check = None;
            if let Err(e) = self.write() {
                return Some(Err(e));
            }
            if self.back {
                undo.pop();
            } else {
                undo.push(Undo { what: self.names(), files: self.files.iter().map(|f| (f.0.clone(), f.1.clone())).collect() });
            }
            self.since = Instant::now();
            return None;
        }
        let head = if self.back { format!("退回了 {}", self.names()) } else { format!("写好了 {}", self.names()) };
        let (turns, wrong, told) = if self.paints() { (g.shades.0, &g.shades.1[..], "画面程序已更新") } else { (g.renewed().1, g.errors(), "内容已更新") };
        if turns == self.turns {
            return (self.since.elapsed() > PATIENCE).then(|| Err(format!("{head}，但等了半分钟游戏还没换上")));
        }
        if !wrong.is_empty() {
            return Some(Err(format!("{head}，但游戏没换上，世界照旧：\n{}\n用 undo 能退回", wrong.join("\n"))));
        }
        let said = g.events(f64::MIN).into_iter().rev().find(|e| e.1.starts_with(told)).map_or(String::new(), |e| e.1);
        let left = undo.last().map_or(String::new(), |u| format!("（undo 会退回 {}）", u.what));
        Some(Ok(format!("{head}。{said}{left}")))
    }
    fn names(&self) -> String {
        self.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>().join("、")
    }
    fn write(&self) -> Result<(), String> {
        for (n, was, now) in &self.files {
            let dir = home(n);
            let at = dir.join(n);
            let no = |e: std::io::Error| format!("{n} 写不进去：{e}");
            // 编译的这会儿人也在改同一个文件，就不盖掉
            let real = std::fs::read(&at).ok().map(|b| String::from_utf8_lossy(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).into_owned());
            // 画面程序头一次改时文件夹里还没有
            let first = real.is_none() && self.paints();
            if real.map(|s| if self.paints() { s.replace("\r\n", "\n") } else { s }) != *was && !first {
                return Err(format!("{n} 刚才被别人改过了，重新读了再改"));
            }
            if let Some(s) = was {
                backup(n, s);
            }
            match now {
                Some(s) => {
                    let half: PathBuf = dir.join(format!("{n}.tmp"));
                    std::fs::write(&half, s).and_then(|_| std::fs::rename(&half, &at)).map_err(no)?;
                }
                None => std::fs::remove_file(&at).map_err(no)?,
            }
        }
        Ok(())
    }
}
/// 抄一份旧的。名字里带编号，越往后越新，每个文件只留最近十份
fn backup(n: &str, s: &str) {
    let _ = std::fs::create_dir_all(BACK);
    let mut had: Vec<u32> = std::fs::read_dir(BACK).into_iter().flatten().flatten().filter_map(|f| f.file_name().to_str()?.strip_prefix(n)?.strip_prefix('.')?.parse().ok()).collect();
    had.sort();
    let _ = std::fs::write(PathBuf::from(BACK).join(format!("{n}.{:05}", had.last().map_or(1, |k| k + 1))), s);
    for k in had.iter().rev().skip(9) {
        let _ = std::fs::remove_file(PathBuf::from(BACK).join(format!("{n}.{k:05}")));
    }
}
