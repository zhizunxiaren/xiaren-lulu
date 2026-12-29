//! 一局游戏：把世界、人物、剧情、玩家和镜头接在一起，规定每一帧的先后顺序。
//! 不依赖窗口，测试里也能跑。
//!
//! - player.rs 玩家的身体和移动
//! - camera.rs 镜头和准星
//! - hands.rs  抓、扔、锤子、法杖、放置
//! - life.rs   受伤、歇息、昏倒和醒来
//! - pack.rs   背包：收、取、放下
//! - craft.rs  把两件东西绑成一件，挥动自己做的工具
//! - rope.rs   绑绳子、解绳子
//! - reach.rs  隔空手：远远地抓起、转动、粘合、拆开
//! - map.rs    地图、路碑和远距离移动
//! - scene.rs  把一局游戏的状态变成画面：人的身体、雨、光柱、结局镜头
//! - guide.rs  开头的引导：下一步该做什么
//! - hud.rs    界面
//! - settings.rs 设置页，和难度改了什么
//! - renew.rs  内容文件改了，世界原地更新
//! - mood.rs   什么时候放什么音乐
//! - film.rs   几个大场面的镜头，随时能跳过
//! - folk.rs   村民闲着时手上在做什么
//! - clime.rs  桦溪和白牙山各自的光线、落叶、飘雪和音乐
//! - freight.rs 各章交的货：装车、摆在装箱处、船来应一声
//! - harbor.rs 船长的船：绕过岛来，靠上栈桥
//! - fete.rs   灯塔点亮以后岛上的灯、小旗和船
pub mod badge;
mod brief;
mod climb;
pub mod feel;
mod pad;
pub mod camera;
mod craft;
mod crops;
mod cues;
mod fete;
mod harbor;
mod freight;
mod clime;
mod vigil;
pub mod film;
mod folk;
mod fly;
pub mod gm;
mod guide;
mod hands;
mod hud;
mod journal;
pub mod keys;
pub mod life;
mod lay;
mod line;
mod load;
mod map;
mod mood;
mod pack;
mod reach;
mod renew;
pub mod player;
pub mod tune;
pub mod rope;
mod scene;
mod steer;
mod skin;
pub mod settings;

use std::collections::HashSet;
use std::sync::Arc;

use engine::base::math::*;
use engine::base::meter::time;
use engine::content::lang::Program;
use engine::view::audio::Audio;
use engine::view::fx::Effects;
use engine::view::render::Light;
use engine::world::sim::{Sim, DT};

use crate::content;
use crate::people::People;
use crate::body::Pang;
use crate::hero::{Act, Deed};
use crate::save;
use crate::story::Story;
pub use load::Goal;
pub use renew::QUIET;
use crate::wild::Wild;
use camera::{Aim, Camera};
use cues::Cue;
use player::Player;
use scene::Scene;

