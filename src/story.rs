//! 剧情：对话、任务和完成条件。条件只看世界状态，玩家用什么办法都算数。
use std::collections::{HashMap, HashSet};

use engine::content::lang::Def;
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::weather::Sky;

use crate::people::People;

/// 记在世界大事里：已经有滑翔布
pub const GLIDE: &str = "glide";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// 前置没完成
    Locked,
    /// 可以去找人接
    Open,
    Active,
    Done,
}
pub struct Talk {
    pub npc: usize,
    /// 说话的人叫什么；内容更新后人的次序会变
    name: String,
    pub lines: Vec<String>,
    pub at: usize,
    /// 当前这句已经显示了多久
    pub age: f32,
    /// 说完之后开始哪个任务
    start: Option<String>,
}
#[derive(Default)]
pub struct Story {
    pub active: HashMap<String, f32>,
    pub done: Vec<String>,
    /// 已解锁的工具
    pub tools: [bool; 7],
    pub talk: Option<Talk>,
    /// 完成了但还没听到感谢的话
    pub thanks: Vec<String>,
    hold: HashMap<String, f32>,
    /// 船要把人送到哪个地点，主循环看到就动身
    pub sail: Option<String>,
    /// 灯塔点亮后过了多久
    pub ending: Option<f32>,
    pub cheer: Vec<String>,
    pub played: f32,
    chat: usize,
    supply: f32,
    /// 前置没做完，但人已经自己走到了后面，可以先接
    early: HashSet<String>,
    /// 还没做完，不过人已经走远了，先不拿它当眼前的事
    aside: HashSet<String>,
}

/// 同样记在世界大事里，所以跟着存档走：提前能接的任务、最近接下的任务、玩家自己选来看的任务
const EARLY: &str = "early:";
/// 听过了的新鲜话：谁、哪个任务以后的
const HEARD: &str = "heard:";
const TRACK: &str = "track:";
const PIN: &str = "pin:";
fn mark(sim: &mut Sim, tag: &str, q: Option<&str>) {
    sim.happened.retain(|h| !h.starts_with(TRACK) && !h.starts_with(PIN));
    if let Some(q) = q {
        sim.happened.insert(format!("{tag}{q}"));
    }
}

/// give 指令里各件工具的名字
pub const NAMES: [&str; 7] = ["hand", "hammer", "fire", "water", "cold", "zap", "place"];

/// 把“名字(参数, 参数)”拆开
pub(crate) fn call(s: &str) -> (&str, Vec<&str>) {
    let Some((f, rest)) = s.trim().split_once('(') else { return (s.trim(), vec![]) };
    (f.trim(), rest.trim_end_matches(')').split(',').map(|x| x.trim()).collect())
}

