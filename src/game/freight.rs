//! 交货：桦溪的木料装上车，白牙山的烽火一亮，北边海上的船就应一声。
//! 货摆在装箱处，做完了一直看得见，直到船来取走。只画出来，不动世界。
use engine::base::math::*;
use engine::view::audio::Stuff;
use engine::view::render::Extra;

use super::film::Reel;
use super::{Game, Mode};
use crate::hero::boat::Boat;
use crate::hero::{cargo, smooth, Act, Deed, Hero, Look};

/// 三根木料各在第几秒落到车上，和短曲里的鼓点对齐
pub(super) const LOADS: [f32; 3] = [0.45, 1.25, 2.05];
/// 木料从多高放下来，用多久
const LIFT: (f32, f32) = (0.62, 0.42);
/// 烽火那一段，第几秒切到海上；船灯闪三下
pub(super) const SEEN: f32 = 1.9;
/// 从峰顶望过去，两座山之间看得见海的那个方向
pub(super) const SEAWARD: Vec3 = vec3(-0.4226, 0.0, -0.9063);
const FLASH: [f32; 3] = [2.5, 3.0, 3.5];

#[derive(Default)]
pub(super) struct Freight {
    hands: Vec<Hero>,
}
impl Game {
    fn did(&self, q: &str) -> bool {
        self.story.done.iter().any(|d| d == q)
    }
    /// 装箱处在哪；内容里没写就没有
    pub(super) fn stack(&self, name: &str) -> Option<Vec3> {
        let s = self.people.spot(name)?;
        Some(vec3(s.at.x, self.sim.ground(s.at.x, s.at.y), s.at.y))
    }
    /// 放烽火那一段时，船在北边海上
    pub(super) fn answering(&self) -> Option<Boat> {
        let t = self.film.time(Reel::Axle)?;
        let top = self.stack("summit")?;
        // 朝着烽火这边开过来
        let at = (top + SEAWARD * 430.0 + vec3(1.9, 0.0, 1.4) * t).with_y(0.0);
        let lit = if FLASH.iter().any(|f| (0.0..0.26).contains(&(t - f))) { 1.0 } else { 0.25 };
        Some(Boat { at, yaw: -2.25, time: self.time, furl: 0.0, lit, rock: 1.0, plank: None })
    }
    /// 摆在装箱处的货，和正在搬的人
    pub(super) fn load_up(&mut self, dt: f32, out: &mut Vec<Extra>) {
        if self.mode != Mode::Island {
            return;
        }
        let eye = self.view().eye;
        let near = |p: &Vec3| p.distance(eye) < 90.0;
        if let Some(p) = self.stack("birch_crate").filter(near) {
            let t = self.film.time(Reel::Frame);
            if t.is_some() || self.did("b2") {
                let t = t.unwrap_or(99.0);
                let logs: Vec<f32> = LOADS.iter().filter(|l| t > **l - LIFT.1 - 0.25).map(|l| LIFT.0 * (1.0 - smooth(l - LIFT.1, *l, t))).collect();
                // 每放上一根，车身往下一沉
                let dip = LOADS.iter().map(|l| if t > *l { (-(t - l) * 9.0).exp() * ((t - l) * 26.0).sin() * 0.030 } else { 0.0 }).sum::<f32>();
                out.extend(cargo::cart(p - Vec3::Y * dip, CART, &logs, t > LOADS[2] + 0.5));
                if t < 90.0 {
                    self.haul(p, t, &logs, dt, out);
                }
            }
        }
        if let Some(p) = self.stack("snow_crate").filter(near) {
            // 船取走以后就没有了
            if self.did("m1") && (!self.did("w5") || self.film.time(Reel::Axle).is_some()) {
                out.extend(cargo::sled(p, 0.7));
            }
        }
    }
    /// 两个水手一头一个，把木料抬上车，最后朝这边招招手
    fn haul(&mut self, at: Vec3, t: f32, logs: &[f32], dt: f32, out: &mut Vec<Extra>) {
        let q = Quat::from_rotation_y(CART);
        self.freight.hands.resize_with(2, Hero::new);
        for (k, h) in self.freight.hands.iter_mut().enumerate() {
            let s = if k == 0 { -1.0f32 } else { 1.0 };
            let p = at + q * vec3(0.10 * s, 0.0, s * (cargo::LOG + 0.42));
            let feet = vec3(p.x, self.sim.ground(p.x, p.z), p.z);
            let yaw = CART + if k == 0 { std::f32::consts::PI } else { 0.0 };
            let last = logs.len().wrapping_sub(1);
            let free = t > LOADS[2] + 0.35;
            let held = (!free && !logs.is_empty()).then(|| at + q * (cargo::rest(last) + vec3(0.0, logs[last], s * (cargo::LOG + 0.02))));
            let deed = (free && k == 1).then(|| (Deed::Wave, ((t - LOADS[2] - 0.35) / 1.9).min(1.0)));
            let act = Act { held, load: if held.is_some() { 14.0 } else { 0.0 }, deed, ..Act::plain(feet, Vec3::ZERO, yaw) };
            h.look = Look { coat: [[0.62, 0.30, 0.22], [0.24, 0.38, 0.46]][k], hair: [0.14, 0.10, 0.08], hat: ["band", "none"][k].into(), wear: ["short stripe tan", "crop vest mustache"][k].into(), pack: false, scarf: None, ..Look::hero() };
            h.update(&act, dt);
            h.yaw = yaw;
            h.beats.clear();
            out.extend(h.build(&act, |_, _| feet.y, false));
        }
    }
    /// 跟着画面走的声音：木料落在车上，船钟远远应一声
    pub(super) fn freight_cues(&mut self, reel: Reel, was: f32, now: f32) {
        let hit = |at: &f32| was < *at && now >= *at;
        match reel {
            Reel::Frame => LOADS.iter().enumerate().filter(|(_, l)| hit(l)).for_each(|(n, _)| {
                self.knock_near(Stuff::Wood, 0.85 - 0.08 * n as f32, 0.42, 0.0);
                self.knock_near(Stuff::Wood, 0.40, 0.16, 0.09);
            }),
            Reel::Axle => FLASH.iter().filter(|f| hit(f)).for_each(|_| self.far_bell()),
            _ => {}
        }
    }
}
/// 车停的方向
pub(super) const CART: f32 = 0.9;
