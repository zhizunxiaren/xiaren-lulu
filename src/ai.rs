//! 给 AI 用的门。AI 经过它看世界、动手、改内容、验证，和人玩的是同一局、同一套按键和规则。
//!
//! - `tools` 有哪些工具，各要什么参数，给 AI 读的说明
//! - `look`  把世界、人物、东西、内容里的定义写成文字
//! - `act`   一串按键和转头，跨很多帧做完；可以边做边记数
//! - `touch` 直接改一件东西，摆上新的
//! - `edit`  改内容文件：先编译，没错才写，等游戏换上再回话；能退回
//! - `room`  没人开着游戏时，自己开一个不带窗口的世界
//! - `mcp`   `lulu-ai` 程序：一头是 MCP，一头连着游戏
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::base::math::*;
use engine::host::link::{Ask, Link};
use engine::view::render::{Renderer, Ui, View};
use serde_json::{json, Value};

use crate::game::{Game, Goal, Input, Mode};

mod act;
mod edit;
mod look;
pub mod mcp;
pub mod room;
mod tools;
mod touch;

/// 正在玩的游戏把门牌写在这里，和存档放在一起
pub const DOOR: &str = "ai-door.txt";
/// 最多存几个时刻
const MOMENTS: usize = 12;
/// 第一次动世界之前自动存的那个时刻
const FIRST: &str = "动手前";
/// 去别处最多等多久
const TRIP: Duration = Duration::from_secs(60);

/// 一句答话：文字，也许带一张图
#[derive(Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    /// PNG，base64
    pub image: Option<String>,
    pub bad: bool,
}
impl Reply {
    fn send(self, to: &Sender<String>) {
        let mut v = json!({ "text": self.text });
        if let Some(i) = self.image {
            v["image"] = i.into();
        }
        if self.bad {
            v["bad"] = true.into();
        }
        let _ = to.send(v.to_string());
    }
    pub fn read(s: &str) -> Reply {
        let v: Value = serde_json::from_str(s).unwrap_or_default();
        Reply { text: v["text"].as_str().unwrap_or("答话读不懂").into(), image: v["image"].as_str().map(String::from), bad: v["bad"].as_bool().unwrap_or(!v["text"].is_string()) }
    }
}
/// 退回改动用的，和存着的时刻
pub type Bundle = (Value, Vec<(String, Arc<Vec<u8>>)>);
pub type Said = Result<String, String>;
impl From<Said> for Reply {
    fn from(r: Said) -> Reply {
        let bad = r.is_err();
        Reply { text: r.unwrap_or_else(|e| e), image: None, bad }
    }
}
/// 一时答不了的事
enum Job {
    Act(Box<act::Act>),
    Edit(edit::Edit),
    Picture(Shot),
    Trip(Goal, Instant),
    /// 新版来接这一局了，由窗口那边把东西交出去
    Part,
}
struct Shot {
    eye: Option<(Vec3, Vec3)>,
    fov: f32,
    size: (u32, u32),
    ui: bool,
}
/// 门里的管事：一次办一件，办完再听下一件
pub struct Mind {
    link: Link,
    job: Option<(Job, Sender<String>)>,
    moments: Vec<(String, Arc<Vec<u8>>)>,
    undo: Vec<edit::Undo>,
    /// 不带窗口的世界里只有 AI 自己
    alone: bool,
    /// 上一次办事是什么时候，好在画面上说一声
    last: Option<Instant>,
    /// 画面多大（像素），点页面时用
    pub screen: Vec2,
    /// 新版已经接过去了，这边可以关了
    pub left: bool,
}
/// 参数里的一个数，写错了说清楚是哪个
fn num(v: &Value, k: &str) -> Result<Option<f32>, String> {
    match &v[k] {
        Value::Null => Ok(None),
        x => x.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).map(Some).ok_or(format!("`{k}` 要写成数字")),
    }
}
/// 参数里的一组数
fn nums<const N: usize>(v: &Value, k: &str) -> Result<Option<[f32; N]>, String> {
    let Value::Null = v[k] else {
        let l: Vec<f32> = v[k].as_array().into_iter().flatten().filter_map(|x| x.as_f64()).map(|n| n as f32).filter(|n| n.is_finite()).collect();
        return l.try_into().map(Some).map_err(|_| format!("`{k}` 要写成 {N} 个数的一组"));
    };
    Ok(None)
}
fn word<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str().ok_or(format!("少了 `{k}`"))
}
/// 内容里的坐标 (东, 北, 高) 和世界里的互相换
fn inside(p: [f32; 3]) -> Vec3 {
    vec3(p[0], p[2], -p[1])
}

