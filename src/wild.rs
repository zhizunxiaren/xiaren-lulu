//! 野生动物：按地貌一群群出现，用和人相同的世界规则感知火、水、路和彼此。
//! 每种动物的样子和脾气写在内容里（animal）。离开很远就不再算，只记住每群死了几只。
use std::collections::{BTreeMap, HashMap};

use crate::body::{near_line, water_near, Body};
use engine::base::math::*;
use engine::content::lang::Def;
use engine::content::matter::MatId;
use engine::world::sim::*;
use rapier3d::prelude::*;

/// 碰撞体编号从这里开始，和村民分开
pub const FIRST: usize = 1000;
/// 每格最多一群的种群格子边长
const CELL: f32 = 96.0;
/// 种群格子离玩家多近才出现、多远才消失
const NEAR: f32 = 210.0;
const FAR: f32 = 290.0;
/// 死掉的过这么多步补回来一只（约二十分钟）
const REGROW: u64 = 72_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    Calm,
    /// 抬头盯着
    Alert,
    Flee,
    /// 追猎物
    Hunt,
    Eat,
}
/// 一种动物
#[derive(Clone)]
pub struct Kind {
    pub name: String,
    pub title: String,
    pub coat: [f32; 3],
    pub pale: [f32; 3],
    pub size: f32,
    /// 腿长、脖子长
    pub legs: f32,
    pub neck: f32,
    pub horn: bool,
    /// 往后弯的角
    pub curl: bool,
    /// 驼峰
    pub hump: bool,
    pub ear: f32,
    pub tail: f32,
    walk: f32,
    run: f32,
    /// 怕人的距离
    shy: f32,
    pub hunter: bool,
    zone: Option<usize>,
    herd: (f32, f32),
    /// 每格出现一群的机会
    chance: f32,
    /// 要多大力气才打得死（焦）
    tough: f32,
    kg: f32,
}
impl Kind {
    fn of(d: &Def) -> Kind {
        let c = |k: &str| d.nums(k).map_or([0.5; 3], |v| v.to_array());
        let herd = d.nums("herd").unwrap_or(vec3(1.0, 1.0, 0.0));
        Kind {
            name: d.name.clone(),
            title: d.title.clone(),
            coat: c("coat"),
            pale: c("pale"),
            size: d.num("size", 1.0),
            legs: d.num("legs", 0.6),
            neck: d.num("neck", 0.3),
            horn: d.num("horn", 0.0) > 0.0,
            hump: d.num("hump", 0.0) > 0.0,
            curl: d.num("curl", 0.0) > 0.0,
            ear: d.num("ear", 1.0),
            tail: d.num("tail", 0.1),
            walk: d.num("walk", 1.0),
            run: d.num("run", 6.0),
            shy: d.num("shy", 12.0),
            hunter: d.num("hunter", 0.0) > 0.0,
            zone: engine::world::terrain::ZONES.iter().position(|z| z.0 == d.str("zone")),
            herd: (herd.x, herd.y),
            chance: d.num("chance", 0.3),
            tough: d.num("tough", 100.0),
            kg: d.num("kg", 20.0),
        }
    }
}
impl Beast {
    /// 追到跟前，正要扑上去
    pub fn lunging(&self) -> bool {
        self.mood == Mood::Hunt && self.goal.is_some_and(|g| g.distance(vec2(self.pos.x, self.pos.z)) < 2.4)
    }
}
pub struct Beast {
    pub kind: usize,
    /// 所属的群
    pub herd: u32,
    /// 脚底
    pub pos: Vec3,
    pub vel: Vec2,
    pub yaw: f32,
    pub mood: Mood,
    /// 步态相位
    pub phase: f32,
    pub time: f32,
    pub body: Body,
    home: Vec2,
    goal: Option<Vec2>,
    rest: f32,
    hp: f32,
    hunger: f32,
    /// 刚吃过亏，先躲一会儿
    wary: f32,
    /// 守窝的：白天也扑人，不走远
    den: bool,
    pub id: usize,
    col: Option<ColliderHandle>,
}
#[derive(Default)]
pub struct Wild {
    pub kinds: Vec<Kind>,
    pub beasts: Vec<Beast>,
    /// 已经放出来的种群格子
    cells: HashMap<(i32, i32), Vec2>,
    /// 每群死了几只，最近一次是哪一步
    pub lost: BTreeMap<u32, (u32, u32)>,
    next: usize,
    /// 有狼扑到玩家，往这个方向撞
    pub bite: Option<Vec3>,
    /// 夜里狼从多远找上人，和举着火时离多远就逃（米）
    pub reach: f32,
    pub dread: f32,
    booms: usize,
    meat: Option<MatId>,
}
fn hash(a: i32, b: i32, c: i32) -> f32 {
    let mut n = (a.wrapping_mul(374761393) ^ b.wrapping_mul(668265263) ^ c.wrapping_mul(1442695041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) >> 8) as f32 / 16777216.0
}
fn flat(p: Vec3) -> Vec2 {
    vec2(p.x, p.z)
}