pub const TOOLS: [(&str, &str); 7] = [
    ("手", "左键抓起东西　滚轮调镜头远近"),
    ("旧锤", "左键砸　右键挖地，按住不放就一直抡　按住 Shift 右键填土"),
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
    /// 右键按着没放
    pub rmb: bool,
    pub rmb_down: bool,
    pub tool: Option<usize>,
    pub take: bool,
    /// 收进背包
    pub stow: bool,
    /// 打开、关上背包
    pub bag: bool,
    /// 打开、合上见闻本
    pub notes: bool,
    /// 系绳子、解绳子
    pub tie: bool,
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
    /// 把现场写成一份文字
    pub brief: bool,
    /// 切换第一、第三人称
    pub camera: bool,
    /// 镜头转回身后
    pub center: bool,
    /// 打开、收起隔空手
    pub reach: bool,
    /// 暂停菜单
    pub esc: bool,
    /// 打开、关上 GM 控制台
    pub gm: bool,
    /// 控制台开着时敲的字；回车、退格、Tab 也在里面
    pub typed: String,
    /// 换键页等着的时候按下的那个键，名字见 keys.rs
    pub key: Option<String>,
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
    pub rope: rope::Rope,
    reach: reach::Reach,
    /// 手感的数值
    pub feel: feel::Feel,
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
    /// 上次没存成是为什么；已经为这个拦过一次要走的人
    unsaved: Option<String>,
    warned: bool,
    pub save_path: String,
    /// 正在玩的是选章节进来的那一份
    pub apart: bool,
    desk: save::Desk,
    /// 正在后台建、还没进去的世界
    coming: Option<load::Coming>,
    /// 盯着内容文件的人，和他送来的新内容
    news: renew::News,
    diary: brief::Diary,
    // ── 给人看和听的 ──
    pub audio: Audio,
    pub fx: Effects,
    guide: guide::Guide,
    nerves: mood::Nerves,
    film: film::Film,
    fete: fete::Fete,
    harbor: harbor::Harbor,
    freight: freight::Freight,
    pub land: clime::Land,
    scene: Scene,
    // ── 界面 ──
    pub settings: settings::Settings,
    page: settings::Page,
    keypage: keys::Page,
    pads: pad::Hold,
    pub paused: bool,
    /// 玩家选了退出
    pub quit: bool,
    pub menu: bool,
    /// 正看着背包里
    pub packing: bool,
    /// 打开的是见闻本，不是背包；看到第几页；上次看时发生过几件事、记了哪几条
    pub reading: bool,
    leaf: usize,
    told: Option<(usize, Vec<String>)>,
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
    /// 主菜单里打开了选章节那一页
    pub picking: bool,
    /// GM 控制台
    pub gm: gm::Gm,
    reset_ask: f32,
    /// 外面的程序叫世界停住，好慢慢看。内容改了照样换上
    pub still: bool,
    /// 改过的画面程序换上几次了（没换成的也算），和现在有什么错
    pub shades: (u32, Vec<String>),
}

