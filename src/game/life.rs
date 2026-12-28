//! 伤势：挨了什么会伤，在哪歇着能好，撑不住了怎么醒来。
//! 昏倒只丢下背包，走过的路、做过的事都还在。
use engine::base::math::*;
use engine::world::sim::*;

use super::cues::Cue;
use super::{load, Game, Mode};
use crate::bag::Left;
use crate::hero::Deed;

/// 站着不动多久算坐下歇着（秒）
const SETTLE: f32 = 2.5;
/// 倒下后多久醒来，其中最后这么多秒画面渐渐黑下去
const DOWN: f32 = 3.0;
const DIM: f32 = 1.4;
/// 昏过去多久（游戏里的小时）
const HOURS: f32 = 1.0;
/// 醒来时还带着多少伤
const SORE: f32 = 0.4;
/// 被浪冲上岸时身上带着的伤，在第一堆火边歇一会儿就好
pub(super) const ASHORE: f32 = 0.3;
/// 落地快过这么多才会摔伤（米每秒），从五米高处跳下约 13.5
const LEAP: f32 = 13.5;
/// 人有多重（公斤），和世界里算的一样
pub(super) const KG: f32 = 70.0;
/// 砸到身上比这轻的不疼（焦）
const TAP: f32 = 80.0;
/// 气浪这么重就伤到九成以上（焦）
const BLAST: f32 = 12000.0;
/// 前后隔不到这么多步的几下，算同一次塌落
const HEAP: u64 = 120;
/// 隔不到这么多步（六十步一秒）又炸一下，算同一声
const ROLL: u64 = 15;