/// 一个人搬不动的重量，公斤
const HEAVY: f32 = 150.0;
/// 上面紧压着搬不动的东西，抽不出来
fn buried(w: &Sim, i: usize) -> bool {
    let (lo, hi) = w.part_aabb(i);
    let c = (lo + hi) / 2.0;
    let on = |j: usize| {
        let (a, b) = w.part_aabb(j);
        w.parts[j].alive && w.parts[j].body != w.parts[i].body && w.body_mass(j) > HEAVY && a.y > c.y - 0.1 && b.y > hi.y && a.x < c.x && b.x > c.x && a.z < c.z && b.z > c.z
    };
    w.near(vec3(c.x, hi.y, c.z), vec3(c.x, hi.y + 0.2, c.z)).into_iter().any(on)
}
/// 停在熔岩的壳上，底下陷进去了几厘米：两百多公斤的东西卡在里头，推不出来
pub(crate) fn mired(w: &Sim, i: usize) -> bool {
    let low = w.siblings(i).iter().filter(|j| w.parts[**j].body == w.parts[i].body).map(|j| w.part_aabb(*j).0.y).fold(f32::INFINITY, f32::min);
    w.field.cell(w.pos(i).x, w.pos(i).z).is_some_and(|c| w.field.molten(c) && low < w.field.h[c] + w.field.depth(c) - 0.04)
}
/// 这一件里头盛着多少公斤东西
pub(crate) fn content(p: &Part) -> f32 {
    p.mix.as_ref().map_or(0.0, |x| x.items.iter().map(|q| q.1).sum())
}
/// 任务要用的东西被毁掉、压住、玩家又不在旁边时，悄悄补一份，免得走进死胡同
fn restock(w: &mut Sim, list: &[String]) {
    for l in list {
        let v: Vec<&str> = l.split_whitespace().collect();
        // 第四个数是搬出去多远还算在，不写是 24 米
        let (name, x, y, far, core) = match v[..] {
            [name, x, y] => (name, x, y, 24.0, 0.0),
            [name, x, y, far] => (name, x, y, far.parse().unwrap_or(24.0), 0.0),
            [name, x, y, far, core] | [name, x, y, far, core, _] => (name, x, y, far.parse().unwrap_or(24.0), core.parse().unwrap_or(0.0)),
            _ => continue,
        };
        let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) else { continue };
        let Ok(b) = w.pg.clone().build(name, 1) else { continue };
        if vec2(w.focus.x, w.focus.z).distance(vec2(x, -y)) < 14.0 || !w.awake_at(vec2(x, -y)) {
            continue;
        }
        // 沉在或漂在深水里的捞不上来，也算没了
        let sea = |i: usize| w.field.cell(w.pos(i).x, w.pos(i).z).is_some_and(|c| w.field.depth(c) > 2.0 && w.pos(i).y < w.field.h[c] + w.field.depth(c) + 0.7);
        // 岛上别处的同样东西不算：可能隔着河，过不去
        let here = |i: usize| vec2(w.pos(i).x, w.pos(i).z).distance(vec2(x, -y)) < far;
        // 裹在外面的冰本来就是要化掉的，不算在内
        let ice = w.lib().find("ice");
        let good = |i: usize, p: &Part| p.alive && Some(p.mat) != ice && w.ents[p.ent].name == name && p.level == 0 && p.char < 0.5 && p.hp > 0.0 && here(i);
        // 陷在熔岩里的也捞不上来。大半沉到面下的，上头再结了壳也是冻死在里面
        let pit = |i: usize| {
            // 陷得浅的，等人走开了再收
            let left = vec2(w.focus.x, w.focus.z).distance(vec2(w.pos(i).x, w.pos(i).z)) > 8.0;
            left && mired(w, i) || w.field.cell(w.pos(i).x, w.pos(i).z).is_some_and(|c| {
                let over = w.pos(i).y - w.field.h[c] - w.field.depth(c);
                w.field.molten(c) && over < if w.field.holds(c) { 0.0 } else { 0.5 }
            })
        };
        let sunk: Vec<usize> = (0..w.parts.len()).filter(|i| w.parts[*i].alive && w.ents[w.parts[*i].ent].name == name && !w.is_fixed(*i) && Some(w.parts[*i].body) != w.held && here(*i) && pit(*i)).collect();
        let left = w.parts.iter().enumerate().filter(|(i, p)| good(*i, p) && !sunk.contains(i) && !sea(*i) && !buried(w, *i)).count();
        let one = b.parts.iter().filter(|p| Some(p.mat) != ice).count();
        let made = one * list.iter().filter(|o| o.split(' ').next() == Some(name)).count();
        // 写了第五个数的，没有这么重的一整块就不能用了：灯轴断了，光剩两只轮子
        let split = core > 0.0 && w.parts.iter().any(|p| p.alive && w.ents[p.ent].name == name) && !w.parts.iter().enumerate().any(|(i, p)| good(i, p) && p.mass >= core);
        // 盛着东西的，里头的烧光漏光了，壳还在也不能用：油盆里没了油就再也点不着
        let full = b.parts.iter().filter_map(|p| p.fill.as_ref()).map(|f| f.items.iter().map(|q| q.1).sum::<f32>()).fold(0.0, f32::max);
        let dry = full > 1.0 && !(0..w.parts.len()).any(|i| {
            let p = &w.parts[i];
            p.alive && w.ents[p.ent].name == name && here(i) && (p.burning || content(p) > full * 0.1)
        });
        // 少了大半件就补一件
        if left * 2 + one < made * 2 || split || dry {
            // 陷在熔岩里的就当沉下去了，连着的也一起，免得轮子没了还剩一根光杆
            let went = |i: &usize| sunk.iter().any(|j| w.parts[*j].body == w.parts[*i].body);
            let mut old: Vec<usize> = (0..w.parts.len()).filter(went).collect();
            // 断了的那根连同碎冰、轮子没了剩下的光杆先收走，免得堆在原地卡住新的，提示也还指着它
            if core > 0.0 {
                old.extend((0..w.parts.len()).filter(|i| w.parts[*i].alive && w.ents[w.parts[*i].ent].name == name && here(*i) && Some(w.parts[*i].body) != w.held));
            }
            // 空了又搬不走的，得先收掉，新的才有地方摆
            if dry {
                old.extend((0..w.parts.len()).filter(|i| w.parts[*i].alive && w.ents[w.parts[*i].ent].name == name && here(*i) && w.is_fixed(*i)));
            }
            for i in old {
                if w.parts[i].alive {
                    w.remove(i);
                }
            }
            // 原来的地方被压住了，就摆在旁边
            let ring = (0..8).map(|k| Vec2::from_angle(k as f32 * 0.785) * 2.2);
            let free = |d: &Vec2| {
                let p = vec3(x + d.x, w.ground(x + d.x, -y + d.y) + 0.5, -y + d.y);
                !w.near(p - Vec3::splat(0.45), p + Vec3::splat(0.45)).into_iter().any(|i| !w.is_fixed(i) && w.body_mass(i) > HEAVY)
            };
            let Some(d) = std::iter::once(Vec2::ZERO).chain(ring).find(free) else { continue };
            let p = vec3(x + d.x, w.ground(x + d.x, -y + d.y) + 0.1, -y + d.y);
            // 第六个数：朝向，和场景里 at 的 rot 一样是度
            let turn = v.get(5).and_then(|r| r.parse::<f32>().ok()).map_or(0.4, f32::to_radians);
            let _ = w.spawn_asset(name, p, turn);
        }
    }
}
/// 判断一个条件此刻是否成立
pub fn holds(w: &mut Sim, people: &mut People, cond: &str) -> bool {
    // 逐条都算一遍：两地连通要一直在后台找路
    cond.split('&').fold(true, |ok, c| one(w, people, c) && ok)
}
fn one(w: &mut Sim, people: &mut People, cond: &str) -> bool {
    let (f, a) = call(cond);
    let num = |i: usize| a.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
    if f == "link" {
        return a.len() == 2 && people.linked(a[0], a[1]);
    }
    if f == "north" {
        // 人在这条东西线的北边
        return -w.focus.z > num(0);
    }
    let Some(s) = a.first().and_then(|n| people.spot(n)).cloned() else { return false };
    if f == "at" {
        return vec2(w.focus.x, w.focus.z).distance(s.at) < num(1);
    }
    let flat = |p: Vec3| vec2(p.x, p.z).distance(s.at);
    if f == "reach" {
        // 路通了，或者人已经自己翻过去了
        let there = people.spot(a[1]).is_some_and(|b| vec2(w.focus.x, w.focus.z).distance(b.at) < b.r + 3.0);
        return there || people.linked(a[0], a[1]);
    }
    // 离得太远，那里的东西没在算，不下结论
    if !w.awake_at(s.at) {
        return false;
    }
    let iron = w.lib().find("iron");
    let water = w.lib().find("water");
    let ids = || (0..w.parts.len()).filter(|i| w.parts[*i].alive);
    match f {
        "burning" => ids().any(|i| w.parts[i].burning && flat(w.pos(i)) < s.r + 0.3),
        "iron" => {
            let own = |i: usize| matches!(w.ents[w.parts[i].ent].name.as_str(), "anvil" | "cauldron");
            let kg: f32 = ids()
                .filter(|i| Some(w.parts[*i].mat) == iron && !own(*i) && !w.is_fixed(*i))
                .filter(|i| Some(w.parts[*i].body) != w.held && flat(w.pos(*i)) < s.r)
                .map(|i| w.parts[i].mass)
                .sum();
            kg >= num(1)
        }
        "hot" => ids().any(|i| {
            let p = &w.parts[i];
            let kg = p.mix.as_ref().map_or(0.0, |x| x.items.iter().filter(|q| Some(q.0) == water).map(|q| q.1).sum());
            kg > 4.0 && p.t >= num(1) && flat(w.pos(i)) < s.r
        }),
        // 这里还有酸在起作用
        "acid" => {
            let acid = w.lib().find("acid");
            let near = |c: &usize| w.field.main_liquid(*c) == acid && acid.is_some() && w.field.depth(*c) > 0.002;
            w.field.around(s.at, s.r).iter().any(near)
        }
        "calm" => {
            let part = ids().any(|i| w.parts[i].burning && flat(w.pos(i)) < s.r + 1.5);
            !part && w.field.around(s.at, s.r + 1.5).into_iter().all(|i| w.field.fire[i] <= 0.0)
        }
        "lit" => {
            let g = w.ground(s.at.x, s.at.y);
            // 灯塔要是塌了，在原地生一堆火也算数
            // 风车每隔一会儿供一次电，一次管 0.6 秒；比这长的是法杖打上去的，只是闪一下
            let fed = |k: f32| k > 0.0 && k <= 0.61;
            let fallen = !ids().any(|i| w.parts[i].lamp && flat(w.pos(i)) < s.r && w.pos(i).y > g + 4.2);
            ids().any(|i| {
                let p = &w.parts[i];
                let q = w.pos(i);
                flat(q) < s.r && (p.lamp && fed(p.power) || p.burning && (fallen || q.y > g + 4.2))
            })
        }
        "wet" => {
            let c = w.field.around(s.at, s.r);
            let n = c.iter().filter(|i| w.field.damp[**i] > 0.35 || w.field.depth(**i) > 0.01).count();
            n as f32 >= num(1) * c.len() as f32
        }
        "thawed" => {
            let c = w.field.around(s.at, s.r);
            c.iter().filter(|i| w.field.ice[**i] < 0.02).count() * 10 >= c.len() * 9
        }
        "stuff" => {
            let (mat, wet) = (a.get(1).and_then(|m| w.lib().find(m)), if a.len() > 4 { num(4) } else { 1.0 });
            // 第六个数：最多多烫
            let cool = if a.len() > 5 { num(5) } else { f32::INFINITY };
            let good = |i: &usize| {
                let p = &w.parts[*i];
                Some(p.mat) == mat && p.mix.is_none() && p.t <= cool && p.mass >= num(3) && p.wet <= wet * p.mass && p.char < 0.5 && !p.burning && !w.is_fixed(*i) && Some(p.body) != w.held && flat(w.pos(*i)) < s.r
            };
            ids().filter(good).count() >= num(2) as usize
        }
        // 这里的锅或桶里盛着这么多公斤某样东西，材料写 any 就是不管什么
        "holds" => {
            let mat = a.get(1).and_then(|m| w.lib().find(m));
            let any = a.get(1) == Some(&"any");
            let of = |i: usize| w.parts[i].mix.as_ref().map_or(0.0, |x| x.items.iter().filter(|q| any || Some(q.0) == mat).map(|q| q.1).sum::<f32>());
            ids().any(|i| flat(w.pos(i)) < s.r && of(i) >= num(2))
        }
        // 这里散放着的某样东西一共有这么多公斤，手里的不算
        "heap" => {
            let mat = a.get(1).and_then(|m| w.lib().find(m));
            let ok = |i: &usize| Some(w.parts[*i].mat) == mat && w.parts[*i].mix.is_none() && Some(w.parts[*i].body) != w.held && flat(w.pos(*i)) < s.r;
            ids().filter(ok).map(|i| w.parts[i].mass).sum::<f32>() >= num(2)
        }
        // 这一片的沼气淡了：平均多浓不超过这么多
        "airy" => w.fumes(vec3(s.at.x, 0.0, s.at.y), s.r) <= num(1),
        "flock" => {
            let mut n = people.npcs.iter().filter(|n| n.beast).peekable();
            n.peek().is_some() && n.all(|n| flat(n.pos) < s.r + 0.4)
        }
        _ => false,
    }
}