impl Mind {
    /// 开门。door 写在当前目录里
    pub fn open(door: &str, alone: bool) -> std::io::Result<Mind> {
        Ok(Mind { link: Link::open(door.as_ref())?, job: None, moments: vec![], undo: vec![], alone, last: None, screen: vec2(1600.0, 900.0), left: false })
    }
    /// 现在连着几个
    pub fn guests(&self) -> usize {
        self.link.guests()
    }
    /// 正在办一件要好几帧的事，世界得照常走
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    /// 正替玩家按着键
    pub fn acting(&self) -> bool {
        matches!(self.job, Some((Job::Act(_), _)))
    }
    /// 新版来接了，等着拿东西
    pub fn parting(&self) -> bool {
        matches!(self.job, Some((Job::Part, _)))
    }
    pub fn part(&mut self, r: Said) {
        self.finish(r.into());
    }
    /// 存着的时刻和能退回的改动，交给新版接着用
    pub fn pack(&self) -> Bundle {
        let undo: Vec<Value> = self.undo.iter().map(|u| json!([u.what, u.files])).collect();
        (undo.into(), self.moments.clone())
    }
    pub fn unpack(&mut self, (undo, moments): Bundle) {
        self.undo = undo.as_array().into_iter().flatten().filter_map(|u| Some(edit::Undo { what: u[0].as_str()?.into(), files: serde_json::from_value(u[1].clone()).ok()? })).collect();
        self.moments = moments;
    }
    /// 正在换画面程序，要有显卡才换得上
    pub fn painting(&self) -> bool {
        matches!(&self.job, Some((Job::Edit(e), _)) if e.paints())
    }
    /// 等着拍照
    pub fn shooting(&self) -> bool {
        matches!(self.job, Some((Job::Picture(_), _)))
    }
    /// 每帧推进世界之前叫一次。正在操作时用 AI 的按键换掉 i。human：人碰了键鼠，操作马上还给人
    pub fn before(&mut self, g: &mut Game, i: &mut Input, dt: f32, human: bool) {
        if human && !self.alone {
            g.still = false;
        }
        while self.job.is_none() {
            let Some(Ask { text, back }) = self.link.take() else { break };
            self.last = Some(Instant::now());
            let v: Value = serde_json::from_str(&text).unwrap_or_default();
            match self.answer(g, v["tool"].as_str().unwrap_or(""), &v["args"]) {
                Ok(Ok(s)) => Reply::from(Ok(s)).send(&back),
                Ok(Err(job)) => self.job = Some((job, back)),
                Err(e) => Reply::from(Err(e)).send(&back),
            }
        }
        let done = match &mut self.job {
            Some((Job::Act(a), _)) => {
                let r = a.step(g, i, dt, human && !self.alone);
                if r.is_none() && i.mouse.x >= 0.0 {
                    i.mouse *= self.screen;
                }
                r
            }
            Some((Job::Edit(e), _)) => e.step(g, &mut self.undo),
            Some((Job::Trip(goal, t), _)) => match g.going() {
                None if g.mode == mode(*goal) => Some(Ok(format!("到了。{}", look::state(g)))),
                None => Some(Err("没去成，原因见 look 里最近发生的事".into())),
                Some(_) if t.elapsed() > TRIP => Some(Err("一分钟了还没建好世界".into())),
                Some(_) => None,
            },
            _ => None,
        };
        if let Some(r) = done {
            self.finish(r.into());
        }
    }
    /// 每帧画完以后叫一次：要拍照的这时拍。r 是空的表示现在没有显卡可用
    pub fn after(&mut self, g: &mut Game, r: Option<&mut Renderer>) {
        let Some((Job::Picture(s), _)) = &self.job else { return };
        let reply = match r {
            Some(r) => match s.take(g, r) {
                Ok(png) => Reply { text: s.told(g), image: Some(png), bad: false },
                Err(e) => Err(e).into(),
            },
            None => Err("现在画不了：显卡还没准备好".to_string()).into(),
        };
        self.finish(reply);
    }
    fn finish(&mut self, r: Reply) {
        self.last = Some(Instant::now());
        if let Some((_, back)) = self.job.take() {
            r.send(&back);
        }
    }
    /// 画面上说一声 AI 在不在、在做什么
    /// swap：新版正连着这边等接手，它不算 AI；held：世界是为换版停的，不是 AI 停的
    pub fn sign(&self, g: &Game, u: &mut Ui, swap: bool, held: bool) {
        if self.alone || held || self.guests() <= swap as usize {
            return;
        }
        let s = match &self.job {
            Some((Job::Act(_), _)) => "AI 正在操作，碰一下键鼠就还给你",
            Some((Job::Edit(_), _)) => "AI 正在改内容",
            _ if g.still => "AI 让世界停住了，碰一下键鼠就继续",
            _ if self.last.is_some_and(|t| t.elapsed().as_secs() < 3) => "AI 在看",
            _ => "AI 已连上",
        };
        let w = u.width(s, 14.0);
        // 右下角空着，上面正中是任务提示
        let (x, y) = (u.w() - w - 25.0, u.h() - 38.0);
        u.rect(x - 11.0, y, w + 22.0, 24.0, 7.0, [0.05, 0.06, 0.07, 0.62]);
        u.label(x, y + 3.0, 14.0, [0.62, 0.86, 0.95, 1.0], s);
    }
    /// 办一件事。当场说得清的给文字，要等的给 Job
    fn answer(&mut self, g: &mut Game, tool: &str, a: &Value) -> Result<Result<String, Job>, String> {
        Ok(Ok(match tool {
            "tools" => json!({ "guide": tools::GUIDE, "tools": tools::list() }).to_string(),
            "look" => look::look(g, a)?,
            "catalog" => look::catalog(g, a)?,
            "health" => self.health(g),
            "act" => {
                need_world(g)?;
                return Ok(Err(Job::Act(Box::new(act::Act::new(g, a, self.alone)?))));
            }
            "picture" => return Ok(Err(Job::Picture(Shot::new(g, a)?))),
            "command" => {
                need_world(g)?;
                let l: Vec<&str> = a["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
                if l.is_empty() {
                    return Err("`lines` 里要写指令，有哪些见 catalog 的 commands".into());
                }
                let note = self.before_touch(g);
                let mut out = vec![];
                let mut bad = false;
                for c in l {
                    bad |= !g.gm_run(c);
                    out.push(format!("{c}：{}", g.gm_said()));
                    if bad {
                        break;
                    }
                }
                let s = out.join("\n") + note;
                if bad {
                    return Err(s);
                }
                s
            }
            "change" => {
                need_world(g)?;
                let todo = touch::parse(g, a)?;
                let note = self.before_touch(g);
                touch::apply(g, todo)? + note
            }
            "content" => match edit::content(g, a, &mut self.undo)? {
                Ok(s) => s,
                Err(e) => return Ok(Err(Job::Edit(e))),
            },
            "time" => {
                need_world(g)?;
                match word(a, "do")? {
                    "stop" => {
                        g.still = true;
                        "世界停住了。改内容照样换上；act 时会走，做完又停".into()
                    }
                    "run" => {
                        (g.still, g.front.paused) = (false, false);
                        if self.alone { "这个世界只在 act 和 time step 的时候走".into() } else { "世界照常走了".into() }
                    }
                    "step" => {
                        let s = num(a, "secs")?.unwrap_or(1.0);
                        return Ok(Err(Job::Act(Box::new(act::Act::new(g, &json!({ "steps": [{ "secs": s }] }), self.alone)?))));
                    }
                    x => return Err(format!("没有 {x} 这个做法，只有 stop、run、step")),
                }
            }
            "handover" if !self.alone => return Ok(Err(Job::Part)),
            "leave" if !self.alone => {
                self.left = true;
                "走了".into()
            }
            "moment" => self.moment(g, a)?,
            "begin" => {
                let goal = match word(a, "where")? {
                    "new" if !self.alone => return Err("正在玩的游戏里不能替玩家新开一局，会盖掉进度。要试新局：world 换到 own，或者用 test、lab、chapter".into()),
                    "new" => Goal::New,
                    "resume" => Goal::Resume,
                    "test" => Goal::Test,
                    "lab" => Goal::Lab,
                    "title" => Goal::Title,
                    "chapter" => {
                        let k = num(a, "chapter")?.unwrap_or(1.0) as usize;
                        let all = g.sim.pg.defs("chapter").count();
                        if k == 0 || k > all {
                            return Err(format!("只有第 1 到第 {all} 章"));
                        }
                        Goal::Chapter(k - 1)
                    }
                    x => return Err(format!("没有 {x} 这个去处")),
                };
                if goal == Goal::Resume && !g.has_save() {
                    return Err("还没有存档".into());
                }
                g.save_now();
                g.front.paused = false;
                g.begin(goal);
                return Ok(Err(Job::Trip(goal, Instant::now())));
            }
            x => return Err(format!("没有 {x} 这个工具")),
        }))
    }
    /// 直接动世界之前：留一个能回来的时刻。返回要顺便告诉 AI 的话
    fn before_touch(&mut self, g: &mut Game) -> &'static str {
        if g.gm.used {
            return "";
        }
        if let Ok(d) = g.freeze() {
            self.keep(FIRST, d);
        }
        g.gm_mind();
        "\n（这一局从现在起不再写存档。动手之前的样子存成了时刻“动手前”，用 moment back 能回去，回去以后照常存档）"
    }
    fn keep(&mut self, name: &str, d: Vec<u8>) {
        self.moments.retain(|m| m.0 != name);
        if self.moments.len() == MOMENTS {
            self.moments.remove(0);
        }
        self.moments.push((name.into(), Arc::new(d)));
    }
    fn moment(&mut self, g: &mut Game, a: &Value) -> Said {
        let name = a["name"].as_str().unwrap_or("1");
        Ok(match word(a, "do")? {
            "save" => {
                let d = g.freeze()?;
                let kb = d.len() / 1024;
                self.keep(name, d);
                format!("存下了时刻“{name}”，{kb} KB。只在这次运行里有")
            }
            "back" => {
                let d = self.moments.iter().find(|m| m.0 == name).map(|m| m.1.clone()).ok_or(format!("没有时刻“{name}”，有：{}", self.names()))?;
                let paused = g.front.paused;
                let still = g.still;
                g.thaw(&d)?;
                (g.front.paused, g.still) = (paused, still);
                format!("回到了“{name}”。东西的编号变了，要重新看。{}", look::state(g))
            }
            "list" => self.names(),
            x => return Err(format!("没有 {x} 这个做法，只有 save、back、list")),
        })
    }
    fn names(&self) -> String {
        if self.moments.is_empty() { "一个也没存".into() } else { self.moments.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join("、") }
    }
    fn health(&self, g: &Game) -> String {
        let mut v = vec![format!("灰湾岛 {}，{}", env!("CARGO_PKG_VERSION"), if self.alone { "不带窗口的世界，只有 AI 自己" } else { "玩家正开着的游戏" })];
        v.push(look::state(g));
        v.push(format!("内容文件夹 {}，{}", crate::home::full(&crate::content::dir().to_string_lossy()), if g.renewed().0 { "改了会马上换上" } else { "没在盯着" }));
        if crate::content::paints() != crate::content::dir() {
            v.push(format!("画面程序在 {}，一样马上换上", crate::home::full(&crate::content::paints().to_string_lossy())));
        }
        v.push(format!("存档和记录放在 {}（耗时记录 lulu-speed.log，出错记录 lulu-error.log）", crate::home::full("")));
        v.push(if g.errors().is_empty() && g.shades.1.is_empty() { "内容没有错".into() } else { format!("内容有错：\n{}", [g.errors(), &g.shades.1].concat().join("\n")) });
        if !g.front.stats.is_empty() {
            v.push(g.front.stats.clone());
        }
        let s = &g.sim;
        v.push(format!("世界里 {} 块东西，走到第 {} 步，时刻：{}", s.parts.iter().filter(|p| p.alive).count(), s.ticks, self.names()));
        v.join("\n")
    }
}
fn mode(g: Goal) -> Mode {
    match g {
        Goal::Lab => Mode::Lab,
        Goal::Title => Mode::Title,
        _ => Mode::Island,
    }
}
fn need_world(g: &Game) -> Result<(), String> {
    if g.mode == Mode::Title { Err("还在主菜单，没有进到世界里。先用 begin".into()) } else { Ok(()) }
}

