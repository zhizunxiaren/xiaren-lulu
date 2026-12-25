//! 绑绳子：先在一处按 G 系上一头，走到另一处再按 G 系上另一头；对着系好的绳子按 G 解开。
//! 一头在手里时按住左键就是拽着走，隔着火和水也能把东西拖过来。
//! 绳子怎么绷、怎么荡、怎么烧断都由世界决定，这里只管手上的操作。
use engine::base::math::*;
use engine::world::soft::{Knot, Strand};
use engine::content::matter::Phase;
use engine::world::sim::Sim;

use super::camera::Aim;
use super::cues::Cue;
use super::{Game, Input};
use crate::hero::Deed;

/// 手够得着多远
const REACH: f32 = 4.2;
/// 一根绳子最长多少米，再远就从手里滑掉
const LONGEST: f32 = 12.0;
/// 系好时比两头的距离多留多少
const SPARE: f32 = 0.05;
/// 拽着的时候绳子被拉长到几倍就脱手
const SLIP: f32 = 1.5;

/// 能系绳子的世界。测试里用假的也能跑同一套操作
pub trait Ropes {
    fn tie(&mut self, a: Knot, b: Knot, len: f32) -> Option<usize>;
    fn untie(&mut self, id: usize) -> bool;
    fn strand_at(&self, o: Vec3, d: Vec3, max: f32) -> Option<(usize, Vec3)>;
    fn haul(&mut self, id: usize, end: usize, at: Vec3) -> bool;
    /// 部件上的一点此刻在哪；部件没了返回 None
    fn at(&self, part: usize, local: Vec3) -> Option<Vec3>;
    fn local(&self, part: usize, at: Vec3) -> Vec3;
}
impl Ropes for Sim {
    fn tie(&mut self, a: Knot, b: Knot, len: f32) -> Option<usize> {
        Sim::tie(self, a, b, len)
    }
    fn untie(&mut self, id: usize) -> bool {
        Sim::untie(self, id)
    }
    fn strand_at(&self, o: Vec3, d: Vec3, max: f32) -> Option<(usize, Vec3)> {
        Sim::strand_at(self, o, d, max)
    }
    fn haul(&mut self, id: usize, end: usize, at: Vec3) -> bool {
        Sim::haul(self, id, end, at)
    }
    fn at(&self, part: usize, local: Vec3) -> Option<Vec3> {
        self.parts.get(part).filter(|p| p.alive).map(|_| self.pose(part).transform_point(local))
    }
    fn local(&self, part: usize, at: Vec3) -> Vec3 {
        self.pose(part).inverse_transform_point(at)
    }
}
/// 按一下 G 的结果
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    /// 系上了一头，另一头在手里
    Began,
    Tied(usize),
    Untied,
    /// 眼前没有可以系的地方
    Nothing,
    /// 两头是同一件东西
    Same,
    TooFar,
    /// 世界说系不住
    Refused,
}
/// 准星此刻指着什么：能系的一点，和挡在它前面的绳子
#[derive(Clone, Copy, Debug, Default)]
pub struct Sight {
    pub spot: Option<(Option<usize>, Vec3)>,
    pub strand: Option<usize>,
}
/// 系了一头、另一头还在手里的绳子
#[derive(Clone, Copy, Debug)]
pub struct Loose {
    part: Option<usize>,
    /// 在部件自己的坐标里；系在地上时是世界坐标
    at: Vec3,
    /// 滚轮多放出来的长度
    slack: f32,
    /// 正拽着：绳子的编号和这时有多长
    pull: Option<(usize, f32)>,
    /// 攥紧时东西在哪，看拖动了没有
    from: Vec3,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Rope {
    loose: Option<Loose>,
}
impl Rope {
    pub fn holding(&self) -> bool {
        self.loose.is_some()
    }
    /// 系在哪个部件上
    pub fn part(&self) -> Option<usize> {
        self.loose.and_then(|l| l.part)
    }
    pub fn drop(&mut self, w: &mut impl Ropes) {
        self.ease(w);
        self.loose = None;
    }
    /// 正拽着多长的一根
    pub fn pulling(&self) -> Option<f32> {
        self.loose.and_then(|l| l.pull).map(|p| p.1)
    }
    /// 攥紧：绳子不再放长，人走它就绷起来
    pub fn grip(&mut self, w: &mut impl Ropes, hand: Vec3) -> bool {
        let (Some(from), Some(l)) = (self.end(w), self.loose) else { return false };
        if l.pull.is_none() {
            let len = from.distance(hand).max(0.5);
            let id = w.tie(Knot { part: l.part, at: from }, Knot { part: None, at: hand }, len);
            self.loose = Some(Loose { pull: id.map(|id| (id, len)), from, ..l });
        }
        self.pulling().is_some()
    }
    /// 这一回拖出去多远
    pub fn dragged(&self, w: &impl Ropes) -> f32 {
        self.end(w).zip(self.loose).filter(|p| p.1.pull.is_some()).map_or(0.0, |(p, l)| p.distance(l.from))
    }
    /// 松劲，绳头还在手里
    pub fn ease(&mut self, w: &mut impl Ropes) {
        if let Some((id, _)) = self.loose.as_mut().and_then(|l| l.pull.take()) {
            w.untie(id);
        }
    }
    /// 拽着走一步。绷得太紧、绳子断了就脱手，返回 false
    pub fn tug(&mut self, w: &mut impl Ropes, hand: Vec3) -> bool {
        let Some((id, len)) = self.loose.and_then(|l| l.pull) else { return true };
        let ok = self.end(w).is_some_and(|p| p.distance(hand) < len * SLIP) && w.haul(id, 1, hand);
        if !ok {
            self.drop(w);
        }
        ok
    }
    /// 系着的那一头现在在哪
    pub fn end(&self, w: &impl Ropes) -> Option<Vec3> {
        let l = self.loose?;
        l.part.map_or(Some(l.at), |p| w.at(p, l.at))
    }
    /// 系到 to 要多长
    pub fn length(&self, w: &impl Ropes, to: Vec3) -> Option<f32> {
        Some(self.end(w)?.distance(to) + SPARE + self.loose?.slack)
    }
    pub fn pay_out(&mut self, more: f32) {
        if let Some(l) = &mut self.loose {
            l.slack = (l.slack + more).clamp(0.0, 4.0);
        }
    }
    /// 系着的东西没了，或者人走得太远：绳子从手里滑掉，返回 false
    pub fn keep(&mut self, w: &impl Ropes, me: Vec3) -> bool {
        // 正拽着的归 tug 管
        let ok = self.loose.is_none_or(|l| l.pull.is_some()) || self.end(w).is_some_and(|p| p.distance(me) < LONGEST);
        if !ok {
            self.loose = None;
        }
        ok
    }
    pub fn press(&mut self, w: &mut impl Ropes, s: Sight) -> Did {
        let Some(l) = self.loose else {
            if let Some(id) = s.strand {
                return if w.untie(id) { Did::Untied } else { Did::Nothing };
            }
            let Some((part, at)) = s.spot else { return Did::Nothing };
            self.loose = Some(Loose { part, at: part.map_or(at, |p| w.local(p, at)), slack: 0.0, pull: None, from: at });
            return Did::Began;
        };
        let Some((part, at)) = s.spot else { return Did::Nothing };
        if part.is_some() && part == l.part {
            return Did::Same;
        }
        let (Some(from), Some(len)) = (self.end(w), self.length(w, at)) else {
            self.loose = None;
            return Did::Nothing;
        };
        if len > LONGEST {
            return Did::TooFar;
        }
        self.ease(w);
        match w.tie(Knot { part: l.part, at: from }, Knot { part, at }, len) {
            Some(id) => {
                self.loose = None;
                Did::Tied(id)
            }
            None => Did::Refused,
        }
    }
}

impl Game {
    /// 准星指着的绳子和能系的地方。绳子在手里时不看别的绳子
    pub(super) fn sight(&self) -> Sight {
        let (o, d) = (self.cam.origin(&self.me), self.me.dir());
        let aim = self.aim(REACH);
        let far = aim.as_ref().map_or(REACH + 1.5, |a| a.dist + 0.1);
        let near = |p: &Vec3| p.distance(self.me.eye()) < REACH + 0.2;
        let strand = if self.rope.holding() { None } else { self.sim.strand_at(o, d, far).filter(|s| near(&s.1)).map(|s| s.0) };
        // 水面系不住绳子
        let dry = |a: &Aim| a.part.is_some() || self.sim.field.level(a.at.x, a.at.z).is_none_or(|l| l.0 < a.at.y - 0.02);
        Sight { spot: aim.filter(dry).map(|a| (a.part, a.at)), strand }
    }
    pub(super) fn rope_step(&mut self, i: &Input) {
        if !self.rope.keep(&self.sim, self.me.pos) {
            self.say("绳子从手里滑掉了，一根最长 12 米");
        }
        if self.rope.holding() {
            if i.rmb_down {
                self.rope.drop(&mut self.sim);
                self.say("把绳子收起来了");
            }
            self.rope.pay_out(i.wheel * 0.25);
            let hand = self.rope_hand();
            if !i.lmb {
                self.rope.ease(&mut self.sim);
            } else if self.rope.pulling().is_none() && !self.rope.grip(&mut self.sim, hand) && i.lmb_down {
                self.say("这里拽不住");
            }
        }
        if !i.tie {
            return;
        }
        let s = self.sight();
        // 手里拿着一件，对准另一件：把两件绑成一件
        if let (Some(a), Some(b), None) = (self.held_part(), self.pointed(REACH).and_then(|a| a.part), s.strand) {
            if self.bindable(a, b) {
                return self.bind(a, b);
            }
        }
        if let Some(p) = self.fibre().filter(|_| s.strand.is_none() && !self.rope.holding()) {
            return self.spin(p);
        }
        if let Some(why) = s.spot.filter(|_| s.strand.is_none()).and_then(|p| self.slippery(p.0?)) {
            self.refuse();
            return self.say(why);
        }
        match self.rope.press(&mut self.sim, s) {
            Did::Began => {
                self.me.held = None;
                self.do_now(Deed::Lash, 0.7);
                self.cue(Cue::Grab);
            }
            Did::Tied(_) => {
                self.sim.event("tie");
                self.do_now(Deed::Lash, 0.7);
                self.cue(Cue::Place);
            }
            Did::Untied => self.cue(Cue::Grab),
            Did::Nothing => {}
            Did::Same => self.say("两头是同一件东西，换一处系"),
            Did::TooFar => self.say("太远了，一根绳子最长 12 米"),
            Did::Refused => {
                self.refuse();
                self.say("这里系不住");
            }
        }
    }
    /// 这件东西为什么系不住绳子
    fn slippery(&self, i: usize) -> Option<&'static str> {
        let p = &self.sim.parts[i];
        let m = self.sim.lib().get(p.mat);
        if p.mix.is_some() || m.phase != Phase::Solid {
            Some("粉末和液体系不住绳子")
        } else if m.soft {
            Some("叶子太软，系不住绳子，系在树干上试试")
        } else {
            None
        }
    }
    /// 绳头攥在哪
    fn rope_hand(&self) -> Vec3 {
        self.me.pos + self.me.right() * 0.28 - Vec3::Y * 0.02
    }
    /// 世界每走一步，拽着的绳头跟着手走；另一头沉，人就走不快
    pub(super) fn tug(&mut self) {
        self.me.leash = None;
        let hand = self.rope_hand();
        let Some(len) = self.rope.pulling() else { return };
        if !self.rope.tug(&mut self.sim, hand) {
            return self.say("绳子从手里挣脱了");
        }
        if self.rope.dragged(&self.sim) > 1.0 {
            self.sim.event("haul");
        }
        self.me.leash = self.rope.end(&self.sim).map(|p| (p, len, self.rope.part().map_or(0.0, |i| self.sim.body_mass(i))));
    }
    /// 锤子砸在绳子或布上：砸断、撕开。比部件离得近才算
    pub(super) fn sever(&mut self, far: f32) -> bool {
        let (o, d) = (self.cam.origin(&self.me), self.me.dir());
        let far = self.aim(far).map_or(far + 1.5, |a| a.dist);
        let hit = [self.sim.strand_at(o, d, far), self.sim.sheet_at(o, d, far)].into_iter().flatten();
        let hit = hit.filter(|h| h.1.distance(self.me.eye()) < 3.6).min_by(|a, b| a.1.distance(o).total_cmp(&b.1.distance(o)));
        let Some((id, at)) = hit.filter(|h| self.sim.cut(h.0, h.1)) else { return false };
        if !self.sim.sheets().iter().any(|s| s.id == id) {
            self.sim.event("cut_rope");
        }
        self.fx.dust(at, 4);
        true
    }
    /// 准星下面的提示
    pub(super) fn rope_tip(&self) -> Option<String> {
        let s = self.sight();
        if self.rope.pulling().is_some() {
            return Some("往外走就能拖动它　松开左键停下".into());
        }
        if self.rope.holding() {
            return Some(match s.spot.and_then(|p| self.rope.length(&self.sim, p.1)) {
                Some(l) if l <= LONGEST => format!("G　系在这里，绳长 {l:.1} 米　滚轮放长收短　按住左键拽　右键不系了"),
                Some(_) => "太远了，一根绳子最长 12 米".into(),
                None => "对准另一样东西或地面，按 G 系上　按住左键拽着走　右键不系了".into(),
            });
        }
        if let (Some(a), Some(b)) = (self.held_part(), self.held_part().and_then(|_| self.pointed(REACH)?.part)) {
            if self.bindable(a, b) {
                let name = |i: usize| self.sim.ents[self.sim.parts[i].ent].title.clone();
                return Some(format!("G　把{}和{}绑成一件", name(a), name(b)));
            }
        }
        if self.fibre().is_some() && s.strand.is_none() {
            return Some("G　搓成绳子".into());
        }
        s.strand.map(|_| "G　解开绳子".into())
    }
    /// 手里那根绳子的样子：从系着的一头垂到手边。和系好的绳子用同一种画法
    pub(super) fn draw_rope(&mut self) {
        self.scene.cord = None;
        // 拽着的时候世界里真有一根
        if self.rope.pulling().is_some() {
            return;
        }
        let Some(a) = self.rope.end(&self.sim) else { return };
        let b = self.rope_hand();
        let sag = (0.9 - a.distance(b) * 0.07).max(0.1);
        let floor = |p: Vec3| p.with_y(p.y.max(self.sim.field.ground(p.x, p.z) + 0.03));
        let at = |k: usize| {
            let u = k as f32 / 12.0;
            floor(a.lerp(b, u) - Vec3::Y * sag * 4.0 * u * (1.0 - u))
        };
        let mat = self.sim.lib().find("rope").unwrap_or_default();
        self.scene.cord = Some(Strand { id: usize::MAX, pts: (0..13).map(at).collect(), r: 0.018, mat, color: [0.70, 0.56, 0.34], t: vec![], wet: vec![], char: vec![] });
    }
}
