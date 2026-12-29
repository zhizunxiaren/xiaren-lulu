//! 建一个世界：新开一局、进实验场、读存档。
//! 建的过程不碰正在玩的这一局，所以既能当场建，也能放到后台，两种走的是同一段代码。
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use engine::base::math::*;
use engine::content::lang::Program;
use engine::view::audio::Sting;
use engine::world::sim::Sim;

use super::{map, Game, Mode};
use crate::bag::Bag;
use crate::people::People;
use crate::save;
use crate::story::Story;
use crate::wild::Wild;

/// 要去哪
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goal {
    New,
    Lab,
    Resume,
    /// 从第几章开头玩起，从 0 数
    Chapter(usize),
    /// 接着玩上次选的章节
    Again,
    /// 测试功能：站在沙滩上，能力全给，不写存档
    Test,
    Title,
}
impl Goal {
    /// 从沙滩上醒来的那一段开始
    fn wakes(self) -> bool {
        matches!(self, Goal::New | Goal::Chapter(0))
    }
    /// 选章节玩的，存在自己的一份里
    fn apart(self) -> bool {
        matches!(self, Goal::Chapter(_) | Goal::Again)
    }
}
/// 建好的世界，连同住在里面的人和剧情
pub(super) struct World {
    pub sim: Sim,
    pub people: People,
    pub wild: Wild,
    pub story: Story,
    /// 存档里玩家在哪
    pub me: Option<save::Player>,
    /// 读的时候出过什么事，要告诉玩家
    pub note: Option<String>,
}
/// 正在后台建的世界。换主意时整个扔掉，旧的结果没有地方可送，不会晚到
pub(super) struct Coming {
    pub goal: Goal,
    rx: Receiver<Result<World, String>>,
}

/// 实验场南边常年刮的东风：在哪、多大一片、往哪吹
const YARD_GALE: (Vec2, f32, Vec2) = (vec2(-25.0, 21.0), 22.0, vec2(-13.0, 0.0));
/// 实验场的东风不在存下来的东西里，建好以后吹上
pub(super) fn blow(sim: &mut Sim) {
    if sim.land == "lab" {
        sim.field.add_gale(YARD_GALE.0, YARD_GALE.1, YARD_GALE.2);
    }
}
/// 换成一个新建的世界，和住在里面的人；实验场里没有人
pub(super) fn people_of(sim: &mut Sim) -> People {
    if sim.land == "lab" {
        blow(sim);
        return People::default();
    }
    People::new(sim)
}
/// 一进来站在哪
pub(super) fn door(sim: &Sim) -> Vec3 {
    let (x, z) = if sim.land == "lab" { (0.0, 1.5) } else { (-1.0, 65.5) };
    vec3(x, sim.ground(x, z) + 0.95, z)
}
/// 新世界的头几步特别费事：所有东西第一次互相找邻居，整片地都要看一遍。
/// 趁还没交出去先走完，进来以后就不会顿。读存档时不能这样：读出来的要和存的时候一样
pub(super) fn warm(sim: &mut Sim) {
    (0..4).for_each(|_| sim.step());
}
/// 站在一章的开头：前面几章算做完，本事、路碑、穿戴都给上，面朝要找的人
fn opening(sim: &mut Sim, people: &mut People, story: &mut Story, k: usize) -> Option<save::Player> {
    let pg = sim.pg.clone();
    let c = pg.defs("chapter").nth(k)?;
    let first = pg.def("quest", c.str("start"))?;
    let at = c.nums("pos")?;
    story.skip(sim, people, c.str("start"));
    sim.happened.extend(c.lines("way").iter().map(|w| map::key(w)));
    let feet = |sim: &Sim| vec3(at.x, sim.ground(at.x, -at.y) + 0.95, -at.y);
    sim.arrive(feet(sim));
    let mut me = save::Player { pos: feet(sim), pitch: super::camera::REST, ..Default::default() };
    let at = me.pos;
    dress(sim, &mut me.bag, &c.lines("gear"), at);
    if let Some(n) = people.npc(first.str("who")) {
        let d = n.pos - me.pos;
        me.yaw = (-d.x).atan2(-d.z);
    }
    Some(me)
}
/// 穿戴上几样东西，已经穿着的不再给。东西先摆到眼前，再收进包里穿上
pub(super) fn dress(sim: &mut Sim, bag: &mut Bag, gear: &[String], at: Vec3) {
    let pg = sim.pg.clone();
    for g in gear {
        let had = sim.parts.len();
        if sim.spawn_asset(g, at + Vec3::Y * 2.0, 0.0).is_ok() {
            if let Some(p) = (had..sim.parts.len()).find(|i| sim.parts[*i].alive).and_then(|i| sim.pocket(i).ok()) {
                bag.items.push(p);
                bag.wear(bag.items.len() - 1, &pg);
            }
        }
    }
}
fn build(goal: Goal, pg: Arc<Program>, path: &str) -> Result<World, String> {
    if matches!(goal, Goal::Resume | Goal::Again) {
        let ((sim, people, wild, story, me), note) = save::read(pg, path)?;
        return Ok(World { sim, people, wild, story, me: Some(me), note });
    }
    let mut sim = Sim::world(pg.clone(), if goal == Goal::Lab { "lab" } else { "island" });
    let mut people = people_of(&mut sim);
    let wild = Wild::new(&sim);
    let mut story = Story::new(matches!(goal, Goal::Lab | Goal::Test));
    let mut me = None;
    if let Goal::Chapter(k @ 1..) = goal {
        sim.hour = 8.5;
        me = Some(opening(&mut sim, &mut people, &mut story, k).ok_or("没有这一章")?);
    }
    if goal == Goal::Test {
        sim.hour = 8.5;
        sim.arrive(door(&sim));
    }
    if goal.wakes() {
        sim.hour = 8.5;
        sim.arrive(door(&sim));
        for q in pg.defs("quest") {
            story.run(&mut sim, &mut people, q.str("open"));
        }
    }
    warm(&mut sim);
    Ok(World { sim, people, wild, story, me, note: None })
}

