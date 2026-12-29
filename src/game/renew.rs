//! 内容文件改了，正在玩的世界原地更新。
//! 后台盯着文件夹，改了就编译；编译过了再到后台排好新的摆放；都好了才在一帧里换上。
//! 写错的时候世界照旧，只把错在哪个文件哪一行写在画面上。
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use engine::base::math::*;
use engine::content::lang::{Error, Program};
use engine::host::watch::Watch;
use engine::world::sim::Sim;
use engine::world::stream::renew::{fits, Draft};

use super::scene::Scene;
use super::{tune, Game};
use crate::content;

/// 读新内容的几个线程。它们出错时世界照旧，不算游戏出错
pub const QUIET: [&str; 2] = ["watch", "draft"];

/// 还在路上的新内容
#[derive(Default)]
pub(super) struct News {
    watch: Option<Watch<Result<Program, Vec<Error>>>>,
    /// 正在排的：内容、是哪片场地、排好了从这里送来
    draft: Option<(Arc<Program>, String, Receiver<Draft>)>,
    /// 刚换过，远处还在一块块摆，先留意有没有压到人
    fresh: bool,
    /// 地面可能升高了，把人抬上来
    raise: bool,
    /// 换之前就挨着东西站的人（空的是玩家自己），不是新东西压的，不用挪
    tight: Vec<String>,
    /// 改过的内容有结果几次了：换上了，或者写错了没换
    pub(super) turns: u32,
}
/// 自己写的材料，按次序。带 ~ 的是成分推出来的，次序跟着走
fn names(pg: &Program) -> Vec<String> {
    pg.lib.mats.iter().map(|m| m.name.clone()).filter(|n| !n.contains('~')).collect()
}
pub(super) fn show(v: Vec<Error>) -> Vec<String> {
    v.iter().map(|e| e.to_string()).collect()
}

