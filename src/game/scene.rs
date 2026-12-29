//! 画面：从一局游戏的状态算出要画的身体、雨、光柱和镜头位置。不改变玩法。
use std::collections::HashMap;
use std::sync::Arc;

use engine::base::math::*;
use engine::base::pace::Glide;
use engine::content::lang::Program;
use engine::view::audio::{Ambient, Crunch, Knock, Puff, Src, Stuff};
use engine::view::fx::Effects;
use engine::view::tread::Tread;
use engine::view::render::{Extra, FxInst, Light, Renderer, Ui, View};
use engine::world::sim::DT;
use engine::world::soft::Strand;

use super::cues::{ailment, Ear, Voicing};
use super::folk::Manner;
use super::{Game, Input, Mode};
use std::f32::consts::{PI, TAU};
use crate::hero::{self, smooth, Act, Beat, Hero, Plight};
use crate::people::{Mood, People};
use crate::wild;

/// 屋顶高度缓存的格子边长
const ROOF: f32 = 1.0;

#[derive(Default)]
pub(super) struct Scene {
    folk: Vec<Hero>,
    /// 村民和羊的身体
    crowd: Vec<Extra>,
    /// 村民和动物在两步之间走到哪了；动物的编号加上人数
    glide: HashMap<usize, Glide>,
    /// 每一小块地面上方遮挡物的高度，雨滴到这里为止
    roofs: HashMap<(i32, i32), f32>,
    /// 村民的脸朝着哪，慢慢转
    faces: Vec<f32>,
    pub lights: Vec<Light>,
    /// 到这个时刻之前不再哼声
    hush: f32,
    ears: Ears,
    /// 身上着着火的人：在哪、多大
    pub torches: Vec<(Vec3, f32)>,
    /// 草被踩倒的痕迹
    pub tread: Tread,
    /// 手里正牵着、还没系好的绳子
    pub cord: Option<Strand>,
    /// 惊着人、让人高兴的事
    pub(super) stir: super::folk::Stir,
    /// 动物走到哪了、步子迈到一圈的几成
    steps: HashMap<usize, (Vec3, f32)>,
    /// 每只野兽正做的动作、是不是警觉着、离上一次扑或者抖过去了多少秒
    stirs: HashMap<usize, (hero::clip::Playing, bool, f32)>,
    /// 动作是从哪份内容里学的
    moves: Option<Arc<Program>>,
}
/// 朝几个方向听
const WAYS: usize = 12;
/// 耳朵周围的地貌。每帧只看一个方向，一圈下来五分之一秒
#[derive(Default)]
struct Ears {
    turn: usize,
    /// 每个方向上：海有多响、溪水和水塘有多响、树有多密，
    /// 水是不是一直铺到远处、有多急、墙有多近、山壁有多陡、山壁多远
    ways: [[f32; 8]; WAYS],
    /// 头顶有没有东西挡着
    roof: f32,
}
/// 踩在什么上面
#[derive(Clone, Copy, PartialEq, Debug)]
enum Floor {
    Water,
    Snow,
    Mud,
    Grass,
    Sand,
    /// 树底下厚厚的落叶，火山灰和碎渣
    Leaves,
    Ash,
    Dirt,
    /// 架空的木板：底下是空的，嗡嗡地响
    Deck,
    On(Stuff),
}
impl Scene {
    pub fn new(p: &People) -> Scene {
        Scene { folk: p.npcs.iter().map(|_| Hero::new()).collect(), ..Default::default() }
    }
}
/// 身上冒出来的东西：火舌、烟、火星、水滴、哈气、电弧。first 是第一人称时眼睛的位置，太近的不画
pub(super) fn aura(fx: &mut Effects, body: &[Extra], (p, soot, mouth): (Plight, f32, Vec3), vel: Vec3, dt: f32, first: Option<Vec3>, torches: &mut Vec<(Vec3, f32)>) {
    if body.is_empty() || p == Plight::default() && soot == 0.0 {
        return;
    }
    let few = if fx.tier == 0 { 0.4 } else { 1.0 };
    let hit = |fx: &mut Effects, rate: f32| fx.roll(0.0, 1.0) < rate * few * dt;
    // 身上随便一处的表面
    let spot = |fx: &mut Effects| {
        let e = &body[(fx.roll(0.0, 0.9999) * body.len() as f32) as usize];
        e.pos + e.rot * (vec3(fx.roll(-1.0, 1.0), fx.roll(-1.0, 1.0), fx.roll(-1.0, 1.0)) * e.size)
    };
    let clear = |q: Vec3| first.is_none_or(|e| q.distance(e) > 0.6);
    if p.burn > 0.08 {
        let feet = body.iter().map(|e| e.pos.y).fold(f32::MAX, f32::min);
        torches.push((vec3(mouth.x, feet + 1.1, mouth.z), p.burn));
        for _ in 0..2 {
            if hit(fx, 11.0 * p.burn) {
                let q = spot(fx);
                let s = fx.roll(0.05, 0.10) * (0.6 + 0.6 * p.burn);
                if clear(q) {
                    fx.lick(q + Vec3::Y * s, s, vel * 0.55);
                }
            }
        }
        if hit(fx, 6.0 * p.burn) {
            let q = spot(fx);
            if clear(q) {
                fx.wisp(q + Vec3::Y * 0.25, 0.10, vel * 0.25 + Vec3::Y * 1.1, 0.13, 0.30 * p.burn, 1.7);
            }
        }
        if hit(fx, 5.0 * p.burn) {
            let q = spot(fx);
            fx.ember(q);
        }
    } else if soot > 0.25 && p.wet < 0.5 && hit(fx, 2.0 * soot) {
        // 刚灭的火还冒着青烟
        let q = spot(fx);
        if clear(q) {
            fx.wisp(q, 0.05, vec3(0.0, 0.6, 0.0), 0.45, 0.14, 1.6);
        }
    }
    if p.wet > 0.15 && hit(fx, 13.0 * p.wet) {
        let q = spot(fx);
        if clear(q) {
            fx.drip(q, vel * 0.8);
        }
    }
    // 热得冒汗：汗珠从头上甩下来
    if p.hot > 0.35 && hit(fx, 2.6 * p.hot) {
        let j = vec3(fx.roll(-0.14, 0.14), 0.12, fx.roll(-0.14, 0.14));
        if clear(mouth) {
            fx.drip(mouth + j, vel * 0.8 + j * 3.0 + Vec3::Y * 0.6);
        }
    }
    if p.shock > 0.2 {
        for _ in 0..2 {
            if hit(fx, 9.0 * p.shock) {
                let (a, b) = (spot(fx), spot(fx));
                if clear(a) && clear(b) {
                    let l = (0.45 / a.distance(b).max(0.05)).min(1.0);
                    fx.arc(a, a.lerp(b, l));
                }
            }
        }
    }
}
impl Game {
    /// 照着身上着火的人的光
    pub(super) fn torchlight(&mut self) {
        for (n, (p, k)) in self.scene.torches.iter().take(3).enumerate() {
            let fl = 0.85 + 0.15 * (self.time * 12.0 + n as f32).sin() * (self.time * 19.0).sin();
            self.scene.lights.insert(0, Light { p: *p, r: 4.0 + 4.0 * k, c: vec3(1.7, 0.75, 0.24) * 1.7 * k.sqrt() * fl });
        }
        self.scene.lights.truncate(16);
    }
    /// 让村民身上出现某种状况，检查用。名字不对就返回 false
    pub fn afflict(&mut self, name: &str, p: Option<Plight>) -> bool {
        let Some(k) = self.people.npcs.iter().position(|n| n.name == name) else { return false };
        self.scene.folk[k].ail.force = p;
        true
    }
    /// 主菜单背后的小岛
    pub(super) fn backdrop(&mut self, dt: f32) {
        self.me.body.clear();
        self.sim.focus = vec3(0.0, -50.0, 0.0);
        self.acc = (self.acc + dt).min(DT * 2.0);
        while self.acc >= DT {
            self.acc -= DT;
            self.step_world();
        }
        self.between(dt);
        self.sim.log.clear();
        self.harbor.adrift(self.boat());
        self.bodies(dt);
        let v = self.view();
        let right = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        self.fx.consume(&mut self.sim, &self.audio, v.eye, right);
        self.scene.lights = self.fx.update(&self.sim, dt, self.time, v.eye).0;
        self.glow();
        self.listen(v.eye, right, 0.0, None);
    }
    /// 村民和羊的身体
    pub(super) fn bodies(&mut self, dt: f32) {
        self.trample();
        self.stir();
        let eye = if self.mode == Mode::Title || self.cine().is_some() { self.view().eye } else { self.cam.at };
        let (smith, mut lamp, landing) = (self.smith(), vec![], self.aboard("captain"));
        self.casting(&mut lamp);
        self.find_doors();
        self.trim(&mut lamp);
        let manners: Vec<Manner> = (0..self.people.npcs.len()).map(|k| if self.people.npcs[k].pos.distance(eye) < 50.0 { self.manner(k) } else { Manner::default() }).collect();
        self.scene.faces.resize(self.people.npcs.len(), f32::NAN);
        let miens: Vec<_> = manners.iter().enumerate().map(|(k, m)| self.mien(k, m)).collect();
        let pg = self.sim.pg.clone();
        self.stand(&mut lamp);
        self.fleet(dt, &mut lamp);
        self.load_up(dt, &mut lamp);
        let around = self.around();
        self.me.hero.around = around;
        let f = &self.sim.field;
        self.scene.crowd.clear();
        self.scene.torches.clear();
        let right = self.me.right();
        let (tick, blend, folk) = (self.sim.ticks, self.sim.blend, self.people.npcs.len());
        let glide = &mut self.scene.glide;
        if self.scene.moves.as_ref().is_none_or(|m| !Arc::ptr_eq(m, &pg)) {
            hero::clip::learn(&pg).unwrap_or_else(|e| e.iter().for_each(|e| eprintln!("{e}")));
            self.scene.moves = Some(pg.clone());
        }
        let steps = &mut self.scene.steps;
        let stirs = &mut self.scene.stirs;
        let mut seen = |k: usize, p: Vec3, yaw: f32| glide.entry(k).or_insert(Glide::new(p, yaw)).see(tick, blend, p, yaw);
        self.scene.crowd.extend(lamp);
        for l in self.me.left.iter().filter(|l| l.at.distance(eye) < 80.0) {
            self.scene.crowd.extend(hero::sack(l.at));
        }
        for b in &self.wild.beasts {
            let far = b.pos.distance(eye);
            if far > 190.0 || self.mode == Mode::Title {
                continue;
            }
            let (pos, yaw) = seen(folk + b.id, b.pos, b.yaw);
            let k = &self.wild.kinds[b.kind];
            let shape = hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
            let v = b.vel.length();
            // 没事时低头吃草，偶尔抬头看看
            let head = match b.mood {
                wild::Mood::Calm if v < 0.3 => (b.time * 0.4).sin().max(0.0).powf(0.3),
                wild::Mood::Eat => 0.1 + 0.1 * (b.time * 6.0).sin(),
                _ if v > 3.0 => 0.7,
                _ => 1.0,
            };
            let d = vec2(-yaw.sin(), -yaw.cos()) * 0.5;
            let tilt = if far < 60.0 { f.ground(pos.x + d.x, pos.z + d.y) - f.ground(pos.x - d.x, pos.z - d.y) } else { 0.0 };
            // 步子按画出来的身子真走了多远来迈，脚才踩得住地
            let (last, phase) = steps.entry(b.id).or_insert((pos, b.phase));
            let went = (pos - *last).dot(vec3(-yaw.sin(), 0.0, -yaw.cos()));
            if went.abs() < 1.0 {
                *phase = (*phase + went / shape.steps(v).stride).rem_euclid(1.0);
            }
            *last = pos;
            let phase = *phase;
            let from = self.scene.crowd.len();
            // 吃着草猛地发现了什么，惊一下
            let wary = matches!(b.mood, wild::Mood::Alert | wild::Mood::Flee);
            let (clips, was, since) = stirs.entry(b.id).or_insert((Default::default(), wary, 9.0));
            if wary && !*was {
                clips.play("startle");
            }
            *was = wary;
            // 追到跟前扑上去，一次没扑着要缓一缓
            *since += dt;
            if b.lunging() && *since > 2.5 {
                clips.play("pounce");
                *since = 0.0;
            }
            // 太平无事，隔一阵伸伸腰、甩甩尾巴，各有各的时候
            if b.mood == wild::Mood::Calm && v < 0.1 && far < 60.0 {
                let own = b.id as f32 * 0.618;
                let turn = |t: f32| ((t / 17.0 + own).floor(), (t / 17.0 + own).fract());
                let ((n, k), (_, was)) = (turn(self.time), turn(self.time - dt));
                if k < was {
                    clips.play(if (n as usize + b.id as usize).is_multiple_of(3) { "limber" } else { "swish" });
                }
            }
            // 从水里上来，隔一会儿抖一抖
            let dry = f.level(b.pos.x, b.pos.z).is_none_or(|l| l.0 < b.pos.y + 0.1);
            if b.body.wet > 0.15 && dry && v < 0.5 && !wary && *since > 5.0 {
                clips.play("shake");
                *since = 0.0;
            }
            clips.update(dt);
            hero::animal::posed(&shape, pos, yaw, phase, v, head, tilt.clamp(-0.7, 0.7), far > 60.0, &clips.pose(false), &mut self.scene.crowd);
            let p = super::player::plight(&b.body);
            if far < 40.0 && p != Plight::default() {
                let soot = hero::ail::coat(&mut self.scene.crowd, from, &p, self.time);
                aura(&mut self.fx, &self.scene.crowd[from..], (p, soot, pos + Vec3::Y * 0.4), vec3(b.vel.x, 0.0, b.vel.y), dt, None, &mut self.scene.torches);
            }
        }
        for (k, (n, h)) in self.people.npcs.iter().zip(&mut self.scene.folk).enumerate() {
            let smith = smith.filter(|_| n.name == "tiesheng");
            if n.pos.distance(eye) > 110.0 && smith.is_none() || landing && n.name == "captain" {
                continue;
            }
            let (pos, yaw) = seen(k, n.pos, n.yaw);
            let feet = smith.map_or(pos - Vec3::Y * 0.87, |s| s.0);
            let yaw = smith.map_or(yaw, |s| s.1);
            let still = vec2(n.vel.x, n.vel.z).length() < 0.08 || smith.is_some();
            let vel = if still { Vec3::ZERO } else { vec3(n.vel.x, 0.0, n.vel.z) };
            if n.beast {
                h.mood.mien = if n.shy > 0.0 { hero::Mien::Fright } else { hero::Mien::Calm };
                h.pace(vel, dt);
                let from = self.scene.crowd.len();
                self.scene.crowd.extend(h.sheep(feet, yaw, n.shy > 0.0));
                let p = super::player::plight(&n.body);
                if p != Plight::default() && n.pos.distance(eye) < 40.0 {
                    let soot = hero::ail::coat(&mut self.scene.crowd, from, &p, self.time);
                    aura(&mut self.fx, &self.scene.crowd[from..], (p, soot, pos), vel, dt, None, &mut self.scene.torches);
                }
                continue;
            }
            let Some(d) = pg.def("npc", &n.name) else { continue };
            h.look = hero::Look::of(d);
            // 玩家在旁边时看着玩家
            let to = self.me.pos - n.pos;
            let near = to.length() < 5.0 && still && smith.is_none();
            // 站着时慢慢转向要看的人或东西，走起来就照走的方向
            let m = if smith.is_some() { Manner::default() } else { manners[k] };
            let face = &mut self.scene.faces[k];
            let yaw = match m.face.filter(|_| still) {
                Some(to) if face.is_finite() => {
                    let gap = (to - *face + PI).rem_euclid(TAU) - PI;
                    *face += gap * (1.0 - (-dt * 5.0).exp());
                    *face
                }
                _ if smith.is_some() || !still || !face.is_finite() => {
                    *face = yaw;
                    yaw
                }
                _ => *face,
            };
            let smith = smith.or(m.swing.map(|s| (feet, yaw, s.0)));
            let act = Act {
                feet,
                vel,
                grounded: true,
                swim: n.mood == Mood::Swim,
                look_yaw: if near { (-to.x).atan2(-to.z) } else { yaw },
                pitch: 0.0,
                tool: smith.is_some() as usize,
                using: smith.is_some(),
                swing: smith.map_or(1.0, |s| s.2),
                held: None,
                grip: None,
                wield: false,
                load: 0.0,
                target: m.swing.map(|s| s.1).or(smith.map(|s| s.0 + vec3(1.08, 0.7, 0.0))).unwrap_or_default(),
                glide: false,
                climb: false,
                wall: None,
                brake: None,
                push: None,
                plight: super::player::plight(&n.body),
                deed: m.deed,
            };
            // 锤子砸到铁砧上那一下
            if let Some((s, at)) = m.swing {
                if h.last_swing() < 0.48 && s >= 0.48 && at.distance(eye) < 30.0 {
                    let e = Ear::of(at, eye, right);
                    self.audio.knock(Knock { stuff: Stuff::Metal, size: 0.42, hard: 0.85, gain: 0.42 * e.near, pan: e.pan, far: e.far, wait: 0.0 });
                    (0..3).for_each(|_| self.fx.ember(at + Vec3::Y * 0.03));
                }
            }
            if smith.is_none() || m.swing.is_some() {
                let (mien, talking, duck) = miens[k];
                (h.mood.mien, h.mood.talking, h.mood.fear) = (mien, talking, duck as u32 as f32);
            } else {
                (h.mood.mien, h.mood.talking, h.mood.fear) = (hero::Mien::Work, false, 0.0);
            }
            h.lively = true;
            h.heed = m.listen && still;
            h.around = around;
            h.update(&act, dt);
            if still {
                h.yaw = yaw;
            }
            let body = h.build(&act, |x, z| f.ground(x, z), false);
            // 走路抡锤这些不出声，身上的状况听得见也看得见
            let beats: Vec<Beat> = h.beats.drain(..).filter(Beat::ailing).collect();
            if (h.ail.any() || h.doing.on > 0.0) && n.pos.distance(eye) < 30.0 {
                let who = Voicing { ear: Ear::of(h.mouth.0, eye, right), pitch: 0.85 + 0.35 * (k as f32 * 0.618).fract() };
                beats.into_iter().for_each(|b| ailment(&mut self.fx, &self.audio, b, h.mouth, who));
                aura(&mut self.fx, &body, (h.ail.now, h.ail.soot, h.mouth.0), vel, dt, None, &mut self.scene.torches);
            }
            self.scene.crowd.extend(body);
        }
    }
    /// 这里的草被踩倒了几成
    pub fn trod(&self, p: Vec2) -> f32 {
        self.scene.tread.at(p, self.time)
    }
    /// 人、牲口和重东西走过的地方，草倒下去
    fn trample(&mut self) {
        let (eye, now) = (self.view().eye, self.time);
        let t = &mut self.scene.tread;
        t.follow(eye);
        let f = &self.sim.field;
        let mut foot = |feet: Vec3, r: f32, hard: f32, go: Vec2| {
            if feet.distance_squared(eye) < 900.0 && (feet.y - f.ground(feet.x, feet.z)).abs() < 0.3 {
                t.press(vec2(feet.x, feet.z), r, hard, go, now);
            }
        };
        if self.me.grounded && self.mode != Mode::Title {
            foot(self.me.pos - Vec3::Y * 0.87, 0.32, 0.95, vec2(self.me.vel.x, self.me.vel.z));
        }
        for n in &self.people.npcs {
            foot(n.pos - Vec3::Y * 0.87, 0.32, 0.9, vec2(n.vel.x, n.vel.z));
        }
        for b in &self.wild.beasts {
            foot(b.pos, 0.22 + 0.12 * self.wild.kinds[b.kind].size, 0.75, b.vel);
        }
        t.weigh(&self.sim, eye, now);
    }
    /// 从这一点往下踩，踩到的是什么地面
    pub fn underfoot(&self, from: Vec3) -> String {
        let (part, at) = self.sim.ray(from, Vec3::NEG_Y, 6.0).map_or((None, from), |h| (h.0, h.1));
        format!("{:?}", self.floor(part, at))
    }
    fn floor(&self, part: Option<usize>, at: Vec3) -> Floor {
        let f = &self.sim.field;
        if f.level(at.x, at.z).is_some_and(|l| l.0 - at.y > 0.02) {
            return Floor::Water;
        }
        if let Some(p) = part {
            let s = engine::view::guise::stuff(self.sim.lib().get(self.sim.parts[p].mat), self.sim.parts[p].t, self.sim.parts[p].wet);
            // 木板底下半米以内没有东西，就是架空的
            let thin = at - Vec3::Y * 0.02;
            if s == Stuff::Wood && self.sim.ray_past(Some(self.sim.parts[p].body), thin, Vec3::NEG_Y, 0.55).is_none() {
                return Floor::Deck;
            }
            return Floor::On(s);
        }
        let cell = f.cell(at.x, at.z);
        if cell.is_some_and(|c| f.ice[c] > 0.08) {
            return Floor::On(Stuff::Ice);
        }
        let s = self.sim.wild_spot(vec2(at.x, at.z));
        if s.zone[0] > 0.5 {
            Floor::Snow
        } else if s.zone[3] > 0.5 || cell.is_some_and(|c| f.damp[c] > 0.5) {
            Floor::Mud
        } else if s.zone[1] > 0.5 || (self.sim.sea && s.h < 1.2 && s.grass < 0.3) {
            Floor::Sand
        } else if s.zone[2] > 0.5 {
            Floor::Ash
        } else if s.woods * (1.0 - s.bare) > 0.55 || self.clime(at)[0] > 0.5 && s.grass > 0.4 {
            Floor::Leaves
        } else if s.grass > 0.4 {
            Floor::Grass
        } else {
            Floor::Dirt
        }
    }
    /// 眼前是什么天气、什么地方，闲着的人看着它挑小动作
    fn around(&self) -> hero::clip::Around {
        let a = self.audio.heard();
        let (h, open) = (self.sim.hour, a.roof < 0.5);
        hero::clip::Around {
            night: self.sim.sea && !(5.0..20.0).contains(&h),
            sun: self.sim.sea && open && (10.0..16.0).contains(&h) && self.sim.sky.cloud < 0.4 && a.snow < 0.3,
            rain: open && a.rain > 0.15,
            wind: open && a.wind > 6.0,
            snow: a.snow > 0.5,
            sand: a.sand > 0.5,
            marsh: a.mud > 0.3,
            high: self.sim.sea && open && self.me.pos.y > 24.0,
        }
    }
    /// 听听周围：风、浪、水、雨、火和虫鸟，按地方、天气、时刻和方向
    pub(super) fn listen(&mut self, eye: Vec3, right: Vec3, fire: f32, jet: Option<usize>) {
        let birch = self.clime(eye)[0];
        let sim = &mut self.sim;
        let e = &mut self.scene.ears;
        // 耳边的风：这一处的风；被布带着飞时，听的是风迎着自己跑的那个速度
        let sail = self.me.hero.sail;
        let gale = sail.map_or_else(|| sim.wind_at(eye).length(), |s| s.air.length()).min(24.0);
        let taut = sail.map_or(0.0, |s| (s.lift * 0.8).clamp(0.0, 1.0) * (1.0 - 0.8 * smooth(0.8, 1.0, s.stall)) * (gale / 9.0).min(1.0));
        let flap = sail.map_or(0.0, |s| smooth(0.62, 1.0, s.stall) * (gale / 8.0).min(1.0));
        let flat = vec2(right.x, right.z).normalize_or(Vec2::X);
        // 自己或身边的人着着火，也听得见火声
        let own = self.scene.torches.iter().map(|(p, k)| k * 0.55 / (1.0 + p.distance_squared(eye) * 0.05)).sum::<f32>();
        let fire = (fire + own).min(1.0);
        let side = |(gain, at): (f32, Vec3)| Src { gain, pan: (at - eye).dot(right) / (at.distance(eye) + 1.0) };
        // 三处以内是小火，四十来处就是一片火海
        let big = ((self.fx.pyre.0 - 3.0).max(0.0) / 40.0).sqrt().min(1.0);
        let (buzz, fizz) = (side(self.fx.hum), side(self.fx.fizz));
        let (drag, roll) = (side(self.fx.drag), side(self.fx.roll));
        let (spout, spout_hz) = (side((self.fx.spout.hiss.0, self.fx.spout.hiss.1)), self.fx.spout.hiss.2);
        // 室内实验场没有野外
        if !sim.sea {
            let fire = Src { gain: fire, pan: 0.0 };
            self.audio.around(Ambient { wind: gale * 0.5, roof: 1.0, fire, buzz, fizz, spout, spout_hz, drag, roll, blaze: big, blaze_far: self.fx.pyre.1, room: 0.6, taut, flap, jet: (jet == Some(1)) as u8 as f32, hiss: (jet == Some(2)) as u8 as f32, ..Default::default() });
            return;
        }
        let way = |k: usize| Vec2::from_angle(k as f32 / WAYS as f32 * std::f32::consts::TAU);
        let mut look = |sim: &engine::world::sim::Sim, k: usize| {
            let mut w = [0.0f32; 8];
            // 上一处水面有多高，这一处低了多少
            let mut was: Option<(f32, f32)> = None;
            for d in [4.0, 11.0, 24.0, 48.0, 90.0, 150.0, 240.0] {
                let p = vec2(eye.x, eye.z) + way(k) * d;
                let s = sim.wild_spot(p);
                let far = vec2(d, eye.y - s.h.max(0.0)).length();
                if s.water > 0.06 {
                    // 水面贴着海平面的是海，高出来的是溪水和水塘
                    let sea = s.h + s.water < 0.12;
                    let near = if sea { 1.0 / (1.0 + (far / 17.0).powi(2)) } else { 1.0 / (1.0 + (far / 6.0).powi(2)) };
                    w[!sea as usize] = w[!sea as usize].max(near);
                    w[3] += (d > 40.0) as u8 as f32 / 4.0;
                    let top = s.h + s.water;
                    if let Some((h, at)) = was {
                        w[4] = w[4].max(smooth(0.02, 0.14, (h - top).abs() / (d - at)) * near);
                    }
                    was = Some((top, d));
                } else {
                    was = None;
                }
                // 又高又陡的坡能把声音挡回来
                let steep = smooth(0.18, 0.55, (s.h - eye.y) / d) * smooth(4.0, 10.0, s.h - eye.y);
                if steep > w[6] {
                    (w[6], w[7]) = (steep, d);
                }
                w[2] = w[2].max(s.woods * (1.0 - s.bare) * (1.0 - d / 70.0).max(0.0));
            }
            // 一人高的墙，八米以内才算屋里
            let to = way(k);
            w[5] = sim.ray(eye, vec3(to.x, 0.0, to.y), 8.0).map_or(0.0, |h| 1.0 - 0.6 * h.1.distance(eye) / 8.0);
            e.ways[k] = w;
        };
        if e.turn == 0 {
            (0..WAYS).for_each(|k| look(sim, k));
        } else {
            look(sim, e.turn % WAYS);
        }
        if e.turn % 10 == 0 {
            let up = sim.ray(eye + Vec3::Y * 0.3, Vec3::Y, 14.0);
            // 树冠不算屋顶
            let solid = up.and_then(|h| h.0).is_some_and(|p| sim.lib().get(sim.parts[p].mat).look != 5);
            e.roof = solid as u8 as f32;
        }
        e.turn += 1;
        // 一种水的响度取最近的方向，左右按各个方向平均
        let water = |i: usize| {
            let (mut most, mut sum, mut side) = (0.0f32, 0.0, 0.0);
            for (k, w) in e.ways.iter().enumerate() {
                most = most.max(w[i]);
                sum += w[i];
                side += w[i] * way(k).dot(flat);
            }
            Src { gain: most, pan: side / (sum + 0.05) }
        };
        let (mut sea, mut brook) = (water(0), water(1));
        let mean = |i: usize| e.ways.iter().map(|w| w[i]).sum::<f32>() / WAYS as f32;
        // 看得见一大片水才有浪；夹在两岸中间的，水面再平也是条河，慢慢地流
        let open = smooth(0.06, 0.24, mean(3));
        let river = sea.gain * (1.0 - open) * 0.45;
        if river > brook.gain {
            brook = Src { gain: river, pan: sea.pan };
        }
        sea.gain *= open;
        let wide = if river >= brook.gain { 0.8 } else { smooth(0.1, 0.5, mean(1)) };
        let mut rapid = e.ways.iter().map(|w| w[4]).fold(0.0, f32::max) / brook.gain.max(0.05);
        // 当场变出来的急水和落水，比远处的溪水响就听它的
        let (rush, at, fast, thick) = self.fx.torrent.sound(eye);
        let mut wide = wide;
        if rush > brook.gain {
            (brook, rapid, wide) = (side((rush, at)), rapid.max(fast), wide.max(thick));
        }
        // 头顶有遮挡，四面又有墙，才是屋里
        let room = e.roof * smooth(0.25, 0.7, mean(5));
        let cliff = mean(6);
        let vale = smooth(0.04, 0.40, cliff) * (1.0 - 0.8 * e.roof);
        let gap = e.ways.iter().map(|w| w[6] * w[7]).sum::<f32>() / (cliff * WAYS as f32).max(0.01) * 2.0 / 340.0;
        let trees = e.ways.iter().map(|w| w[2]).sum::<f32>() / WAYS as f32;
        let s = sim.wild_spot(vec2(eye.x, eye.z));
        let [snow, sand, ash, marsh] = s.zone;
        let wild = (1.0 - snow).max(0.0) * (1.0 - sand).max(0.0) * (1.0 - ash).max(0.0);
        let h = sim.hour;
        let day = smooth(4.6, 5.6, h) * (1.0 - smooth(18.6, 19.8, h));
        // 天刚亮时鸟叫得最热闹
        let dawn = 1.0 + 0.9 * smooth(4.8, 5.6, h) * (1.0 - smooth(7.0, 9.0, h));
        let night = 1.0 - smooth(4.2, 5.4, h) * (1.0 - smooth(18.8, 20.2, h));
        // 站得越高风越大
        let high = if sail.is_some() { 1.0 } else { 1.0 + ((eye.y - 12.0) / 40.0).clamp(0.0, 0.8) };
        let blaze = self.fx.blaze - eye;
        let green = (0.25 + trees * 1.6 + s.grass * 0.35).min(1.0);
        self.audio.around(Ambient {
            wind: gale * high,
            leaves: (trees * 1.5).min(1.0) * wild,
            grass: s.grass * wild,
            snow,
            sand,
            ash,
            sea,
            brook,
            rain: sim.field.rain * (1.0 - snow * 0.85),
            roof: e.roof,
            fire: Src { gain: fire, pan: blaze.dot(right) / (blaze.length() + 1.0) },
            jet: (jet == Some(1)) as u8 as f32,
            hiss: (jet == Some(2)) as u8 as f32,
            buzz,
            drag,
            roll,
            fizz,
            spout,
            spout_hz,
            birds: day * dawn * green * wild * (1.0 - 0.6 * e.roof),
            gulls: day * sea.gain * (1.0 - ash) * (1.0 - snow * 0.5),
            crickets: night * (0.25 + 0.75 * s.grass) * wild * (1.0 - 0.5 * e.roof),
            owls: night * trees.min(1.0) * wild,
            pecks: day * birch * (1.0 - 0.6 * e.roof),
            ravens: day * snow,
            hawks: day * sand,
            booms: marsh * (0.35 + 0.65 * night),
            mud: marsh * (1.0 - 0.6 * e.roof),
            ice: snow * (1.0 - 0.5 * day),
            frogs: marsh.max(brook.gain * 0.35 * wild) * (0.25 + 0.75 * night),
            blaze: big,
            blaze_far: self.fx.pyre.1,
            wide,
            rapid: rapid.min(1.0),
            taut,
            flap,
            room,
            vale,
            gap,
        });
    }
    /// 量出脚底下真正的高度，让靴子贴着它；返回踩着的部件
    fn sole(&mut self, foot: usize) -> (Option<usize>, Vec3) {
        let f = &mut self.me.hero.gait.feet[foot];
        // 不穿过手里拿的东西去找地面，也不去够比膝盖还高的台面
        let hit = self.sim.ray(f.at + Vec3::Y * 0.40, Vec3::NEG_Y, 0.8);
        let held = self.me.held.as_ref().map(|h| h.part);
        let Some((part, p, _)) = hit.filter(|h| h.0.is_none() || h.0 != held) else { return (None, f.at) };
        (f.at.y, f.sure) = (p.y, true);
        (part, f.at)
    }
    /// 一只脚踩下去。返回会不会扬尘
    fn tread(&mut self, part: Option<usize>, at: Vec3, gain: f32, pan: f32) -> bool {
        let floor = self.floor(part, at);
        // 水有多深；下过雨地面吸了多少水
        let deep = if floor == Floor::Water { self.sim.field.level(at.x, at.z).map_or(0.0, |l| l.0 - at.y) } else { 0.0 };
        let soak = self.sim.field.cell(at.x, at.z).map_or(0.0, |c| smooth(0.25, 0.7, self.sim.field.moist(c)));
        // 每一步都略有不同，不像机器
        let (tune, gain) = (self.fx.roll(0.86, 1.16), gain * self.fx.roll(0.8, 1.15));
        let au = &self.audio;
        let knock = |stuff, size: f32, hard, k: f32| au.knock(Knock { stuff, size: size * tune, hard, gain: gain * k, pan, far: 1.2, wait: 0.0 });
        let crunch = |freq: f32, grains, time, k: f32, wait| au.crunch(Crunch { freq: freq * tune, grains, time, gain: gain * k, pan, far: 1.2, wait });
        match floor {
            Floor::Water => {
                // 浅的溅得脆，没过小腿以后是沉沉地推水
                let k = smooth(0.10, 0.45, deep);
                crunch(850.0 - 430.0 * k, 2600.0, 0.16 + 0.16 * k, 1.4 + 0.5 * k, 0.0);
                crunch(2300.0 - 900.0 * k, 300.0, 0.24 + 0.12 * k, 0.8 - 0.3 * k, 0.05);
            }
            // 雪嘎吱响，先压实再滑一下
            Floor::Snow => {
                knock(Stuff::Soft, 0.30, 0.2, 0.7);
                crunch(1500.0, 520.0, 0.17, 1.7, 0.0);
                crunch(2600.0, 260.0, 0.10, 0.6, 0.09);
            }
            Floor::Mud => {
                knock(Stuff::Soft, 0.45, 0.2, 1.1);
                crunch(420.0, 3000.0, 0.15, 1.5, 0.01);
                crunch(980.0, 180.0, 0.09, 0.6, 0.11);
            }
            Floor::Grass => {
                knock(Stuff::Soft, 0.40, 0.3, 1.0);
                crunch(2900.0, 700.0, 0.13, 0.55, 0.01);
            }
            Floor::Sand => {
                knock(Stuff::Soft, 0.45, 0.1, 0.7);
                crunch(1150.0, 5000.0, 0.18, 1.0, 0.0);
            }
            // 落叶一脚踩下去碎一片，抬脚又带起几片
            Floor::Leaves => {
                knock(Stuff::Soft, 0.40, 0.2, 0.8);
                crunch(3600.0 - 1500.0 * soak, 420.0, 0.20, 1.25 - 0.6 * soak, 0.0);
                crunch(2300.0, 160.0, 0.13, 0.6 - 0.3 * soak, 0.12);
            }
            // 火山渣又轻又脆，像踩碎玻璃碴
            Floor::Ash => {
                knock(Stuff::Grain, 0.28, 0.6, 0.9);
                crunch(2500.0, 330.0, 0.15, 1.2, 0.0);
                crunch(900.0, 1600.0, 0.12, 0.7, 0.02);
            }
            Floor::Deck => {
                knock(Stuff::Wood, 1.05, 0.35, 1.25);
                knock(Stuff::Wood, 2.0, 0.10, 0.75);
                knock(Stuff::Soft, 0.30, 0.3, 0.5);
            }
            Floor::Dirt => {
                knock(Stuff::Grain, 0.35, 0.4, 0.9);
                crunch(1500.0, 240.0, 0.12, 0.8, 0.015);
            }
            Floor::On(stuff) => {
                // 地板比手里的东西大得多，声音也低；鞋底是软的，不会敲得很亮
                let (size, k) = match stuff {
                    Stuff::Wood => (0.75, 1.0),
                    Stuff::Metal => (0.60, 0.45),
                    Stuff::Glass | Stuff::Ice => (0.70, 0.6),
                    Stuff::Soft | Stuff::Grain => (0.40, 1.2),
                    _ => (0.50, 0.8),
                };
                knock(stuff, size, 0.25, k);
                knock(Stuff::Soft, 0.30, 0.3, 0.6);
            }
        }
        // 地湿了，底下多一声吧唧，也不再扬尘
        let earth = matches!(floor, Floor::Grass | Floor::Dirt | Floor::Sand | Floor::Leaves | Floor::Ash);
        if earth && soak > 0.05 {
            crunch(520.0, 2400.0, 0.12, 1.1 * soak, 0.01);
            crunch(1250.0, 200.0, 0.08, 0.5 * soak, 0.10);
        }
        earth && soak < 0.5
    }
    /// 使劲时的喘气和闷哼。刚出过声就不再出，免得一直哼
    fn grunt(&mut self, pitch: f32, time: f32, throat: f32, gain: f32) {
        if self.time < self.scene.hush {
            return;
        }
        self.scene.hush = self.time + self.fx.roll(0.7, 1.4);
        let f = pitch * self.fx.roll(0.92, 1.1);
        self.audio.puff(Puff { from: f * 1.12, to: f * 0.82, time, peak: 0.22, gain, pan: 0.0, wait: 0.0, throat: Some(throat) });
    }
    /// 脚步、落地、用力的声音和扬尘，并量出脚下的真实高度
    pub(super) fn footfall(&mut self) {
        // 正往地上送的那件，手跟着送下去
        self.me.hero.heft.lay = self.me.ease.map(|(i, _)| super::player::girth(&self.sim, i));
        let feet = self.me.pos - Vec3::Y * 0.87;
        for b in std::mem::take(&mut self.me.hero.beats) {
            if b.ailing() {
                ailment(&mut self.fx, &self.audio, b, self.me.hero.mouth, Voicing { ear: Ear { near: 1.0, pan: 0.0, far: 0.6 }, pitch: 1.0 });
                continue;
            }
            let rub = Puff { from: 700.0, to: 420.0, time: 0.12, peak: 0.3, gain: 0.05, pan: 0.0, wait: 0.0, throat: None };
            match b {
                Beat::Step { foot, speed } => {
                    let (part, at) = self.sole(foot);
                    let pan = foot as f32 * 0.3 - 0.15;
                    let gain = 0.045 + 0.026 * speed;
                    let dusty = self.tread(part, at, gain, pan);
                    // 脚跟先响，脚掌随后跟上
                    self.audio.puff(Puff { gain: gain * 0.35, pan, wait: 0.035, time: 0.07, ..rub });
                    if dusty && speed > 4.5 {
                        self.fx.dust(at, 2);
                    }
                }
                Beat::Land { fall } => {
                    let hard = (fall / 9.0).min(1.3);
                    self.sole(0);
                    let part = self.sole(1).0;
                    let dusty = self.tread(part, feet, 0.16 + 0.30 * hard, 0.0);
                    self.audio.knock(Knock { stuff: Stuff::Grain, size: 0.9, hard: 0.5, gain: 0.12 + 0.45 * hard, pan: 0.0, far: 1.2, wait: 0.0 });
                    if dusty {
                        // 两只脚底下各扬一片
                        for f in self.me.hero.gait.feet {
                            self.fx.dust(f.at, 1 + (hard * 4.0) as usize);
                        }
                    }
                    if fall > 7.5 {
                        self.fx.shake = self.fx.shake.max(0.12 * hard);
                        self.grunt(135.0, 0.22, 0.75, 0.16);
                    }
                }
                // 布甩开：一阵风呼地鼓起来，到头“啪”地绷直。收回：风声往下掉，布卷闷闷地一裹
                Beat::Unfurl => {
                    self.audio.puff(Puff { from: 240.0, to: 1500.0, time: 0.30, peak: 0.72, gain: 0.46, ..rub });
                    self.audio.puff(Puff { from: 1700.0, to: 420.0, time: 0.16, peak: 0.08, gain: 0.50, wait: 0.21, ..rub });
                    self.audio.knock(Knock { stuff: Stuff::Grain, size: 0.75, hard: 0.5, gain: 0.20, pan: 0.0, far: 1.0, wait: 0.22 });
                }
                Beat::Fold => {
                    self.audio.puff(Puff { from: 1300.0, to: 300.0, time: 0.28, peak: 0.25, gain: 0.48, ..rub });
                    self.audio.puff(Puff { from: 620.0, to: 260.0, time: 0.12, peak: 0.12, gain: 0.40, wait: 0.24, ..rub });
                }
                // 布“嘭”地兜满，架子一声闷响，人被拽得闷哼
                Beat::Caught { hard } => {
                    self.audio.puff(Puff { from: 900.0, to: 160.0, time: 0.26, peak: 0.06, gain: 0.35 + 0.45 * hard, ..rub });
                    self.audio.knock(Knock { stuff: Stuff::Grain, size: 1.3, hard: 0.7, gain: 0.20 + 0.35 * hard, pan: 0.0, far: 1.0, wait: 0.0 });
                    self.grunt(140.0, 0.20, 0.6, 0.12 * hard);
                    self.fx.shake = self.fx.shake.max(0.05 * hard);
                }
                Beat::Jump => {
                    self.audio.puff(Puff { gain: 0.10, ..rub });
                    self.grunt(185.0, 0.15, 0.15, 0.11);
                }
                Beat::Skid => {
                    self.audio.puff(Puff { from: 1000.0, time: 0.20, gain: 0.13, ..rub });
                    let part = self.sim.ray(feet + Vec3::Y * 0.45, Vec3::NEG_Y, 0.9).and_then(|h| h.0);
                    if matches!(self.floor(part, feet), Floor::Grass | Floor::Dirt | Floor::Sand) {
                        for f in self.me.hero.gait.feet {
                            self.fx.dust(f.at, 3);
                        }
                    }
                }
                Beat::Swing => {
                    self.audio.puff(Puff { from: 260.0, to: 1000.0, time: 0.17, peak: 0.6, gain: 0.42, ..rub });
                    self.grunt(165.0, 0.17, 0.45, 0.13);
                }
                // 脚底蹬滑了：短短地搓一下，带起一点土
                Beat::Slip { foot } => {
                    self.audio.puff(Puff { from: 820.0, time: 0.15, gain: 0.10, ..rub });
                    let part = self.sim.ray(feet + Vec3::Y * 0.45, Vec3::NEG_Y, 0.9).and_then(|h| h.0);
                    if matches!(self.floor(part, feet), Floor::Grass | Floor::Dirt | Floor::Sand) {
                        self.fx.dust(self.me.hero.gait.feet[foot].at, 2);
                    }
                }
                Beat::Strain { hard } => self.grunt(150.0 - 20.0 * hard, 0.34 + 0.16 * hard, 0.5, 0.05 + 0.07 * hard),
                Beat::Lift { load } => {
                    self.audio.puff(Puff { from: 1500.0, to: 900.0, gain: 0.05, ..rub });
                    if load > 12.0 {
                        let k = (load / 80.0).min(1.0);
                        self.grunt(170.0 - 35.0 * k, 0.24 + 0.22 * k, 0.35 + 0.5 * k, 0.09 + 0.07 * k);
                    }
                }
                Beat::Toss { load } => {
                    let k = (load / 60.0).min(1.0);
                    self.audio.puff(Puff { from: 420.0, to: 1100.0, time: 0.16, peak: 0.5, gain: 0.22, ..rub });
                    self.grunt(175.0 - 30.0 * k, 0.18 + 0.12 * k, 0.25 + 0.5 * k, 0.10 + 0.06 * k);
                }
                _ => {}
            }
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
            // 三个坐标要互不相干，先打散再取值，否则雨滴排成一条斜线
            let h = |a: u32| {
                let mut x = k.wrapping_mul(2654435761) ^ a.wrapping_mul(0x9E3779B1);
                x = (x ^ x >> 15).wrapping_mul(0x85EBCA6B);
                x = (x ^ x >> 13).wrapping_mul(0xC2B2AE35);
                (x >> 16) as f32 / 65536.0
            };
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
        let much = if self.answering().is_some() { super::harbor::FAR } else { 1.0 };
        if let Some(p) = self.boat().map(|b| b.at + (b.lamp() - b.at) * much) {
            // 船灯：找不到方向时忽明忽暗
            let k = if let Some(b) = self.answering() { b.lit * 1.3 } else if self.story.ending.is_some() { 1.0 } else { 0.5 + 0.5 * (self.time * 1.7).sin() };
            let far = p.distance(self.cam.at);
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.35 + far * 0.012], c: [4.0, 2.2, 0.8, 0.9 * k * (0.15 + 0.85 * self.dusk())], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            // 灯在水面的倒影：朝看的人拉成断断续续的一条
            if self.answering().is_some() {
                let to = (self.view().eye - p).with_y(0.0).normalize_or(Vec3::Z);
                for n in 0..16 {
                    let n = n as f32;
                    let on = 0.55 + 0.45 * (self.time * 3.1 + n * 2.3).sin();
                    let q = p.with_y(0.4) + to * (5.0 + n * 3.6) + Vec3::Y.cross(to) * (self.time * 1.3 + n * 1.9).sin() * 1.2;
                    out.push(FxInst { ps: [q.x, q.y, q.z, 2.6 - n * 0.09], c: [4.0, 2.2, 0.8, 0.55 * k * on * (1.0 - n / 17.0) * (0.10 + 0.90 * self.dusk())], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
                }
            }
        }
        let mut lit: Vec<Vec3> = (0..self.sim.parts.len()).filter(|i| self.sim.parts[*i].alive && self.sim.parts[*i].lamp && self.sim.parts[*i].power > 0.0).map(|i| self.sim.pos(i)).collect();
        // 点亮以后老灯会守着它：用火点亮的，烧完了灯也不再灭
        lit.extend(self.lantern().filter(|l| !l.1 && (self.story.ending.is_some() || self.mode == Mode::Title)).map(|l| l.0));
        for p in lit {
            let far = p.distance(self.view().eye);
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.9 + far * 0.02], c: [4.0, 3.2, 1.8, 0.8], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            if self.mode == Mode::Lab {
                continue;
            }
            // 主菜单里转得慢一些，光柱也看得更清楚
            let (a, show) = if self.mode == Mode::Title { (self.time * 0.22, 2.2) } else { (self.time * 0.5, 1.0) };
            for s in [0.0, std::f32::consts::PI] {
                let d = vec3((a + s).cos(), -0.02, (a + s).sin());
                for (w, c) in [(0.5, 0.16), (1.6, 0.05)] {
                    let m = p + d * 42.0;
                    out.push(FxInst { ps: [m.x, m.y, m.z, w], c: [2.0, 1.7, 1.1, c * show * (0.25 + 0.75 * self.dusk())], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 42.0] });
                }
            }
        }
    }
    pub fn view(&self) -> View {
        if self.mode == Mode::Title {
            // 站在灯塔下面的草坡上，慢慢左右走几步。灯塔偏右，左边留给菜单
            let a = (self.time * 0.05).sin();
            let (x, z) = (20.0 + 2.5 * a, -45.0 - 1.2 * a);
            let eye = vec3(x, self.sim.field.ground(x, z) + 4.2 + 0.25 * (self.time * 0.083).sin(), z);
            let g = self.sim.field.ground(5.0, -71.0);
            return View { eye, dir: (vec3(-1.5, g + 5.0, -71.0) - eye).normalize(), fov: 46.0, hour: super::fete::TITLE_HOUR, time: self.time };
        }
        if let Some(c) = self.cine() {
            // 大灯在哪个时辰点亮都一样：看的时候天已经黑了
            let hour = if self.film.time(super::film::Reel::Great).is_some() { 20.4 } else { self.sim.hour };
            return View { eye: c.eye, dir: c.dir, fov: c.fov, hour, time: self.time };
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
            eye.y += (self.me.hero.gait.phase * 2.0 * std::f32::consts::TAU).cos() * 0.02 * k + self.cam.pivot - self.me.pos.y;
        }
        // 屈膝时镜头跟着沉一点，落地有分量
        eye.y -= self.me.hero.dip() * if self.cam.third { 0.22 } else { 0.5 };
        View { eye, dir: (self.me.dir() + j * 0.25).normalize(), fov: self.cam.fov, hour: self.sim.hour, time: self.time }
    }
    pub fn render(&mut self, r: &mut Renderer) -> (View, Vec<Light>, Vec<FxInst>) {
        let v = self.view();
        // 镜头被挤到贴身时不画身体，免得糊住画面
        r.extra = if self.hidden() { vec![] } else if self.cine().is_some() || self.cam.third && self.cam.boom > 0.75 || !self.cam.third { self.me.body.clone() } else { vec![] };
        r.extra.extend_from_slice(&self.scene.crowd);
        self.fx.tier = r.tier();
        // 镜头不在自己身上时眼前不发黑
        r.dim = if self.cine().is_some() || self.cam.shot.is_some() { 0.0 } else { self.me.hero.ail.dim() };
        r.strands.retain(|s| s.id != usize::MAX);
        r.strands.extend(self.scene.cord.clone());
        r.sheets.retain(|s| s.id < usize::MAX - 16);
        r.sheets.extend(self.me.hero.canopy());
        r.reveal = (self.cam.cuts() && self.cine().is_none() && self.cam.shot.is_none()).then_some(self.me.pos);
        let mut fx = self.fx.instances(&self.sim, v.eye, v.dir);
        r.breeze.step(&self.sim, v.eye, v.dir, v.time);
        r.breeze.motes(v.eye, &mut fx);
        self.rain(&mut fx);
        self.powder(v.eye, &mut fx);
        self.drift(v.eye, &mut fx);
        self.miasma(v.eye, &mut fx);
        self.cinders(v.eye, &mut fx);
        self.plume(v.eye, &mut fx);
        r.lay(&mut self.scene.tread);
        r.air = self.clime(v.eye);
        r.scorch = self.scorch(v.eye);
        r.fall = self.golden();
        self.leaves(v.eye, &mut r.extra);
        self.crops(v.eye, &mut r.extra);
        self.reach_beam(&mut r.extra);
        r.extra.extend(self.fx.rubble.bits());
        r.extra.extend(engine::view::lure::shown(&self.sim, v.eye));
        r.extra.extend(engine::view::spout::Spouts::necks(&self.sim, v.eye));
        r.wobble = self.fx.wobble();
        r.tint = self.reach_glow();
        r.nudge = self.fx.spout.swollen();
        self.beams(&mut fx);
        self.answer(v.eye, &mut fx);
        self.glint(v.eye, &mut fx);
        self.halos(&mut fx);
        if self.me.tool == 6 && self.front.hud && !self.front.menu {
            if let Some(a) = self.aim(9.0) {
                let p = a.at + Vec3::Y * 0.05;
                fx.push(FxInst { ps: [p.x, p.y, p.z, 0.35], c: [1.2, 0.9, 0.4, 0.7], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            }
        }
        (v, self.scene.lights.clone(), fx)
    }
    /// 把当前画面连同界面存成图片（检查用）
    pub fn snap(&mut self, r: &mut Renderer, w: u32, h: u32, path: &str, input: &Input) {
        // 主菜单会拿去拍宣传画面，不写这行字
        self.front.stats = if self.mode == Mode::Title { String::new() } else { "检查截图".into() };
        r.ui.size = vec2(w as f32, h as f32);
        r.ui.scale = h as f32 / 900.0;
        let (view, l, fx) = self.render(r);
        let mut u = std::mem::replace(&mut r.ui, Ui::empty());
        self.ui(&mut u, input);
        // 图标在另一个线程里画，等它们都画好再拍
        while u.icons.waiting() {
            std::thread::sleep(std::time::Duration::from_millis(2));
            self.ui(&mut u, input);
        }
        r.ui = u;
        let d = r.shot(&self.sim, &view, &l, &fx, w, h);
        Renderer::png(path, &d, w, h);
        println!("{path} 粒子 {} 手里 {:?} 位置 {:?} 事件 {:?}", fx.len(), self.holding(), self.me.pos, self.sim.happened);
    }
}