impl Shot {
    fn new(g: &Game, a: &Value) -> Result<Shot, String> {
        let eye = match (nums::<3>(a, "eye")?, nums::<3>(a, "at")?) {
            (None, None) => None,
            (Some(e), Some(t)) => Some((inside(e), inside(t))),
            // 只说看哪：从玩家这边过去，离它四米
            (None, Some(t)) => {
                let t = inside(t);
                let back = (g.view().eye - t).normalize_or(Vec3::Z);
                Some((t + vec3(back.x, back.y.max(0.35), back.z).normalize() * 4.0, t))
            }
            _ => return Err("写了 `eye` 就要写 `at`".into()),
        };
        if eye.is_some_and(|(e, t)| e.distance(t) < 0.01) {
            return Err("`eye` 和 `at` 不能在同一处".into());
        }
        let side = |k: &str, or: f32| num(a, k).map(|n| n.unwrap_or(or).clamp(160.0, 1920.0) as u32);
        Ok(Shot { eye, fov: num(a, "fov")?.unwrap_or(60.0).clamp(5.0, 120.0), size: (side("width", 960.0)?, side("height", 540.0)?), ui: a["ui"].as_bool().unwrap_or(false) })
    }
    fn told(&self, g: &Game) -> String {
        match self.eye {
            Some((e, t)) => format!("从 {} 看 {}", look::at(e), look::at(t)),
            None => format!("玩家看到的画面。{}", look::state(g)),
        }
    }
    fn take(&self, g: &mut Game, r: &mut Renderer) -> Result<String, String> {
        let (w, h) = self.size;
        let was = (g.cam.shot, g.cam.fov);
        if let Some((e, t)) = self.eye {
            (g.cam.shot, g.cam.fov) = (Some((e, (t - e).normalize())), self.fov);
        }
        let (view, lights, fx): (View, _, _) = g.render(r);
        (g.cam.shot, g.cam.fov) = was;
        let mut u = std::mem::replace(&mut r.ui, Ui::empty());
        let kept = (u.size, u.scale, std::mem::take(&mut u.q));
        if self.ui {
            (u.size, u.scale) = (vec2(w as f32, h as f32), (h as f32 / 900.0).max(0.6));
            let idle = Input { mouse: vec2(-1.0, -1.0), ..Default::default() };
            g.ui(&mut u, &idle);
            let t = Instant::now();
            while u.icons.waiting() && t.elapsed() < Duration::from_millis(300) {
                std::thread::sleep(Duration::from_millis(2));
                g.ui(&mut u, &idle);
            }
        }
        r.ui = u;
        let d = r.aside(&g.sim, &view, &lights, &fx, w, h);
        (r.ui.size, r.ui.scale, r.ui.q) = kept;
        let mut png = vec![];
        Renderer::png_to(&mut png, &d?, w, h);
        Ok(base64(&png))
    }
}
fn base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..4).for_each(|k| s.push(if k <= c.len() { T[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' }));
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_as_everyone_writes_it() {
        assert_eq!(["", "f", "fo", "foo", "foobar"].map(|s| super::base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYmFy"]);
    }
}
