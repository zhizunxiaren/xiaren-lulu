//! 开头的引导：看玩家此刻的处境，说出下一步该做什么、按什么键。
//! 步骤写在 content/story.lulu 的 guide 里，每条是“条件 => 说法”，从上往下第一条成立的算数。
//! 只给建议，不影响任务能不能完成。
//!
//! 条件用 & 连接，前面加 ! 表示相反：
//!   near(地点, 米)  人在这个范围里     hold(物体)  手里拿着它，不写名字表示拿着任何东西
//!   tool(工具)      正拿着这件工具     late(秒)    任务已经做了这么久
//!   swim()          正在水里
//!   其余的和任务的 when 一样，例如 burning(地点)
//! 说法里的 {地点} 换成方向和距离，{dry} 换成任务地点的柴烘干了几成。
use engine::base::math::*;
use engine::content::lang::Def;

use super::{Game, Input, Mode};
use crate::story::{call, holds, Stage, NAMES};

#[derive(Default)]
pub(super) struct Guide {
    /// 现在显示的话
    pub text: String,
    wait: f32,
    /// 走过多远、转过多少镜头，两样都试过才算会了
    walked: f32,
    turned: f32,
    /// 柴最湿的时候有多湿
    soak: f32,
}
impl Guide {
    fn moved(&self) -> bool {
        self.walked > 2.0 && self.turned > 0.4
    }
}
impl Game {
    /// 现在该做什么；不需要说时为空
    pub fn guide(&self) -> &str {
        &self.guide.text
    }
    pub(super) fn advise(&mut self, i: &Input, dt: f32) {
        self.guide.walked += self.me.pace * dt;
        self.guide.turned += i.look.length();
        self.guide.wait -= dt;
        if self.guide.wait > 0.0 {
            return;
        }
        self.guide.wait = 0.2;
        self.guide.text = if self.mode == Mode::Island { self.advice() } else { String::new() };
    }
    fn advice(&mut self) -> String {
        let pg = self.sim.pg.clone();
        let Some((q, stage)) = self.story.main_quest(&self.sim).map(|(q, s)| (q.name.clone(), s)) else { return String::new() };
        let Some(q) = pg.def("quest", &q) else { return String::new() };
        if stage != Stage::Active {
            if q.str("after").is_empty() && !self.guide.moved() && self.facing().is_none() {
                return "按 W A S D 走动，移动鼠标看看四周".into();
            }
            let Some(n) = self.people.npc(q.str("who")) else { return String::new() };
            let way = self.way(vec2(n.pos.x, n.pos.z));
            return format!("走到{}跟前，按 E 说话：{way}", n.title);
        }
        for l in q.lines("guide") {
            let (cond, say) = l.split_once("=>").unwrap_or(("", &l));
            if cond.split('&').all(|c| self.fits_step(q, c.trim())) {
                return self.fill(q, say.trim());
            }
        }
        // 没写步骤的任务：至少说清去哪
        match self.people.spot(q.str("at")) {
            Some(s) if self.off(s.at) > s.r + 6.0 => format!("去{}：{}", s.title, self.way(s.at)),
            _ => String::new(),
        }
    }
    fn fits_step(&mut self, q: &Def, c: &str) -> bool {
        if let Some(c) = c.strip_prefix('!') {
            return !self.fits_step(q, c.trim());
        }
        let (f, a) = call(c);
        let first = a.first().copied().unwrap_or("");
        let num = |i: usize| a.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
        match f {
            "" => true,
            "near" => self.people.spot(first).is_some_and(|s| self.off(s.at) < num(1)),
            "tool" => NAMES.get(self.me.tool) == Some(&first),
            "swim" => self.me.swim,
            "late" => self.story.active.get(&q.name).is_some_and(|t| *t >= num(0)),
            "hold" => self.me.held.as_ref().is_some_and(|h| {
                first.is_empty() || self.sim.ents[self.sim.parts[h.part].ent].name == first
            }),
            _ => holds(&mut self.sim, &mut self.people, c),
        }
    }
    fn fill(&mut self, q: &Def, say: &str) -> String {
        let mut out = String::new();
        let mut rest = say;
        while let Some((a, b)) = rest.split_once('{') {
            let (key, tail) = b.split_once('}').unwrap_or((b, ""));
            out += a;
            if key == "dry" {
                out += &format!("{:.0}%", self.dry(q.str("at")) * 100.0);
            } else if let Some(s) = self.people.spot(key) {
                out += &self.way(s.at);
            }
            rest = tail;
        }
        out + rest
    }
    /// 这个地点最干的一块木头干到几成
    fn dry(&mut self, spot: &str) -> f32 {
        let Some(s) = self.people.spot(spot) else { return 0.0 };
        let wood = self.sim.lib().find("wood");
        let near = |i: &usize| {
            let (p, q) = (&self.sim.parts[*i], self.sim.pos(*i));
            p.alive && Some(p.mat) == wood && vec2(q.x, q.z).distance(s.at) < s.r + 0.3
        };
        let wet = (0..self.sim.parts.len()).filter(near).map(|i| self.sim.parts[i].wet).fold(f32::MAX, f32::min);
        self.guide.soak = if wet < 1e5 { self.guide.soak.max(wet) } else { 0.0 };
        if self.guide.soak > 0.01 { 1.0 - wet / self.guide.soak } else { 1.0 }
    }
    fn off(&self, p: Vec2) -> f32 {
        p.distance(vec2(self.me.pos.x, self.me.pos.z))
    }
    /// 从镜头看过去的方向和距离
    fn way(&self, p: Vec2) -> String {
        let d = p - vec2(self.me.pos.x, self.me.pos.z);
        let (f, r) = (vec2(-self.me.yaw.sin(), -self.me.yaw.cos()), vec2(self.me.yaw.cos(), -self.me.yaw.sin()));
        let a = d.dot(r).atan2(d.dot(f)).to_degrees();
        let side = if a > 0.0 { "右" } else { "左" };
        let dir = match a.abs() {
            x if x < 20.0 => "正前方".into(),
            x if x < 65.0 => format!("{side}前方"),
            x if x < 115.0 => format!("{side}边"),
            x if x < 155.0 => format!("{side}后方"),
            _ => "身后".into(),
        };
        format!("{dir} {:.0} 米", d.length())
    }
}
