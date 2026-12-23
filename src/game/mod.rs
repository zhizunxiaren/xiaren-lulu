//! 一局游戏：把世界、人物、剧情、玩家和镜头接在一起，规定每一帧的先后顺序。
//! 不依赖窗口，测试里也能跑。
//!
//! - player.rs 玩家的身体和移动
//! - camera.rs 镜头和准星
//! - hands.rs  抓、扔、锤子、法杖、放置
//! - map.rs    地图、路碑和远距离移动
//! - scene.rs  把一局游戏的状态变成画面：人的身体、雨、光柱、结局镜头
//! - guide.rs  开头的引导：下一步该做什么
//! - hud.rs    界面
//! - settings.rs 设置页，和难度改了什么
//! - mood.rs   什么时候放什么音乐
pub mod camera;
mod cues;
mod guide;
mod hands;
mod hud;
mod map;
mod mood;
pub mod player;
mod scene;
pub mod settings;

use std::collections::HashSet;
use std::rc::Rc;

use engine::base::math::*;
use engine::base::meter::time;
use engine::content::lang::{Error, Program};
use engine::view::audio::Audio;
use engine::view::fx::Effects;
use engine::view::render::Light;
use engine::world::sim::{Sim, DT};

use crate::content;
use crate::people::People;
use crate::hero::Act;
use crate::save;
use crate::story::Story;
use crate::wild::Wild;
use camera::{Aim, Camera};
use cues::Cue;
use player::Player;
use scene::Scene;

pub const TOOLS: [(&str, &str); 7] = [
    ("手", "左键抓起东西　滚轮调镜头远近"),
    ("锤", "左键砸　右键挖地，按住 Shift 右键填土"),
    ("火", "按住左键喷火"),
    ("水", "按住左键喷水"),
    ("寒气", "按住左键降温"),
    ("电", "左键放电"),
    ("放置", "左键放下　右键移走　滚轮或 Tab 换物体"),
];

/// 一帧的输入；按下类字段只在按下那一帧为真
#[derive(Default, Clone)]
pub struct Input {
    pub fwd: f32,
    pub side: f32,
    pub jump: bool,
    pub run: bool,
    pub look: Vec2,
    pub wheel: f32,
    pub lmb: bool,
    pub lmb_down: bool,
    pub rmb_down: bool,
    pub tool: Option<usize>,
    pub take: bool,
    pub reset: bool,
    pub reload: bool,
    pub help: bool,
    pub tab: bool,
    pub slow: bool,
    pub later: bool,
    pub hide: bool,
    /// 看地图
    pub map: bool,
    /// 换一个任务看
    pub next: bool,
    /// 切换第一、第三人称
    pub camera: bool,
    /// 暂停菜单
    pub esc: bool,
    /// 菜单打开时的鼠标位置（像素）
    pub mouse: Vec2,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Title,
    Island,
    Lab,
}
pub(crate) struct Toast {
    pub text: String,
    pub age: f32,
    pub n: u32,
}

pub struct Game {
    // ── 这局游戏的状态 ──
    pub mode: Mode,
    pub sim: Sim,
    pub people: People,
    pub wild: Wild,
    pub story: Story,
    pub me: Player,
    pub cam: Camera,
    /// 实验场里做完的实验
    pub(crate) done: HashSet<String>,
    pub(crate) time: f32,
    /// 还没模拟的时间
    acc: f32,
    slow: bool,
    /// 上一帧按着 Shift；切换式奔跑是不是开着
    shift: bool,
    jog: bool,
    since: f32,
    pub save_path: String,
    desk: save::Desk,
    // ── 给人看和听的 ──
    pub audio: Audio,
    pub fx: Effects,
    guide: guide::Guide,
    nerves: mood::Nerves,
    scene: Scene,
    // ── 界面 ──
    pub settings: settings::Settings,
    page: settings::Page,
    pub paused: bool,
    /// 玩家选了退出
    pub quit: bool,
    pub menu: bool,
    pub map: bool,
    /// 远距离移动后画面从黑里亮起来
    veil: f32,
    /// 地图的底图，第一次打开时算
    chart: Vec<(f32, f32, f32, [f32; 4])>,
    pub help: bool,
    pub hud: bool,
    /// 放置工具选中的物体
    pub place: usize,
    pub(crate) placeable: Vec<(String, String)>,
    pub stats: String,
    pub notice: String,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) cheer: Option<(String, f32)>,
    pub(crate) errors: Vec<String>,
    pub(crate) new_ask: f32,
    reset_ask: f32,
}

