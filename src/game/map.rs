//! 地图：整个世界的样子、走到过的地点，以及回到路碑旁。
use engine::base::math::*;
use engine::view::render::Ui;
use engine::world::terrain::{FAR_N, FAR_STEP};

use super::cues::Cue;
use super::skin::{self, Mark, DIM, GOLD, INK, PLATE, SKY, SMALL};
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
        self.front.veil = 1.0;
    }
    fn chart(&mut self) -> &[Strip] {
        if self.front.chart.is_empty() {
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
                            self.front.chart.extend(last.take());
                            last = Some((c as f32, r as f32, 1.0, col));
                        }
                    }
                }
                self.front.chart.extend(last);
            }
        }
        &self.front.chart
    }
    /// 整页地图。点一个亮着的路碑就过去
    pub(super) fn map_page(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        skin::shade(u);
        let side = (h - 112.0).min(w - 60.0);
        let (x0, y0) = (w / 2.0 - side / 2.0, 76.0);
        skin::page(u, x0 - 16.0, 16.0, side + 32.0, h - 30.0, "地图");
        let half = self.sim.terrain().bound() + 20.0;
        let dot = side / DOTS as f32;
        for (x, y, l, c) in self.chart() {
            u.rect(x0 + x * dot, y0 + y * dot, l * dot + 1.0, dot + 1.0, 0.0, *c);
        }
        let at = |p: Vec2| vec2(x0 + (p.x + half) / (2.0 * half) * side, y0 + (p.y + half) / (2.0 * half) * side);
        u.label(x0 + 74.0, 37.0, SMALL, DIM, "点亮着的路碑可以直接过去　按 M 或 Esc 关闭");
        // 图例：每种记号是什么
        let mut x = x0 + side - 8.0;
        for (m, c, s) in [(Mark::Side(1), SKY, "别的事"), (Mark::Now, [1.0, 0.50, 0.24, 1.0], "眼前的事"), (Mark::Way, GOLD, "路碑")] {
            x -= u.width(s, SMALL);
            u.label(x, 37.0, SMALL, DIM, s);
            x -= 15.0;
            skin::mark(u, vec2(x, 47.0), 6.5, m, c);
            x -= 22.0;
        }
        let m = input.mouse / u.scale;
        let mut go = None;
        let spots: Vec<_> = self.people.spots.iter().filter(|s| s.way && self.known(&s.name)).collect();
        // 点先占好地方，名字绕着点放，谁也不压谁
        let mut taken: Vec<(Vec2, Vec2)> = spots.iter().map(|s| (at(s.at), Vec2::splat(9.0))).collect();
        for s in spots {
            let p = at(s.at);
            let hot = m.distance(p) < 15.0;
            let r = if hot { 10.0 } else { 7.0 };
            skin::mark(u, p, r, Mark::Way, if hot { [1.0, 1.0, 1.0, 1.0] } else { GOLD });
            let half = vec2(u.width(&s.title, 16.0) / 2.0 + 7.0, 12.0);
            // 四边都挤满了，指到才显示
            let c = skin::beside(p, half, 11.0, &taken).or(hot.then_some(p + vec2(0.0, 23.0)));
            if let Some(c) = c {
                taken.push((c, half));
                u.rect(c.x - half.x, c.y - half.y, half.x * 2.0, half.y * 2.0, 6.0, PLATE);
                u.label(c.x - half.x + 7.0, c.y - 9.0, 16.0, INK, &s.title);
            }
            if hot && input.lmb_down {
                go = Some(s.clone());
            }
        }
        // 正在做的事
        let pg = self.sim.pg.clone();
        let others: Vec<String> = self.story.others(&self.sim).iter().map(|q| q.0.name.clone()).collect();
        for q in pg.defs("quest") {
            let now = self.story.focus(&self.sim).is_some_and(|m| m.0.name == q.name);
            if !now && self.story.stage(q) != Stage::Active {
                continue;
            }
            let Some(t) = self.story.target(&self.sim, &self.people, q) else { continue };
            let p = at(vec2(t.x, t.z));
            if now {
                skin::mark(u, p, 8.0, Mark::Now, [1.0, 0.50, 0.24, 1.0]);
            } else {
                // 和任务栏里写的是同一个号
                let n = others.iter().position(|n| *n == q.name).map_or(0, |k| k + 1);
                skin::mark(u, p, 8.0, Mark::Side(n), SKY);
            }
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
            self.front.map = false;
            self.travel(&s);
        }
    }
    pub(super) fn can_map(&self) -> bool {
        self.mode == Mode::Island && self.story.talk.is_none() && self.cine().is_none() && !self.front.paused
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
