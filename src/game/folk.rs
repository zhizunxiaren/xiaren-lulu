//! 村民闲着时手上在做什么（各人几点做什么写在内容的 `day` 里）：说话打手势、招手、打铁、捆东西、拔草、傍晚围着火坐下。
//! 只改画出来的样子。人去哪、站多久、怕什么，都在 people.rs。
use engine::base::math::*;
use engine::world::sim::Fx;

use super::{Game, Mode};
use crate::body::Body;
use crate::hero::{Deed, Mien};
use crate::people::{Mood, Npc};

/// 一个人这一刻的样子
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manner {
    /// 脸朝哪；None 照原来的方向
    pub face: Option<f32>,
    pub deed: Option<(Deed, f32)>,
    /// 正听别人说话
    pub listen: bool,
    /// 抡锤子抡到几成，砸在哪
    pub swing: Option<(f32, Vec3)>,
}
/// 惊着人、让人高兴的事，过去多久了
#[derive(Default)]
pub(super) struct Stir {
    /// 上一次爆炸：在哪、什么时候
    bang: Option<(Vec3, f32)>,
    /// 灯亮了，大家朝哪看、高兴到什么时候
    joy: Option<(Vec2, f32)>,
    /// 做完了几个任务；还没看过是 None
    done: Option<usize>,
    /// 大灯是这一回点亮的，还没当面高兴过的人见到玩家要高兴一下
    news: bool,
    /// 每个人自己高兴到什么时候；0 是还没高兴过
    met: Vec<f32>,
}
/// 爆炸多远以内会抱头，抱多久
const DUCK: (f32, f32) = (32.0, 1.9);
/// 看见灯亮高兴多久
const JOY: f32 = 9.0;
/// 一锤多久
pub(super) const BLOW: f32 = 1.15;

