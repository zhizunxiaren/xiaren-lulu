//! 替玩家按键。每一步按着几个键、转多少、走到哪，跨很多帧做完；走的是玩家自己的按键那条路，规则一样。
use engine::base::math::*;
use serde_json::Value;

use super::{inside, look, nums, num, Said};
use crate::game::{Game, Input, TOOLS};

/// 一次最多做多少秒：正在玩的游戏里真的要等这么久
const LONG: (f32, f32) = (50.0, 600.0);
/// 转头最快每秒多少弧度
const SPIN: f32 = 7.0;
/// 记下来的最多几行
const ROWS: usize = 240;
/// 按住的键
const HOLD: [&str; 8] = ["fwd", "back", "left", "right", "jump", "run", "use", "alt"];
/// 按一下的键
const TAP: [&str; 15] = ["take", "stow", "tie", "bag", "notes", "map", "next", "camera", "center", "slow", "hide", "tab", "esc", "later", "reset"];

#[derive(Default)]
struct Step {
    /// 最多做多久，做完了也可以提前结束
    secs: f32,
    keys: Vec<&'static str>,
    turn: Vec2,
    /// 看着哪一处；没写时间的，对准就算完
    aim: Option<At>,
    go: Option<Vec2>,
    tool: Option<usize>,
    wheel: f32,
    click: Option<Vec2>,
    timed: bool,
}
/// 一个地方，或者一件会动的东西
enum At {
    Spot(Vec3),
    Thing(look::Id),
}
struct Record {
    every: f32,
    next: f32,
    things: Vec<look::Id>,
    rows: Vec<String>,
}
pub struct Act {
    steps: Vec<Step>,
    k: usize,
    /// 这一步做了多久，一共做了多久
    t: f32,
    all: f32,
    fresh: bool,
    was: (bool, bool),
    from: Vec3,
    began: f64,
    rec: Option<Record>,
    notes: Vec<String>,
}
fn pick(v: &Value, from: &[&'static str], what: &str) -> Result<Vec<&'static str>, String> {
    let mut out = vec![];
    for x in v.as_array().into_iter().flatten() {
        let s = x.as_str().unwrap_or("");
        out.push(*from.iter().find(|k| **k == s).ok_or(format!("{what}没有 `{s}`，只有 {}", from.join(" ")))?);
    }
    Ok(out)
}
fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}
impl Step {
    fn new(g: &Game, v: &Value) -> Result<Step, String> {
        const KNOWN: [&str; 9] = ["secs", "hold", "press", "turn", "aim", "go", "tool", "wheel", "click"];
        let o = v.as_object().ok_or("每一步要写成 {…}")?;
        if let Some(k) = o.keys().find(|k| !KNOWN.contains(&k.as_str())) {
            return Err(format!("一步里没有 `{k}`，只有 {}", KNOWN.join(" ")));
        }
        let mut s = Step { keys: pick(&v["hold"], &HOLD, "按住的键")?, ..Default::default() };
        s.keys.extend(pick(&v["press"], &TAP, "按一下的键").map_err(|e| format!("{e}；跑、跳、用工具这些写在 hold 里"))?);
        s.turn = nums::<2>(v, "turn")?.map_or(Vec2::ZERO, |t| vec2(t[0], t[1]) * std::f32::consts::PI / 180.0);
        s.aim = match &v["aim"] {
            Value::Null => None,
            Value::String(id) => Some(At::Thing(look::find(g, id)?)),
            _ => nums::<3>(v, "aim")?.map(|p| At::Spot(inside(p))),
        };
        s.go = nums::<2>(v, "go")?.map(|p| vec2(p[0], -p[1]));
        s.wheel = num(v, "wheel")?.unwrap_or(0.0);
        s.click = nums::<2>(v, "click")?.map(|c| vec2(c[0], c[1]));
        s.tool = match &v["tool"] {
            Value::Null => None,
            t => Some(TOOLS.iter().position(|x| Some(x.0) == t.as_str()).ok_or(format!("没有这件工具，只有 {}", TOOLS.map(|t| t.0).join(" ")))?),
        };
        let secs = num(v, "secs")?;
        s.timed = secs.is_some();
        s.secs = secs.unwrap_or(if s.go.is_some() { 20.0 } else if s.aim.is_some() { 2.0 } else if s.turn != Vec2::ZERO { 0.3 } else { 0.0 }).max(0.0);
        Ok(s)
    }
    fn on(&self, k: &str) -> bool {
        self.keys.contains(&k)
    }
}
impl Act {
    pub fn new(g: &Game, a: &Value, alone: bool) -> Result<Act, String> {
        let l = a["steps"].as_array().filter(|l| !l.is_empty()).ok_or("`steps` 里要写至少一步")?;
        let steps = l.iter().enumerate().map(|(k, v)| Step::new(g, v).map_err(|e| format!("第 {} 步：{e}", k + 1))).collect::<Result<Vec<_>, _>>()?;
        let most = if alone { LONG.1 } else { LONG.0 };
        let all: f32 = steps.iter().map(|s| s.secs).sum();
        if all > most {
            return Err(format!("加起来要 {all:.0} 秒，一次最多 {most:.0} 秒，分几次做"));
        }
        let rec = match &a["record"] {
            Value::Null => None,
            r => {
                let every = num(r, "every")?.unwrap_or(0.1).max(0.0);
                let things = r["things"].as_array().into_iter().flatten().map(|x| look::find(g, x.as_str().unwrap_or(""))).collect::<Result<_, _>>()?;
                Some(Record { every, next: 0.0, things, rows: vec![] })
            }
        };
        Ok(Act { steps, k: 0, t: 0.0, all: 0.0, fresh: true, was: (g.front.paused, g.still), from: g.me.pos, began: g.sim.time, rec, notes: vec![] })
    }
    /// 做一帧：把这一帧的按键写进 i。做完了给出结果
    pub fn step(&mut self, g: &mut Game, i: &mut Input, dt: f32, human: bool) -> Option<Said> {
        if !self.fresh || self.k > 0 {
            self.note(g);
        }
        if human {
            return Some(Err(format!("人碰了键鼠，操作还给人了，做到第 {} 步。{}", self.k + 1, self.told(g, false))));
        }
        while self.over(g) {
            (self.k, self.t, self.fresh) = (self.k + 1, 0.0, true);
            if self.k == self.steps.len() {
                return Some(Ok(self.told(g, true)));
            }
        }
        (g.front.paused, g.still) = (g.front.paused && self.steps[self.k].on("esc"), false);
        *i = self.keys(g, dt);
        self.fresh = false;
        self.t += dt;
        self.all += dt;
        None
    }
    /// 这一步做完没有
    fn over(&mut self, g: &Game) -> bool {
        let s = &self.steps[self.k];
        if self.fresh {
            return false;
        }
        if let Some(to) = s.go {
            let d = to.distance(vec2(g.me.pos.x, g.me.pos.z));
            if d < 0.7 {
                return true;
            }
            if self.t + 1e-4 >= s.secs {
                self.notes.push(format!("第 {} 步没走到，还差 {d:.1} 米，可能被挡住了", self.k + 1));
                return true;
            }
            return false;
        }
        if let (Some(a), false) = (&s.aim, s.timed) {
            let Some(p) = place(g, a) else { return true };
            let d = to_face(g, p);
            if d.length() < 0.004 {
                return true;
            }
        }
        self.t + 1e-4 >= s.secs
    }
    fn keys(&self, g: &Game, dt: f32) -> Input {
        let s = &self.steps[self.k];
        let ax = |a, b| s.on(a) as i32 as f32 - s.on(b) as i32 as f32;
        let mut i = Input { fwd: ax("fwd", "back"), side: ax("right", "left"), jump: s.on("jump"), run: s.on("run"), lmb: s.on("use"), rmb: s.on("alt"), mouse: vec2(-1.0, -1.0), ..Default::default() };
        let mut look = Vec2::ZERO;
        if self.t < s.secs && s.turn != Vec2::ZERO {
            // 正的往右、往上；最后一帧只补剩下的
            let k = (dt.min(s.secs - self.t) / s.secs).min(1.0);
            look = vec2(s.turn.x, -s.turn.y) * k;
        }
        let face = s.aim.as_ref().and_then(|a| place(g, a)).map(|p| to_face(g, p)).or_else(|| {
            let to = s.go? - vec2(g.me.pos.x, g.me.pos.z);
            i.fwd = if wrap((-to.x).atan2(-to.y) - g.me.yaw).abs() < 0.6 { 1.0 } else { 0.0 };
            Some(vec2(wrap(g.me.yaw - (-to.x).atan2(-to.y)), 0.0))
        });
        if let Some(d) = face {
            look = d.clamp_length_max(SPIN * dt);
        }
        i.look = vec2(look.x, if g.settings.invert { -look.y } else { look.y });
        if let Some(c) = s.click {
            i.mouse = c;
        }
        if self.fresh {
            i.lmb_down = s.on("use") || s.click.is_some();
            i.rmb_down = s.on("alt");
            i.wheel = s.wheel;
            i.tool = s.tool;
            for k in &s.keys {
                match *k {
                    "take" => i.take = true,
                    "stow" => i.stow = true,
                    "tie" => i.tie = true,
                    "bag" => i.bag = true,
                    "notes" => i.notes = true,
                    "map" => i.map = true,
                    "next" => i.next = true,
                    "camera" => i.camera = true,
                    "center" => i.center = true,
                    "reach" => i.reach = true,
                    "slow" => i.slow = true,
                    "hide" => i.hide = true,
                    "tab" => i.tab = true,
                    "esc" => i.esc = true,
                    "later" => i.later = true,
                    "reset" => i.reset = true,
                    _ => {}
                }
            }
        }
        i
    }
    /// 记一行数
    fn note(&mut self, g: &Game) {
        let Some(r) = &mut self.rec else { return };
        if self.all + 1e-4 < r.next || r.rows.len() >= ROWS {
            return;
        }
        r.next = self.all + r.every;
        let (me, eye) = (&g.me, g.view().eye);
        let flat = vec2(me.vel.x, me.vel.z).length();
        let doing = if me.glide { "滑翔" } else if me.climb { "攀爬" } else if me.swim { "游泳" } else if me.grounded { "着地" } else { "腾空" };
        let mut s = format!("{:.3} {:.3} {:.3} {:.3} {flat:.2} {:.2} {:.1} {:.1} {:.2} {:.3} {:.3} {:.3} {doing}", self.all, me.pos.x, -me.pos.z, me.pos.y, me.vel.y, (-me.yaw).to_degrees().rem_euclid(360.0), me.pitch.to_degrees(), eye.distance(me.pos), eye.x, -eye.z, eye.y) + &format!(" {:.2}", me.breath);
        for id in &r.things {
            s += &id.part(g).map_or(" 没了 没了 没了".into(), |i| {
                let p = g.sim.pos(i);
                format!(" {:.3} {:.3} {:.3}", p.x, -p.z, p.y)
            });
        }
        r.rows.push(s);
    }
    fn told(&mut self, g: &mut Game, done: bool) -> String {
        // 做完了，世界回到做之前那样停着或者走着
        g.still = self.was.1;
        if done {
            g.front.paused |= self.was.0;
        }
        let mut s = format!("{:.2} 秒，走开 {:.1} 米。{}", self.all, self.from.distance(g.me.pos), look::state(g));
        self.notes.iter().for_each(|n| s += &format!("\n{n}"));
        let list = look::events(g, self.began);
        if !list.is_empty() {
            s += &format!("\n这期间：\n{list}");
        }
        if let Some(r) = &self.rec {
            s += "\n秒 东 北 高 水平速度 竖直速度 朝向° 俯仰° 镜头离人 镜头东 镜头北 镜头高 状态 体力";
            r.things.iter().for_each(|id| s += &format!(" {id}东 北 高"));
            r.rows.iter().for_each(|x| s += &format!("\n{x}"));
            if r.rows.len() >= ROWS {
                s += &format!("\n只记了头 {ROWS} 行，every 写大一点");
            }
        }
        s
    }
}
/// 朝向：0 是北，90 是东
pub fn heading(yaw: f32) -> f32 {
    (-yaw).to_degrees().round().rem_euclid(360.0).abs()
}
fn place(g: &Game, a: &At) -> Option<Vec3> {
    match a {
        At::Spot(p) => Some(*p),
        At::Thing(id) => id.middle(g),
    }
}
/// 镜头还要转多少才对准 p：按鼠标的方向，往右、往下是正的
fn to_face(g: &Game, p: Vec3) -> Vec2 {
    let d = (p - g.view().eye).normalize_or(g.me.dir());
    vec2(wrap(g.me.yaw - (-d.x).atan2(-d.z)), g.me.pitch - d.y.clamp(-1.0, 1.0).asin().clamp(-1.5, 1.5))
}