impl Game {
    /// 从现在起盯着这个文件夹
    pub fn watch(&mut self, dir: &Path) {
        // 世界按次序认材料：已经有的照原来的次序，新的接在后面
        let order = std::sync::Mutex::new(names(&self.sim.pg));
        self.news.watch = Some(Watch::new(dir, content::EXT, move |files| {
            // 写得太怪、连编译都出错时也要报出来，不能就此不再更新
            let odd = |_| Err(vec![Error { file: "content".into(), line: 0, msg: "写法太怪，读不下去；退回上一次能用的写法再试".into() }]);
            let first = order.lock().map(|o| o.clone()).unwrap_or_default();
            let r = std::panic::catch_unwind(|| tune::compile(&files, &first)).unwrap_or_else(odd);
            if let (Ok(pg), Ok(mut o)) = (&r, order.lock()) {
                *o = names(pg);
            }
            r
        }));
    }
    /// 正盯着内容文件夹；到现在改过的内容有结果几次了
    pub fn renewed(&self) -> (bool, u32) {
        (self.news.watch.is_some(), self.news.turns)
    }
    pub(super) fn renew(&mut self) {
        match self.news.watch.as_ref().and_then(|w| w.take()) {
            Some(Ok(pg)) => {
                let bad = fits(&self.sim.pg, &pg, &self.sim.land);
                self.errors = show(bad);
                self.news.turns += !self.errors.is_empty() as u32;
                if self.errors.is_empty() {
                    self.draft(Arc::new(pg));
                }
            }
            Some(Err(e)) => {
                // 前一次改对的还没换上也不换了，等这次改好
                self.news.draft = None;
                self.errors = show(e);
                self.news.turns += 1;
            }
            None => {}
        }
        if let Some((pg, land, rx)) = &self.news.draft {
            match rx.try_recv() {
                Ok(d) if *land == self.sim.land => {
                    self.news.draft = None;
                    self.swap(d);
                    self.news.turns += 1;
                }
                // 排的时候人已经去了别处
                Ok(_) => self.draft(pg.clone()),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.news.draft = None;
                    self.news.turns += 1;
                    self.say("content 没能更新，世界照旧");
                }
            }
        }
        if self.news.fresh {
            self.news.fresh = !self.sim.unpacked();
            self.make_room();
            self.news.raise = false;
        }
    }
    fn draft(&mut self, pg: Arc<Program>) {
        let (tx, rx) = channel();
        let (p, base) = (pg.clone(), self.sim.base());
        let job = move || {
            engine::base::os::later();
            drop(tx.send(Draft::new(p, base)));
        };
        if std::thread::Builder::new().name("draft".into()).stack_size(16 << 20).spawn(job).is_ok() {
            self.news.draft = Some((pg, self.sim.land.clone(), rx));
        }
    }
    fn swap(&mut self, mut d: Draft) {
        self.news.tight = self.people.npcs.iter().filter(|n| self.sim.squeezed(n.pos)).map(|n| n.name.clone()).collect();
        self.news.tight.extend(self.sim.squeezed(self.me.pos).then(String::new));
        let was = self.sim.pg.clone();
        let c = self.sim.renew(&mut d);
        let left = self.me.left.iter_mut().flat_map(|l| &mut l.items);
        self.me.bag.items.iter_mut().chain(&mut self.me.bag.worn).chain(left).for_each(|p| d.recast(&was, p));
        self.me.bag.fit(&self.sim.pg);
        if self.sim.land != "lab" {
            let who = |g: &Game| g.people.npcs.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
            let was = who(self);
            self.people.renew(&mut self.sim);
            self.story.renew(&self.people);
            if who(self) != was {
                self.scene = Scene::new(&self.people);
            }
        }
        self.wild.renew(&mut self.sim);
        self.stock();
        self.chart.clear();
        // 换下来的旧内容让后台去拆
        let _ = std::thread::Builder::new().name("scrap".into()).spawn(move || {
            engine::base::os::later();
            drop(d);
        });
        (self.news.fresh, self.news.raise) = (true, c.land);
        // 正在去别处的话，按新内容重新建
        if let Some(goal) = self.going() {
            self.stay();
            self.begin(goal);
        }
        let list = [("新摆", c.added), ("拿走", c.removed), ("改了", c.changed)];
        let mut s: Vec<String> = list.iter().filter(|x| x.1 > 0).map(|(a, n)| format!("{a} {n} 件")).collect();
        if c.kept > 0 {
            s.push(format!("{} 件已经动过，留着原样", c.kept));
        }
        let more = if s.is_empty() { String::new() } else { format!("：{}", s.join("，")) };
        self.say(format!("内容已更新{more}"));
    }
    /// 新摆出来的东西和人挤在一起时，把人挪到旁边；地面升高了就站到地面上
    fn make_room(&mut self) {
        const FEET: f32 = 0.87;
        let (sim, raise, tight) = (&mut self.sim, self.news.raise, &self.news.tight);
        let up = |sim: &Sim, p: Vec3| if raise { sim.ground(p.x, p.z) - (p.y - FEET) } else { 0.0 };
        let lift = up(sim, self.me.pos);
        self.me.pos.y += if lift > 0.05 { lift } else { 0.0 };
        if !tight.iter().any(|n| n.is_empty()) && sim.squeezed(self.me.pos) {
            self.me.pos = sim.aside(self.me.pos) + Vec3::Y * (FEET + 0.03);
            self.me.vel = Vec3::ZERO;
        }
        for k in 0..self.people.npcs.len() {
            let p = self.people.npcs[k].pos;
            if !sim.awake_at(vec2(p.x, p.z)) {
                continue;
            }
            let lift = up(sim, p);
            if !tight.contains(&self.people.npcs[k].name) && sim.squeezed(p) {
                let to = sim.aside(p) + Vec3::Y * (FEET + 0.03);
                self.people.place_npc(sim, k, to);
            } else if lift > 0.05 {
                self.people.place_npc(sim, k, p + Vec3::Y * lift);
            }
        }
    }
}
