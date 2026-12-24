//! 建一个世界：新开一局、进实验场、读存档。
//! 建的过程不碰正在玩的这一局，所以既能当场建，也能放到后台，两种走的是同一段代码。
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use engine::base::math::*;
use engine::content::lang::Program;
use engine::view::audio::Sting;
use engine::world::sim::Sim;

use super::{Game, Mode};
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
    Title,
}
/// 建好的世界，连同住在里面的人和剧情
pub(super) struct World {
    pub sim: Sim,
    pub people: People,
    pub wild: Wild,
    pub story: Story,
    /// 存档里玩家在哪
    pub me: Option<save::Player>,
}
/// 正在后台建的世界。换主意时整个扔掉，旧的结果没有地方可送，不会晚到
pub(super) struct Coming {
    pub goal: Goal,
    rx: Receiver<Result<World, String>>,
}

/// 换成一个新建的世界，和住在里面的人；实验场里没有人
pub(super) fn people_of(sim: &mut Sim) -> People {
    if sim.land == "lab" { People::default() } else { People::new(sim) }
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
fn build(goal: Goal, pg: Arc<Program>, path: &str) -> Result<World, String> {
    if goal == Goal::Resume {
        let d = std::fs::read(path).map_err(|e| e.to_string())?;
        // 旧存档读进来以后会存成新格式，先留一份原样的
        if save::is_old(&d) {
            let _ = std::fs::copy(path, format!("{path}.old"));
        }
        let (sim, people, wild, story, me) = save::unpack(pg, d)?;
        return Ok(World { sim, people, wild, story, me: Some(me) });
    }
    let mut sim = Sim::world(pg.clone(), if goal == Goal::Lab { "lab" } else { "island" });
    let mut people = people_of(&mut sim);
    let wild = Wild::new(&sim);
    let mut story = Story::new(goal == Goal::Lab);
    if goal == Goal::New {
        sim.hour = 8.5;
        sim.arrive(door(&sim));
        for q in pg.defs("quest") {
            story.run(&mut sim, &mut people, q.str("open"));
        }
    }
    warm(&mut sim);
    Ok(World { sim, people, wild, story, me: None })
}

impl Game {
    /// 当场建好、当场进去
    pub(super) fn go(&mut self, goal: Goal) {
        self.coming = None;
        let _ = self.desk.finish();
        let w = build(goal, self.sim.pg.clone(), &self.save_path);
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
        let (pg, path) = (self.sim.pg.clone(), self.save_path.clone());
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
    fn land(&mut self, goal: Goal, w: Result<World, String>) {
        let w = match w {
            Ok(w) => w,
            Err(e) => return self.say(if goal == Goal::Resume { format!("存档读不出来：{e}") } else { e }),
        };
        let old = World {
            sim: std::mem::replace(&mut self.sim, w.sim),
            people: std::mem::replace(&mut self.people, w.people),
            wild: std::mem::replace(&mut self.wild, w.wild),
            story: std::mem::replace(&mut self.story, w.story),
            me: None,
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
        if goal == Goal::New {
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
            self.say("已读取存档");
        }
    }
}
