//! 几个大场面的镜头：醒来、桥通、矿口打开、灯座铸成、雷击、点亮灯塔。
//! 只管画面从哪看、暗不暗、放哪句曲子，不碰世界和任务。
//! 按任何一个键就跳过；一直按着方向键或左键不放，也只等一小会儿。身边有危险时不放，只响曲子。
//! 醒来的镜头要接到平时的镜头上，写在 camera.rs；点亮灯塔跟着 `Story::ending` 走，存档里也记着。
use engine::base::math::*;
use engine::view::audio::Sting;
use engine::view::render::{Extra, Light, Ui};

use super::cues::Cue;
use super::{Game, Input, Mode};
use crate::hero::{self, smooth};

/// 站在场面多远以内才切过去看（米）
const NEAR: f32 = 45.0;
/// 刚切过去的一瞬间不算玩家要跳过，免得正好在点鼠标
const GRACE: f32 = 0.25;
/// 按着不放的人最多等这么久
const HELD: f32 = 1.5;
/// 鼠标转了这么多弧度，说明想自己看了
const TURNED: f32 = 0.5;
/// 灯塔点亮：近看灯、从海上看、从岛上看各到第几秒，最后出字
pub(super) const LAMP: f32 = 3.2;
pub(super) const SEA: f32 = 6.4;
pub(super) const CARD: f32 = 9.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reel {
    Bridge,
    Gate,
    Cast,
    Bolt,
    /// 船长的船靠岸
    Ashore,
    /// 桦溪的灯架装车
    Frame,
    /// 峰顶的烽火亮了，海上的船应声来取灯轴
    Axle,
    /// 赤砂的透镜装箱
    Lens,
    /// 雾沼的灯油装车
    Oil,
    /// 烬山的大灯亮了，各处的灯火一处处跟着亮
    Great,
}
impl Reel {
    pub fn of(name: &str) -> Option<Reel> {
        Some(match name {
            "bridge" => Reel::Bridge,
            "gate" => Reel::Gate,
            "cast" => Reel::Cast,
            "bolt" => Reel::Bolt,
            "ashore" => Reel::Ashore,
            "frame" => Reel::Frame,
            "axle" => Reel::Axle,
            "lens" => Reel::Lens,
            "oil" => Reel::Oil,
            "great" => Reel::Great,
            _ => return None,
        })
    }
    fn time(self) -> f32 {
        match self {
            Reel::Bridge => 3.4,
            Reel::Gate => 3.8,
            Reel::Cast => 3.9,
            Reel::Bolt => 3.0,
            Reel::Ashore => super::harbor::END,
            Reel::Frame => 4.4,
            Reel::Axle => 5.0,
            Reel::Lens => 5.0,
            Reel::Oil => 4.4,
            Reel::Great => super::vigil::END,
        }
    }
    /// 在哪发生
    fn spot(self) -> &'static str {
        ["gap", "bars", "anvil", "hayfield", "berth", "birch_crate", "summit", "sand_crate", "marsh_crate", "great_lamp"][self as usize]
    }
}
/// 正在放的一段
pub(super) struct Play {
    reel: Reel,
    t: f32,
    /// 开始时就按着没放
    held: bool,
    turned: f32,
    /// 从哪一侧看，开始时挑好就不变
    side: f32,
    /// 开始时伤到几成
    hurt: f32,
}
impl Film {
    /// 这一段放到第几秒；没在放就是 None
    pub fn time(&self, reel: Reel) -> Option<f32> {
        // 片尾出字的时候，画面还停在大灯那一段的最后，光照样转
        let coda = self.coda.filter(|_| reel == Reel::Great).map(|(t, _)| reel.time() + t);
        self.on.as_ref().filter(|p| p.reel == reel).map(|p| p.t).or(coda)
    }
    /// 镜头和片尾都收掉。返回刚才是不是在放
    pub fn stop(&mut self) -> bool {
        self.on.take().is_some() | self.coda.take().is_some()
    }
}
#[derive(Default)]
pub(super) struct Film {
    pub on: Option<Play>,
    /// 大灯亮了以后的片尾放到第几秒，从哪一侧看
    pub coda: Option<(f32, f32)>,
    /// 上一帧做完了几件事、雷劈过没有。None 是刚进来，先不和过去比
    seen: Option<(usize, bool)>,
    /// 上一帧按着方向键或左键
    busy: bool,
}
/// 镜头：从哪、朝哪、多宽
#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub eye: Vec3,
    pub dir: Vec3,
    pub fov: f32,
}
fn shot(eye: Vec3, to: Vec3, fov: f32) -> Shot {
    Shot { eye, dir: (to - eye).normalize_or(Vec3::Z), fov }
}
/// 做完一个任务响哪一句
fn sting(quest: &str) -> Sting {
    match quest {
        "q1" => Sting::Fire,
        "q2" => Sting::Bridge,
        "q3" => Sting::Gate,
        "q4" => Sting::Cast,
        "q5" => Sting::Quench,
        "q6" | "a3" => Sting::Light,
        "s1" => Sting::Flock,
        "s2" => Sting::Soup,
        "o1" => Sting::Ashore,
        "b2" => Sting::Frame,
        "w5" => Sting::Axle,
        "d2" => Sting::Lens,
        "f1" => Sting::Oil,
        _ => Sting::Done,
    }
}
/// 铁生站在离铁砧多远
const REACH: f32 = 1.08;
/// 片尾两页字：第一页收尾，第二页名单和统计，各到第几秒
pub(super) const PAGE: f32 = 11.0;
const CODA: f32 = 26.0;
/// 抡三锤，每一锤落下的时刻
const BLOWS: [f32; 3] = [0.55, 1.25, 1.95];

