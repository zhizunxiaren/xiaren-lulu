//! 画面：从一局游戏的状态算出要画的身体、雨、光柱和镜头位置。不改变玩法。
use std::collections::HashMap;

use engine::base::math::*;
use engine::view::fx::Effects;
use engine::view::render::{Extra, FxInst, Light, Renderer, Ui, View};
use engine::world::sim::DT;

use super::{Game, Input, Mode};
use crate::hero::{self, Act, Hero};
use crate::people::{Mood, People};
use crate::wild;

/// 屋顶高度缓存的格子边长
const ROOF: f32 = 1.0;

#[derive(Default)]
pub(super) struct Scene {
    folk: Vec<Hero>,
    /// 村民和羊的身体
    crowd: Vec<Extra>,
    /// 每一小块地面上方遮挡物的高度，雨滴到这里为止
    roofs: HashMap<(i32, i32), f32>,
    pub lights: Vec<Light>,
}
impl Scene {
    pub fn new(p: &People) -> Scene {
        Scene { folk: p.npcs.iter().map(|_| Hero::new()).collect(), ..Default::default() }
    }
}
impl Game {
    /// 主菜单背后的小岛
    pub(super) fn backdrop(&mut self, dt: f32) {
        self.me.body.clear();
        self.sim.focus = vec3(0.0, -50.0, 0.0);
        self.acc = (self.acc + dt).min(DT * 2.0);
        while self.acc >= DT {
            self.acc -= DT;
            self.step_world();
        }
        self.sim.log.clear();
        self.bodies(dt);
        let v = self.view();
        let right = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        self.fx.consume(&mut self.sim, &self.audio, v.eye, right);
        self.scene.lights = self.fx.update(&self.sim, dt, self.time, v.eye).0;
        Effects::sounds(&self.audio, 0.0, None, 0.0, 1.0);
    }
    /// 村民和羊的身体
    pub(super) fn bodies(&mut self, dt: f32) {
        let eye = if self.mode == Mode::Title { self.view().eye } else { self.cam.at };
        let pg = self.sim.pg.clone();
        let ship = self.ship();
        let f = &self.sim.field;
        self.scene.crowd.clear();
        if let Some((p, yaw)) = ship {
            self.scene.crowd.extend(hero::ship(p, yaw, self.time));
        }
        for b in &self.wild.beasts {
            let far = b.pos.distance(eye);
            if far > 190.0 || self.mode == Mode::Title {
                continue;
            }
            let k = &self.wild.kinds[b.kind];
            let shape = hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, ear: k.ear, tail: k.tail };
            let v = b.vel.length();
            // 没事时低头吃草，偶尔抬头看看
            let head = match b.mood {
                wild::Mood::Calm if v < 0.3 => (b.time * 0.4).sin().max(0.0).powf(0.3),
                wild::Mood::Eat => 0.1 + 0.1 * (b.time * 6.0).sin(),
                _ if v > 3.0 => 0.7,
                _ => 1.0,
            };
            let d = vec2(-b.yaw.sin(), -b.yaw.cos()) * 0.5;
            let tilt = if far < 60.0 { f.ground(b.pos.x + d.x, b.pos.z + d.y) - f.ground(b.pos.x - d.x, b.pos.z - d.y) } else { 0.0 };
            hero::beast(&shape, b.pos, b.yaw, b.phase, v, head, tilt.clamp(-0.7, 0.7), far > 60.0, &mut self.scene.crowd);
        }
        for (n, h) in self.people.npcs.iter().zip(&mut self.scene.folk) {
            if n.pos.distance(eye) > 110.0 {
                continue;
            }
            let feet = n.pos - Vec3::Y * 0.87;
            let still = n.vel.length() < 0.08;
            let vel = if still { Vec3::ZERO } else { vec3(n.vel.x, 0.0, n.vel.z) };
            if n.beast {
                h.pace(vel, dt);
                self.scene.crowd.extend(h.sheep(feet, n.yaw, n.shy > 0.0));
                continue;
            }
            let Some(d) = pg.def("npc", &n.name) else { continue };
            h.look = hero::Look::of(d);
            // 玩家在旁边时看着玩家
            let to = self.me.pos - n.pos;
            let near = to.length() < 5.0 && still;
            let act = Act {
                feet,
                vel,
                grounded: true,
                swim: n.mood == Mood::Swim,
                look_yaw: if near { (-to.x).atan2(-to.z) } else { n.yaw },
                pitch: 0.0,
                tool: 0,
                using: false,
                swing: 1.0,
                held: None,
                target: Vec3::ZERO,
                glide: false,
                climb: false,
            };
            h.update(&act, dt);
            if still {
                h.yaw = n.yaw;
            }
            self.scene.crowd.extend(h.build(&act, |x, z| f.ground(x, z), false));
        }
    }
    /// 每帧更新镜头附近几格的屋顶高度
    pub(super) fn shelter(&mut self) {
        if self.sim.field.rain < 0.02 {
            self.scene.roofs.clear();
            return;
        }
        let c = (self.cam.at / ROOF).floor();
        self.scene.roofs.retain(|k, _| (k.0 - c.x as i32).abs() < 12 && (k.1 - c.z as i32).abs() < 12);
        let t = (self.time * 60.0) as i32;
        for k in 0..36 {
            let n = (t * 36 + k).rem_euclid(18 * 18);
            let key = (c.x as i32 + n % 18 - 9, c.z as i32 + n / 18 - 9);
            let p = vec3((key.0 as f32 + 0.5) * ROOF, self.cam.at.y + 14.0, (key.1 as f32 + 0.5) * ROOF);
            let y = self.sim.ray(p, Vec3::NEG_Y, 40.0).map_or(-9.0, |h| h.1.y);
            self.scene.roofs.insert(key, y);
        }
    }
    pub(super) fn roof(&self, p: Vec3) -> f32 {
        self.scene.roofs.get(&((p.x / ROOF).floor() as i32, (p.z / ROOF).floor() as i32)).copied().unwrap_or(-9.0)
    }
    /// 雨丝：固定数量，围着镜头循环落下
    fn rain(&self, out: &mut Vec<FxInst>) {
        let r = self.sim.field.rain;
        if r < 0.03 {
            return;
        }
        let w = self.sim.field.wind;
        let v = vec3(w.x * 0.7, -13.0, w.y * 0.7);
        let l = 18.0;
        for k in 0..(r * 1300.0) as u32 {
            let h = |a: u32| (k.wrapping_mul(2654435761).wrapping_add(a.wrapping_mul(40503919)) >> 7) as f32 % 4096.0 / 4096.0;
            let o = vec3(h(1), h(2), h(3)) * l + v * self.time - self.cam.at;
            let q = vec3(o.x.rem_euclid(l), o.y.rem_euclid(l), o.z.rem_euclid(l)) - l / 2.0;
            let p = self.cam.at + q;
            if p.y < self.roof(p).max(self.sim.field.ground(p.x, p.z)) || q.length() < 0.9 {
                continue;
            }
            let c = 0.7 * (1.0 - q.length() / 16.0).max(0.0);
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.006], c: [0.66, 0.74, 0.84, c], k: [3.0, 0.0, 0.5, 0.0], vel: [v.x, v.y, v.z, 0.022] });
        }
    }
    /// 灯塔通电后扫过夜空的光柱
    fn beams(&self, out: &mut Vec<FxInst>) {
        if let Some((p, _)) = self.ship() {
            // 船灯：找不到方向时忽明忽暗
            let k = if self.story.ending.is_some() { 1.0 } else { 0.5 + 0.5 * (self.time * 1.7).sin() };
            let far = p.distance(self.cam.at);
            out.push(FxInst { ps: [p.x, p.y + 3.4, p.z, 0.5 + far * 0.012], c: [4.0, 2.2, 0.8, 0.9 * k], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        }
        for i in (0..self.sim.parts.len()).filter(|i| self.sim.parts[*i].alive && self.sim.parts[*i].lamp && self.sim.parts[*i].power > 0.0) {
            let p = self.sim.pos(i);
            let far = p.distance(self.cam.at);
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.9 + far * 0.02], c: [4.0, 3.2, 1.8, 0.8], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            if self.mode == Mode::Lab {
                continue;
            }
            let a = self.time * 0.5;
            for s in [0.0, std::f32::consts::PI] {
                let d = vec3((a + s).cos(), -0.02, (a + s).sin());
                for (w, c) in [(0.5, 0.16), (1.6, 0.05)] {
                    let m = p + d * 42.0;
                    out.push(FxInst { ps: [m.x, m.y, m.z, w], c: [2.0, 1.7, 1.1, c], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 42.0] });
                }
            }
        }
    }
    /// 海上那条船现在的位置和朝向；最后一个任务开始后才出现
    fn ship(&self) -> Option<(Vec3, f32)> {
        let lost = self.story.active.contains_key("q6");
        if self.mode != Mode::Island || !lost && self.story.ending.is_none() {
            return None;
        }
        let far = vec3(-6.0, 0.0, -178.0);
        let Some(t) = self.story.ending else {
            let a = self.time * 0.05;
            return Some((far + vec3(a.sin() * 9.0, 0.0, a.cos() * 4.0), a));
        };
        // 看见光以后转向，慢慢驶近
        let k = (t / 40.0).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let to = vec3(2.0, 0.0, -112.0);
        let d = to - far;
        Some((far.lerp(to, k), (-d.x).atan2(-d.z)))
    }
    /// 结局时的镜头：从岛上望过去，灯塔在近处，船在海上
    pub(crate) fn cine(&self) -> Option<(Vec3, Vec3)> {
        let t = self.story.ending.filter(|t| *t > 1.2 && *t < 900.0)?;
        let g = self.sim.field.ground(5.0, -71.0);
        let a = 0.62 - t.min(60.0) * 0.004;
        let mut eye = vec3(5.0 + a.sin() * 27.0, g + 6.5, -71.0 + a.cos() * 27.0);
        eye.y = eye.y.max(self.sim.field.ground(eye.x, eye.z) + 2.5);
        let ship = self.ship()?.0;
        let look = vec3(5.0, g + 6.5, -71.0).lerp(vec3(ship.x + 14.0, 2.0, ship.z), 0.22);
        Some((eye, (look - eye).normalize()))
    }
    pub fn view(&self) -> View {
        if self.mode == Mode::Title {
            let a = 1.9 + self.time * 0.018;
            let eye = vec3(a.cos() * 78.0, 25.0, a.sin() * 78.0);
            return View { eye, dir: (vec3(0.0, 4.0, 0.0) - eye).normalize(), fov: 48.0, hour: 16.7, time: self.time };
        }
        if let Some((eye, dir)) = self.cine() {
            return View { eye, dir, fov: 52.0, hour: self.sim.hour, time: self.time };
        }
        if let Some((eye, dir)) = self.cam.shot {
            return View { eye, dir, fov: self.cam.fov, hour: self.sim.hour, time: self.time };
        }
        let s = self.fx.shake;
        let t = self.time;
        let j = vec3((t * 47.0).sin(), (t * 61.0).sin(), (t * 53.0).cos()) * s * 0.10;
        let mut eye = self.cam.at + j;
        if !self.cam.third {
            let k = (vec2(self.me.vel.x, self.me.vel.z).length() / 4.0).min(1.0) * if self.me.grounded { 1.0 } else { 0.0 };
            eye.y += (self.me.hero.phase * 2.0 * std::f32::consts::TAU).cos() * 0.02 * k + self.cam.pivot - self.me.pos.y;
        }
        View { eye, dir: (self.me.dir() + j * 0.25).normalize(), fov: self.cam.fov, hour: self.sim.hour, time: self.time }
    }
    pub fn render(&mut self, r: &mut Renderer) -> (View, Vec<Light>, Vec<FxInst>) {
        let v = self.view();
        // 镜头被挤到贴身时不画身体，免得糊住画面
        r.extra = if self.cine().is_some() || self.cam.third && self.cam.boom > 0.75 || !self.cam.third { self.me.body.clone() } else { vec![] };
        r.extra.extend_from_slice(&self.scene.crowd);
        let mut fx = self.fx.instances(&self.sim, v.eye, v.dir);
        self.rain(&mut fx);
        self.beams(&mut fx);
        if self.me.tool == 6 && self.hud && !self.menu {
            if let Some(a) = self.aim(9.0) {
                let p = a.at + Vec3::Y * 0.05;
                fx.push(FxInst { ps: [p.x, p.y, p.z, 0.35], c: [1.2, 0.9, 0.4, 0.7], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            }
        }
        (v, self.scene.lights.clone(), fx)
    }
    /// 把当前画面连同界面存成图片（检查用）
    pub fn snap(&mut self, r: &mut Renderer, w: u32, h: u32, path: &str, input: &Input) {
        self.stats = "检查截图".into();
        r.ui.size = vec2(w as f32, h as f32);
        r.ui.scale = h as f32 / 900.0;
        let (view, l, fx) = self.render(r);
        let mut u = std::mem::replace(&mut r.ui, Ui::empty());
        self.ui(&mut u, input);
        r.ui = u;
        let d = r.shot(&self.sim, &view, &l, &fx, w, h);
        Renderer::png(path, &d, w, h);
        println!("{path} 粒子 {} 手里 {:?} 位置 {:?} 事件 {:?}", fx.len(), self.holding(), self.me.pos, self.sim.happened);
    }
}