impl Game {
    /// 存档文件：自己的进度一份，选章节玩的另有一份，互不相干
    pub fn file(&self, apart: bool) -> String {
        if apart { std::path::Path::new(&self.save_path).with_extension("chapter.sav").to_string_lossy().into() } else { self.save_path.clone() }
    }
    /// 第几章叫什么
    pub fn chapter_name(&self, k: usize) -> String {
        let n = ["一", "二", "三", "四", "五", "六", "七", "八", "九"].get(k).copied().unwrap_or("？");
        format!("第{n}章　{}", self.sim.pg.defs("chapter").nth(k).map_or("", |c| &c.title))
    }
    /// 当场建好、当场进去
    pub(super) fn go(&mut self, goal: Goal) {
        self.coming = None;
        let _ = self.desk.finish();
        let w = build(goal, self.sim.pg.clone(), &self.file(goal.apart()));
        self.land(goal, w);
    }
    /// 放到后台去建，建好以后由 `update` 换进来，这期间画面照常动。
    /// 重复点同一个不会从头再来；改点别的，以最后点的为准
    pub fn begin(&mut self, goal: Goal) {
        if self.going() == Some(goal) {
            return;
        }
        let _ = self.desk.finish();
        let (tx, rx) = channel();
        let (pg, path) = (self.sim.pg.clone(), self.file(goal.apart()));
        let job = move || drop(tx.send(build(goal, pg, &path)));
        match std::thread::Builder::new().name("load".into()).spawn(job) {
            Ok(_) => self.coming = Some(Coming { goal, rx }),
            Err(_) => self.go(goal),
        }
    }
    /// 不去了，留在原地
    pub fn stay(&mut self) {
        self.coming = None;
    }
    /// 正在载入哪里
    pub fn going(&self) -> Option<Goal> {
        self.coming.as_ref().map(|c| c.goal)
    }
    /// 建好了就换进去。dt 是这一帧的秒数：换的这一帧要重传地表和远景，世界等下一帧再开始走
    pub(super) fn arrive(&mut self, dt: f32) {
        let Some(c) = &self.coming else { return };
        let (goal, w) = match c.rx.try_recv() {
            Ok(w) => (c.goal, w),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (c.goal, Err("载入时出错".into())),
        };
        self.coming = None;
        self.acc = -dt;
        self.land(goal, w);
    }
    pub(super) fn land(&mut self, goal: Goal, w: Result<World, String>) {
        let w = match w {
            Ok(w) => w,
            Err(e) => return self.say(if matches!(goal, Goal::Resume | Goal::Again) { format!("存档读不出来：{e}") } else { e }),
        };
        let old = World {
            sim: std::mem::replace(&mut self.sim, w.sim),
            people: std::mem::replace(&mut self.people, w.people),
            wild: std::mem::replace(&mut self.wild, w.wild),
            story: std::mem::replace(&mut self.story, w.story),
            me: None,
            note: None,
        };
        // 旧世界零件很多，拆它也要时间，让后台去拆
        let _ = std::thread::Builder::new().name("scrap".into()).spawn(move || {
            engine::base::os::later();
            drop(old);
        });
        self.enter();
        self.mode = match goal {
            Goal::Lab => Mode::Lab,
            Goal::Title => Mode::Title,
            _ => Mode::Island,
        };
        self.front.picking = false;
        if goal == Goal::Test {
            self.gm_begin();
        }
        if goal != Goal::Title {
            self.apart = goal.apart();
        }
        if goal.wakes() {
            // 人躺在沙滩上醒来，镜头绕一圈落到背后；同时有人招呼
            self.cam.open(true);
            self.me.hero.lay();
            self.me.state.hurt = super::life::ASHORE;
            self.audio.sting(Sting::Wake);
            self.aim_camera();
        }
        if let Some(p) = w.me {
            (self.me.pos, self.me.yaw, self.me.pitch, self.me.state) = (p.pos, p.yaw, p.pitch, p.state);
            self.me.tool = if self.story.tools.get(p.tool) == Some(&true) { p.tool } else { 0 };
            (self.me.fed, self.me.life.rest, self.me.bag, self.me.left) = (p.fed, p.rest, p.bag, p.left);
            self.me.bag.fit(&self.sim.pg);
            self.sim.focus = self.me.pos;
            self.cam.pivot = self.me.pos.y;
            self.me.hero.yaw = self.me.yaw;
            self.aim_camera();
            match goal {
                Goal::Chapter(k) => self.say(format!("{}。前面几章算做完了", self.chapter_name(k))),
                _ => self.say(w.note.unwrap_or("已读取存档".into())),
            }
        }
    }
}
