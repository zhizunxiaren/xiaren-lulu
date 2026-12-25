//! 地图：整个世界的样子、走到过的地点，以及回到路碑旁。
use engine::base::math::*;
use engine::view::render::Ui;
use engine::world::terrain::{FAR_N, FAR_STEP};

use super::cues::Cue;
use super::{Game, Input, Mode};
use crate::people::Spot;
use crate::story::Stage;

/// 地图上每边多少格
const DOTS: usize = 170;

/// 同色的一横条：左、上、长度（格）和颜色
type Strip = (f32, f32, f32, [f32; 4]);

pub(super) fn key(name: &str) -> String {
    format!("way:{name}")
}
/// 看见过这处地方
fn found(name: &str) -> String {
    format!("seen:{name}")
}
impl Game {
    /// 走到过这个路碑
    pub fn known(&self, name: &str) -> bool {
        self.sim.happened.contains(&key(name))
    }
    /// 走近路碑就记下来
    pub(super) fn explore(&mut self) {
        let me = vec2(self.me.pos.x, self.me.pos.z);
        let new = self.people.spots.iter().find(|s| s.way && s.at.distance(me) < s.r + 5.0 && !self.known(&s.name)).cloned();
        if let Some(s) = new {
            self.sim.happened.insert(key(&s.name));
            self.say(format!("来到{}，路碑亮了（按 M 看地图）", s.title));
        }
        // 走近值得看看的地方：说一句，记在地图上
        let pg = self.sim.pg.clone();
        let near = |s: &&Spot| s.at.distance(me) < 26.0 && !self.sim.happened.contains(&found(&s.name)) && pg.def("place", &s.name).is_some_and(|d| !d.str("lure").is_empty());
        if let Some(s) = self.people.spots.iter().find(near).cloned() {
            self.sim.happened.insert(found(&s.name));
            self.say(format!("{}：{}", s.title, pg.def("place", &s.name).unwrap().str("lure")));
        }
    }
    /// 回到一个走到过的路碑旁
    pub fn travel(&mut self, s: &Spot) {
        self.me.held = None;
        self.sim.held = None;
        // 路上也要花时间，大约每小时六公里
        let hours = self.me.pos.distance(vec3(s.at.x, 0.0, s.at.y)) / 6000.0;
        self.put_down(s.at, hours);
        self.cue(Cue::Travel);
    }
    /// 坐船长的船过去，到了那里的路碑也算到过，以后按 M 就能来
    pub(super) fn ferry(&mut self, s: &Spot) {
        self.sim.happened.insert(key(&s.name));
        self.travel(s);
        self.say(format!("船长把你送到了{}", s.title));
    }
    /// 过了 hours 小时，人站在 to 旁边。离开的地方在这段时间里继续变化
    pub(super) fn put_down(&mut self, to: Vec2, hours: f32) {
        self.sim.journey(vec3(to.x, 0.0, to.y), hours * 150.0);
        // 站到最近的空地上
        let f = &self.sim.field;
        let mut near = f.around(to, 9.0);
        near.sort_by(|a, b| f.pos(*a).distance(to).total_cmp(&f.pos(*b).distance(to)));
        let hot = |g: &Game, p: Vec2, y: f32| g.sim.too_hot(vec3(p.x, y, p.y));
        let spot = near.into_iter().find_map(|c| {
            let (p, y) = (self.sim.field.pos(c), self.sim.stand(c)?);
            (y < self.sim.field.h[c] + 0.4 && !hot(self, p, y)).then_some(vec3(p.x, y + 0.95, p.y))
        });
        self.me.pos = spot.unwrap_or(vec3(to.x, self.sim.ground(to.x, to.y) + 1.0, to.y));
        self.me.vel = Vec3::ZERO;
        self.sim.focus = self.me.pos;
        self.sim.hour = (self.sim.hour + hours) % 24.0;
        self.cam.pivot = self.me.pos.y;
        self.aim_camera();
        self.veil = 1.0;
    }
    fn chart(&mut self) -> &[Strip] {
        if self.chart.is_empty() {
            let t = self.sim.terrain();
            let far = &t.wide().far;
            let half = t.bound() + 20.0;
            let at = |x: f32, z: f32| {
                let i = |v: f32| ((v / FAR_STEP) as i32 + FAR_N as i32 / 2).clamp(0, FAR_N as i32 - 1) as usize;
                far[i(z) * FAR_N + i(x)]
            };
            let step = half * 2.0 / DOTS as f32;
            for r in 0..DOTS {
                let mut last: Option<Strip> = None;
                for c in 0..DOTS {
                    let (x, z) = ((c as f32 + 0.5) * step - half, (r as f32 + 0.5) * step - half);
                    let col = tint(at(x, z), at(x - step, z - step)[0], step);
                    match &mut last {
                        Some(l) if l.3 == col => l.2 += 1.0,
                        _ => {
                            self.chart.extend(last.take());
                            last = Some((c as f32, r as f32, 1.0, col));
                        }
                    }
                }
                self.chart.extend(last);
            }
        }
        &self.chart
    }
    /// 整页地图。点一个亮着的路碑就过去
    pub(super) fn map_page(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        u.rect(0.0, 0.0, w, h, 0.0, [0.02, 0.03, 0.05, 0.62]);
        let side = (h - 96.0).min(w - 60.0);
        let (x0, y0) = (w / 2.0 - side / 2.0, 58.0);
        let half = self.sim.terrain().bound() + 20.0;
        let dot = side / DOTS as f32;
        u.rect(x0 - 6.0, y0 - 6.0, side + 12.0, side + 12.0, 6.0, [0.10, 0.09, 0.08, 1.0]);
        for (x, y, l, c) in self.chart() {
            u.rect(x0 + x * dot, y0 + y * dot, l * dot + 1.0, dot + 1.0, 0.0, *c);
        }
        let at = |p: Vec2| vec2(x0 + (p.x + half) / (2.0 * half) * side, y0 + (p.y + half) / (2.0 * half) * side);
        let gold = [0.98, 0.76, 0.36, 1.0];
        u.label(x0, 18.0, 24.0, gold, "地图");
        u.label(x0 + 70.0, 24.0, 15.0, [0.85, 0.84, 0.80, 1.0], "点亮着的路碑可以直接过去　按 M 或 Esc 关闭");
        let m = input.mouse / u.scale;
        let mut go = None;
        let mut names = vec![];
        for s in self.people.spots.iter().filter(|s| s.way && self.known(&s.name)) {
            let p = at(s.at);
            let hot = m.distance(p) < 15.0;
            let r = if hot { 10.0 } else { 7.0 };
            u.rect(p.x - r - 2.0, p.y - r - 2.0, r * 2.0 + 4.0, r * 2.0 + 4.0, r + 2.0, [0.05, 0.05, 0.05, 0.8]);
            u.rect(p.x - r, p.y - r, r * 2.0, r * 2.0, r, if hot { [1.0, 1.0, 1.0, 1.0] } else { gold });
            let tw = u.width(&s.title, 15.0);
            // 名字挤在一起时先到的显示，别的指到才显示
            let clash = names.iter().any(|(q, l): &(Vec2, f32)| (q.x - p.x).abs() < (tw + l) / 2.0 + 12.0 && (q.y - p.y).abs() < 23.0);
            if clash && !hot {
                continue;
            }
            names.push((p, tw));
            u.rect(p.x - tw / 2.0 - 6.0, p.y + 11.0, tw + 12.0, 21.0, 5.0, [0.05, 0.055, 0.065, 0.72]);
            u.label(p.x - tw / 2.0, p.y + 13.0, 15.0, [0.96, 0.95, 0.92, 1.0], &s.title);
            if hot && input.lmb_down {
                go = Some(s.clone());
            }
        }
        // 正在做的事
        let pg = self.sim.pg.clone();
        for q in pg.defs("quest") {
            let now = self.story.focus(&self.sim).is_some_and(|m| m.0.name == q.name);
            if !now && self.story.stage(q) != Stage::Active {
                continue;
            }
            let Some(t) = self.story.target(&self.sim, &self.people, q) else { continue };
            let p = at(vec2(t.x, t.z));
            u.rect(p.x - 7.0, p.y - 7.0, 14.0, 14.0, 3.0, [0.05, 0.05, 0.05, 0.9]);
            u.rect(p.x - 5.0, p.y - 5.0, 10.0, 10.0, 2.0, if !now { [0.62, 0.82, 0.95, 1.0] } else { [1.0, 0.50, 0.24, 1.0] });
        }
        // 自己：一点加朝向
        let p = at(vec2(self.me.pos.x, self.me.pos.z));
        let d = vec2(-self.me.yaw.sin(), -self.me.yaw.cos());
        for (k, r) in [(0.0, 6.5), (6.0, 4.5), (11.0, 3.0)] {
            let q = p + d * k;
            u.rect(q.x - r - 1.5, q.y - r - 1.5, r * 2.0 + 3.0, r * 2.0 + 3.0, r + 1.5, [0.05, 0.05, 0.05, 0.9]);
        }
        for (k, r) in [(0.0, 6.5), (6.0, 4.5), (11.0, 3.0)] {
            let q = p + d * k;
            u.rect(q.x - r, q.y - r, r * 2.0, r * 2.0, r, [0.86, 0.26, 0.18, 1.0]);
        }
        if let Some(s) = go {
            self.map = false;
            self.travel(&s);
        }
    }
    pub(super) fn can_map(&self) -> bool {
        self.mode == Mode::Island && self.story.talk.is_none() && self.cine().is_none() && !self.paused
    }
}
/// 一格的颜色：高低、草、树、地貌和向阳背阴
fn tint(f: [f32; 4], corner: f32, step: f32) -> [f32; 4] {
    let (h, lv, floor) = (f[0], f[1], f[2]);
    let z = f[3].to_bits();
    let zone = |i: u32| (z >> (8 * i) & 255) as f32 / 255.0;
    let c = if h < 0.0 || lv > h {
        let deep = if lv > h { lv - h } else { -h };
        vec3(0.24, 0.46, 0.52).lerp(vec3(0.10, 0.24, 0.34), (deep / 5.0).clamp(0.0, 1.0))
    } else {
        let woods = (floor % 16.0).floor() / 8.0;
        let grass = floor.fract();
        let mut c = vec3(0.72, 0.64, 0.46).lerp(vec3(0.52, 0.60, 0.34), grass).lerp(vec3(0.24, 0.38, 0.22), woods * 0.8);
        c = c.lerp(vec3(0.84, 0.70, 0.46), zone(1)).lerp(vec3(0.30, 0.27, 0.27), zone(2) * 0.9).lerp(vec3(0.36, 0.40, 0.26), zone(3) * 0.8);
        c = c.lerp(vec3(0.92, 0.94, 0.97), zone(0));
        c * (1.0 + ((h - corner) / step * 0.9).clamp(-0.38, 0.22))
    };
    // 颜色归到有限几档，相同的连成一条
    let q = |v: f32| (v * 36.0).round() / 36.0;
    [q(c.x), q(c.y), q(c.z), 1.0]
}