fn load() -> (Rc<Program>, Vec<String>) {
    let show = |v: Vec<Error>| v.iter().map(|e| e.to_string()).collect::<Vec<_>>();
    match content::compile(&content::sources()) {
        Ok(p) => match p.scene("lab").and_then(|_| p.scene("island")) {
            Ok(_) => (Rc::new(p), vec![]),
            Err(e) => (Rc::new(builtin()), show(vec![e])),
        },
        Err(e) => (Rc::new(builtin()), show(e)),
    }
}
fn builtin() -> Program {
    content::compile(&content::builtin()).unwrap_or_else(|_| panic!("内置内容无法编译"))
}

/// 住进一个世界的人：实验场里没有人
fn settle(sim: &mut Sim) -> People {
    if sim.land == "lab" { People::default() } else { People::new(sim) }
}

impl Game {
    /// 从主菜单开始，背景是小岛
    pub fn new(sound: bool) -> Game {
        Game::open(sound, "island")
    }
    /// 直接进实验场（检查脚本和测试用）
    pub fn lab(sound: bool) -> Game {
        let mut g = Game::open(sound, "lab");
        g.mode = Mode::Lab;
        g.story = Story::new(true);
        g
    }
    fn open(sound: bool, land: &str) -> Game {
        let (pg, errors) = load();
        let mut sim = Sim::world(pg, land);
        let mut g = Game {
            mode: Mode::Title,
            people: settle(&mut sim),
            wild: Wild::new(&sim),
            sim,
            story: Story::new(false),
            me: Player::new(Vec3::ZERO),
            cam: Camera::new(true),
            done: HashSet::new(),
            time: 0.0,
            acc: 0.0,
            slow: false,
            shift: false,
            jog: false,
            since: 0.0,
            save_path: "save/island.sav".into(),
            desk: Default::default(),
            audio: Audio::new(sound),
            fx: Effects::new(),
            guide: Default::default(),
            nerves: Default::default(),
            scene: Scene::default(),
            settings: Default::default(),
            page: Default::default(),
            paused: false,
            quit: false,
            menu: false,
            map: false,
            veil: 0.0,
            chart: vec![],
            help: false,
            hud: true,
            place: 0,
            placeable: vec![],
            stats: String::new(),
            notice: String::new(),
            toasts: vec![],
            cheer: None,
            errors,
            new_ask: 0.0,
            reset_ask: 0.0,
        };
        g.enter();
        g
    }
    fn enter(&mut self) {
        let pg = &self.sim.pg;
        self.placeable = pg.order.iter().map(|n| (n.clone(), pg.assets[n].title.clone())).collect();
        self.place = self.placeable.iter().position(|a| a.0 == "crate").unwrap_or(0);
        let (x, z) = if self.sim.land == "lab" { (0.0, 1.5) } else { (-1.0, 65.5) };
        self.me = Player::new(vec3(x, self.sim.ground(x, z) + 0.95, z));
        self.sim.focus = self.me.pos;
        self.fx = Effects::new();
        self.guide = Default::default();
        self.nerves = Default::default();
        self.apply_settings();
        self.cam.open(false);
        self.scene = Scene::new(&self.people);
        self.menu = false;
        self.map = false;
        self.paused = false;
        self.toasts.clear();
        self.cheer = None;
        self.since = 0.0;
        self.time = 0.0;
        self.cam.pivot = self.me.pos.y;
        self.aim_camera();
    }
    // ───────────── 模式切换 ─────────────
    /// 换成一个新建的世界，和住在里面的人
    fn load_world(&mut self, pg: Rc<Program>, land: &str) {
        self.sim = Sim::world(pg, land);
        self.people = settle(&mut self.sim);
        self.wild = Wild::new(&self.sim);
    }
    pub fn start_new(&mut self) {
        self.load_world(self.sim.pg.clone(), "island");
        self.sim.hour = 8.5;
        self.story = Story::new(false);
        self.mode = Mode::Island;
        self.enter();
        self.sim.arrive(self.me.pos);
        // 先绕着主角看一圈，再落到背后；同时有人招呼
        self.cam.open(true);
        self.aim_camera();
        let pg = self.sim.pg.clone();
        for q in pg.defs("quest") {
            self.story.run(&mut self.sim, &mut self.people, q.str("open"));
        }
    }
    pub fn start_lab(&mut self) {
        self.load_world(self.sim.pg.clone(), "lab");
        self.story = Story::new(true);
        self.mode = Mode::Lab;
        self.enter();
    }
    pub fn to_title(&mut self) {
        self.save_now();
        self.to_title_unsaved();
    }
    /// 不存档，直接回主菜单
    pub fn to_title_unsaved(&mut self) {
        if self.sim.land != "island" {
            self.load_world(self.sim.pg.clone(), "island");
        }
        self.enter();
        self.mode = Mode::Title;
    }
    pub fn has_save(&self) -> bool {
        std::path::Path::new(&self.save_path).is_file()
    }
    pub fn resume(&mut self) {
        let _ = self.desk.finish();
        let d = std::fs::read(&self.save_path);
        // 旧存档读进来以后会存成新格式，先留一份原样的
        if d.as_ref().is_ok_and(|d| save::is_old(d)) {
            let _ = std::fs::copy(&self.save_path, format!("{}.old", self.save_path));
        }
        let r = d.map_err(|e| e.to_string()).and_then(|d| save::unpack(self.sim.pg.clone(), d));
        match r {
            Ok((sim, people, wild, story, p)) => {
                (self.sim, self.people, self.wild, self.story) = (sim, people, wild, story);
                self.enter();
                self.mode = Mode::Island;
                (self.me.pos, self.me.yaw, self.me.pitch) = (p.pos, p.yaw, p.pitch);
                self.me.tool = if self.story.tools.get(p.tool) == Some(&true) { p.tool } else { 0 };
                self.sim.focus = self.me.pos;
                self.cam.pivot = self.me.pos.y;
                self.me.hero.yaw = self.me.yaw;
                self.aim_camera();
                self.say("已读取存档");
            }
            Err(e) => self.say(format!("存档读不出来：{e}")),
        }
    }
    /// 立即存档，写完才回来；只有剧情模式需要存
    pub fn save_now(&mut self) {
        self.save_soon();
        self.saved(true);
    }
    /// 玩到一半自动存的：内容这时定下，写文件放在后台
    fn save_soon(&mut self) {
        if self.mode != Mode::Island {
            return;
        }
        self.since = 0.0;
        let mut p = save::Player { pos: self.me.pos, yaw: self.me.yaw, pitch: self.me.pitch, tool: self.me.tool };
        let d = save::pack(&mut self.sim, &mut self.people, &mut self.wild, &mut self.story, &mut p);
        if let Err(e) = self.desk.send(&self.save_path, d) {
            self.say(format!("存档没写成：{e}"));
        }
    }
    fn saved(&mut self, wait: bool) {
        if let Err(e) = if wait { self.desk.finish() } else { self.desk.check() } {
            self.say(format!("存档没写成：{e}"));
        }
    }
    /// 需要鼠标指针的界面打开着
    pub fn free(&self) -> bool {
        self.mode == Mode::Title || self.menu || self.map || self.paused
    }
    /// 剧情模式里眼前能说话的人
    pub fn facing(&self) -> Option<usize> {
        if self.mode != Mode::Island || self.story.talk.is_some() {
            return None;
        }
        let d = self.me.dir();
        let flat = vec2(d.x, d.z).normalize_or(Vec2::Y);
        let score = |k: usize| {
            let v = self.people.npcs[k].pos - self.me.pos;
            let l = vec2(v.x, v.z).length();
            (l < 3.0 && v.y.abs() < 1.8 && (l < 0.9 || vec2(v.x, v.z).dot(flat) > l * 0.55)).then_some(l)
        };
        (0..self.people.npcs.len()).filter_map(|k| Some((k, score(k)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
    }
    pub fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        if let Some(t) = self.toasts.iter_mut().find(|t| t.text == s && t.age < 5.0) {
            t.n += 1;
            t.age = t.age.min(0.4);
            return;
        }
        self.toasts.push(Toast { text: s, age: 0.0, n: 1 });
        if self.toasts.len() > 6 {
            self.toasts.remove(0);
        }
    }
    pub fn update(&mut self, i: &Input, dt: f32) {
        let dt = dt.min(0.1);
        self.time += dt;
        self.me.swing += dt * 2.6;
        self.me.zap -= dt;
        self.reset_ask -= dt;
        self.new_ask -= dt;
        self.veil -= dt * 1.6;
        self.toasts.iter_mut().for_each(|t| t.age += dt);
        self.toasts.retain(|t| t.age < 6.0);
        if i.esc && self.page.open {
            self.page.open = false;
            return;
        }
        if self.mode == Mode::Title {
            self.audio.music(self.tune());
            return self.backdrop(dt);
        }
        if i.esc {
            if self.map {
                self.map = false;
            } else if self.menu {
                self.menu = false;
            } else if self.help {
                self.help = false;
            } else {
                self.paused = !self.paused;
                self.save_now();
            }
        }
        if self.paused {
            return;
        }
        let lab = self.mode == Mode::Lab;
        self.sim.hour = (self.sim.hour + dt / if lab { 100.0 } else { 150.0 }) % 24.0;
        if i.map {
            self.map = !self.map && self.can_map();
        }
        if i.next && !lab {
            match self.story.next_focus(&mut self.sim) {
                Some(t) if !self.story.others(&self.sim).is_empty() => self.say(format!("现在看：{t}")),
                _ => self.say("手上只有这一件事"),
            }
            self.guide.hurry();
        }
        if i.help {
            self.help = !self.help;
        }
        if i.hide {
            self.hud = !self.hud;
        }
        if i.camera {
            self.cam.third = !self.cam.third;
        }
        if i.slow {
            self.slow = !self.slow;
            self.say(if self.slow { "慢动作" } else { "正常速度" });
        }
        if i.later && lab {
            self.sim.hour = (self.sim.hour + 3.0) % 24.0;
        }
        if lab && (i.reload || i.reset && self.reset_ask > 0.0) {
            if i.reload {
                let (pg, e) = load();
                self.errors = e;
                self.load_world(pg, "lab");
            } else {
                self.load_world(self.sim.pg.clone(), "lab");
            }
            self.enter();
            self.say(if i.reload { "已重新载入 content 文件夹" } else { "实验场已复原" });
        } else if i.reset && lab {
            self.reset_ask = 2.5;
            self.say("再按一次 R，复原整个实验场");
        }
        if i.tab && self.story.tools[6] {
            self.menu = !self.menu;
            self.me.held = None;
        }
        if let Some(t) = i.tool.filter(|t| !self.story.tools[*t]) {
            if t != 6 {
                self.say(format!("法杖的“{}”还没有苏醒", TOOLS[t].0));
            }
        }
        if let Some(t) = i.tool.filter(|t| self.story.tools[*t]) {
            if t != self.me.tool {
                self.me.held = None;
            }
            self.me.tool = t;
            self.menu = false;
        }
        let idle = Input::default();
        // 说话时站着不动，E 或左键看下一句
        let talking = self.story.talk.as_ref().map(|t| t.npc);
        let ended = self.story.ending.is_some_and(|t| t > 9.0 && t < 900.0);
        if ended && (i.take || i.lmb_down) {
            self.story.ending = Some(1000.0);
            self.story.tools[6] = true;
        } else if talking.is_some() {
            if i.take || i.lmb_down {
                self.story.next_line(&mut self.sim, &mut self.people);
            }
        } else if let (true, Some(k)) = (i.take && !self.menu, self.facing()) {
            self.story.talk_to(&mut self.sim, &mut self.people, k);
        }
        if let Some(k) = talking {
            // 镜头慢慢转向说话的人
            let d = self.people.npcs[k].pos + Vec3::Y * 0.4 - self.me.eye();
            let t = std::f32::consts::TAU;
            let a = ((-d.x).atan2(-d.z) - self.me.yaw + t / 2.0).rem_euclid(t) - t / 2.0;
            let k = 1.0 - (-dt * 5.0f32).exp();
            self.me.yaw += a * k;
            self.me.pitch += (-0.14 - self.me.pitch) * k;
        }
        let i = if self.menu || self.map || ended || self.cine().is_some() || talking.is_some() || self.story.talk.is_some() { &idle } else { i };
        let held = Input { run: self.running(i), look: i.look * vec2(1.0, if self.settings.invert { -1.0 } else { 1.0 }), ..i.clone() };
        let i = &held;
        self.zoom(i);
        self.me.yaw -= i.look.x;
        self.me.pitch = (self.me.pitch - i.look.y).clamp(-1.54, 1.54);
        self.me.using -= dt;
        self.check_held();
        if (1..=5).contains(&self.me.tool) && (i.lmb || i.lmb_down) || self.me.strike {
            self.me.using = 0.25;
        }
        self.cam.trail(&mut self.me, &self.sim, i, dt);
        self.advise(i, dt);
        time("·走", || self.walk(i, dt));
        time("·用工具", || self.use_tool(i));
        let jet = (i.lmb && (2..=4).contains(&self.me.tool) && self.me.hero.ready(self.me.yaw)).then(|| self.me.tool - 2);
        if let Some(k) = jet {
            let reach = [7.0, 9.0, 8.0][k];
            let to = self.aim(reach).map_or(self.cam.origin(&self.me) + self.me.dir() * reach, |a| a.at);
            let from = self.muzzle();
            self.fx.jet(k, from, to, dt);
        }
        let sprint = i.run && self.me.grounded && vec2(self.me.vel.x, self.me.vel.z).length() > 4.5;
        let fov = if sprint { 66.0 } else { 60.0 };
        self.cam.fov += (fov - self.cam.fov) * (1.0 - (-6.0 * dt).exp());
        let fdt = dt * if self.slow { 0.2 } else { 1.0 };
        self.acc += fdt;
        let mut n = 0;
        while self.acc >= DT {
            self.acc -= DT;
            n += 1;
            if n > 3 {
                // 电脑跟不上时放慢世界，不丢步
                self.acc = 0.0;
                break;
            }
            self.carry();
            if let Some(k) = jet {
                if let Some(a) = self.aim([7.0, 9.0, 8.0][k]) {
                    match k {
                        0 => self.sim.tool_fire(a.at, DT),
                        1 => self.sim.tool_water(a.at, self.me.dir(), DT),
                        _ => self.sim.tool_cold(a.at, DT),
                    }
                }
            }
            self.sim.focus = self.me.pos;
            let now = self.me.held.as_ref().map(|h| self.sim.parts[h.part].body);
            self.sim.hold(now);
            self.step_world();
            self.check_held();
        }
        self.between(fdt);
        let act = self.act();
        let f = &self.sim.field;
        self.me.body = self.me.hero.build(&act, |x, z| f.ground(x, z), !self.cam.third);
        time("·人偶", || self.bodies(dt));
        let (eye, right) = (self.me.eye(), self.me.right());
        self.fx.consume(&mut self.sim, &self.audio, eye, right);
        let (l, loud) = time("·粒子", || self.fx.update(&self.sim, fdt, self.time, eye));
        self.scene.lights = l;
        // 火把本身也照明
        if self.me.tool == 2 && !self.menu {
            self.scene.lights.insert(0, Light { p: self.muzzle(), r: 9.0, c: vec3(1.7, 0.85, 0.32) * 1.5 });
            self.scene.lights.truncate(16);
        }
        self.shelter();
        time("·听", || self.listen(eye, right, loud, jet));
        for s in std::mem::take(&mut self.sim.log) {
            self.say(s);
        }
        if !lab {
            time("·剧情", || self.tell(dt));
        }
        let pg = self.sim.pg.clone();
        for e in pg.defs("experiment").filter(|_| lab) {
            if !self.done.contains(&e.name) && e.str("when").split(',').any(|w| self.sim.happened.contains(w.trim())) {
                self.done.insert(e.name.clone());
                self.cheer = Some((format!("实验完成：{}", e.title), 0.0));
                self.cue(Cue::Done);
            }
        }
        if let Some(c) = &mut self.cheer {
            c.1 += dt;
        }
        self.cheer.take_if(|c| c.1 > 4.0);
    }

    /// 画面走到两步之间的哪里。一帧就走满一步的时候直接画最新的，不多等
    fn between(&mut self, dt: f32) {
        self.sim.blend = if dt > DT * 0.97 { 1.0 } else { (self.acc / DT).clamp(0.0, 1.0) };
    }
    /// 世界走一步，然后人走一步
    fn step_world(&mut self) {
        self.sim.step();
        time("·村民", || self.people.step(&mut self.sim));
        if self.mode != Mode::Island {
            return;
        }
        if self.sim.ticks % 30 == 7 {
            let keep: Vec<Vec2> = self.people.spots.iter().filter(|s| s.way).map(|s| s.at).chain([Vec2::ZERO]).collect();
            time("·动物", || self.wild.populate(&mut self.sim, &keep));
            self.explore();
        }
        let torch = self.me.tool == 2 && self.me.held.is_none();
        let still = vec2(self.me.vel.x, self.me.vel.z).length() < 2.0;
        time("·动物", || self.wild.step(&mut self.sim, torch, still));
        if let Some(d) = self.wild.bite.take() {
            self.fx.push += d * 5.0 + Vec3::Y * 2.2;
            self.fx.shake = self.fx.shake.max(0.5);
            self.me.held = None;
            self.say("被狼撞开了！狼怕火，把火杖举在手里");
        }
    }
    /// 现在算不算在跑。设成“按一下切换”时，松开方向键就停
    fn running(&mut self, i: &Input) -> bool {
        let press = i.run && !self.shift;
        self.shift = i.run;
        if !self.settings.toggle_run {
            return i.run;
        }
        let moving = i.fwd != 0.0 || i.side != 0.0;
        self.jog = moving && self.jog != press;
        self.jog
    }
    /// 滚轮调镜头远近；手里拿着东西时推远收近，放置时换物体
    fn zoom(&mut self, i: &Input) {
        if i.wheel == 0.0 || !self.cam.third || self.me.held.is_some() || self.me.tool == 6 {
            return;
        }
        self.settings.zoom = (self.settings.zoom * 0.88f32.powf(i.wheel)).clamp(camera::ZOOMS.0, camera::ZOOMS.1);
        self.keep_settings();
    }
    fn walk(&mut self, i: &Input, dt: f32) {
        let shove = std::mem::take(&mut self.fx.push);
        self.feel(shove.length(), dt);
        self.audio.music(self.tune());
        self.me.walk(&mut self.sim, &self.people, i, shove, dt);
        self.cam.follow(&self.me, &self.sim, self.story.talk.is_some(), dt);
        let act = self.act();
        self.me.hero.update(&act, dt);
        self.footfall();
    }
    fn act(&self) -> Act {
        let target = self.aim(12.0).map_or(self.cam.origin(&self.me) + self.me.dir() * 12.0, |a| a.at);
        self.me.act(&self.sim, target)
    }
    /// 准星指着的部件、地面或液面
    pub(crate) fn aim(&self, max: f32) -> Option<Aim> {
        self.cam.aim(&self.me, &self.sim, max)
    }
    /// 立即把镜头放到位
    pub fn aim_camera(&mut self) {
        self.cam.follow(&self.me, &self.sim, self.story.talk.is_some(), 0.0);
    }
    pub fn target(&self) -> Option<(Vec3, Vec<String>)> {
        self.aim(3.4).map(|a| (a.at, a.part.map(|p| self.sim.describe(p)).unwrap_or_default()))
    }
    pub fn holding(&self) -> Option<Vec3> {
        self.me.held.as_ref().map(|h| self.sim.pos(h.part))
    }
    /// 手里拿着的部件
    pub fn held_part(&self) -> Option<usize> {
        self.me.held.as_ref().map(|h| h.part)
    }
    /// 推进剧情，隔一阵自动存一次
    fn tell(&mut self, dt: f32) {
        let done = self.story.done.len();
        self.story.update(&mut self.sim, &mut self.people, dt);
        self.since += dt;
        if self.cheer.is_none() && !self.story.cheer.is_empty() {
            self.cheer = Some((self.story.cheer.remove(0), 0.0));
            self.cue(Cue::Done);
        }
        if self.story.done.len() != done || self.since > 90.0 && self.story.talk.is_none() {
            time("·存档", || self.save_soon());
        }
        self.saved(false);
    }
}
