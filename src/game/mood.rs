//! 什么时候放什么音乐。这里只判断气氛，曲子和怎么过渡在引擎的声音部分。
use engine::base::math::*;
use engine::view::audio::Tune;

use super::{Game, Mode};

/// 危险过去以后再等几秒才换回平静的音乐，免得来回跳
const CALM_AFTER: f32 = 6.0;
/// 险情持续这么久才算数，被爆炸推开这类突然的除外
const SURE: f32 = 0.6;

#[derive(Default)]
pub(super) struct Nerves {
    /// 险情持续了多久
    fright: f32,
    /// 还要紧张几秒
    tense: f32,
    /// 上次站稳时的高度
    foot: f32,
}
impl Game {
    /// 现在的气氛该配哪段音乐
    pub fn tune(&self) -> Tune {
        if self.story.ending.is_some_and(|t| t < 900.0) {
            Tune::Ending
        } else if self.nerves.tense > 0.0 {
            Tune::Danger
        } else if self.mode == Mode::Island && !(5.5..20.0).contains(&self.sim.hour) {
            Tune::Night
        } else {
            self.local()
        }
    }
    /// 每帧看一眼四周有没有危险。push 是这一帧爆炸或野兽把人推开的速度
    pub(super) fn feel(&mut self, push: f32, dt: f32) {
        if !self.me.climb {
            self.nerves.foot = self.me.pos.y;
        }
        let me = vec2(self.me.pos.x, self.me.pos.z);
        let danger = self.mode == Mode::Island && (self.wild.stalks(me) || self.in_fire(me) || self.hanging());
        self.nerves.fright = if danger { self.nerves.fright + dt } else { 0.0 };
        self.nerves.tense -= dt;
        if self.mode == Mode::Island && push > 2.0 || self.nerves.fright > SURE {
            self.nerves.tense = CALM_AFTER;
        }
    }
    /// 草火烧到了身边。营火和火把只是一小点，不算
    fn in_fire(&self, me: Vec2) -> bool {
        let f = &self.sim.field;
        f.around(me, 6.0).into_iter().filter(|c| f.fire[*c] > 0.0).count() >= 8
    }
    /// 吊在高处，快没力气了
    fn hanging(&self) -> bool {
        self.me.climb && self.me.breath < 0.3 && self.me.pos.y - self.nerves.foot > 5.0
    }
}
