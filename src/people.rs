//! 村民和动物：按作息走动，用和玩家相同的世界规则感知火、水、雨和路。
use rapier3d::prelude::*;

use crate::body::{near_line, water_near, Body, Pang};
use engine::base::math::*;
use engine::world::legs::{self, FEET, FOLK};
use engine::world::nav::{Route, Search};
use engine::world::sim::*;

mod daily;
pub use daily::{day, Task};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    Calm,
    /// 躲火
    Flee,
    /// 躲雨
    Shelter,
    /// 泡在水里
    Swim,
    /// 身上着了火，跑去水边
    Douse,
}
pub struct Npc {
    pub name: String,
    pub title: String,
    /// 胶囊中心
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub mood: Mood,
    pub beast: bool,
    pub size: f32,
    /// 三个去处：白天、傍晚、夜里
    pub work: String,
    pub eve: String,
    pub home: String,
    /// 内容里写的白天、傍晚的去处；剧情会让人搬家
    plan: (String, String),
    /// 一天里几点做什么，内容里没写的人只有上面三个去处
    day: Vec<Task>,
    /// 头顶冒出的话，和剩余秒数
    pub say: Option<(String, f32)>,
    /// 正在和玩家说话，站住别动
    pub busy: f32,
    pub col: Option<ColliderHandle>,
    pub grounded: bool,
    pub shy: f32,
    pub body: Body,
    /// 正在火堆边烤干
    drying: bool,
    route: Vec<Vec3>,
    search: Option<Search>,
    goal: Option<Vec3>,
    think: f32,
    rest: f32,
    /// 上一帧算下来一丝没动
    still: bool,
    stuck: f32,
    fall: f32,
    /// 到不了目的地的次数
    lost: u32,
    /// 在哪里卡住的，连着卡了几回
    jam: (Vec3, u32),
    cool: f32,
    /// 离玩家很远，只按作息在地图上移动，不算碰撞
    away: bool,
}
/// 地点
#[derive(Debug, Clone)]
pub struct Spot {
    pub name: String,
    pub title: String,
    pub at: Vec2,
    pub r: f32,
    /// 有路碑，走到过就能直接回来
    pub way: bool,
    /// 说的是原来摆在这里的一件东西：东西没了，这里就什么也没有
    pub item: bool,
}
impl Npc {
    /// 又没走成。连着第四回还在附近 r 米内，就算这里过不去
    fn jam(&mut self, r: f32) -> bool {
        self.jam = if self.jam.0.distance(self.pos) < r { (self.jam.0, self.jam.1 + 1) } else { (self.pos, 1) };
        if self.jam.1 > 3 {
            self.jam.1 = 0;
            return true;
        }
        false
    }
}

/// 岛上所有人、动物、地点，和任务关心的“两地能否走通”
#[derive(Default)]
pub struct People {
    pub npcs: Vec<Npc>,
    pub spots: Vec<Spot>,
    links: Vec<Link>,
    /// 做完了的任务
    done: Vec<String>,
    chat: Option<daily::Chat>,
    /// 还要安静多久才再起一段闲话，和每一段说过几回
    hush: f32,
    told: std::collections::HashMap<String, u32>,
}