fn toward(from: Vec3, to: Vec3) -> f32 {
    let d = to - from;
    (-d.x).atan2(-d.z)
}
fn flat(a: Vec3, b: Vec3) -> f32 {
    vec2(a.x - b.x, a.z - b.z).length()
}
/// 身上没什么要紧的。烟气、湿、冷都是慢慢散的，剩一丝丝不算，不然闻过一口烟的人半天不肯坐下
fn well(b: &Body) -> bool {
    let p = super::player::plight(b);
    [p.burn, p.wet, p.cold, p.hot, p.shock, p.choke, p.hurt].iter().all(|v| *v < 0.01)
}
fn idle(n: &Npc) -> bool {
    !n.beast && n.mood == Mood::Calm && vec2(n.vel.x, n.vel.z).length() < 0.08 && well(&n.body)
}
impl Game {
    /// 看看这一帧有没有惊动大家的事
    pub(super) fn stir(&mut self) {
        let (now, cine) = (self.time, self.cine().is_some());
        let st = &mut self.scene.stir;
        for f in &self.sim.fx {
            if let Fx::Boom { p, .. } = f {
                st.bang = Some((*p, now));
            }
        }
        let done = &self.story.done;
        // 读档时一下子多出好几个，那是早就点亮的
        if st.done.is_some_and(|n| n + 1 == done.len()) {
            let lamp = match done.last().map(String::as_str) {
                Some("q6") => Some("beacon"),
                Some("a3") => Some("great_lamp"),
                _ => None,
            };
            if let Some(s) = lamp.and_then(|l| self.people.spot(l)) {
                st.joy = Some((s.at, now + JOY));
                if s.name == "great_lamp" {
                    (st.news, st.met) = (true, vec![0.0; self.people.npcs.len()]);
                }
            }
        } else if st.done != Some(done.len()) {
            (st.joy, st.news) = (None, false);
        }
        st.done = Some(done.len());
        // 放片子的时候先等着，片子完了再看见大家高兴
        if let Some(j) = st.joy.as_mut().filter(|_| cine) {
            j.1 = now + JOY;
        }
        if st.news && !cine {
            for (n, t) in self.people.npcs.iter().zip(&mut st.met) {
                if *t == 0.0 && idle(n) && flat(n.pos, self.me.pos) < 12.0 {
                    *t = now + 4.5;
                }
            }
        }
    }
    /// 吓得抱头：爆炸在哪边
    fn duck(&self, k: usize) -> Option<Vec3> {
        let (p, at) = self.scene.stir.bang?;
        let d = p.distance(self.people.npcs[k].pos);
        // 声音传过来才听见，每个人缓过来的快慢不一样
        let t = self.time - at - d / 340.0;
        (d < DUCK.0 && (0.0..DUCK.1 + (k as f32 * 0.618).fract() * 0.8).contains(&t)).then_some(p)
    }
    /// 正为灯亮高兴，灯在哪边
    fn joy(&self, k: usize) -> Option<Vec2> {
        let st = &self.scene.stir;
        let all = st.joy.filter(|j| self.time < j.1).map(|j| j.0);
        all.or_else(|| st.met.get(k).filter(|t| self.time < **t).and_then(|_| self.people.spot("great_lamp")).map(|s| s.at))
    }
    /// 第 k 个村民脸上什么神气，是不是正说着话，要不要缩着身子（跑着就是举着手）
    pub fn mien(&self, k: usize, m: &Manner) -> (Mien, bool, bool) {
        let n = &self.people.npcs[k];
        let deed = m.deed.map(|d| d.0);
        let talking = deed == Some(Deed::Talk);
        if self.duck(k).is_some() && !matches!(n.mood, Mood::Swim | Mood::Douse) {
            return (Mien::Fright, false, true);
        }
        match n.mood {
            Mood::Flee => return (Mien::Fright, false, vec2(n.vel.x, n.vel.z).length() > 0.5),
            Mood::Swim | Mood::Douse => return (Mien::Fright, false, false),
            // 刚被东西砸到
            _ if n.say.as_ref().is_some_and(|(s, left)| *left > 1.6 && matches!(s.as_str(), "哎哟！" | "看着点！" | "别乱扔东西！")) => return (Mien::Fright, false, false),
            _ => {}
        }
        let lamp = || self.people.spot("great_lamp").filter(|_| self.story.done.iter().any(|d| d == "a3"));
        let gazing = || lamp().zip(m.face).is_some_and(|(s, f)| (toward(n.pos, vec3(s.at.x, 0.0, s.at.y)) - f).abs() < 0.01);
        let mien = match deed {
            _ if self.joy(k).is_some() => Mien::Glad,
            Some(Deed::Wave | Deed::Cheer) => Mien::Glad,
            Some(Deed::Rest) if gazing() => Mien::Glad,
            Some(Deed::Lash | Deed::Pick | Deed::Bag) => Mien::Work,
            _ if m.swing.is_some() => Mien::Work,
            _ if n.mood == Mood::Shelter => Mien::Worry,
            _ => Mien::Calm,
        };
        (mien, talking, false)
    }
    /// 第 k 个村民现在在做什么
    pub fn manner(&self, k: usize) -> Manner {
        let mut m = Manner::default();
        let n = &self.people.npcs[k];
        if self.mode != Mode::Island || !idle(n) {
            return m;
        }
        // 每个人的节奏错开
        let t = self.time + k as f32 * 3.7;
        let beat = |len: f32| (t / len).fract();
        let me = self.me.pos;
        if let Some(p) = self.duck(k) {
            return Manner { face: Some(toward(n.pos, p)), ..m };
        }
        if let Some(talk) = &self.story.talk {
            if talk.npc == k {
                // 字还在往外冒的时候才打手势
                let saying = talk.age * 28.0 < talk.lines[talk.at].chars().count() as f32 + 6.0;
                m.deed = saying.then(|| (Deed::Talk, beat(2.6)));
                m.listen = !saying;
                m.face = Some(toward(n.pos, me));
            }
            if flat(n.pos, me) < 6.0 {
                return m;
            }
        }
        let far = flat(n.pos, me);
        if let Some(at) = self.joy(k) {
            return Manner { face: Some(toward(n.pos, vec3(at.x, 0.0, at.y))), deed: Some((Deed::Cheer, beat(1.0))), ..m };
        }
        // 闲聊时看着对方，说到自己才打手势；自言自语的接着做手上的事
        let mate = self.people.chatting(k);
        if let Some(j) = mate.filter(|j| *j != k) {
            // 坐在凳上、火边歇脚的，听人说话时照样坐着
            let sat = || self.people.doing(self.sim.hour, k).filter(|t| t.deed == "rest").and_then(|t| self.people.spot(&t.place)).is_some_and(|s| vec2(n.pos.x, n.pos.z).distance(s.at) < s.r + 0.8);
            let deed = if n.say.is_some() { Some((Deed::Talk, beat(2.6))) } else { sat().then_some((Deed::Rest, 0.5)) };
            return Manner { face: Some(toward(n.pos, self.people.npcs[j].pos)), deed, listen: n.say.is_none(), ..m };
        }
        if mate.is_none() && n.say.is_some() && far < 14.0 {
            return Manner { face: Some(toward(n.pos, me)), deed: Some((Deed::Talk, beat(2.6))), ..m };
        }
        // 有事找玩家：看见人走过来就招手，走近了就停
        if (5.0..16.0).contains(&far) && self.story.wants(&self.sim, &n.name) && beat(6.0) < 0.42 {
            return Manner { face: Some(toward(n.pos, me)), deed: Some((Deed::Wave, beat(6.0) / 0.42)), ..m };
        }
        if far < 3.5 {
            return m;
        }
        let near = |s: &str, more: f32| self.people.spot(s).filter(|s| vec2(n.pos.x, n.pos.z).distance(s.at) < s.r + more).map(|s| vec3(s.at.x, n.pos.y, s.at.y));
        let hour = self.sim.hour;
        if let Some(t) = self.people.doing(hour, k).filter(|_| (6.0..21.0).contains(&hour)) {
            // 到了地方才动手
            if near(&t.place, 0.8).is_some() {
                m.face = self.people.spot(&t.face).map(|s| toward(n.pos, vec3(s.at.x, 0.0, s.at.y)));
                let on = beat(15.0) < 0.66;
                // 喝口水、收拾东西，做一下停一会儿
                let once = |d: Deed| (beat(8.0) < 0.3).then(|| (d, beat(8.0) / 0.3));
                m.deed = match t.deed.as_str() {
                    "rest" => Some((Deed::Rest, 0.5)),
                    "pick" => on.then(|| (Deed::Pick, beat(2.4))),
                    "lash" => on.then(|| (Deed::Lash, beat(3.2))),
                    "bag" => once(Deed::Bag),
                    "drink" => once(Deed::Drink),
                    "eat" => once(Deed::Eat),
                    _ => None,
                };
                if m != Manner::default() {
                    return m;
                }
            }
        } else if hour >= 18.0 && n.eve.starts_with("fire") {
            // 傍晚围着火堆坐
            if let Some(c) = near(&n.eve, 0.8).filter(|c| flat(*c, n.pos) > 1.3) {
                return Manner { face: Some(toward(n.pos, c)), deed: Some((Deed::Rest, 0.5)), ..m };
            }
        }
        if (6.0..18.0).contains(&hour) && near(&n.work, 0.6).is_some() {
            // 干一阵歇一阵
            let on = beat(15.0) < 0.66;
            match n.name.as_str() {
                "tiesheng" => {
                    let top = self.anvil().filter(|a| (0.75..1.6).contains(&flat(*a, n.pos)));
                    if let Some(a) = top {
                        m.face = Some(toward(n.pos, a));
                        m.swing = on.then(|| ((t / BLOW).fract(), a));
                        return m;
                    }
                }
                "song" | "ahai" if on => return Manner { deed: Some((Deed::Lash, beat(3.2))), ..m },
                "xiaoman" if on => return Manner { deed: Some((Deed::Pick, beat(2.4))), ..m },
                _ => {}
            }
        }
        // 两个人站得近，就你一句我一句
        let mate = |j: &usize| *j != k && idle(&self.people.npcs[*j]) && flat(self.people.npcs[*j].pos, n.pos) < 3.2;
        if let Some(j) = (0..self.people.npcs.len()).filter(mate).min_by(|a, b| flat(self.people.npcs[*a].pos, n.pos).total_cmp(&flat(self.people.npcs[*b].pos, n.pos))) {
            m.face = Some(toward(n.pos, self.people.npcs[j].pos));
            let turn = (self.time / 5.0) as usize % 2;
            m.deed = ((k < j) as usize == turn).then(|| (Deed::Talk, beat(2.6)));
            m.listen = m.deed.is_none();
        }
        m
    }
}