/// 伤势以外，和歇息、昏倒有关的几个数
#[derive(Default)]
pub struct Life {
    /// 已经一动不动多久了
    still: f32,
    /// 正在歇着，恢复得多快（每秒）。0 是没在歇
    pub ease: f32,
    /// 上次歇的地方，昏倒后在这里醒来
    pub rest: Option<Vec3>,
    /// 倒下以后还有多久醒来
    pub down: f32,
    /// 醒来还不到这么久，免得一醒来又倒在同一处
    woke: f32,
    /// 这一阵塌落里最重的一下伤了多少，最近一下是哪一步
    struck: (f32, u64),
    /// 一片气接连炸开时最重的一下伤了多少，最近一下是哪一步
    blown: (f32, u64),
}
impl Game {
    /// 倒在地上，什么都做不了
    pub fn fainted(&self) -> bool {
        self.me.life.down > 0.0
    }
    /// 世界走完一步之后：炸、砸、摔这些一下子的伤。挨了多重由世界来算，这里只管伤到几成
    pub(super) fn bruise(&mut self) {
        let v = std::mem::take(&mut self.me.fall);
        if self.mode == Mode::Title || self.fainted() {
            return;
        }
        let harm = self.me.harm;
        let t = self.me.felt;
        if t.blast > 0.0 {
            // 一片气接连炸开十几下是一回事，按其中最重的一下算
            let now = self.sim.ticks;
            let (had, at) = self.me.life.blown;
            let had = if now < at + ROLL { had } else { 0.0 };
            let hit = (t.blast / BLAST).min(0.95);
            self.me.state.blow((hit - had).max(0.0) * harm);
            self.me.life.blown = (hit.max(had), now);
        }
        // 落在水里、草垛上轻得多，换算成硬地上的速度
        let e = self.sim.landing(self.me.pos - Vec3::Y * 0.87, v);
        let fall = ((2.0 * e / KG).sqrt() - LEAP) / 9.0;
        if fall > 0.0 {
            self.me.state.blow(fall * harm);
            self.fx.shake = self.fx.shake.max(0.4);
            self.say("摔伤了。太高的地方慢慢爬下来");
        }
        if t.hit > TAP {
            // 一堆东西一起塌下来，按其中最重的一下算，不一块块累加
            let now = self.sim.ticks;
            let (had, at) = self.me.life.struck;
            let had = if now < at + HEAP { had } else { 0.0 };
            let hit = (t.hit / 2000.0).min(0.7);
            self.me.state.blow((hit - had).max(0.0) * harm);
            self.me.life.struck = (hit.max(had), now);
            self.say("被砸中了！");
        }
        if t.hit > TAP || t.blast > TAP {
            self.fx.push += (t.push + Vec3::Y).clamp_length_max(8.0);
            self.fx.shake = self.fx.shake.max(0.4);
        }
    }
    /// 站着不动：火边、屋檐下、床上能歇着恢复；野外铺一把干草也行。歇过的地方记下来
    pub(super) fn repose(&mut self) {
        let t = self.me.felt;
        let calm = self.me.grounded && !self.me.swim && self.me.held.is_none() && self.me.using <= 0.0;
        let safe = !t.flame && t.shock == 0.0 && t.smoke < 0.4 && t.depth < 0.1 && self.me.state.burn == 0.0 && t.heat < 12.0;
        let moving = vec2(self.me.vel.x, self.me.vel.z).length() > 0.3;
        let l = &mut self.me.life;
        l.woke = (l.woke - DT).max(0.0);
        if !calm || !safe || moving {
            (l.still, l.ease) = (0.0, 0.0);
            return;
        }
        l.still += DT;
        // 四周是什么样，半秒看一次就够
        if l.still < SETTLE || self.sim.ticks % 30 != 0 {
            return;
        }
        let me = self.me.pos;
        let fire = t.heat > 0.45;
        let roof = !self.sim.open_sky(me + Vec3::Y * 0.9);
        let bed = self.bed(me);
        let stalked = self.wild.stalks(vec2(me.x, me.z));
        let ease = if stalked || !(fire || roof || bed) { 0.0 } else if bed && roof { 1.0 / 14.0 } else if fire { 1.0 / 22.0 } else { 1.0 / 60.0 };
        let l = &mut self.me.life;
        l.ease = ease;
        if ease > 0.0 {
            let new = l.rest.is_none_or(|r| r.distance(me) > 12.0);
            l.rest = Some(me);
            if new {
                self.say("在这里歇下了，撑不住时会回到这里");
            }
        }
    }
    /// 手边有软和的铺盖
    fn bed(&self, me: Vec3) -> bool {
        let lib = self.sim.lib();
        (0..self.sim.parts.len()).any(|i| {
            let p = &self.sim.parts[i];
            p.alive && matches!(lib.get(p.mat).name.as_str(), "cloth" | "straw") && self.sim.pos(i).distance(me) < 1.9 && p.wet < 0.3
        })
    }
    /// 歇着就慢慢好起来；撑不住就倒下，过一会儿在上次歇过的地方醒来
    pub(super) fn live(&mut self) {
        if self.mode == Mode::Title {
            return;
        }
        let l = &self.me.life;
        if l.down > 0.0 {
            self.me.life.down -= DT;
            if self.me.life.down <= 0.0 {
                self.wake();
            }
            return;
        }
        self.repose();
        let fed = if self.me.fed > 0.0 { 1.0 / 240.0 } else { 0.0 };
        // 伤到撑不住了就先倒下，不会靠歇一口气缓过来
        if self.me.state.hurt < 1.0 {
            self.me.state.mend((self.me.life.ease + fed) * DT);
        }
        if self.me.life.ease > 0.0 && self.me.deed.is_none_or(|d| d.0 == Deed::Rest) && self.tired() {
            let at = self.me.deed.map_or(0.0, |d| d.1);
            self.me.deed = Some((Deed::Rest, at, 1.5));
        } else if self.me.deed.is_some_and(|d| d.0 == Deed::Rest) {
            self.me.deed = None;
        }
        if self.me.state.hurt >= 1.0 {
            self.me.life.down = DOWN;
            self.me.held = None;
            self.me.strike = false;
            self.me.deed = None;
            self.menu = false;
            self.map = false;
            self.packing = false;
            self.say("撑不住，昏过去了");
        }
    }
    /// 有伤、发冷，或者站了很久，才坐下来
    fn tired(&self) -> bool {
        self.me.state.hurt > 0.02 || self.me.state.cold > 0.1 || self.me.life.still > 12.0
    }
    /// 画面因为昏倒暗下去几成
    pub(super) fn dim(&self) -> f32 {
        if self.fainted() { (1.0 - self.me.life.down / DIM).clamp(0.0, 1.0) } else { 0.0 }
    }
    fn wake(&mut self) {
        let fell = self.me.pos;
        self.drop_bag(fell);
        // 刚醒又倒下，说明那里也不安全，回到最开始的地方
        let door = load::door(&self.sim);
        let rest = self.me.life.rest.filter(|_| self.me.life.woke <= 0.0).unwrap_or(door);
        self.put_down(vec2(rest.x, rest.z), HOURS);
        let mut b = crate::body::Body::default();
        b.hurt = SORE;
        self.me.state = b;
        self.me.breath = 1.0;
        self.me.vel = Vec3::ZERO;
        let l = &mut self.me.life;
        (l.down, l.still, l.ease, l.woke) = (0.0, 0.0, 0.0, 60.0);
        (l.rest, self.me.fall) = (Some(self.me.pos), 0.0);
        self.fx.push = Vec3::ZERO;
        self.wild.bite = None;
        self.say(if self.me.left.iter().any(|l| l.at.distance(fell) < 12.0) {
            "醒来了。背包还留在倒下的地方，可以去捡回来"
        } else {
            "醒来了，身上还疼，在火边歇一会儿就好"
        });
        self.save_soon();
    }
    /// 把背包留在 at 附近的地面或水面上
    fn drop_bag(&mut self, at: Vec3) {
        let items = std::mem::take(&mut self.me.bag.items);
        if items.is_empty() {
            return;
        }
        let ground = self.sim.ray(at + Vec3::Y * 0.3, Vec3::NEG_Y, 60.0).map_or(self.sim.ground(at.x, at.z), |h| h.1.y);
        let y = self.sim.field.level(at.x, at.z).map_or(ground, |l| l.0.max(ground));
        self.me.left.push(Left { at: vec3(at.x, y, at.z), items });
    }
    /// 身边有一个自己丢下的背包
    pub(super) fn left_near(&self) -> Option<usize> {
        let near = |l: &Left| {
            let d = l.at - (self.me.pos - Vec3::Y * 0.87);
            vec2(d.x, d.z).length() < 1.8 && d.y.abs() < 1.8
        };
        self.me.left.iter().position(near)
    }
    pub(super) fn regain(&mut self, k: usize) {
        let l = self.me.left.remove(k);
        self.me.bag.items.extend(l.items);
        self.do_now(Deed::Bag, 0.8);
        self.cue(Cue::Grab);
        self.say("背包捡回来了");
    }
    /// 做不成：闷响一声，摇摇头
    pub(super) fn refuse(&mut self) {
        self.cue(super::cues::Cue::Blocked);
        self.me.hero.clips.play("refuse");
    }
    /// 手上开始做一件事，secs 秒做完
    pub(super) fn do_now(&mut self, d: Deed, secs: f32) {
        self.me.deed = Some((d, 0.0, secs));
    }
}
