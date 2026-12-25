//! 交货：桦溪的木料装上车，白牙山的烽火一亮，北边海上的船就应一声。
//! 赤砂的透镜垫着干草装箱，雾沼的灯油抬上车，都不见明火。
//! 货摆在装箱处，做完了一直看得见，直到船来取走。只画出来，不动世界。
use engine::base::math::*;
use engine::view::audio::Stuff;
use engine::view::render::{Extra, FxInst};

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

/// 透镜从第几秒往下放，第几秒落进草窝；两颗钉子各在第几秒
const EASE: (f32, f32) = (1.2, 2.2);
const NAILS: [f32; 2] = [3.45, 3.85];
/// 油桶第几秒落在车上，第几秒敲紧塞子
const HEFT: f32 = 1.3;
const PLUG: f32 = 2.1;
/// 第 t 秒透镜在箱子上方的哪里、怎么斜着：先立起来对着太阳看一眼，再放平
fn laid(t: f32) -> (Vec3, Quat) {
    let k = smooth(EASE.0, EASE.1, t);
    (vec3(0.0, 1.22 - 0.95 * k, 0.0), Quat::from_rotation_z((1.25 - 0.35 * smooth(0.3, 1.2, t)) * (1.0 - smooth(EASE.0 - 0.1, EASE.1 - 0.25, t))))
}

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
    /// 货该摆在哪：正在放这一段，或者任务做完了、装箱处也有
    fn shown(&self, reel: Reel, place: &str, quest: &str) -> Option<Vec3> {
        if self.film.time(reel).is_some() { Some(self.scene_at(reel)) } else { self.stack(place).filter(|_| self.did(quest)) }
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
        // 箱子和油桶在交货的那一刻才画，交完就一直在
        if let Some(p) = self.shown(Reel::Lens, "sand_crate", "d2").filter(near) {
            match self.film.time(Reel::Lens) {
                Some(t) => self.case(p, t, dt, out),
                None => out.extend(cargo::chest(p, CART, None, 1.0)),
            }
        }
        if let Some(p) = self.shown(Reel::Oil, "marsh_crate", "f1").filter(near) {
            match self.film.time(Reel::Oil) {
                Some(t) => self.barrel(p, t, dt, out),
                None => {
                    let q = Quat::from_rotation_y(CART);
                    out.extend(cargo::cart(p, CART, &[], false));
                    out.extend(cargo::keg(p + q * cargo::KEG, q, true, true));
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
        let last = logs.len().wrapping_sub(1);
        let done = LOADS[2] + 0.35;
        let grip = |s: f32| (t <= done && !logs.is_empty()).then(|| at + q * (cargo::rest(last) + vec3(0.0, logs[last], s * (cargo::LOG + 0.02))));
        self.pair(at, |s| vec3(0.10 * s, 0.0, s * (cargo::LOG + 0.42)), grip, t - done, dt, out);
    }
    /// 一箱透镜：两个人扶着放进干草窝里，盖上盖，钉两下
    fn case(&mut self, at: Vec3, t: f32, dt: f32, out: &mut Vec<Extra>) {
        let q = Quat::from_rotation_y(CART);
        let (lens, turn) = laid(t);
        out.extend(cargo::chest(at, CART, Some((lens, q * turn)), smooth(NAILS[0] - 1.0, NAILS[0] - 0.35, t)));
        let grip = |s: f32| (t < EASE.1 + 0.25).then(|| at + q * (lens + vec3(0.0, 0.0, s * cargo::LENS.0)));
        self.pair(at, |s| vec3(0.0, 0.0, 1.02 * s), grip, t - NAILS[1] - 0.15, dt, out);
    }
    /// 一桶灯油：两个人抬上车，塞子敲紧，捆上绳子
    fn barrel(&mut self, at: Vec3, t: f32, dt: f32, out: &mut Vec<Extra>) {
        let q = Quat::from_rotation_y(CART);
        let up = 0.40 * (1.0 - smooth(HEFT - 0.9, HEFT, t));
        let dip = if t > HEFT { (-(t - HEFT) * 9.0).exp() * ((t - HEFT) * 26.0).sin() * 0.035 } else { 0.0 };
        out.extend(cargo::cart(at - Vec3::Y * dip, CART, &[], false));
        out.extend(cargo::keg(at + q * cargo::KEG + Vec3::Y * (up - dip), q, t > PLUG, t > PLUG + 0.5));
        let grip = |s: f32| (t < HEFT + 0.25).then(|| at + q * (cargo::KEG + vec3(s * 0.31, up - 0.12, 0.0)));
        self.pair(at, |s| vec3(1.08 * s, 0.0, 0.0), grip, t - PLUG - 0.5, dt, out);
    }
    /// 两个水手面对面站着，foot 是各自站哪（货的坐标，s 是 -1 或 1），grip 是手扶在哪；free 是忙完多久了，忙完其中一个招招手
    fn pair(&mut self, at: Vec3, foot: impl Fn(f32) -> Vec3, grip: impl Fn(f32) -> Option<Vec3>, free: f32, dt: f32, out: &mut Vec<Extra>) {
        self.freight.hands.resize_with(2, Hero::new);
        for (k, h) in self.freight.hands.iter_mut().enumerate() {
            let s = if k == 0 { -1.0f32 } else { 1.0 };
            let off = foot(s);
            let p = at + Quat::from_rotation_y(CART) * off;
            let feet = vec3(p.x, self.sim.ground(p.x, p.z), p.z);
            // 朝着货
            let yaw = CART + if off.x.abs() > 0.5 { s * std::f32::consts::FRAC_PI_2 } else if k == 0 { std::f32::consts::PI } else { 0.0 };
            let held = grip(s);
            let deed = (free > 0.0 && k == 1).then(|| (Deed::Wave, (free / 1.9).min(1.0)));
            let act = Act { held, load: if held.is_some() { 14.0 } else { 0.0 }, deed, ..Act::plain(feet, Vec3::ZERO, yaw) };
            h.look = Look { coat: [[0.62, 0.30, 0.22], [0.24, 0.38, 0.46]][k], hair: [0.14, 0.10, 0.08], hat: ["band", "none"][k].into(), wear: ["short stripe tan", "crop vest mustache"][k].into(), pack: false, scarf: None, ..Look::hero() };
            h.update(&act, dt);
            h.yaw = yaw;
            h.beats.clear();
            out.extend(h.build(&act, |_, _| feet.y, false));
        }
    }
    /// 太阳照在透镜上的一闪：转过去的那一下最亮
    pub(super) fn glint(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let Some(t) = self.film.time(Reel::Lens) else { return };
        let at = self.scene_at(Reel::Lens);
        let p = at + Quat::from_rotation_y(CART) * laid(t).0;
        let p = p + (eye - p).normalize_or(Vec3::Y) * 0.3;
        let a = (-((t - 0.95) / 0.28).powi(2)).exp() * (1.0 - 0.6 * self.dusk());
        if a > 0.01 {
            for (s, k) in [(0.10, 1.0), (0.55, 0.45)] {
                out.push(FxInst { ps: [p.x, p.y, p.z, s], c: [4.5, 4.0, 2.8, a * k], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            }
            let side = (p - eye).cross(Vec3::Y).normalize_or(Vec3::X);
            for d in [side, Vec3::Y] {
                out.push(FxInst { ps: [p.x, p.y, p.z, 0.010], c: [4.5, 4.0, 2.8, a * 0.8], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 0.75 * a] });
            }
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
            Reel::Lens => {
                if hit(&EASE.1) {
                    self.knock_near(Stuff::Glass, 1.15, 0.10, 0.0);
                }
                NAILS.iter().filter(|n| hit(n)).for_each(|_| self.knock_near(Stuff::Wood, 1.25, 0.34, 0.0));
            }
            Reel::Oil => {
                if hit(&HEFT) {
                    self.knock_near(Stuff::Wood, 0.62, 0.45, 0.0);
                }
                [PLUG, PLUG + 0.28].iter().filter(|n| hit(n)).for_each(|_| self.knock_near(Stuff::Wood, 1.35, 0.26, 0.0));
            }
            Reel::Axle => FLASH.iter().filter(|f| hit(f)).for_each(|_| self.far_bell()),
            _ => {}
        }
    }
}
/// 车停的方向
pub(super) const CART: f32 = 0.9;