impl Story {
    pub fn new(all_tools: bool) -> Story {
        let mut s = Story { tools: [all_tools; 7], ..Default::default() };
        s.tools[0] = true;
        s.tools[1] = true;
        s
    }
    pub fn stage(&self, q: &Def) -> Stage {
        let a = q.str("after");
        if self.done.contains(&q.name) {
            Stage::Done
        } else if self.active.contains_key(&q.name) {
            Stage::Active
        } else if (a.is_empty() || self.done.iter().any(|d| d == a) || self.early.contains(&q.name)) && q.lines("also").iter().all(|a| self.done.contains(a)) {
            Stage::Open
        } else {
            Stage::Locked
        }
    }
    /// 正在进行或等着接的主线
    pub fn main_quest<'a>(&self, sim: &'a Sim) -> Option<(&'a Def, Stage)> {
        let left = || sim.pg.defs("quest").filter(|q| q.num("side", 0.0) == 0.0).map(|q| (q, self.stage(q))).filter(|x| x.1 != Stage::Done);
        // 人已经走到后面去了，就先说后面的；后面没有能做的再回头
        left().find(|x| x.1 != Stage::Locked && !self.aside.contains(&x.0.name)).or_else(|| left().next())
    }
    /// 玩家眼前在做的任务：最近接下或者自己选的那个，没有就是主线
    pub fn focus<'a>(&self, sim: &'a Sim) -> Option<(&'a Def, Stage)> {
        let pick = |tag: &str| sim.happened.iter().find_map(|h| h.strip_prefix(tag)).and_then(|n| sim.pg.def("quest", n));
        let live = |q: &Def| matches!(self.stage(q), Stage::Open | Stage::Active);
        let q = pick(PIN).filter(|q| live(q)).or_else(|| pick(TRACK).filter(|q| live(q) && !self.aside.contains(&q.name)));
        q.map(|q| (q, self.stage(q))).or_else(|| self.main_quest(sim))
    }
    /// 手上除了眼前这个，还有哪些没做完的
    pub fn others<'a>(&self, sim: &'a Sim) -> Vec<(&'a Def, Stage)> {
        let now = self.focus(sim).map(|f| f.0.name.clone());
        let main = self.main_quest(sim).map(|m| m.0.name.clone());
        let all = sim.pg.defs("quest").map(|q| (q, self.stage(q)));
        all.filter(|(q, s)| Some(&q.name) != now.as_ref() && (*s == Stage::Active || Some(&q.name) == main.as_ref())).collect()
    }
    /// 换一个任务看
    pub fn next_focus(&self, sim: &mut Sim) -> Option<String> {
        let pg = sim.pg.clone();
        let mut list: Vec<String> = self.others(sim).iter().map(|o| o.0.name.clone()).collect();
        let now = self.focus(sim)?.0.name.clone();
        // 过了岔路口，几章先做哪个都行，还没接的主线也能换着看
        if pg.defs("quest").any(|q| q.num("fork", 0.0) > 0.0 && self.done.contains(&q.name)) {
            list.extend(pg.defs("quest").filter(|q| q.num("side", 0.0) == 0.0 && self.stage(q) == Stage::Open).map(|q| q.name.clone()));
        }
        list.push(now.clone());
        let order = |n: &String| pg.defs("quest").position(|q| q.name == *n);
        list.sort_by_key(order);
        list.dedup();
        if list.len() < 2 {
            return None;
        }
        let k = list.iter().position(|n| *n == now)?;
        let to = list[(k + 1) % list.len()].clone();
        mark(sim, PIN, Some(&to));
        pg.def("quest", &to).map(|q| q.title.clone())
    }
    /// 前面的事没做完也能往后走：看人到了哪里
    fn wander(&mut self, sim: &mut Sim, people: &mut People) {
        let pg = sim.pg.clone();
        for q in pg.defs("quest") {
            let key = format!("{EARLY}{}", q.name);
            if self.early.contains(&q.name) || sim.happened.contains(&key) {
                self.early.insert(q.name.clone());
            } else if !q.str("early").is_empty() && self.stage(q) == Stage::Locked && self.meets(sim, people, q.str("early")) {
                sim.happened.insert(key);
                self.early.insert(q.name.clone());
            }
            let away = !q.str("aside").is_empty() && self.stage(q) != Stage::Done && self.meets(sim, people, q.str("aside"));
            if away {
                self.aside.insert(q.name.clone());
            } else {
                self.aside.remove(&q.name);
            }
        }
    }
    /// 除了世界的状态，还能问哪些任务接过、做完了
    fn meets(&self, sim: &mut Sim, people: &mut People, cond: &str) -> bool {
        cond.split('&').all(|c| {
            let c = c.trim();
            let (no, c) = c.strip_prefix('!').map_or((false, c), |c| (true, c));
            let (f, a) = call(c);
            let quest = a.first().copied().unwrap_or("");
            no != match f {
                "done" => self.done.iter().any(|d| d == quest),
                "begun" => self.done.iter().any(|d| d == quest) || self.active.contains_key(quest),
                _ => holds(sim, people, c),
            }
        })
    }
    /// 这个人现在有没有事要说
    pub fn wants(&self, sim: &Sim, npc: &str) -> bool {
        sim.pg.defs("quest").any(|q| q.str("who") == npc && (self.stage(q) == Stage::Open || self.thanks.contains(&q.name)))
    }
    pub fn talk_to(&mut self, sim: &mut Sim, people: &mut People, k: usize) {
        let pg = sim.pg.clone();
        let name = people.npcs[k].name.clone();
        if people.npcs[k].beast {
            people.npcs[k].say = Some(("咩——".into(), 2.0));
            return;
        }
        people.npcs[k].say = None;
        let mut lines = vec![];
        let mut start = None;
        // 先道谢，再说新的事
        for q in pg.defs("quest").filter(|q| q.str("who") == name) {
            if let Some(i) = self.thanks.iter().position(|t| *t == q.name) {
                self.thanks.remove(i);
                lines.extend(q.lines("done"));
            }
        }
        if lines.is_empty() {
            if let Some(q) = pg.defs("quest").find(|q| q.str("who") == name && self.stage(q) == Stage::Open) {
                lines = q.lines("say");
                start = Some(q.name.clone());
            } else if let Some(q) = pg.defs("quest").find(|q| q.str("who") == name && self.stage(q) == Stage::Active) {
                lines = vec![q.str("hint").to_string()];
            } else if let Some(d) = pg.def("npc", &name) {
                // 眼下的事先说，没听过的头一个说；再往后和平常的话轮着来
                let mut news = self.news(d);
                news.reverse();
                let fresh = news.first().is_some_and(|(q, _)| sim.happened.insert(format!("{HEARD}{name}:{q}")));
                let l: Vec<String> = news.into_iter().map(|x| x.1).take(2).chain(d.lines("lines")).collect();
                if fresh {
                    self.chat = 0;
                    lines = vec![l[0].clone()];
                } else if !l.is_empty() {
                    self.chat += 1;
                    lines = vec![l[self.chat % l.len()].clone()];
                }
            }
        }
        if !lines.is_empty() {
            self.talk = Some(Talk { npc: k, name, lines, at: 0, age: 0.0, start });
        }
    }
    /// 下一句；全部说完时开始任务
    pub fn next_line(&mut self, sim: &mut Sim, people: &mut People) {
        let Some(t) = &mut self.talk else { return };
        // 字还没显示完，先一次显示完
        if t.age * 28.0 < t.lines[t.at].chars().count() as f32 {
            t.age = 99.0;
            return;
        }
        t.at += 1;
        t.age = 0.0;
        if t.at < t.lines.len() {
            return;
        }
        let start = t.start.take();
        self.talk = None;
        if let Some(q) = start {
            self.active.insert(q.clone(), 0.0);
            mark(sim, TRACK, Some(&q));
            let pg = sim.pg.clone();
            if let Some(d) = pg.def("quest", &q) {
                self.run(sim, people, d.str("begin"));
            }
        }
    }
    /// 从某个任务开始玩：它前面的主线都算做完，学到的本事、搬过去的人也都照办
    pub fn skip(&mut self, sim: &mut Sim, people: &mut People, to: &str) {
        let pg = sim.pg.clone();
        for q in pg.defs("quest").take_while(|q| q.name != to).filter(|q| q.num("side", 0.0) == 0.0) {
            self.pass(sim, people, q.str("begin"));
            self.pass(sim, people, q.str("finish"));
            // 做完以后留下的样子：桥修好了，矿口开着。要人到了那一片才改得动
            if let Some(s) = people.spot(q.str("at")).filter(|_| !q.str("left").is_empty()) {
                sim.arrive(vec3(s.at.x, sim.ground(s.at.x, s.at.y), s.at.y));
                self.run(sim, people, q.str("left"));
            }
            self.done.push(q.name.clone());
        }
        self.cheer.clear();
    }
    /// 跳过的任务只照办这几样：学到的本事、搬过去的人
    fn pass(&mut self, sim: &mut Sim, people: &mut People, script: &str) {
        for c in script.split(';') {
            match c.split_whitespace().next() {
                Some("give" | "move" | "bring") => self.run(sim, people, c),
                // 灯塔早就点着了，不再放一遍那场戏
                Some("end") => self.ending = Some(1000.0),
                _ => {}
            }
        }
    }
    /// 玩到一半跳到某个任务，直接开始做它。前面的主线都算做完，后面的都算没做
    pub fn jump(&mut self, sim: &mut Sim, people: &mut People, to: &str) {
        let pg = sim.pg.clone();
        let Some(q) = pg.def("quest", to) else { return };
        self.done.clear();
        self.active.clear();
        self.hold.clear();
        self.thanks.clear();
        (self.talk, self.ending, self.sail) = (None, None, None);
        self.skip(sim, people, to);
        self.active.insert(to.into(), 0.0);
        mark(sim, TRACK, Some(to));
        self.run(sim, people, q.str("begin"));
        // 要用的东西马上补齐
        self.supply = 1000.0;
    }
    /// 不管做没做到，算这个任务做完
    pub fn finish(&mut self, sim: &mut Sim, people: &mut People, name: &str) {
        let pg = sim.pg.clone();
        let Some(q) = pg.def("quest", name).filter(|q| !self.done.contains(&q.name)) else { return };
        self.talk = None;
        if !self.active.contains_key(name) {
            self.pass(sim, people, q.str("begin"));
        }
        self.complete(sim, people, q);
    }
    /// 执行剧情指令，分号隔开
    pub fn run(&mut self, sim: &mut Sim, people: &mut People, script: &str) {
        for c in script.split(';') {
            let v: Vec<&str> = c.split_whitespace().collect();
            let n = |i: usize| v.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
            match v.first().copied().unwrap_or("") {
                "give" if v.get(1) == Some(&"glide") => {
                    if sim.happened.insert(GLIDE.into()) {
                        self.cheer.push("得到滑翔布（在空中按住空格）".into());
                    }
                }
                "give" => {
                    if let Some(i) = NAMES.iter().position(|x| Some(x) == v.get(1)) {
                        if !self.tools[i] {
                            self.tools[i] = true;
                            let t = ["", "", "火", "水", "寒气", "电", ""][i];
                            self.cheer.push(format!("法杖苏醒：{t}（按 {} 切换）", i + 1));
                        }
                    }
                }
                "sky" => {
                    if let Some(s) = v.get(1).and_then(|s| Sky::parse(s)) {
                        // 后面加 free 就只起个头，过几分钟照常变天
                        sim.set_sky(s, v.get(2) != Some(&"free"));
                    }
                }
                "hour" if sim.hour > 4.0 && sim.hour < n(1) => sim.hour = n(1),
                "move" if v.len() == 3 => {
                    if let Some(p) = people.npcs.iter_mut().find(|p| p.name == v[1]) {
                        p.work = v[2].into();
                        p.eve = if v[2] == "yard" { v[2].into() } else { "fire_square".into() };
                    }
                }
                // 把人直接带到一个地方，以后就在那儿待着
                "bring" if v.len() == 3 => {
                    if let (Some(k), Some(s)) = (people.npcs.iter().position(|p| p.name == v[1]), people.spot(v[2]).cloned()) {
                        let at = s.at + vec2(1.2, 0.6);
                        people.place_npc(sim, k, vec3(at.x, sim.ground(at.x, at.y) + 0.92, at.y));
                        (people.npcs[k].work, people.npcs[k].eve) = (v[2].into(), v[2].into());
                        people.npcs[k].home = v[2].into();
                    }
                }
                // 做成的东西装车运走：收走这地方最合格的几块
                "load" if v.len() == 5 => {
                    if let (Some(s), mat) = (people.spot(v[1]).cloned(), sim.lib().find(v[2])) {
                        let flat = |i: usize| vec2(sim.pos(i).x, sim.pos(i).z).distance(s.at);
                        let good = |i: &usize| {
                            let p = &sim.parts[*i];
                            Some(p.mat) == mat && p.mass >= n(4) && p.char < 0.5 && !p.burning && !sim.is_fixed(*i) && flat(*i) < s.r
                        };
                        let mut all: Vec<usize> = (0..sim.parts.len()).filter(|i| sim.parts[*i].alive).filter(good).collect();
                        all.sort_by(|a, b| sim.parts[*a].char.total_cmp(&sim.parts[*b].char));
                        for i in all.into_iter().take(n(3) as usize) {
                            // 连着的一起走
                            let body = sim.parts[i].body;
                            for j in (0..sim.parts.len())
                                .filter(|j| sim.parts[*j].alive && sim.parts[*j].body == body)
                                .collect::<Vec<_>>()
                            {
                                sim.remove(j);
                            }
                        }
                    }
                }
                // 第三个数只收走这种材料的
                "clear" if v.len() == 3 || v.len() == 4 => {
                    let mat = v.get(3).and_then(|m| sim.lib().find(m));
                    if let Some(s) = people.spot(v[1]).cloned() {
                        let here = |i: &usize| sim.parts[*i].alive && mat.is_none_or(|m| sim.parts[*i].mat == m) && sim.ents[sim.parts[*i].ent].name == v[2] && vec2(sim.pos(*i).x, sim.pos(*i).z).distance(s.at) < s.r + 1.0;
                        let all: Vec<usize> = (0..sim.parts.len()).filter(here).collect();
                        all.into_iter().for_each(|i| sim.remove(i));
                    }
                }
                "sail" if v.len() == 2 => self.sail = Some(v[1].into()),
                // 第四个数是朝向，度
                "spawn" if v.len() == 4 || v.len() == 5 => {
                    let p = vec3(n(2), sim.ground(n(2), -n(3)) + 0.25, -n(3));
                    let _ = sim.spawn_asset(v[1], p, if v.len() == 5 { n(4).to_radians() } else { 0.3 });
                }
                // 摆在海拔 n(4) 米的地方，不管底下是什么
                "lay" if v.len() == 6 => {
                    let _ = sim.spawn_asset(v[1], vec3(n(2), n(4), -n(3)), n(5).to_radians());
                }
                // 地点里的空容器装上多少公斤、多少度的东西
                "fill" if v.len() == 5 => {
                    if let (Some(s), Some(m)) = (people.spot(v[1]).cloned(), sim.lib().find(v[2])) {
                        let near = |i: &usize| sim.parts[*i].alive && vec2(sim.pos(*i).x, sim.pos(*i).z).distance(s.at) < s.r;
                        if let Some(i) = (0..sim.parts.len()).filter(near).find(|i| sim.parts[*i].mix.as_ref().is_some_and(|x| x.open && x.items.is_empty())) {
                            sim.parts[i].mix.as_mut().unwrap().add(m, n(3));
                            for j in sim.siblings(i).to_vec() {
                                sim.parts[j].t = n(4);
                            }
                        }
                    }
                }
                "strike" => {
                    let p = vec3(n(1), sim.ground(n(1), -n(2)) + 0.6, -n(2));
                    sim.thunder(p, true);
                    // 这一刻刚摆出来的东西，按位置找的那张表里还没有，补着点上
                    for i in 0..sim.parts.len() {
                        if sim.parts[i].alive && !sim.parts[i].burning && sim.pos(i).distance(p) < 0.7 {
                            let a = sim.parts[i].area.min(1.5);
                            sim.heat_part(i, 900.0 * a);
                            sim.ignite_part(i);
                        }
                    }
                }
                "say" if v.len() >= 3 => {
                    if let Some(p) = people.npcs.iter_mut().find(|p| p.name == v[1]) {
                        p.say = Some((v[2].into(), 5.0));
                    }
                }
                "end" => {
                    self.ending = Some(0.0);
                    sim.set_sky(Sky::Cloudy, false);
                }
                _ => {}
            }
        }
    }
    /// 内容更新了：接过、做完的都算数，只是说话的人可能换了位置或者不在了
    pub fn renew(&mut self, people: &People) {
        self.talk = self.talk.take().and_then(|t| Some(Talk { npc: people.npcs.iter().position(|n| n.name == t.name)?, ..t }));
    }
    /// 带过来的人以后就住在这儿。住处不进存档，读档以后照任务再认一遍
    fn settle(&self, pg: &engine::content::lang::Program, people: &mut People) {
        for q in pg.defs("quest").filter(|q| matches!(self.stage(q), Stage::Done | Stage::Active)) {
            let end = if self.stage(q) == Stage::Done { q.str("finish") } else { "" };
            for c in q.str("begin").split(';').chain(end.split(';')) {
                if let ["bring", who, to] = c.split_whitespace().collect::<Vec<_>>()[..] {
                    if let Some(n) = people.npcs.iter_mut().find(|n| n.name == who) {
                        n.home = to.into();
                    }
                }
            }
        }
    }
    /// 做完了哪些任务以后，这个人多出来的话，新的在后
    fn news(&self, d: &Def) -> Vec<(String, String)> {
        let cut = |l: String| l.split_once("=>").map(|(q, s)| (q.trim().to_string(), s.trim().to_string()));
        d.lines("now").into_iter().filter_map(cut).filter(|(q, _)| self.done.contains(q)).collect()
    }
    /// 岛上的人知道出了什么事：日子跟着变，玩家走近时先招呼一声
    fn spread(&self, sim: &mut Sim, people: &mut People) {
        let pg = sim.pg.clone();
        people.heed(&self.done);
        if self.talk.is_some() || self.ending.is_some_and(|t| t < 900.0) {
            return;
        }
        for k in 0..people.npcs.len() {
            let n = &people.npcs[k];
            if n.pos.distance(sim.focus) > 8.0 || self.wants(sim, &n.name) {
                continue;
            }
            let Some((q, s)) = pg.def("npc", &n.name).and_then(|d| self.news(d).pop()) else { continue };
            let key = format!("{HEARD}{}:{q}", n.name);
            if !sim.happened.contains(&key) && people.hail(k, &s) {
                sim.happened.insert(key);
                return;
            }
        }
    }
    /// 每帧推进：检查条件、完成任务
    pub fn update(&mut self, sim: &mut Sim, people: &mut People, dt: f32) {
        self.played += dt;
        if let Some(t) = &mut self.ending {
            *t += dt;
        }
        if let Some(t) = &mut self.talk {
            t.age += dt;
            people.npcs[t.npc].busy = 0.6;
        }
        self.wander(sim, people);
        if sim.ticks % 30 == 0 {
            self.spread(sim, people);
        }
        let pg = sim.pg.clone();
        self.supply += dt;
        let refill = self.supply > 20.0;
        if refill {
            self.supply = 0.0;
            self.settle(&pg, people);
        }
        for q in pg.defs("quest") {
            // 写了 meet 的，等着接的时候人就在那儿；老存档里他可能还在水那边
            let (who, meet) = (q.str("who"), q.str("meet"));
            if !meet.is_empty() && self.stage(q) == Stage::Open && people.npc(who).is_some_and(|n| n.work != meet) {
                self.run(sim, people, &format!("bring {who} {meet}"));
            }
            let Some(t) = self.active.get_mut(&q.name) else { continue };
            *t += dt;
            if *t < q.num("wait", 0.0) {
                continue;
            }
            if refill {
                restock(sim, &q.lines("stock"));
            }
            let ok = holds(sim, people, q.str("when"));
            let h = self.hold.entry(q.name.clone()).or_insert(0.0);
            *h = if ok { *h + dt } else { 0.0 };
            let need = q.num("hold", if q.str("when").starts_with("lit") { 4.0 } else { 1.2 });
            if *h < need {
                continue;
            }
            self.complete(sim, people, q);
        }
    }
    /// 做完了：记下来，照办结尾的事，说句话
    fn complete(&mut self, sim: &mut Sim, people: &mut People, q: &Def) {
        let pg = sim.pg.clone();
        self.active.remove(&q.name);
        self.done.push(q.name.clone());
        self.thanks.push(q.name.clone());
        self.cheer.push(format!("任务完成：{}", q.title));
        self.run(sim, people, q.str("finish"));
        // 看着的任务做完了：支线有下文就接着指下文，没有就回到主线
        if sim.happened.contains(&format!("{TRACK}{}", q.name)) || sim.happened.contains(&format!("{PIN}{}", q.name)) {
            let next = pg.defs("quest").find(|n| n.num("side", 0.0) > 0.0 && q.num("side", 0.0) > 0.0 && n.str("after") == q.name);
            mark(sim, TRACK, next.map(|n| n.name.as_str()));
        }
        let who = q.str("who");
        let near = people.npc(who).is_some_and(|n| n.pos.distance(sim.focus) < 14.0);
        if let (Some(l), true) = (q.lines("done").first(), near) {
            let l = l.clone();
            if let Some(n) = people.npcs.iter_mut().find(|n| n.name == who) {
                n.say = Some((l, 4.0));
            }
        }
    }
    /// 任务指向的位置，用来画指引标记
    pub fn target(&self, sim: &Sim, people: &People, q: &Def) -> Option<Vec3> {
        match self.stage(q) {
            Stage::Open => people.npc(q.str("who")).map(|n| n.pos + Vec3::Y * 1.2),
            Stage::Active => people.spot(q.str("at")).map(|s| vec3(s.at.x, sim.ground(s.at.x, s.at.y).max(0.0) + 1.6, s.at.y)),
            _ => None,
        }
    }
}