impl Game {
    /// 正在放哪一段。醒来和点亮灯塔不在内
    pub fn reel(&self) -> Option<Reel> {
        self.film.on.as_ref().map(|p| p.reel)
    }
    /// 放一段，不问条件（检查画面用）
    pub fn roll(&mut self, reel: Reel) {
        if reel == Reel::Ashore {
            self.moor();
        }
        let p = self.scene_at(reel);
        let to = self.me.pos - p;
        // 从玩家对面看过去，不让玩家的后脑勺挡住；那一侧有东西挡着就换一侧
        let axis = match reel {
            Reel::Cast => Vec3::Z,
            _ => Vec3::X,
        };
        let mut side = if to.dot(axis) > 0.0 { -1.0 } else { 1.0 };
        if matches!(reel, Reel::Bridge | Reel::Cast | Reel::Frame | Reel::Lens | Reel::Oil) {
            // 从镜头前后两个位置看中间和两边，数一数有几处被挡
            let shut = |s: f32| {
                let wide = if reel == Reel::Cast { vec3(1.1, 0.0, 0.0) } else { vec3(0.0, 0.0, 6.0) };
                let see = |t: f32, x: f32| {
                    let eye = self.frame(reel, t, s).eye;
                    let d = p + Vec3::Y * 1.0 + wide * x - eye;
                    self.sim.ray(eye, d.normalize(), d.length() * 0.85).is_some()
                };
                [0.3, 2.0, 3.3].into_iter().flat_map(|t| [-1.0, 0.0, 0.5].map(|x| see(t, x))).filter(|x| *x).count()
            };
            if shut(side) > shut(-side) {
                side = -side;
            }
        }
        self.film.on = Some(Play { reel, t: 0.0, held: self.film.busy, turned: 0.0, side, hurt: self.me.state.hurt });
    }
    /// 这一段的场地中心，贴着地面或水面
    pub(super) fn scene_at(&self, reel: Reel) -> Vec3 {
        if reel == Reel::Great {
            return self.altar();
        }
        let at = self.people.spot(reel.spot()).map_or(vec2(self.me.pos.x, self.me.pos.z), |s| s.at);
        if reel == Reel::Cast {
            // 铁砧能搬走，按它现在的位置
            let iron = self.sim.lib().find("iron");
            let part = (0..self.sim.parts.len()).find(|i| {
                let p = &self.sim.parts[*i];
                p.alive && Some(p.mat) == iron && self.sim.ents[p.ent].name == "anvil" && vec2(self.sim.pos(*i).x, self.sim.pos(*i).z).distance(at) < 3.0
            });
            if let Some(i) = part {
                return self.sim.pos(i) + Vec3::Y * self.sim.parts[i].size.y.min(self.sim.parts[i].size.z);
            }
            return vec3(at.x, self.sim.ground(at.x, at.y) + 0.65, at.y);
        }
        vec3(at.x, self.sim.ground(at.x, at.y).max(0.0), at.y)
    }
    /// 正在放的往前走一点，看看要不要收。返回这一帧的按键是不是归镜头用
    pub(super) fn play_on(&mut self, i: &Input, dt: f32) -> bool {
        let holding = i.fwd != 0.0 || i.side != 0.0 || i.lmb;
        let press = holding && !self.film.busy || i.lmb_down || i.rmb_down || i.take || i.jump || i.stow || i.tool.is_some();
        self.film.busy = holding;
        let mine = self.filming();
        if let Some((t, _)) = &mut self.film.coda {
            *t += dt;
            let t = *t;
            if press && t > GRACE || holding && t > 2.5 || t > CODA || !self.fit() {
                self.film.coda = None;
                self.front.veil = self.front.veil.max(0.5);
                let (got, all) = self.tale_of_notes();
                if got < all {
                    self.say(format!("还有 {} 样反应没见过，见闻本里各留了一句线索（按 N 看）", all - got));
                }
            }
        }
        if let Some(p) = &mut self.film.on {
            let was = p.t;
            p.t += dt;
            p.held &= holding;
            p.turned += i.look.length();
            let (reel, t, side) = (p.reel, p.t, p.side);
            let cut = press && t > GRACE || p.held && t > HELD || p.turned > TURNED;
            if cut || t > reel.time() || self.me.state.hurt > p.hurt + 0.02 || !self.fit() {
                self.film.on = None;
                if reel == Reel::Ashore {
                    self.moored();
                }
                if reel == Reel::Great && self.fit() {
                    // 画面不断，直接接片尾
                    self.film.coda = Some((0.0, side));
                    self.front.veil = self.front.veil.max(if cut { 0.3 } else { 0.0 });
                } else {
                    self.front.veil = self.front.veil.max(if cut { 0.3 } else { 0.7 });
                }
            } else if reel == Reel::Cast {
                self.forge(was, t);
            } else {
                self.freight_cues(reel, was, t);
            }
        }
        mine
    }
    /// 看看刚才有没有出大事，有就切过去
    pub(super) fn direct(&mut self) {
        if self.mode != Mode::Island {
            return;
        }
        let bolt = self.story.active.contains_key("q5") || self.story.done.iter().any(|d| d == "q5");
        let now = (self.story.done.len(), bolt);
        let Some(was) = self.film.seen.replace(now) else { return };
        for k in was.0..now.0 {
            let q = self.story.done[k].clone();
            self.audio.sting(sting(&q));
            let reel = match q.as_str() {
                // 人自己翻过去、游过去也算做完，那时没有新路可看
                "q2" if self.people.linked("south", "village") => Reel::Bridge,
                "q3" if self.people.linked("village", "mine") => Reel::Gate,
                "q4" => Reel::Cast,
                "b2" if self.stack("birch_crate").is_some() => Reel::Frame,
                "w5" => Reel::Axle,
                "d2" if self.stack("sand_crate").is_some() => Reel::Lens,
                "f1" if self.stack("marsh_crate").is_some() => Reel::Oil,
                "a3" => Reel::Great,
                "o1" => {
                    self.moor();
                    Reel::Ashore
                }
                _ => continue,
            };
            self.cut_to(reel);
        }
        if now.1 && !was.1 {
            self.audio.sting(Sting::Bolt);
            self.cut_to(Reel::Bolt);
        }
    }
    fn cut_to(&mut self, reel: Reel) {
        if self.fit() && self.scene_at(reel).distance(self.me.pos) < NEAR {
            self.roll(reel);
        }
    }
    /// 现在适不适合把镜头拿走：没在说话看地图，人站得稳，身上没事，旁边没有狼
    fn fit(&self) -> bool {
        let busy = self.story.talk.is_some() || self.front.busy() || self.front.map || self.front.help || self.fainted() || self.story.ending.is_some_and(|t| t < 900.0);
        let b = &self.me.state;
        let steady = self.me.grounded && !self.me.climb && !self.me.swim;
        !busy && steady && b.burn < 0.05 && b.shock == 0.0 && b.hurt < 0.6 && !self.wild.stalks(vec2(self.me.pos.x, self.me.pos.z))
    }
    /// 结局的镜头也能跳过：直接到出字那一刻
    pub(super) fn skip_ending(&mut self, i: &Input) {
        if let Some(t) = self.story.ending.as_mut().filter(|t| **t > 0.6 && **t < CARD) {
            if i.take || i.lmb_down || i.jump {
                *t = CARD + 0.01;
            }
        }
    }
    /// 正在放一段场面，这时不听玩家的
    pub fn filming(&self) -> bool {
        self.film.on.is_some() || self.film.coda.is_some()
    }
    /// 片尾放到第几秒
    pub fn coda_at(&self) -> Option<f32> {
        self.film.coda.map(|c| c.0)
    }
    /// 画面不在玩家身上：放场面或者结局
    pub fn rolling(&self) -> bool {
        self.cine().is_some()
    }
    /// 现在画面该从哪看；None 是平时的镜头
    pub(crate) fn cine(&self) -> Option<Shot> {
        if let Some(p) = &self.film.on {
            return Some(self.frame(p.reel, p.t, p.side));
        }
        if let Some((t, side)) = self.film.coda {
            return Some(self.frame(Reel::Great, Reel::Great.time() + t, side));
        }
        let t = self.story.ending.filter(|t| *t < 900.0)?;
        let f = &self.sim.field;
        let g = f.ground(5.0, -71.0);
        let lamp = vec3(5.0, g + 6.0, -71.0);
        let ship = self.boat()?.at;
        if t < LAMP {
            // 就在灯旁边，慢慢升起来
            let k = smooth(0.0, LAMP, t);
            let a = 2.5 + 0.35 * k;
            let eye = lamp + vec3(a.sin() * 6.5, -1.6 + 1.4 * k, a.cos() * 6.5);
            return Some(shot(eye, lamp + vec3(0.0, 0.1 + 0.2 * k, 0.0), 50.0));
        }
        if t < SEA {
            // 船上的人看到的：船在前面，光在远处的岛上
            let k = (t - LAMP) / (SEA - LAMP);
            let to = (lamp - ship).normalize_or(Vec3::Z);
            let right = to.cross(Vec3::Y).normalize_or(Vec3::X);
            let eye = vec3(ship.x, 0.0, ship.z) - vec3(to.x, 0.0, to.z) * (21.0 - 2.0 * k) + right * 7.0 + Vec3::Y * 5.4;
            return Some(shot(eye, lamp.lerp(ship, 0.45) + Vec3::Y * 3.0, 34.0));
        }
        // 从岛上望过去，灯塔在近处，船在海上
        let a = 0.62 - (t - SEA).min(60.0) * 0.004;
        let mut eye = vec3(5.0 + a.sin() * 27.0, g + 6.5, -71.0 + a.cos() * 27.0);
        eye.y = eye.y.max(f.ground(eye.x, eye.z) + 2.5);
        Some(shot(eye, vec3(5.0, g + 6.5, -71.0).lerp(vec3(ship.x + 14.0, 2.0, ship.z), 0.22) + Vec3::Y * 5.5, 52.0))
    }
    fn frame(&self, reel: Reel, t: f32, side: f32) -> Shot {
        let k = smooth(0.0, reel.time(), t);
        let p = self.scene_at(reel);
        let above = |mut e: Vec3, h: f32| {
            e.y = e.y.max(self.sim.field.ground(e.x, e.z).max(0.0) + h);
            e
        };
        match reel {
            // 贴着水面从侧面看整座桥，慢慢靠近
            Reel::Bridge => {
                let eye = p + vec3(side * (15.0 - 2.5 * k), 2.4 + 0.5 * k, 4.5 - 2.0 * k);
                shot(above(eye, 0.9), p + vec3(0.0, 1.0, 0.0), 46.0)
            }
            // 穿过矿口往里走，最后看见矿坑里的东西
            Reel::Gate => {
                let mine = self.people.spot("mine").map_or(p, |s| vec3(s.at.x, self.sim.ground(s.at.x, s.at.y) + 0.8, s.at.y));
                // 门是斜着开的，正对东边走进去，两根门柱都不挡
                let e = p + Vec3::X * (5.4 - 8.4 * k) + Vec3::Y * 1.75;
                let look = (p + Vec3::Y * 1.3).lerp(mine, smooth(0.1, 0.75, t / reel.time()));
                shot(above(e, 1.5), look, 56.0)
            }
            // 铁砧边上，低低地看
            Reel::Cast => {
                let a = 0.55 - 0.45 * k;
                let l = 2.6 - 0.25 * k;
                let e = p + vec3(a.sin() * l, 0.42 + 0.1 * k, side * a.cos() * l);
                shot(above(e, 0.5), p + Vec3::Y * (0.24 - 0.04 * k), 44.0)
            }
            // 站在牧场这头，先仰着看见闪电，再落到着火的草垛上
            Reel::Bolt => {
                let e = p + vec3(-7.0 + 1.0 * k, 1.5, 10.5 - 3.0 * k);
                let drop = smooth(0.15, 1.1, t);
                shot(above(e, 1.2), p + vec3(-1.0, 5.5 - 4.9 * drop, 0.8), 58.0 - 8.0 * k)
            }
            // 绕着车慢慢转半圈，三根木料一根根放上去
            Reel::Frame => {
                let a = super::freight::CART + side * (1.15 - 0.45 * k);
                let e = p + vec3(a.sin(), 0.0, a.cos()) * (5.4 - 0.6 * k) + Vec3::Y * (1.5 + 0.5 * k);
                shot(above(e, 0.9), p + Vec3::Y * (0.95 + 0.1 * k), 46.0)
            }
            // 箱子边上，迎着光看透镜一点点放下去
            Reel::Lens => {
                let a = super::freight::CART + side * (1.30 - 0.25 * k);
                let e = p + vec3(a.sin(), 0.0, a.cos()) * (3.3 - 0.5 * k) + Vec3::Y * (1.35 + 0.25 * k);
                shot(above(e, 0.9), p + Vec3::Y * (1.05 - 0.45 * k), 44.0)
            }
            // 低低地跟着油桶上车
            Reel::Oil => {
                let a = super::freight::CART + side * (0.62 - 0.25 * k);
                let e = p + vec3(a.sin(), 0.0, a.cos()) * (4.9 - 0.6 * k) + Vec3::Y * (1.2 + 0.5 * k);
                shot(above(e, 0.8), p + Vec3::Y * 0.95, 46.0)
            }
            Reel::Great => {
                let (eye, to, fov) = self.overlook(t);
                shot(above(eye, 1.2), to, fov)
            }
            // 先看火，再越过火望到北边的海上：开头看得见天边，远远一点灯火在闪，慢慢推近
            Reel::Axle => {
                use super::freight::{SEAWARD, SEEN};
                if t < SEEN {
                    let k = t / SEEN;
                    return shot(above(p + vec3(3.4 - 0.5 * k, 1.5, 4.6 - 0.4 * k), 0.8), p + Vec3::Y * (0.9 + 0.3 * k), 50.0);
                }
                let k = smooth(SEEN, reel.time() - 1.0, t);
                let ship = self.boat().map_or(p - Vec3::Z * 300.0, |b| b.at + Vec3::Y * 12.0);
                shot(above(p + SEAWARD * 2.4 + Vec3::Y * 3.4, 3.0), ship + Vec3::Y * 62.0 * (1.0 - k), 38.0 - 28.0 * k)
            }
            // 先从岸边看船慢慢靠过来，停稳了再切到桥上，看船长走下跳板
            Reel::Ashore => {
                use super::harbor::{HEAD, MOOR};
                if t < MOOR + 0.2 {
                    let ship = self.boat().map_or(HEAD, |b| b.at);
                    let e = vec3(-17.5, 3.6, 29.0) + vec3(-1.2, 0.5, 0.4) * (t / MOOR);
                    return shot(above(e, 1.2), ship.lerp(HEAD, 0.25) + Vec3::Y * 2.6, 46.0);
                }
                let k = smooth(MOOR, reel.time(), t);
                shot(above(HEAD + vec3(3.6 - 0.8 * k, 1.5 - 0.2 * k, -4.6 + 0.3 * k), 1.2), HEAD + vec3(-0.5, 1.5 - 0.2 * k, 1.7 - 1.7 * k), 48.0 - 4.0 * k)
            }
        }
    }
    /// 黑几成：切过去、切回来时眨一下眼，不硬跳。雷击要快，不眨
    pub(super) fn blink(&self) -> f32 {
        if let Some(p) = &self.film.on {
            let open = if p.reel == Reel::Bolt { 0.0 } else { 1.0 - smooth(0.0, 0.35, p.t) };
            let change = match p.reel {
                Reel::Ashore => super::harbor::MOOR + 0.2,
                Reel::Axle => super::freight::SEEN,
                _ => -9.0,
            };
            let cut = 1.0 - ((p.t - change).abs() / 0.22).min(1.0);
            let shut = if p.reel == Reel::Great { 0.0 } else { smooth(-0.25, 0.0, p.t - p.reel.time()) };
            return open.max(cut).max(shut);
        }
        let near = |t: f32, at: f32| 1.0 - ((t - at).abs() / 0.22).min(1.0);
        match self.story.ending {
            Some(t) if t < CARD => near(t, LAMP).max(near(t, SEA)),
            _ => self.cam.waking().map_or(0.0, |k| 1.0 - smooth(0.02, 0.16, k)),
        }
    }
    /// 上下两条黑边，和怎么跳过
    pub(super) fn frame_bars(&self, u: &mut Ui) {
        let (w, h) = (u.w(), u.h());
        let coda = self.film.coda.map(|c| c.0);
        if let Some(t) = coda {
            self.coda(u, t, smooth(0.2, 1.3, t) * (1.0 - smooth(CODA - 1.0, CODA, t)));
        }
        let (k, t) = match (&self.film.on, self.story.ending) {
            _ if coda.is_some() => (1.0, coda.unwrap_or(0.0)),
            (Some(p), _) => (smooth(0.0, 0.3, p.t), p.t),
            (_, Some(t)) if t < CARD => (smooth(0.0, 0.5, t) * (1.0 - smooth(CARD - 0.6, CARD, t)), t),
            _ => return,
        };
        let b = h * 0.085 * k;
        for y in [0.0, h - b] {
            u.rect(0.0, y, w, b, 0.0, [0.0, 0.0, 0.0, 1.0]);
        }
        let s = if coda.is_some() { "按任意键继续" } else { "按任意键跳过" };
        let a = smooth(0.5, 0.9, t) * 0.75;
        let tw = u.width(s, 18.0);
        u.label(w - tw - 28.0, h - h * 0.085 * 0.5 - 11.0, 18.0, [0.90, 0.89, 0.85, a], s);
    }
    /// 醒来时的章名
    pub(super) fn chapter(&self, u: &mut Ui) {
        let Some(k) = self.cam.waking() else { return };
        let a = smooth(0.18, 0.30, k) * (1.0 - smooth(0.72, 0.86, k));
        let (w, h) = (u.w(), u.h());
        for (s, px, y, c) in [("第一章", 20.0, 0.13, [0.96, 0.94, 0.88, a]), ("灰湾的灯", 48.0, 0.17, [0.99, 0.93, 0.80, a])] {
            let tw = u.width(s, px);
            u.label(w / 2.0 - tw / 2.0 + 2.0, h * y + 2.0, px, [0.0, 0.0, 0.0, 0.5 * a], s);
            u.label(w / 2.0 - tw / 2.0, h * y, px, c, s);
        }
    }
    /// 玩家正好站在镜头和铁砧之间，这一段先不画玩家
    pub(super) fn hidden(&self) -> bool {
        // 人正好站在箱子、车停的地方，也先不画
        if let Some(p) = self.film.on.as_ref().filter(|p| matches!(p.reel, Reel::Frame | Reel::Lens | Reel::Oil)) {
            let d = self.me.pos - self.scene_at(p.reel);
            return vec2(d.x, d.z).length() < 1.5;
        }
        let Some(c) = self.film.on.as_ref().filter(|p| p.reel == Reel::Cast).and(self.cine()) else { return false };
        let to = self.scene_at(Reel::Cast) - c.eye;
        let k = ((self.me.pos - c.eye).dot(to) / to.length_squared()).clamp(-0.3, 1.0);
        let d = self.me.pos - c.eye - to * k;
        k < 0.95 && vec2(d.x, d.z).length() < 0.7
    }
    /// 场面里多出来的光：铸件映在脸上、灯塔照亮塔顶
    pub(super) fn glow(&mut self) {
        let mut l = None;
        if let Some(p) = self.film.on.as_ref().filter(|p| p.reel == Reel::Cast) {
            let hot = 1.0 - 0.75 * smooth(2.2, 3.8, p.t);
            let hit = BLOWS.iter().map(|b| if p.t > *b { (-(p.t - b) * 9.0).exp() } else { 0.0 }).sum::<f32>();
            l = Some(Light { p: self.scene_at(Reel::Cast) + Vec3::Y * 0.35, r: 5.0, c: vec3(1.7, 0.72, 0.22) * (0.9 * hot + 2.2 * hit) });
        } else if let Some((at, _)) = (self.story.ending.is_some() || self.mode == Mode::Title).then(|| self.lantern()).flatten() {
            l = Some(Light { p: at, r: 26.0, c: vec3(1.7, 1.35, 0.75) * 5.0 });
        }
        let mut own = std::mem::take(&mut self.scene.lights);
        self.trim_lights(self.cam.at, &mut own);
        self.scene.lights = own;
        for l in [self.ship_light(), self.great_light(), l].into_iter().flatten() {
            self.scene.lights.insert(0, l);
            self.scene.lights.truncate(16);
        }
    }
    /// 灯塔的灯在哪、通着电没有；塔塌了就没有
    pub(super) fn lantern(&self) -> Option<(Vec3, bool)> {
        let s = self.people.spot("beacon")?;
        let g = self.sim.ground(s.at.x, s.at.y);
        (0..self.sim.parts.len()).find_map(|i| {
            let p = &self.sim.parts[i];
            let at = self.sim.pos(i);
            (p.alive && p.lamp && vec2(at.x, at.z).distance(s.at) < s.r && at.y > g + 4.2).then_some((at, p.power > 0.0))
        })
    }
    /// 铁砧面的中心；搬走了就没有
    pub(super) fn anvil(&self) -> Option<Vec3> {
        let p = self.scene_at(Reel::Cast);
        let at = self.people.spot("anvil")?.at;
        (vec2(p.x, p.z).distance(at) < 3.0).then_some(p)
    }
    /// 铁生这时站在铁砧边抡锤：站哪、朝哪、抡到几成
    pub(super) fn smith(&self) -> Option<(Vec3, f32, f32)> {
        let p = self.film.on.as_ref().filter(|p| p.reel == Reel::Cast)?;
        let at = self.scene_at(Reel::Cast);
        let x = at.x - REACH;
        let feet = vec3(x, self.sim.ground(x, at.z), at.z);
        // 下一锤落下之前抡起来
        let next = BLOWS.iter().find(|b| p.t < **b + 0.30).copied().unwrap_or(-9.0);
        let swing = ((p.t - next) * 1.45 + 0.48).clamp(0.0, 1.0);
        Some((feet, -std::f32::consts::FRAC_PI_2, if next < 0.0 { 1.0 } else { swing }))
    }
    fn forge(&mut self, was: f32, now: f32) {
        let at = self.scene_at(Reel::Cast) + Vec3::Y * 0.06;
        for (n, _) in BLOWS.iter().enumerate().filter(|(_, b)| was < **b && now >= **b) {
            self.cue(Cue::Clang(n));
            (0..22).for_each(|_| self.fx.ember(at));
            self.fx.shake = self.fx.shake.max(0.12);
        }
    }
    /// 铁砧上的灯座：一块红铁，三锤下去变成底盘、立柱和托圈，再慢慢冷下来。
    /// 送上灯塔之前一直放在那里
    pub(super) fn casting(&self, out: &mut Vec<Extra>) {
        // 老灯接过来守着的灯，没通电也亮着
        if let Some((p, false)) = self.story.ending.and(self.lantern()) {
            out.push(Extra { kind: 2, pos: p, rot: Quat::IDENTITY, size: Vec3::splat(0.335), color: [1.0, 0.90, 0.62], look: 11, glow: 1.0, t: 20.0, wet: 0.0, char: 0.0, taper: 3.0 });
        }
        let has = |q: &str| self.story.done.iter().any(|d| d == q);
        let play = self.film.on.as_ref().filter(|p| p.reel == Reel::Cast).map(|p| p.t);
        if self.mode != Mode::Island || play.is_none() && (!has("q4") || has("q5") || self.story.active.contains_key("q5")) {
            return;
        }
        let at = self.scene_at(Reel::Cast);
        if play.is_none() && at.distance(self.cam.at) > 60.0 {
            return;
        }
        let t = play.unwrap_or(99.0);
        let n = BLOWS.iter().filter(|b| t >= **b).count();
        out.extend(hero::holder(at, n, 1050.0 - 1000.0 * smooth(2.1, 4.6, t)));
    }
}