impl Wild {
    pub fn new(w: &Sim) -> Wild {
        Wild { kinds: w.pg.defs("animal").map(Kind::of).collect(), meat: w.lib().find("meat"), reach: 17.0, dread: 13.0, ..Default::default() }
    }
    /// 内容更新了：样子和脾气换上新的。种类有增减时编号全变，重新放出来
    pub fn renew(&mut self, w: &mut Sim) {
        let new = Wild::new(w);
        if new.kinds.iter().map(|k| &k.name).ne(self.kinds.iter().map(|k| &k.name)) {
            self.cells.clear();
            for c in self.beasts.drain(..).filter_map(|b| b.col) {
                w.phys.remove_collider(c);
            }
        }
        self.kinds = new.kinds;
    }
    /// 玩家附近该有哪些种群。keep 是村子之类不该有野兽的地方
    pub fn populate(&mut self, w: &mut Sim, keep: &[Vec2]) {
        let me = flat(w.focus);
        self.nests(w, me);
        let gone: Vec<_> = self.cells.iter().filter(|c| c.1.distance(me) > FAR).map(|c| *c.0).collect();
        for c in gone {
            self.cells.remove(&c);
            for b in self.beasts.extract_if(.., |b| (b.herd >> 4) == cell_id(c)) {
                if let Some(c) = b.col {
                    w.phys.remove_collider(c);
                }
            }
        }
        let r = (NEAR / CELL).ceil() as i32;
        let c = ((me.x / CELL).floor() as i32, (me.y / CELL).floor() as i32);
        for x in -r..=r {
            for z in -r..=r {
                let k = (c.0 + x, c.1 + z);
                let mid = vec2(k.0 as f32 + 0.5, k.1 as f32 + 0.5) * CELL;
                if mid.distance(me) < NEAR && !self.cells.contains_key(&k) {
                    self.cells.insert(k, mid);
                    self.settle(w, k, keep);
                }
            }
        }
    }
    /// 内容里写明有野兽守着的地方：place 的 den 是哪种动物
    fn nests(&mut self, w: &Sim, me: Vec2) {
        let pg = w.pg.clone();
        for (k, d) in pg.defs("place").filter(|d| !d.str("den").is_empty()).enumerate() {
            let at = d.nums("at").unwrap_or_default();
            let at = vec2(at.x, -at.y);
            // 格子的编号到不了这么大，不会和别的群混在一起
            let c = (1900 + k as i32, 1900);
            let Some(n) = self.kinds.iter().position(|q| q.name == d.str("den")) else { continue };
            if at.distance(me) < NEAR && !self.cells.contains_key(&c) {
                self.cells.insert(c, at);
                self.herd(w, c, n, at, true);
            }
        }
    }
    fn settle(&mut self, w: &Sim, c: (i32, i32), keep: &[Vec2]) {
        for n in 0..self.kinds.len() {
            let k = self.kinds[n].clone();
            let h = |i: i32| hash(c.0, c.1, n as i32 * 100 + i);
            if h(0) > k.chance {
                continue;
            }
            let spot = (1..7).map(|i| (vec2(c.0 as f32, c.1 as f32) + vec2(h(i * 2), h(i * 2 + 1))) * CELL).find(|p| {
                let s = w.wild_spot(*p);
                let zone = match k.zone {
                    Some(z) => s.zone[z] > 0.5,
                    None => s.zone.iter().all(|v| *v < 0.4) && s.h < 45.0 && s.grass > 0.3,
                };
                zone && s.h > 0.6 && s.water <= 0.0 && keep.iter().all(|q| q.distance(*p) > 46.0) && w.wade(*p).is_some()
            });
            if let Some(at) = spot {
                self.herd(w, c, n, at, false);
            }
        }
    }
    /// 在 at 放出一群
    fn herd(&mut self, w: &Sim, c: (i32, i32), n: usize, at: Vec2, den: bool) {
        let k = self.kinds[n].clone();
        let h = |i: i32| hash(c.0, c.1, n as i32 * 100 + i);
        let herd = cell_id(c) << 4 | n as u32;
        let dead = self.lost.get(&herd).map_or(0, |l| l.0.saturating_sub(((w.ticks - (l.1 as u64).min(w.ticks)) / REGROW) as u32));
        let count = (k.herd.0 + h(20) * (k.herd.1 - k.herd.0 + 0.99)) as u32;
        for i in 0..count.saturating_sub(dead) as i32 {
            let p = at + vec2(h(30 + i) - 0.5, h(50 + i) - 0.5) * 9.0;
            let Some(y) = w.wade(p) else { continue };
            // 别落在崖壁上
            let steep = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].iter().any(|(a, b)| (w.ground(p.x + a, p.y + b) - y).abs() > 1.1);
            if steep {
                continue;
            }
            self.next += 1;
            self.beasts.push(Beast {
                kind: n,
                herd,
                pos: vec3(p.x, y, p.y),
                vel: Vec2::ZERO,
                yaw: h(70 + i) * 6.28,
                mood: Mood::Calm,
                phase: h(80 + i),
                time: h(90 + i) * 50.0,
                body: Body::default(),
                home: at,
                goal: None,
                rest: h(60 + i) * 6.0,
                hp: k.tough,
                hunger: h(40 + i),
                wary: 0.0,
                den,
                id: self.next,
                col: None,
            });
        }
    }
    /// 世界走完一步之后，动物再走一步。torch：玩家手里举着火
    pub fn step(&mut self, w: &mut Sim, torch: bool, still: bool) {
        for (k, e) in std::mem::take(&mut w.bumps) {
            if let Some(i) = self.beasts.iter().position(|b| b.id + FIRST == k) {
                self.beasts[i].hp -= e;
                self.beasts[i].wary = 6.0;
            }
        }
        // 爆炸
        if w.fx.len() < self.booms {
            self.booms = 0;
        }
        let new: Vec<(Vec3, f32)> = w.fx[self.booms..].iter().filter_map(|f| if let Fx::Boom { p, r } = f { Some((*p, *r)) } else { None }).collect();
        self.booms = w.fx.len();
        for (p, r) in new {
            self.hurt(p, r, 400.0);
            self.scare(p, 60.0);
        }
        if self.beasts.is_empty() {
            return;
        }
        let me = flat(w.focus);
        for i in 0..self.beasts.len() {
            let d = flat(self.beasts[i].pos).distance(me);
            let t = w.ticks + self.beasts[i].id as u64;
            // 越远算得越稀
            let every = if d < 60.0 { 1 } else if d < 130.0 { 3 } else { 8 };
            if t % every != 0 {
                continue;
            }
            let dt = DT * every as f32;
            // 近处的和人一样每步都算，远处没有人看，也不会有什么事
            if d < 60.0 {
                let tall = 1.2 * self.kinds[self.beasts[i].kind].size;
                let b = &mut self.beasts[i];
                b.body.step(&w.touch(b.pos, tall), w.lib(), tall, dt);
            }
            if t % (12.max(every) / every * every) == 0 {
                self.think(w, i, torch, still);
            }
            self.go(w, i, dt);
            self.touch(w, i, d);
        }
        // 靠得太近就互相让开
        if w.ticks % 4 == 0 {
            for i in 0..self.beasts.len() {
                for j in i + 1..self.beasts.len() {
                    let (a, b) = (&self.beasts[i], &self.beasts[j]);
                    let d = flat(a.pos) - flat(b.pos);
                    let room = 0.55 * (self.kinds[a.kind].size + self.kinds[b.kind].size);
                    if a.herd == b.herd && d.length() < room {
                        let u = d.normalize_or(vec2(1.0, 0.0)) * (room - d.length()) * 0.06;
                        for (n, u) in [(i, u), (j, -u)] {
                            let p = self.beasts[n].pos + vec3(u.x, 0.0, u.y);
                            if w.pace(flat(p)).is_some_and(|y| (y - p.y).abs() < 0.8) {
                                self.beasts[n].pos = p;
                            }
                        }
                    }
                }
            }
        }
        self.bury(w);
    }
    /// 离得近的才有碰撞体，扔东西能砸中
    fn touch(&mut self, w: &mut Sim, i: usize, d: f32) {
        let b = &mut self.beasts[i];
        let k = &self.kinds[b.kind];
        let mid = b.pos + Vec3::Y * (k.legs + 0.1) * k.size;
        match b.col {
            Some(c) if d > 50.0 => {
                w.phys.remove_collider(c);
                b.col = None;
            }
            Some(c) => {
                if let Some(c) = w.phys.colliders.get_mut(c) {
                    c.set_translation(mid);
                }
            }
            None if d < 40.0 => {
                let c = ColliderBuilder::ball(0.42 * k.size.max(0.5))
                    .translation(mid)
                    .collision_groups(groups(G_PLAYER, G_SOLID))
                    .user_data(AGENT + (FIRST + b.id) as u128);
                b.col = Some(w.phys.insert_collider(c, None));
            }
            None => {}
        }
    }
    fn think(&mut self, w: &mut Sim, i: usize, torch: bool, still: bool) {
        let k = self.kinds[self.beasts[i].kind].clone();
        let p = self.beasts[i].pos;
        let here = flat(p);
        let me = w.focus - Vec3::Y * 0.9;
        let to_me = p.distance(me);
        let night = !(5.5..19.5).contains(&w.hour);
        self.beasts[i].hunger += 0.0006 * if night { 2.0 } else { 1.0 };
        // 火：看见就躲，身上着了更要跑
        let hot = w.too_hot(p);
        if hot {
            self.beasts[i].hp -= k.tough * 0.08;
        }
        // 身上着了火：往水里冲，附近没有水就照旧躲着火跑
        if self.beasts[i].body.burn > 0.0 {
            self.beasts[i].hp -= k.tough * 0.012;
            if let Some(to) = water_near(w, p, 26.0) {
                let b = &mut self.beasts[i];
                (b.mood, b.goal, b.rest) = (Mood::Flee, Some(to), 1.2);
                return;
            }
        }
        let fire = w.nav.fires.iter().copied().filter(|f| f.distance(p) < 15.0).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        let mut from = fire;
        if torch && to_me < if k.hunter { self.dread } else { k.shy } {
            from = Some(me);
        }
        let shy = k.shy * if still { 0.45 } else { 1.0 };
        if !k.hunter {
            if to_me < shy && from.is_none() {
                from = Some(me);
            }
            // 狼
            let wolf = self.beasts.iter().filter(|b| self.kinds[b.kind].hunter && b.mood == Mood::Hunt || self.kinds[b.kind].hunter && b.pos.distance(p) < 9.0);
            let wolf = wolf.map(|b| b.pos).filter(|q| q.distance(p) < 22.0).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
            from = wolf.or(from);
        } else if self.beasts[i].wary > 0.0 && to_me < 24.0 && from.is_none() {
            from = Some(me);
        }
        if let Some(f) = from {
            let herd = self.beasts[i].herd;
            let u = (here - flat(f)).normalize_or(vec2(1.0, 0.0));
            let bend = (hash(self.beasts[i].id as i32, (w.ticks / 90) as i32, 1) - 0.5) * 0.9;
            let b = &mut self.beasts[i];
            b.goal = Some(here + Vec2::from_angle(bend).rotate(u) * 14.0);
            b.mood = Mood::Flee;
            b.rest = 1.2;
            // 一只跑，整群都警觉
            for o in self.beasts.iter_mut().filter(|o| o.herd == herd && o.mood == Mood::Calm && o.pos.distance(p) < 16.0) {
                (o.mood, o.rest, o.goal) = (Mood::Alert, 1.0, None);
                o.yaw = (f.x - o.pos.x).atan2(f.z - o.pos.z) + std::f32::consts::PI;
            }
            return;
        }
        if k.hunter && self.prowl(w, i, night) {
            return;
        }
        let b = &mut self.beasts[i];
        if matches!(b.mood, Mood::Flee | Mood::Hunt | Mood::Eat) && b.rest <= 0.0 {
            (b.mood, b.rest, b.goal) = (Mood::Alert, 1.5, None);
        }
        if b.rest > 0.0 || b.goal.is_some() {
            return;
        }
        b.mood = Mood::Calm;
        // 吃草：脚下的草真的会变短
        if !k.hunter {
            if let Some(c) = w.field.cell(p.x, p.z) {
                if w.field.grass[c] > 0.35 {
                    w.field.grass[c] -= 0.06;
                    b.hunger = (b.hunger - 0.1).max(0.0);
                }
            }
        }
        let to = if here.distance(b.home) > 34.0 { b.home } else { here + vec2(w.rng.r(-7.0, 7.0), w.rng.r(-7.0, 7.0)) };
        b.goal = Some(to);
        b.rest = w.rng.r(3.0, 9.0);
    }
    /// 狼：先找现成的肉，再找猎物，夜里也敢靠近人
    fn prowl(&mut self, w: &mut Sim, i: usize, night: bool) -> bool {
        let p = self.beasts[i].pos;
        if self.beasts[i].wary > 0.0 {
            return false;
        }
        // 有肉味的：蛋白多、又吃得下去
        let meat = |m: MatId| {
            let m = w.lib().get(m);
            m.made.protein > 0.15 && m.food() > 0.0
        };
        let food = (0..w.parts.len())
            .filter(|j| w.parts[*j].alive && meat(w.parts[*j].mat))
            .map(|j| (j, w.pos(j)))
            .filter(|(_, q)| q.distance(p) < 32.0)
            .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)));
        if let Some((j, q)) = food {
            let b = &mut self.beasts[i];
            if q.distance(p) > 1.3 {
                (b.mood, b.goal, b.rest) = (Mood::Hunt, Some(flat(q)), 2.0);
                return true;
            }
            (b.mood, b.goal, b.rest) = (Mood::Eat, None, 1.0);
            b.yaw = (p.x - q.x).atan2(p.z - q.z);
            b.hunger = (b.hunger - 0.03).max(0.0);
            let part = &mut w.parts[j];
            part.mass -= 0.35;
            if part.mass < 0.6 {
                w.remove(j);
                w.rebuild();
            }
            return true;
        }
        let den = self.beasts[i].den;
        if !den && self.beasts[i].hunger < if night { 0.2 } else { 0.5 } {
            return false;
        }
        let prey = |b: &&Beast| !self.kinds[b.kind].hunter && b.pos.distance(p) < 55.0;
        let prey = self.beasts.iter().filter(prey).min_by(|a, b| a.pos.distance(p).total_cmp(&b.pos.distance(p))).map(|b| (b.id, b.pos));
        let me = w.focus - Vec3::Y * 0.9;
        // 守窝的不管白天黑夜，走近了就扑；离窝远了就不追
        let close = if den { self.reach > 0.0 && flat(me).distance(self.beasts[i].home) < 14.0 } else { night && me.distance(p) < self.reach };
        if close && prey.is_none_or(|q| q.1.distance(p) > me.distance(p)) {
            let b = &mut self.beasts[i];
            (b.mood, b.goal, b.rest) = (Mood::Hunt, Some(flat(me)), 1.0);
            if me.distance(p) < 1.7 {
                self.bite = Some((me - p).normalize_or(Vec3::X));
                (b.wary, b.hunger) = (7.0, b.hunger - 0.1);
            }
            return true;
        }
        let Some((id, q)) = prey.filter(|_| !den) else { return false };
        let b = &mut self.beasts[i];
        (b.mood, b.goal, b.rest) = (Mood::Hunt, Some(flat(q)), 1.0);
        if q.distance(p) < 1.8 {
            if let Some(o) = self.beasts.iter_mut().find(|o| o.id == id) {
                o.hp -= 45.0;
            }
        }
        true
    }
    /// 朝目标走，绕开水、火、墙和陡坡
    fn go(&mut self, w: &mut Sim, i: usize, dt: f32) {
        let k = &self.kinds[self.beasts[i].kind];
        let b = &mut self.beasts[i];
        b.time += dt;
        b.rest -= dt;
        b.wary -= dt;
        let here = flat(b.pos);
        let speed = match b.mood {
            Mood::Flee | Mood::Hunt => k.run,
            Mood::Alert | Mood::Eat => 0.0,
            Mood::Calm => k.walk,
        } * b.body.pace();
        let mut want = Vec2::ZERO;
        if let Some(g) = b.goal {
            let d = g - here;
            if d.length() < 0.8 {
                b.goal = None;
            } else if speed > 0.0 {
                let u = d.normalize();
                let ok = [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.6, -1.6, 2.3, -2.3].into_iter().map(|a| Vec2::from_angle(a).rotate(u)).find(|u| {
                    // 近处也探：紧挨着的窄树根、石头，只看远处会漏掉，一直撞着不动
                    [0.4, 0.8 + speed * 0.12].into_iter().all(|r| {
                        let q = here + *u * r;
                        w.pace(q).is_some_and(|y| (y - b.pos.y).abs() < 1.1) && !w.too_hot(vec3(q.x, b.pos.y, q.y))
                    })
                });
                match ok {
                    Some(u) => want = u * speed.min(d.length() * 2.5 + 0.6),
                    None => b.goal = None,
                }
            }
        }
        b.vel += (want - b.vel) * (1.0 - (-dt * 6.0f32).exp());
        let v = b.vel.length();
        if v < 0.03 {
            return;
        }
        let to = here + b.vel * dt;
        match w.pace(to) {
            Some(y) if (y - b.pos.y).abs() < 1.3 => {
                let y = b.pos.y + (y - b.pos.y) * (1.0 - (-dt * 14.0f32).exp());
                b.pos = vec3(to.x, y, to.y);
            }
            _ => {
                b.vel = Vec2::ZERO;
                b.goal = None;
            }
        }
        let t = std::f32::consts::TAU;
        let d = ((-b.vel.x).atan2(-b.vel.y) - b.yaw + t / 2.0).rem_euclid(t) - t / 2.0;
        b.yaw += d * (1.0 - (-dt * 8.0f32).exp());
        b.phase += v * dt * if v > 3.0 { 0.42 } else { 0.9 } / k.size.max(0.4);
    }
    /// 倒下的变成一块肉，留在世界里
    fn bury(&mut self, w: &mut Sim) {
        let mut i = 0;
        while i < self.beasts.len() {
            if self.beasts[i].hp > 0.0 {
                i += 1;
                continue;
            }
            let b = self.beasts.remove(i);
            if let Some(c) = b.col {
                w.phys.remove_collider(c);
            }
            let l = self.lost.entry(b.herd).or_default();
            *l = (l.0 + 1, w.ticks as u32);
            if let (Some(m), true) = (self.meat, w.awake_at(flat(b.pos))) {
                let k = &self.kinds[b.kind];
                for n in 0..if k.kg > 10.0 { 2 } else { 1 } {
                    w.spawn_loose(m, k.kg.min(6.0), b.pos + vec3(n as f32 * 0.4, 0.4, 0.0), Vec3::Y, 37.0);
                }
                w.rebuild();
            }
        }
    }
    /// 有狼正冲着站在 me 的人来
    pub fn stalks(&self, me: Vec2) -> bool {
        self.beasts.iter().any(|b| {
            self.kinds[b.kind].hunter && b.mood == Mood::Hunt && flat(b.pos).distance(me) < 26.0 && b.goal.is_some_and(|g| g.distance(me) < 4.0)
        })
    }
    /// 伤到 at 周围 r 米内的动物
    pub fn hurt(&mut self, at: Vec3, r: f32, e: f32) -> bool {
        let mut hit = false;
        for b in &mut self.beasts {
            let d = (b.pos + Vec3::Y * 0.5 * self.kinds[b.kind].size).distance(at);
            if d < r {
                b.hp -= e * (1.0 - d / r * 0.6);
                b.wary = 8.0;
                hit = true;
            }
        }
        hit
    }
    /// 水柱从 a 冲到 b，路上的都被浇湿
    pub fn douse(&mut self, a: Vec3, b: Vec3, dt: f32) {
        for o in self.beasts.iter_mut() {
            if near_line(o.pos + Vec3::Y * 0.5 * self.kinds[o.kind].size, a, b) < 0.8 {
                o.body.douse(dt);
            }
        }
    }
    /// 巨响：附近的都跑
    pub fn scare(&mut self, at: Vec3, r: f32) {
        for b in self.beasts.iter_mut().filter(|b| b.pos.distance(at) < r) {
            let u = (flat(b.pos) - flat(at)).normalize_or(vec2(1.0, 0.0));
            (b.mood, b.goal, b.rest, b.wary) = (Mood::Flee, Some(flat(b.pos) + u * 30.0), 4.0, 5.0);
        }
    }
    /// 换了地方：全部重新放
    pub fn clear(&mut self, w: &mut Sim) {
        for c in self.beasts.drain(..).filter_map(|b| b.col) {
            w.phys.remove_collider(c);
        }
        self.cells.clear();
    }
}
fn cell_id(c: (i32, i32)) -> u32 {
    ((c.0 + 2048) as u32) << 12 | (c.1 + 2048) as u32
}
