//! 村民闲着时手上在做什么（各人几点做什么写在内容的 `day` 里）：说话打手势、招手、打铁、捆东西、拔草、傍晚围着火坐下。
//! 只改画出来的样子。人去哪、站多久、怕什么，都在 people.rs。
use engine::base::math::*;

use super::{Game, Mode};
use crate::hero::{Deed, Plight};
use crate::people::{Mood, Npc};

/// 一个人这一刻的样子
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Manner {
    /// 脸朝哪；None 照原来的方向
    pub face: Option<f32>,
    pub deed: Option<(Deed, f32)>,
    /// 抡锤子抡到几成，砸在哪
    pub swing: Option<(f32, Vec3)>,
}
/// 一锤多久
pub(super) const BLOW: f32 = 1.15;

fn toward(from: Vec3, to: Vec3) -> f32 {
    let d = to - from;
    (-d.x).atan2(-d.z)
}
fn flat(a: Vec3, b: Vec3) -> f32 {
    vec2(a.x - b.x, a.z - b.z).length()
}
fn idle(n: &Npc) -> bool {
    !n.beast && n.mood == Mood::Calm && vec2(n.vel.x, n.vel.z).length() < 0.08 && super::player::plight(&n.body) == Plight::default()
}
impl Game {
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
        if let Some(talk) = &self.story.talk {
            if talk.npc == k {
                // 字还在往外冒的时候才打手势
                let saying = talk.age * 28.0 < talk.lines[talk.at].chars().count() as f32 + 6.0;
                m.deed = saying.then(|| (Deed::Talk, beat(2.6)));
                m.face = Some(toward(n.pos, me));
            }
            if flat(n.pos, me) < 6.0 {
                return m;
            }
        }
        let far = flat(n.pos, me);
        // 闲聊时看着对方，说到自己才打手势；自言自语的接着做手上的事
        let mate = self.people.chatting(k);
        if let Some(j) = mate.filter(|j| *j != k) {
            return Manner { face: Some(toward(n.pos, self.people.npcs[j].pos)), deed: n.say.is_some().then(|| (Deed::Talk, beat(2.6))), ..m };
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
        }
        m
    }
}
