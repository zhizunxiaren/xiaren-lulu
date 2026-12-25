//! 村民的一天：几点去哪、手上做什么、脸朝哪，还有凑到一起时聊的闲话。
//! 都写在内容里：人物的 `day`、`now`，和单独的 `chat`。做完哪些任务由剧情告诉这里，做完了日子就跟着变。
use engine::content::lang::Def;

use super::*;

/// 从几点起去哪做什么，到下一样为止
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// 做完这个任务以后才这样过；空的就是一直这样
    after: String,
    from: f32,
    pub place: String,
    /// 手上做什么：pick 弯腰摘、lash 捆扎、bag 收拾、drink 喝水、eat 吃、rest 坐下；- 是就站着
    pub deed: String,
    /// 脸朝哪个地点
    pub face: String,
}
/// 正在聊的一段
pub(super) struct Chat {
    who: Vec<usize>,
    lines: Vec<(usize, String)>,
    at: usize,
    /// 这一句还要多久
    left: f32,
}
/// 聊起来的两个人最多离多远，玩家多近才听得见
const CLOSE: f32 = 4.5;
const EARSHOT: f32 = 15.0;
/// 说完一段隔多久再起头（秒）
const PAUSE: f32 = 25.0;

/// 写法是 `钟点 地点 做什么 朝哪`，后两样可以不写；前面加 `任务 =>` 是做完它以后才这样
pub fn day(d: &Def) -> Vec<Task> {
    let one = |l: &String| {
        let (after, rest) = l.split_once("=>").unwrap_or(("", l));
        let v: Vec<&str> = rest.split_whitespace().collect();
        let word = |k: usize| v.get(k).unwrap_or(&"").to_string();
        Some(Task { after: after.trim().into(), from: v.first()?.parse().ok()?, place: word(1), deed: word(2), face: word(3) })
    };
    d.lines("day").iter().filter_map(one).collect()
}
/// 一句话在头顶留多久：读得完就行
fn span(s: &str) -> f32 {
    1.4 + s.chars().count() as f32 * 0.14
}
impl People {
    /// 剧情走到哪了：做完了哪些任务，哪些人正等着和玩家说话
    pub fn heed(&mut self, done: &[String], asking: Vec<String>) {
        if self.done.len() != done.len() {
            self.done = done.to_vec();
        }
        self.asking = asking;
    }
    fn since(&self, q: &str) -> bool {
        q.is_empty() || self.done.iter().any(|d| d == q)
    }
    /// 第 k 个人这个钟点该做的事。剧情让他搬了家，就不照原来的日子过
    pub fn doing(&self, hour: f32, k: usize) -> Option<&Task> {
        let n = &self.npcs[k];
        if (&n.work, &n.eve) != (&n.plan.0, &n.plan.1) {
            return None;
        }
        n.day.iter().filter(|t| t.from <= hour && self.since(&t.after)).max_by(|a, b| a.from.total_cmp(&b.from))
    }
    /// 正和谁聊着。自言自语时是自己
    pub fn chatting(&self, k: usize) -> Option<usize> {
        let c = self.chat.as_ref().filter(|c| c.who.contains(&k))?;
        c.who.iter().copied().find(|j| *j != k).or(Some(k))
    }
    /// 这会儿有空闲聊
    fn free(&self, k: usize) -> bool {
        let n = &self.npcs[k];
        !n.away && n.mood == Mood::Calm && n.busy <= 0.0 && !n.drying && !self.asking.contains(&n.name)
    }
    /// 聊着的一句一句往下说；没人在聊，就看玩家听得见的地方有没有人凑到了一起
    pub(super) fn gossip(&mut self, w: &Sim) {
        self.hush -= DT;
        if let Some(mut c) = self.chat.take() {
            let near = c.who.iter().all(|k| self.free(*k) && self.npcs[*k].pos.distance(self.npcs[c.who[0]].pos) < CLOSE + 1.5);
            c.left -= DT;
            if near && c.left <= 0.0 {
                c.at += 1;
                self.utter(&mut c);
            }
            if near && c.at < c.lines.len() {
                for k in &c.who {
                    // 说着话就不走开
                    let n = &mut self.npcs[*k];
                    (n.rest, n.search) = (n.rest.max(1.0), None);
                    n.route.clear();
                }
                self.chat = Some(c);
            } else {
                self.hush = PAUSE;
            }
            return;
        }
        if self.hush > 0.0 || w.ticks % 30 != 0 {
            return;
        }
        let pg = w.pg.clone();
        let mut best: Option<(u32, String, Vec<usize>, Vec<(usize, String)>)> = None;
        for d in pg.defs("chat") {
            let until = d.str("until");
            let times = self.told.get(&d.name).copied().unwrap_or(0);
            if !self.since(d.str("after")) || !until.is_empty() && self.since(until) || best.as_ref().is_some_and(|b| b.0 <= times) {
                continue;
            }
            let find = |s: &str| self.npcs.iter().position(|n| n.name == s);
            let Some(who) = d.lines("who").iter().map(|s| find(s)).collect::<Option<Vec<_>>>().filter(|v| !v.is_empty()) else { continue };
            let first = self.npcs[who[0]].pos;
            let ok = |k: &usize| {
                let n = &self.npcs[*k];
                self.free(*k) && n.say.is_none() && n.route.is_empty() && n.pos.distance(first) < CLOSE && n.pos.distance(w.focus) < EARSHOT
            };
            if !who.iter().all(ok) {
                continue;
            }
            // 每句写成“谁 话”，只有一个人时不用写谁
            let line = |l: &String| match l.split_once(' ').and_then(|(a, s)| Some((find(a)?, s))) {
                Some((k, s)) => (k, s.trim().to_string()),
                None => (who[0], l.clone()),
            };
            best = Some((times, d.name.clone(), who.clone(), d.lines("lines").iter().map(line).collect()));
        }
        if let Some((times, name, who, lines)) = best {
            self.told.insert(name, times + 1);
            let mut c = Chat { who, lines, at: 0, left: 0.0 };
            self.utter(&mut c);
            self.chat = Some(c);
        }
    }
    fn utter(&mut self, c: &mut Chat) {
        if let Some((k, s)) = c.lines.get(c.at) {
            c.left = span(s) + 0.5;
            self.npcs[*k].say = Some((s.clone(), span(s)));
        }
    }
    /// 远远招呼一声。人正忙着、正说着别的，就先不打扰
    pub fn hail(&mut self, k: usize, s: &str) -> bool {
        if self.chat.is_some() || !self.free(k) || self.npcs[k].say.is_some() {
            return false;
        }
        self.npcs[k].say = Some((s.into(), span(s) + 1.0));
        self.hush = self.hush.max(span(s) + 3.0);
        true
    }
}