fn load() -> (Arc<Program>, Vec<String>) {
    let show = renew::show;
    match tune::compile(&content::sources(), &Default::default()) {
        Ok(p) => match p.scene("lab").and_then(|_| p.scene("island")) {
            Ok(_) => (Arc::new(p), vec![]),
            Err(e) => (Arc::new(builtin()), show(vec![e])),
        },
        Err(e) => (Arc::new(builtin()), show(e)),
    }
}
fn builtin() -> Program {
    content::compile(&content::builtin()).unwrap_or_else(|_| panic!("内置内容无法编译"))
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
        // 实验场里什么都能试，背上就有滑翔布
        g.sim.happened.insert(crate::story::GLIDE.into());
        g
    }
    fn open(sound: bool, land: &str) -> Game {
        let (pg, errors) = load();
        let mut sim = Sim::world(pg, land);
        let people = load::people_of(&mut sim);
        load::warm(&mut sim);
        let mut g = Game {
            mode: Mode::Title,
            people,
            wild: Wild::new(&sim),
            sim,
            story: Story::new(false),
            me: Player::new(Vec3::ZERO),
            cam: Camera::new(true),
            rope: Default::default(),
            reach: Default::default(),
            feel: Default::default(),
            done: HashSet::new(),
            time: 0.0,
            acc: 0.0,
            slow: false,
            shift: false,
            jog: false,
            since: 0.0,
            unsaved: None,
            warned: false,
            save_path: "save/island.sav".into(),
            apart: false,
            picking: false,
            gm: Default::default(),
            desk: Default::default(),
            coming: None,
            news: Default::default(),
            diary: Default::default(),
            audio: Audio::new(sound),
            fx: Effects::new(),
            guide: Default::default(),
            nerves: Default::default(),
            film: Default::default(),
            fete: Default::default(),
            harbor: Default::default(),
            freight: Default::default(),
            land: Default::default(),
            scene: Scene::default(),
            settings: Default::default(),
            page: Default::default(),
            keypage: Default::default(),
            pads: Default::default(),
            paused: false,
            quit: false,
            menu: false,
            packing: false,
            reading: false,
            leaf: 0,
            told: None,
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
            still: false,
            shades: Default::default(),
        };
        g.enter();
        g
    }
    fn enter(&mut self) {
        self.place = usize::MAX;
        self.stock();
        self.me = Player::new(load::door(&self.sim));
        self.sim.focus = self.me.pos;
        self.fx = Effects::new();
        self.guide = Default::default();
        self.rope = Default::default();
        self.reach = Default::default();
        self.nerves = Default::default();
        self.film = Default::default();
        self.fete = Default::default();
        self.gm = Default::default();
        self.apply_settings();
        self.cam.open(false);
        self.scene = Scene::new(&self.people);
        self.menu = false;
        self.told = None;
        self.packing = false;
        self.map = false;
        self.paused = false;
        self.still = false;
        self.toasts.clear();
        self.diary = Default::default();
        self.cheer = None;
        self.since = 0.0;
        self.time = 0.0;
        self.cam.pivot = self.me.pos.y;
        self.aim_camera();
    }
    /// 放置工具能放的东西；选着的那样还在就接着选着
    fn stock(&mut self) {
        // 内容查过才会用到这里，读得出来
        self.feel = tune::read(&self.sim.pg).unwrap_or_default();
        let pg = &self.sim.pg;
        let now = self.placeable.get(self.place).map_or("crate".into(), |a| a.0.clone());
        self.placeable = pg.order.iter().map(|n| (n.clone(), pg.assets[n].title.clone())).collect();
        self.place = self.placeable.iter().position(|a| a.0 == now).unwrap_or(0);
    }
    // ───────────── 模式切换 ─────────────
    /// 换成一个新建的世界，和住在里面的人
    fn load_world(&mut self, pg: Arc<Program>, land: &str) {
        self.sim = Sim::world(pg, land);
        self.people = load::people_of(&mut self.sim);
        self.wild = Wild::new(&self.sim);
    }
    pub fn start_new(&mut self) {
        self.go(Goal::New);
    }
    /// 从第几章开头玩起，从 0 数
    pub fn start_chapter(&mut self, k: usize) {
        self.go(Goal::Chapter(k));
    }
    pub fn start_lab(&mut self) {
        self.go(Goal::Lab);
    }
    pub fn to_title(&mut self) {
        if self.leave() {
            self.to_title_unsaved();
        }
    }
    /// 存好再走。没存成就先留下，把原因摆在暂停菜单里；再走一次才真的走
    pub fn leave(&mut self) -> bool {
        self.save_now();
        let stuck = self.mode == Mode::Island && !self.gm.used && self.unsaved.is_some();
        let go = !stuck || self.warned;
        self.warned = stuck;
        self.paused |= !go;
        go
    }
    /// 上次没存成是为什么；要走的话再点一次
    pub(crate) fn unsaved(&self) -> Option<String> {
        let why = self.unsaved.as_ref()?;
        Some(format!("存档没写成：{why}{}", if self.warned { "。再点一次就不存，直接走" } else { "" }))
    }
    /// 程序要停了，告诉玩家进度怎么样
    pub fn fate(&self) -> String {
        match &self.unsaved {
            _ if self.mode != Mode::Island => String::new(),
            _ if self.gm.used => "用过 GM 指令的这一局不存档。".into(),
            None => "进度已经存好，重新打开游戏，选“继续”就能接着玩。".into(),
            Some(why) => format!("进度没能存下来：{why}。"),
        }
    }
    /// 同上，但这次没有存，只有以前自动存的
    pub fn fate_unsaved(&mut self) -> String {
        let _ = self.desk.finish();
        if self.mode != Mode::Island || self.gm.used {
            return self.fate();
        }
        format!("最近一次自动存档在 {:.0} 秒以前，重新打开游戏，选“继续”就从那里接着玩。", self.since)
    }
    /// 不存档，直接回主菜单
    pub fn to_title_unsaved(&mut self) {
        if self.sim.land != "island" {
            return self.go(Goal::Title);
        }
        self.enter();
        self.mode = Mode::Title;
    }
    pub fn has_save(&self) -> bool {
        std::path::Path::new(&self.file(false)).is_file()
    }
    /// 有上次选章节玩到一半的存档
    pub fn has_apart(&self) -> bool {
        std::path::Path::new(&self.file(true)).is_file()
    }
    pub fn resume(&mut self) {
        self.go_on(false);
    }
    /// 接着玩：自己的进度，或者上次选的章节
    pub fn go_on(&mut self, apart: bool) {
        self.go(if apart { Goal::Again } else { Goal::Resume });
    }
    /// 立即存档，写完才回来；只有剧情模式需要存
    pub fn save_now(&mut self) {
        self.save_soon();
        self.saved(true);
    }
    /// 玩到一半自动存的：内容这时定下，整理成字节、写文件放在后台
    fn save_soon(&mut self) {
        // 用过 GM 指令的这一局不写，免得盖掉正经玩的进度
        if self.mode != Mode::Island || self.gm.used {
            return;
        }
        // 上一份的结果先问清楚，不然它没写成，这一份也跟着不写了
        self.saved(true);
        self.since = 0.0;
        // 拽着的那根是临时的，不写进存档；左键还按着，下一帧又攥住
        self.rope.ease(&mut self.sim);
        // 正吊在半空的，记成站在脚下的地上，读档不会从天上掉下来
        let pos = if self.me.hoisted() { self.me.pos - Vec3::Y * self.hoist().map_or(0.0, |h| h.0.max(0.0)) } else { self.me.pos };
        let line = self.park();
        let mut p = save::Player { pos, yaw: self.me.yaw, pitch: self.me.pitch, tool: self.me.tool, state: self.me.state, fed: self.me.fed, rest: self.me.life.rest, bag: std::mem::take(&mut self.me.bag), left: std::mem::take(&mut self.me.left) };
        let d = save::draft(&mut self.sim, &mut self.people, &mut self.wild, &mut self.story, &mut p);
        (self.me.bag, self.me.left) = (p.bag, p.left);
        self.unpark(line);
        if let Err(e) = self.desk.send(&self.file(self.apart), move || d.done()) {
            self.spoilt(e);
        }
    }
    fn saved(&mut self, wait: bool) {
        let had = self.desk.busy();
        match if wait { self.desk.finish() } else { self.desk.check() } {
            Err(e) => self.spoilt(e),
            Ok(()) if had && !self.desk.busy() => (self.unsaved, self.warned) = (None, false),
            _ => {}
        }
    }
    /// 没存成：说原因，半分钟以后再试
    fn spoilt(&mut self, e: std::io::Error) {
        let why = save::plain(&e);
        self.say(format!("存档没写成：{why}"));
        self.unsaved = Some(why);
        self.since = 60.0;
    }
    /// 需要鼠标指针的界面打开着
    pub fn free(&self) -> bool {
        self.mode == Mode::Title || self.menu || self.packing || self.map || self.paused || self.gm.open
    }
    /// 剧情模式里眼前能说话的人
    pub fn facing(&self) -> Option<usize> {
        if self.mode != Mode::Island || self.story.talk.is_some() {
            return None;
        }
        let armed = self.wielding();
        let d = self.me.dir();
        let flat = vec2(d.x, d.z).normalize_or(Vec2::Y);
        // 有任务等着说的那个，远近不算数：两个人排成一条线，准星分不出是谁，要找的多半是他
        let who = self.story.focus(&self.sim).filter(|f| f.1 == crate::story::Stage::Open).map(|f| f.0.str("who"));
        let score = |k: usize| {
            let v = self.people.npcs[k].pos - self.me.pos;
            let l = vec2(v.x, v.z).length();
            // 两个人凑在一起聊天时，找的是准星对着的那个，不是离得近的那个。镜头在肩侧，离得近时准星和人的朝向差得多
            let c = self.people.npcs[k].pos - self.cam.at;
            let off = vec2(c.x, c.z).perp_dot(flat).abs();
            let ahead = vec2(v.x, v.z).dot(flat);
            // 拿着有柄的东西低头看地，按 E 是要放下它，不是找旁边的人说话。人站在低处，低头看的就是他
            let down = (c.y + 0.5).atan2(vec2(c.x, c.z).length());
            (!(armed && self.me.pitch < (down - 0.2).min(-0.45)) && l < 3.0 && v.y.abs() < 1.8 && (l < 0.9 || ahead > l * 0.55)).then_some(3.0 * off + if who == Some(self.people.npcs[k].name.as_str()) { 0.0 } else { l })
        };
        (0..self.people.npcs.len()).filter_map(|k| Some((k, score(k)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
    }
    /// 内容文件里现在有哪些错
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
    /// 内容和画面程序里的错，画面上一起列出来
    fn wrongs(&self) -> Vec<&String> {
        self.errors.iter().chain(&self.shades.1).collect()
    }
    /// 屏幕上正显示着这句话
    pub fn said(&self, s: &str) -> bool {
        self.toasts.iter().any(|t| t.text.contains(s))
    }
    pub fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.diary.note(self.sim.time, s.clone());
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
        if self.still {
            return self.wait(dt);
        }
        time("·换世界", || self.arrive(dt));
        time("·换内容", || self.renew());
        self.time += dt;
        // 砸实的那一下，锤子在手里顿一顿再收
        let held = self.me.jolt.min(dt);
        self.me.jolt -= held;
        self.me.swing += (dt - held) * 2.6 * self.brisk();
        self.me.zap -= dt;
        self.reset_ask -= dt;
        self.new_ask -= dt;
        self.veil -= dt * 1.6;
        self.toasts.iter_mut().for_each(|t| t.age += dt);
        self.ask_brief(i);
        self.toasts.retain(|t| t.age < 6.0);
        if i.esc && self.page.open {
            if self.keypage.open {
                self.keypage = Default::default();
            } else {
                self.page.open = false;
            }
            return;
        }
        if self.mode == Mode::Title {
            if i.esc && self.picking {
                self.picking = false;
                self.stay();
            }
            self.audio.music(self.tune());
            return self.backdrop(dt);
        }
        self.gm_keys(i);
        if i.esc {
            if self.gm.open {
                self.gm.open = false;
            } else if self.film.stop() {
                self.veil = self.veil.max(0.3);
            } else if self.map {
                self.map = false;
            } else if self.menu || self.packing {
                (self.menu, self.packing) = (false, false);
            } else if self.help {
                self.help = false;
            } else {
                self.stay();
                self.paused = !self.paused;
                self.save_now();
            }
        }
        if self.paused {
            return;
        }
        let lab = self.mode == Mode::Lab;
        self.sim.hour = (self.sim.hour + dt / if lab { 100.0 } else { 150.0 }) % 24.0;
        if i.map && !self.fainted() {
            self.map = !self.map && self.can_map();
            self.packing = false;
        }
        if (i.bag || i.notes) && !self.map && !self.fainted() && self.story.talk.is_none() {
            self.packing = !self.packing || self.reading != i.notes;
            self.reading = i.notes;
            self.menu = false;
        }
        if i.next && !lab {
            match self.story.next_focus(&mut self.sim) {
                Some(t) => self.say(format!("现在看：{t}")),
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
            self.packing = false;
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
        // 放镜头时人站着不动，按键只用来跳过
        let i = if self.play_on(i, dt) { &idle } else { i };
        // 说话时站着不动，E 或左键看下一句
        let talking = self.story.talk.as_ref().map(|t| t.npc);
        let ended = self.story.ending.is_some_and(|t| t > film::CARD && t < 900.0);
        self.skip_ending(i);
        if ended && (i.take || i.lmb_down) {
            self.story.ending = Some(1000.0);
            self.story.tools[6] = true;
        } else if talking.is_some() {
            if i.take || i.lmb_down {
                self.story.next_line(&mut self.sim, &mut self.people);
            }
        } else if let (true, Some(k)) = (i.take && !self.menu && !self.packing && !self.fainted(), self.facing()) {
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
        self.direct();
        let i = if self.gm.open || self.menu || self.packing || self.map || self.fainted() || ended || self.cine().is_some() || talking.is_some() || self.story.talk.is_some() { &idle } else { i };
        let held = Input { run: self.running(i), look: i.look * vec2(1.0, if self.settings.invert { -1.0 } else { 1.0 }), ..i.clone() };
        let held = self.reach_step(held, dt);
        let i = &held;
        self.zoom(i);
        self.me.yaw -= i.look.x;
        self.me.pitch = (self.me.pitch - i.look.y).clamp(-1.54, 1.54);
        self.me.using -= dt;
        if let Some(d) = &mut self.me.deed {
            d.1 += dt;
        }
        self.me.deed.take_if(|d| d.1 > d.2 && d.0 != Deed::Rest);
        self.check_held();
        if (1..=5).contains(&self.me.tool) && (i.lmb || i.lmb_down) && !self.rope.holding() || self.me.strike {
            self.me.using = 0.25;
        }
        self.cam.trail(&mut self.me, &self.sim, i, &self.feel.camera, dt);
        self.advise(i, dt);
        let hung = self.me.climb;
        time("·走", || self.walk(i, dt));
        if let Some((v, at)) = self.me.skids() {
            // 手脚蹭着崖壁：一路扬灰，一截一截地擦响
            self.fx.dust(at, 1);
            if (v * 0.6) as i32 != ((v + self.feel.climb.catch[0] * dt) * 0.6) as i32 {
                self.fx.dust(at - Vec3::Y * 1.2, 3);
                self.cue(cues::Cue::Skid((v / 20.0).min(1.0)));
            }
        }
        // 绳子在手里时，滚轮和右键归绳子用
        let line = self.line_step(i, dt);
        // 收起绳子的那一下右键也归绳子，不会接着又挖一下地
        // 贴在墙上腾不出手，E 是松手
        let hung = hung || self.me.climb;
        let busy = line || self.rope.holding() || hung;
        if !line {
            self.rope_step(i);
        }
        let spare = Input { lmb: false, lmb_down: false, rmb: false, rmb_down: false, wheel: 0.0, take: i.take && !line && !hung, stow: i.stow && !line && !hung, ..i.clone() };
        time("·用工具", || self.use_tool(if busy { &spare } else { i }));
        let jet = (i.lmb && !busy && (2..=4).contains(&self.me.tool) && self.me.hero.ready(self.me.yaw)).then(|| self.me.tool - 2);
        if let Some(k) = jet {
            let reach = [7.0, 9.0, 8.0][k];
            let to = self.aim(reach).map_or(self.cam.origin(&self.me) + self.me.dir() * reach, |a| a.at);
            let from = self.muzzle();
            self.fx.jet(k, from, to, dt);
        }
        let sprint = i.run && self.me.grounded && vec2(self.me.vel.x, self.me.vel.z).length() > 4.5;
        let fov = self.feel.camera.fov[sprint as usize];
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
            self.reach_pull();
            self.tug();
            if let Some(k) = jet {
                if let Some(a) = self.aim([7.0, 9.0, 8.0][k]) {
                    match k {
                        0 => self.sim.tool_fire(a.at, DT),
                        1 => {
                            self.sim.tool_water(a.at, self.me.dir(), DT);
                            self.splash(a.at);
                        }
                        _ => self.sim.tool_cold(a.at, DT),
                    }
                }
            }
            self.sim.focus = self.me.pos;
            let now = self.held_part().or(self.reached()).map(|p| self.sim.parts[p].body);
            self.sim.hold(now);
            self.sim.wielded = self.me.held.as_ref().is_some_and(|h| h.wield.is_some());
            self.line_hang();
            self.step_world();
            self.line_hung();
            self.gm_guard();
            self.check_held();
        }
        self.between(fdt);
        self.jot();
        self.rig();
        let act = self.act();
        let f = &self.sim.field;
        self.me.body = self.me.hero.build(&act, |x, z| f.ground(x, z), !self.cam.third && self.cine().is_none());
        self.sim.show = self.me.held.as_ref().zip(self.me.hero.hilt).and_then(|(h, (at, q))| Some((self.sim.parts[h.part].body, self.sim.hilt(h.part, at, q)?)));
        self.draw_rope();
        self.sail(dt);
        self.settle();
        time("·人偶", || self.bodies(dt));
        let eye = (!self.cam.third).then(|| self.me.eye());
        scene::aura(&mut self.fx, &self.me.body, (self.me.hero.ail.now, self.me.hero.ail.soot, self.me.hero.mouth.0), self.me.vel, dt, eye, &mut self.scene.torches);
        // 镜头切到别处时，在镜头那里听、那里看
        let (eye, right) = self.cine().map_or((self.me.eye(), self.me.right()), |c| (c.eye, c.dir.cross(Vec3::Y).normalize_or(Vec3::X)));
        self.fx.consume(&mut self.sim, &self.audio, eye, right);
        let (l, loud) = time("·粒子", || self.fx.update(&self.sim, fdt, self.time, eye));
        self.scene.lights = l;
        // 火把本身也照明
        if self.me.tool == 2 && !self.menu {
            self.scene.lights.insert(0, Light { p: self.muzzle(), r: 9.0, c: vec3(1.7, 0.85, 0.32) * 1.5 });
            self.scene.lights.truncate(16);
        }
        self.torchlight();
        self.glow();
        self.shelter();
        time("·听", || self.listen(eye, right, loud, jet));
        for s in std::mem::take(&mut self.sim.log) {
            self.say(s);
        }
        if !lab {
            time("·剧情", || self.tell(dt));
            self.note_down();
        }
        let pg = self.sim.pg.clone();
        for e in pg.defs("experiment").filter(|_| lab) {
            if !self.done.contains(&e.name) && e.str("when").split(',').any(|w| self.sim.happened.contains(w.trim())) {
                self.done.insert(e.name.clone());
                self.cheer = Some((format!("实验完成：{}", e.title), 0.0));
                self.cue(Cue::Done);
            }
        }
        // 放镜头时看不见字，等放完再算时间
        if let Some(c) = self.cheer.as_mut().filter(|_| self.film.on.is_none()) {
            c.1 += dt;
        }
        self.cheer.take_if(|c| c.1 > 4.0);
    }

    /// 画面走到两步之间的哪里。一帧就走满一步的时候直接画最新的，不多等
    fn between(&mut self, dt: f32) {
        self.sim.blend = if dt > DT * 0.97 { 1.0 } else { (self.acc / DT).clamp(0.0, 1.0) };
    }
    /// 水柱冲到 at：路上的人和动物都湿了，冲着自己脚下就是浇自己
    fn splash(&mut self, at: Vec3) {
        let from = self.muzzle();
        self.people.douse(from, at, DT);
        self.wild.douse(from, at, DT);
        if at.distance(self.me.pos - Vec3::Y * 0.87) < 1.2 {
            self.me.state.douse(DT);
        }
    }
    /// 世界走一步，然后人走一步
    fn step_world(&mut self) {
        self.sim.step();
        if let Some(p) = self.me.suffer(&self.sim).filter(|_| self.mode != Mode::Title) {
            self.say(match p {
                Pang::Alight => "身上着火了！跳进水里，或用法杖的水浇脚下",
                Pang::Doused => "身上的火灭了",
                Pang::Cold => "冻得手脚发僵，找火堆烤一烤，身上干了也会好些",
                Pang::Jolt => "触电了！离开带电的水和金属",
                Pang::Choke => "烟太呛，快走到空旷的地方",
            });
        }
        self.bruise();
        time("·村民", || self.people.step(&mut self.sim));
        self.live();
        if self.mode != Mode::Island {
            return;
        }
        if self.sim.ticks % 30 == 7 {
            let keep: Vec<Vec2> = self.people.spots.iter().filter(|s| s.way).map(|s| s.at).chain([Vec2::ZERO]).collect();
            time("·动物", || self.wild.populate(&mut self.sim, &keep));
            self.explore();
        }
        // 火杖，或者手里举着烧着的木棍
        let torch = self.me.held.as_ref().map_or(self.me.tool == 2, |h| self.sim.siblings(h.part).iter().any(|i| self.sim.parts[*i].burning));
        let still = vec2(self.me.vel.x, self.me.vel.z).length() < 2.0;
        time("·动物", || self.wild.step(&mut self.sim, torch, still));
        if let Some(d) = self.wild.bite.take() {
            self.fx.push += d * 5.0 + Vec3::Y * 2.2;
            self.fx.shake = self.fx.shake.max(0.5);
            self.me.held = None;
            self.me.state.blow(0.22 * self.me.harm);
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
        if i.wheel == 0.0 || !self.cam.third || self.me.held.is_some() || self.reach.on || self.me.tool == 6 || self.rope.holding() {
            return;
        }
        self.settings.zoom = (self.settings.zoom * 0.88f32.powf(i.wheel)).clamp(camera::ZOOMS.0, camera::ZOOMS.1);
        self.keep_settings();
    }
    fn walk(&mut self, i: &Input, dt: f32) {
        let shove = std::mem::take(&mut self.fx.push);
        self.feel(shove.length(), dt);
        self.audio.music(self.tune());
        if !self.gm_fly(i, dt) {
            self.me.walk(&mut self.sim, &self.people, i, &self.feel, shove, dt);
        }
        if self.me.beaten(dt) {
            self.say("太沉了，推不动");
        }
        self.cam.follow(&self.me, &self.sim, self.story.talk.is_some(), &self.feel.camera, dt);
        self.rig();
        let act = self.act();
        self.me.hero.ail.haste = self.me.pace > 0.5;
        self.me.hero.lively = self.cam.third && self.cine().is_none();
        self.me.hero.update(&act, dt);
        self.footfall();
    }
    fn act(&self) -> Act {
        let target = self.aim(12.0).map_or(self.cam.origin(&self.me) + self.me.dir() * 12.0, |a| a.at);
        let mut a = self.me.act(&self.sim, target);
        // 刚开场，还躺着
        if self.cam.asleep() {
            a.plight.hurt = 1.0;
        }
        a
    }
    /// 准星指着的部件、地面或液面
    pub(crate) fn aim(&self, max: f32) -> Option<Aim> {
        self.cam.aim(&self.me, &self.sim, max)
    }
    /// 立即把镜头放到位
    pub fn aim_camera(&mut self) {
        self.cam.follow(&self.me, &self.sim, self.story.talk.is_some(), &self.feel.camera, 0.0);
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
    /// 手里的东西有柄，左键是挥动，放下要按 E
    pub fn wielding(&self) -> bool {
        self.me.held.as_ref().is_some_and(|h| h.wield.is_some())
    }
    /// 推进剧情，隔一阵自动存一次
    fn tell(&mut self, dt: f32) {
        let done = self.story.done.len();
        self.story.update(&mut self.sim, &mut self.people, dt);
        self.since += dt;
        if let Some(s) = self.story.sail.take().and_then(|n| self.people.spot(&n).cloned()) {
            self.ferry(&s);
        }
        if self.cheer.is_none() && !self.story.cheer.is_empty() {
            self.cheer = Some((self.story.cheer.remove(0), 0.0));
            // 完成任务各有各的曲子，在 film.rs
            if !self.cheer.as_ref().is_some_and(|c| c.0.starts_with("任务完成")) {
                self.cue(Cue::Done);
            }
        }
        if self.story.done.len() != done || self.since > 90.0 && self.story.talk.is_none() {
            time("·存档", || self.save_soon());
        }
        self.saved(false);
    }
}