impl People {
    /// 按内容里的定义放置人物和地点
    pub fn new(w: &mut Sim) -> People {
        let mut p = People::default();
        p.populate(w);
        p
    }
    fn populate(&mut self, w: &mut Sim) {
        let pg = w.pg.clone();
        self.spots = pg
            .defs("place")
            .map(|d| {
                let a = d.nums("at").unwrap_or(Vec3::ZERO);
                Spot { name: d.name.clone(), title: d.title.clone(), at: vec2(a.x, -a.y), r: d.num("r", 4.0), way: d.num("way", 0.0) > 0.0, item: d.num("item", 0.0) > 0.0 }
            })
            .collect();
        for (k, d) in pg.defs("npc").enumerate() {
            let or = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
            let home = d.str("home").to_string();
            // 开局时人在白天的去处
            let start = or(d.str("work"), &home);
            let s = self.spot(&start).cloned().unwrap();
            let a = k as f32 * 2.4;
            let p = s.at + vec2(a.cos(), a.sin()) * (s.r * 0.35).min(1.5);
            let y = w.ground(p.x, p.y) + FEET + 0.05;
            let col = ColliderBuilder::capsule_y(0.5, 0.28)
                .translation(vec3(p.x, y, p.y))
                .collision_groups(groups(G_PLAYER, G_SOLID | G_PLAYER))
                .user_data(AGENT + k as u128);
            let col = w.phys.insert_collider(col, None);
            let work = or(d.str("work"), &home);
            let eve = or(d.str("eve"), &work);
            self.npcs.push(Npc {
                name: d.name.clone(),
                title: d.title.clone(),
                pos: vec3(p.x, y, p.y),
                vel: Vec3::ZERO,
                yaw: a,
                mood: Mood::Calm,
                beast: d.num("beast", 0.0) > 0.0,
                size: d.num("size", 1.0),
                plan: (work.clone(), eve.clone()),
                day: day(d),
                work,
                eve,
                home,
                say: None,
                busy: 0.0,
                col: Some(col),
                grounded: true,
                shy: 0.0,
                body: Body::default(),
                drying: false,
                route: vec![],
                search: None,
                goal: None,
                think: k as f32 * 0.13,
                rest: 2.0 + k as f32,
                stuck: 0.0,
                still: false,
                fall: 0.0,
                lost: 0,
                jam: (Vec3::ZERO, 0),
                cool: 0.0,
                away: false,
            });
        }
    }
    /// 内容更新了：还在的人留在原地接着做事，只换掉名字、去处这些写在内容里的；新来的人进来，去掉的人离开
    pub fn renew(&mut self, w: &mut Sim) {
        let mut old = std::mem::take(self);
        self.populate(w);
        for new in self.npcs.iter_mut() {
            let Some(i) = old.npcs.iter().position(|n| n.name == new.name) else { continue };
            let was = old.npcs.swap_remove(i);
            // 剧情让人搬去的地方还算数，只要那里还在
            let (moved, late) = (was.work != was.plan.0, was.eve != was.plan.1);
            let here = |s: &str| self.spots.iter().any(|p| p.name == s);
            let work = if moved && here(&was.work) { was.work } else { new.work.clone() };
            let eve = if late && here(&was.eve) { was.eve } else { new.eve.clone() };
            if let Some(c) = new.col.and_then(|c| w.phys.colliders.get_mut(c)) {
                c.set_translation(was.pos);
                c.set_enabled(!was.away);
            }
            if let Some(c) = was.col {
                w.phys.remove_collider(c);
            }
            let next = Npc { title: new.title.clone(), beast: new.beast, size: new.size, home: new.home.clone(), plan: new.plan.clone(), day: std::mem::take(&mut new.day), col: new.col, work, eve, route: vec![], search: None, goal: None, ..was };
            *new = next;
        }
        for c in old.npcs.into_iter().filter_map(|n| n.col) {
            w.phys.remove_collider(c);
        }
        (self.done, self.told) = (old.done, old.told);
        // 两地走不走得通，问过的接着问，先按上次的答案
        self.links = old.links.into_iter().map(|l| Link { search: None, next: 0.0, ..l }).collect();
    }
    pub fn spot(&self, n: &str) -> Option<&Spot> {
        self.spots.iter().find(|s| s.name == n)
    }
    pub fn npc(&self, n: &str) -> Option<&Npc> {
        self.npcs.iter().find(|s| s.name == n)
    }
    pub fn place_npc(&mut self, w: &mut Sim, k: usize, p: Vec3) {
        self.npcs[k].pos = p;
        self.npcs[k].route.clear();
        self.npcs[k].goal = None;
        self.npcs[k].search = None;
        if let Some(c) = self.npcs[k].col.and_then(|c| w.phys.colliders.get_mut(c)) {
            c.set_translation(p);
        }
    }
    /// 被东西砸到
    fn bump(&mut self, tick: u64, k: usize, e: f32) {
        let Some(n) = self.npcs.get_mut(k) else { return };
        if e > 12.0 && n.cool <= 0.0 {
            n.cool = 4.0;
            if !n.beast {
                n.say = Some((["哎哟！", "看着点！", "别乱扔东西！"][tick as usize % 3].into(), 2.5));
            }
        }
    }
    fn people_say(&mut self, k: usize, s: &str) {
        let n = &mut self.npcs[k];
        if n.cool <= 0.0 && !n.beast {
            n.say = Some((s.into(), 3.0));
            n.cool = 9.0;
        }
    }
    /// 世界走完一步之后，人再走一步
    pub fn step(&mut self, w: &mut Sim) {
        // 编号更大的是野生动物，留给它们自己处理
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut w.bumps).into_iter().partition(|b| b.0 < self.npcs.len());
        w.bumps = rest;
        for (k, e) in mine {
            self.bump(w.ticks, k, e);
        }
        if self.npcs.is_empty() {
            return;
        }
        if w.ticks % 20 == 0 {
            w.nav_watch();
        }
        self.links_step(w);
        self.gossip(w);
        // 找路的计算量由正在找的人平分
        let busy = self.npcs.iter().filter(|n| n.search.is_some()).count().max(1);
        let share = (WORK / busy).max(20);
        for k in 0..self.npcs.len() {
            if self.distant(w, k) {
                continue;
            }
            if let Some(mut s) = self.npcs[k].search.take() {
                w.advance(&mut s, share);
                match s.done.take() {
                    Some(r) => self.set_route(k, r),
                    None => self.npcs[k].search = Some(s),
                }
            }
            self.feel(w, k);
            self.think(w, k);
            self.stroll(w, k);
        }
    }
    /// 远处的人不找路也不碰撞，只记着走到哪了；玩家走近时再落到地上
    fn distant(&mut self, w: &mut Sim, k: usize) -> bool {
        let p = self.npcs[k].pos;
        let here = vec2(p.x, p.z);
        if w.awake_at(here) {
            if self.npcs[k].away {
                // 由近到远，找到就停：探一格不便宜，好几个人会同时走近
                let mut spot = w.field.around(here, 6.0);
                spot.sort_by(|a, b| w.field.pos(*a).distance(here).total_cmp(&w.field.pos(*b).distance(here)));
                let near = spot.into_iter().find(|c| w.stand(*c).is_some());
                let to = near.map_or(vec3(p.x, w.ground(p.x, p.z), p.z), |c| {
                    let q = w.field.pos(c);
                    vec3(q.x, w.stand(c).unwrap(), q.y)
                });
                self.place_npc(w, k, to + Vec3::Y * (FEET + 0.03));
                self.npcs[k].away = false;
                self.show(w, k, true);
            }
            return false;
        }
        if !self.npcs[k].away {
            let n = &mut self.npcs[k];
            (n.away, n.search, n.goal, n.say, n.vel, n.mood) = (true, None, None, None, Vec3::ZERO, Mood::Calm);
            n.route.clear();
            self.show(w, k, false);
        }
        if (w.ticks + k as u64 * 7) % 60 == 0 && !self.npcs[k].beast {
            let want = self.schedule(w, k);
            if let Some(s) = self.spot(&want).cloned() {
                let d = s.at - here;
                if d.length() > s.r * 0.5 {
                    let q = here + d.clamp_length_max(1.7);
                    self.npcs[k].pos = vec3(q.x, w.ground(q.x, q.y).max(-0.3) + FEET, q.y);
                }
            }
        }
        true
    }
    fn show(&self, w: &mut Sim, k: usize, on: bool) {
        if let Some(c) = self.npcs[k].col.and_then(|c| w.phys.colliders.get_mut(c)) {
            c.set_enabled(on);
        }
    }
    /// 这个钟点该去哪
    fn schedule(&self, w: &Sim, k: usize) -> String {
        let n = &self.npcs[k];
        let h = w.hour;
        if !(6.0..21.0).contains(&h) || w.field.rain > 0.25 { n.home.clone() } else if let Some(t) = self.doing(h, k) { t.place.clone() } else if h < 18.0 { n.work.clone() } else { n.eve.clone() }
    }
    fn set_route(&mut self, k: usize, r: Route) {
        let n = &mut self.npcs[k];
        if r.ok {
            n.route = r.pts;
            n.lost = 0;
        } else {
            n.route.clear();
            n.goal = None;
            n.lost += 1;
            n.rest = 3.0 + n.lost.min(6) as f32 * 2.0;
        }
    }
    fn go(&mut self, w: &mut Sim, k: usize, to: Vec2, r: f32) {
        let from = self.npcs[k].pos - Vec3::Y * FEET;
        let s = w.seek(from, to, r);
        let n = &mut self.npcs[k];
        n.goal = Some(vec3(to.x, 0.0, to.y));
        n.search = Some(s);
    }
    /// 身上怎么样了，和玩家同一套规则
    fn feel(&mut self, w: &Sim, k: usize) {
        let n = &mut self.npcs[k];
        let tall = if n.beast { 0.9 } else { 1.7 * n.size };
        let t = w.touch(n.pos - Vec3::Y * FEET, tall);
        let say = match n.body.step(&t, w.lib(), tall, DT) {
            Some(Pang::Alight) => {
                // 别的都放下，马上想办法
                (n.think, n.cool, n.busy) = (0.0, 0.0, 0.0);
                "着火了！水，水在哪！"
            }
            Some(Pang::Doused) => {
                n.cool = 0.0;
                "呼……总算灭了。"
            }
            Some(Pang::Cold) => "冻死我了，得找个火堆。",
            Some(Pang::Jolt) => "哎！有电！",
            Some(Pang::Choke) => "咳咳，烟好呛！",
            None => return,
        };
        self.people_say(k, say);
    }
    /// 水柱从 a 冲到 b，路上的人都被浇湿
    pub fn douse(&mut self, a: Vec3, b: Vec3, dt: f32) {
        for n in self.npcs.iter_mut().filter(|n| near_line(n.pos, a, b) < 0.7) {
            n.body.douse(dt);
        }
    }
    fn think(&mut self, w: &mut Sim, k: usize) {
        let n = &mut self.npcs[k];
        n.think -= DT;
        n.rest -= DT;
        n.busy -= DT;
        n.cool -= DT;
        if let Some(s) = &mut n.say {
            s.1 -= DT;
            if s.1 < 0.0 {
                n.say = None;
            }
        }
        if n.think > 0.0 {
            return;
        }
        n.think = 0.4;
        let (pos, beast) = (n.pos, n.beast);
        let feet = pos - Vec3::Y * FEET;
        // 掉进深水：往最近的家游
        if legs::depth(w, pos).1 {
            if self.npcs[k].mood != Mood::Swim {
                // 老在同一处滑下水，就别再试那一步了，直接跨到前面去
                let n = &mut self.npcs[k];
                if n.jam(2.0) {
                    if let Some(t) = n.route.get(1).or(n.route.first()).copied() {
                        n.pos = t + Vec3::Y * (FEET + 0.05);
                        return;
                    }
                }
                self.npcs[k].mood = Mood::Swim;
                self.npcs[k].route.clear();
                self.npcs[k].search = None;
                self.people_say(k, "救命，水好冷！");
            }
            return;
        }
        if self.npcs[k].mood == Mood::Swim {
            let n = &mut self.npcs[k];
            (n.mood, n.goal, n.rest, n.stuck) = (Mood::Calm, None, 1.0, 0.0);
        }
        // 自己身上着了：先往水里跑，附近没有水就离火远点
        if self.npcs[k].body.burn > 0.0 {
            if self.npcs[k].mood == Mood::Douse && (!self.npcs[k].route.is_empty() || self.npcs[k].search.is_some()) {
                return;
            }
            if let Some(to) = water_near(w, feet, 26.0) {
                self.npcs[k].mood = Mood::Douse;
                return self.go(w, k, to, 0.3);
            }
        } else if self.npcs[k].mood == Mood::Douse {
            let n = &mut self.npcs[k];
            (n.mood, n.rest, n.goal, n.search) = (Mood::Calm, 1.5, None, None);
            n.route.clear();
        }
        // 附近着火就跑开，呛着了跑得更远
        let choked = self.npcs[k].body.choke > 0.35;
        let near = w.nav.fires.iter().copied().filter(|f| f.distance(feet) < if beast { 7.0 } else if choked { 9.0 } else { 3.2 });
        let near: Vec<Vec3> = near.collect();
        // 自家营火不怕，只要不贴着
        let camp = self.spots.iter().any(|s| s.name.starts_with("fire") && near.iter().all(|f| vec2(f.x, f.z).distance(s.at) < 1.3));
        let close = near.iter().map(|f| f.distance(feet)).fold(9.0, f32::min);
        if !near.is_empty() && (!camp || choked || close < 1.7) {
            let away = near.iter().map(|f| (feet - *f).normalize_or(Vec3::X)).sum::<Vec3>();
            if self.npcs[k].mood != Mood::Flee || self.npcs[k].route.is_empty() && self.npcs[k].search.is_none() {
                let d = vec2(away.x, away.z).normalize_or(vec2(1.0, 0.0));
                let mut best = None;
                for a in [0.0f32, 0.6, -0.6, 1.2, -1.2, 2.0, -2.0] {
                    let to = vec2(pos.x, pos.z) + Vec2::from_angle(a).rotate(d) * if camp { 2.5 } else { 8.0 };
                    if let Some(c) = w.field.cell(to.x, to.y) {
                        if w.stand(c).is_some() {
                            best = Some(to);
                            break;
                        }
                    }
                }
                if let Some(to) = best {
                    self.go(w, k, to, 1.0);
                }
                if !camp {
                    self.people_say(k, "着火了，快离开！");
                }
            }
            self.npcs[k].mood = Mood::Flee;
            return;
        }
        if self.npcs[k].mood == Mood::Flee {
            self.npcs[k].mood = Mood::Calm;
            self.npcs[k].rest = 2.0;
        }
        if beast {
            return self.graze(w, k);
        }
        // 说话时面向玩家
        if self.npcs[k].busy > 0.0 {
            self.npcs[k].route.clear();
            self.npcs[k].search = None;
            return;
        }
        // 作息
        let wet = w.field.rain > 0.25;
        let want = self.schedule(w, k);
        let n = &self.npcs[k];
        let mood = if wet { Mood::Shelter } else { Mood::Calm };
        if wet && n.mood == Mood::Calm && w.open_sky(pos + Vec3::Y * 1.1) {
            self.people_say(k, "下雨了，回屋去。");
        }
        self.npcs[k].mood = mood;
        let here = vec2(pos.x, pos.z);
        // 身上湿冷，附近又有生着的火堆：先去烤干
        let b = &self.npcs[k].body;
        let damp = !wet && (b.wet > 0.5 || b.cold > 0.4 || self.npcs[k].drying && b.wet > 0.1);
        let lit = |s: &&Spot| s.name.starts_with("fire") && s.at.distance(here) < 40.0 && w.nav.fires.iter().any(|f| vec2(f.x, f.z).distance(s.at) < 1.3);
        let hearth = if damp { self.spots.iter().filter(lit).min_by(|a, b| a.at.distance(here).total_cmp(&b.at.distance(here))).map(|s| s.at) } else { None };
        self.npcs[k].drying = hearth.is_some();
        if let Some(at) = hearth {
            let n = &mut self.npcs[k];
            if here.distance(at) < 2.9 {
                n.route.clear();
                n.yaw = (here.x - at.x).atan2(here.y - at.y);
            } else if n.search.is_none() && n.goal.is_none_or(|g| vec2(g.x, g.z).distance(at) > 0.1) && n.rest <= 0.0 {
                self.go(w, k, at, 2.6);
            }
            return;
        }
        let Some(s) = self.spot(&want).cloned() else { return };
        let n = &self.npcs[k];
        if n.search.is_some() {
            return;
        }
        if here.distance(s.at) > s.r + 1.0 {
            // 换地方；走不通就隔一会儿再试
            if n.route.is_empty() && n.rest <= 0.0 || n.goal.is_some_and(|g| vec2(g.x, g.z).distance(s.at) > s.r + 1.0) && n.rest <= 0.0 {
                self.go(w, k, s.at, (s.r * 0.6).max(0.8));
            }
        } else if n.route.is_empty() && n.rest <= 0.0 {
            let (a, mut d) = (w.rng.r(0.0, std::f32::consts::TAU), w.rng.f().sqrt() * s.r);
            // 围着火堆，不站进火堆里
            if s.name.starts_with("fire") {
                d = d.max(1.6);
            }
            let to = s.at + vec2(a.cos(), a.sin()) * d;
            self.npcs[k].rest = w.rng.r(5.0, 14.0);
            // 坐下歇着的人不会一会儿就起来换地方
            if self.doing(w.hour, k).is_some_and(|t| t.deed == "rest") {
                self.npcs[k].rest *= 6.0;
            }
            if w.field.cell(to.x, to.y).is_some_and(|c| w.stand(c).is_some()) {
                self.go(w, k, to, 0.4);
            }
        }
    }
    /// 羊：怕火，怕人靠太近，看见干草就跟着走
    fn graze(&mut self, w: &mut Sim, k: usize) {
        let pos = self.npcs[k].pos;
        let d = pos - w.focus;
        // 手里拿着羊爱吃的就跟过来：草料，或者糖
        let bait = w.held.and_then(|h| w.parts.iter().position(|p| p.alive && p.body == h && w.lib().get(p.mat).fodder()));
        let l = vec2(d.x, d.z).length();
        let here = vec2(pos.x, pos.z);
        self.npcs[k].shy -= 0.4;
        if let (Some(b), true) = (bait, l < 12.0) {
            let b = w.pos(b);
            if l > 2.4 {
                let me = vec2(w.focus.x, w.focus.z);
                if self.npcs[k].search.is_none() {
                    self.go(w, k, me, 1.7);
                }
            } else {
                self.npcs[k].route.clear();
                let d = b - pos;
                self.npcs[k].yaw = (-d.x).atan2(-d.z);
            }
            self.npcs[k].shy = 1.0;
            return;
        }
        if l < 3.0 && self.npcs[k].search.is_none() && self.npcs[k].shy < 0.0 {
            let u = vec2(d.x, d.z).normalize_or(vec2(1.0, 0.0));
            for a in [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.6, -1.6] {
                let to = here + Vec2::from_angle(a).rotate(u) * 5.5;
                if w.field.cell(to.x, to.y).is_some_and(|c| w.stand(c).is_some()) {
                    self.go(w, k, to, 0.8);
                    self.npcs[k].shy = 0.6;
                    break;
                }
            }
            return;
        }
        if self.npcs[k].route.is_empty() && self.npcs[k].rest <= 0.0 && self.npcs[k].search.is_none() {
            let to = here + vec2(w.rng.r(-3.0, 3.0), w.rng.r(-3.0, 3.0));
            self.npcs[k].rest = w.rng.r(4.0, 11.0);
            let home = self.spot(&self.npcs[k].home).map_or(here, |s| s.at);
            let to = to.lerp(home, if home.distance(here) > 14.0 { 0.0 } else { 0.12 });
            if w.field.cell(to.x, to.y).is_some_and(|c| w.stand(c).is_some()) {
                self.go(w, k, to, 0.6);
            }
        }
    }
    /// 掉进水里往哪游
    fn shore(&self, w: &Sim, k: usize) -> Option<Vec3> {
        let p = self.npcs[k].pos;
        let here = vec2(p.x, p.z);
        let to = self.spot(&self.schedule(w, k)).map_or(here, |s| s.at);
        let dry = |c: &usize| w.field.depth(*c) < 0.3 && w.field.h[*c] > -0.2;
        let far = |c: &usize| w.field.pos(*c).distance(here) + w.field.pos(*c).distance(to) * 0.3;
        // 先看近处，开阔的水面上再往远找
        let c = [12.0, 45.0].into_iter().find_map(|r| w.field.around(here, r).into_iter().filter(&dry).min_by(|a, b| far(a).total_cmp(&far(b))));
        let q = c.map(|c| w.field.pos(c)).unwrap_or(to);
        Some(vec3(q.x, 0.0, q.y))
    }
    /// 沿路线走，处理台阶、重力和卡住
    fn stroll(&mut self, w: &mut Sim, k: usize) {
        let pos = self.npcs[k].pos;
        let (deep, swim) = legs::depth(w, pos);
        // 站着一丝没动的人隔几帧才看一次脚下：再算也是原地。竖着的速度不算，站在地上时它总是往下压着的
        if self.npcs[k].route.is_empty() && !swim && self.npcs[k].grounded && self.npcs[k].still && self.npcs[k].vel.with_y(0.0).length() < 0.05 && (w.ticks + k as u64) % 6 != 0 {
            if self.npcs[k].busy > 0.0 {
                let d = w.focus - pos;
                let want = (-d.x).atan2(-d.z);
                turn(&mut self.npcs[k].yaw, want, 0.12);
            }
            return;
        }
        let mut want = Vec3::ZERO;
        let scared = matches!(self.npcs[k].mood, Mood::Flee | Mood::Douse);
        let speed = match self.npcs[k].mood {
            Mood::Flee => 4.2,
            Mood::Douse => 5.0,
            Mood::Shelter => 3.0,
            _ if self.npcs[k].beast => if self.npcs[k].shy > 0.0 { 2.6 } else { 1.0 },
            _ => 1.7,
        } * self.npcs[k].body.pace();
        if swim {
            // 朝最近的干地游，顺路的那一岸优先；半秒看一次就够
            if self.npcs[k].goal.is_none() || (w.ticks + k as u64) % 30 == 0 {
                self.npcs[k].goal = self.shore(w, k);
            }
            if let Some(h) = self.npcs[k].goal {
                want = vec3(h.x - pos.x, 0.0, h.z - pos.z).normalize_or_zero() * 1.4;
            }
        } else if let Some(t) = self.npcs[k].route.first().copied() {
            let d = vec3(t.x - pos.x, 0.0, t.z - pos.z);
            // 拐弯可以早一点拐；要是这么一拐就踩空（比如转上一根独木），得走到正中再拐
            let near = d.length();
            let next = self.npcs[k].route.get(1).map(|n| vec3(n.x - pos.x, 0.0, n.z - pos.z));
            if near < 0.12 || near < 0.35 && next.is_none_or(|n| firm(w, pos, n)) {
                self.npcs[k].route.remove(0);
                self.npcs[k].stuck = 0.0;
            } else {
                want = d.normalize() * speed;
            }
            // 前面忽然着火或者路断了，重新找
            if w.ticks % 15 == k as u64 % 15 && !scared {
                if !firm(w, pos, want) {
                    // 蹚在水里反复退回来重找，和顶在陡岸上爬不上去一样：几回以后直接跨到下一步
                    if deep > 0.3 && self.npcs[k].jam(1.0) {
                        self.npcs[k].pos = vec3(t.x, t.y + FEET + 0.05, t.z);
                        return;
                    }
                    self.npcs[k].route.clear();
                    self.npcs[k].goal = None;
                    self.npcs[k].rest = 1.0;
                    want = Vec3::ZERO;
                }
            }
        }
        let n = &mut self.npcs[k];
        let a = 1.0 - (-DT * 9.0f32).exp();
        n.vel.x += (want.x - n.vel.x) * a;
        n.vel.z += (want.z - n.vel.z) * a;
        if swim {
            n.vel.y += (legs::float(deep) - n.vel.y) * 0.08;
        } else {
            n.vel.y = if n.grounded { -1.0 } else { n.vel.y - 18.0 * DT };
        }
        if want.length() > 0.1 {
            let y = (-n.vel.x).atan2(-n.vel.z);
            turn(&mut n.yaw, y, 0.14);
        }
        let (vel, col) = (n.vel, n.col);
        let mut q = legs::solid();
        if let Some(c) = col {
            q = q.exclude_collider(c);
        }
        let mv = FOLK.step(w, pos, vel * DT, !swim, DT, q);
        let mut p = pos + mv.by;
        let mut ground = mv.grounded;
        if let Some(y) = legs::sunk(p.y, w.field.ground(p.x, p.z)) {
            p.y = y;
            ground = true;
        }
        let n = &mut self.npcs[k];
        n.fall = if ground { 0.0 } else { n.fall + DT };
        // 只看往前挪了多少：在矮东西上一颠一颠的不算走动
        if want.length() > 0.1 && (p - pos).dot(want.with_y(0.0).normalize()) < want.length() * DT * 0.25 {
            n.stuck += DT;
        } else {
            n.stuck = (n.stuck - DT * 0.5).max(0.0);
        }
        n.still = p == pos;
        n.pos = p;
        n.grounded = ground;
        if n.stuck > 1.2 {
            n.stuck = 0.0;
            n.lost += 1;
            let next = n.route.first().copied().or_else(|| n.goal.filter(|_| swim).map(|g| g.with_y(w.ground(g.x, g.z))));
            n.route.clear();
            n.goal = None;
            n.rest = 0.3;
            // 反复卡在同一处就直接跨过去
            if n.jam(1.0) {
                // 水里顶着陡岸爬不上去也算
                if let Some(t) = next {
                    n.pos = vec3(t.x, t.y + FEET + 0.05, t.z);
                }
            }
        }
        let p = n.pos;
        if let Some(c) = col.and_then(|c| w.phys.colliders.get_mut(c)) {
            c.set_translation(p);
        }
    }

    // ───────────── 两地连通 ─────────────
    /// 两个地点之间现在能不能走通。结果由后台搜索持续更新
    pub fn linked(&mut self, a: &str, b: &str) -> bool {
        match self.links.iter_mut().find(|l| l.a == a && l.b == b) {
            Some(l) => {
                // 隔了很久才又问：路可能早断了，重新查过才算
                l.ok &= l.asked > 0.0;
                l.asked = ASKED;
                l.ok
            }
            None => {
                self.links.push(Link { a: a.into(), b: b.into(), ok: false, search: None, next: 0.0, asked: ASKED });
                false
            }
        }
    }
    fn links_step(&mut self, w: &mut Sim) {
        // 单独一份，不和人抢：任务等着这个结论，人多的时候也不能拖
        let share = LINKS / self.links.iter().filter(|l| l.search.is_some()).count().max(1);
        for k in 0..self.links.len() {
            let l = &mut self.links[k];
            l.next -= DT;
            l.asked -= DT;
            if let Some(mut s) = l.search.take() {
                w.advance(&mut s, share);
                match s.done.take() {
                    Some(r) => {
                        self.links[k].ok = r.ok;
                        self.links[k].next = 1.5;
                    }
                    None => self.links[k].search = Some(s),
                }
            } else if l.next <= 0.0 && l.asked > 0.0 {
                let (a, b) = (l.a.clone(), l.b.clone());
                let me = a == "me";
                let far = self.spot(&a).map(|s| s.r);
                let Some(mut b) = self.spot(&b).map(|s| (s.at, s.r * 0.6)) else { continue };
                let Some(mut a) = (if me { Some(vec2(w.focus.x, w.focus.z)) } else { self.spot(&a).map(|s| s.at) }) else { continue };
                if me {
                    // 头一个写 me：从那头往人这边找。人常站在冰边、板头上，到身边一步就算通
                    (a, b) = (b.0, (a, 1.5));
                }
                // 有一头不在眼前就判断不了，保留上次的结论
                if !w.awake_at(a) || !w.awake_at(b.0) {
                    self.links[k].next = 1.5;
                    continue;
                }
                // 地点正中被挖了坑、堆了土，从那儿出不来，不等于这一头不通：换到旁边平常高的地方出发
                if let Some(r) = far.filter(|_| !me) {
                    let ring: Vec<Vec2> = (0..8).map(|k| a + Vec2::from_angle(k as f32 * 0.785) * r * 0.8).collect();
                    let mut hs: Vec<f32> = ring.iter().map(|p| w.field.ground(p.x, p.y)).collect();
                    hs.sort_by(f32::total_cmp);
                    let off = |p: &Vec2| (w.field.ground(p.x, p.y) - hs[4]).abs();
                    if off(&a) > 0.9 {
                        a = ring.into_iter().min_by(|p, q| off(p).total_cmp(&off(q))).unwrap_or(a);
                    }
                }
                let y = w.field.ground(a.x, a.y);
                let mut s = w.seek(vec3(a.x, y, a.y), b.0, b.1);
                s.bare = true;
                self.links[k].search = Some(s);
            }
        }
    }
}
pub struct Link {
    a: String,
    b: String,
    ok: bool,
    search: Option<Search>,
    next: f32,
    /// 还有多久没人问就不再查了
    asked: f32,
}
/// 问过以后接着查多久（秒）
const ASKED: f32 = 10.0;
/// 每一步花在找路上的工，见 `Sim::advance`。村民平分一份
const WORK: usize = 300;
/// 查两地通不通平分一份。村子到矿口要看两万多格，得在两三秒里有结论
const LINKS: usize = 600;
/// 从 pos 往 to 那边走，前面 0.9 米站不站得住
fn firm(w: &mut Sim, pos: Vec3, to: Vec3) -> bool {
    let ahead = pos + to.normalize_or_zero() * 0.9 - Vec3::Y * FEET;
    !w.too_hot(ahead) && w.field.cell(ahead.x, ahead.z).is_none_or(|c| w.stand(c).is_some_and(|y| (y - ahead.y).abs() <= 1.3))
}
fn turn(a: &mut f32, to: f32, k: f32) {
    let t = std::f32::consts::TAU;
    let d = (to - *a + t / 2.0).rem_euclid(t) - t / 2.0;
    *a += d * k;
}
