//! 结局：烬山上的大灯亮起来，北岸和灰湾玩家亲手点过的灯火一处处跟着亮。
//! 从大灯背后望出去，五个地方都在一个镜头里，不用切来切去。没点过的地方不亮。
use engine::base::math::*;
use engine::view::render::{Extra, FxInst, Light};

use super::film::Reel;
use super::Game;
use crate::hero::smooth;

/// 大灯的位置还没定下来时，先放在火山口北边最高的那块山头上，望出去没有遮挡
const RIM: Vec2 = vec2(581.0, 534.0);
/// 大灯第几秒亮，第一处回应第几秒，后面每处隔几秒
pub(super) const FLARE: f32 = 1.6;
const FIRST: f32 = 3.6;
const EVERY: f32 = 1.25;
pub(super) const END: f32 = 12.0;
/// 灯离灯台底多高
const HIGH: f32 = 2.6;
/// 哪里的灯（前一个地名没有就用后一个）、做过哪个任务才亮、灯离地多高、什么颜色
const HEARTHS: [(&str, &str, f32, Vec3); 5] = [
    ("beacon", "q6", 6.0, vec3(4.0, 3.1, 1.7)),
    ("birch_ring", "b2", 2.0, vec3(4.0, 1.9, 0.6)),
    ("summit", "w5", 2.0, vec3(4.0, 1.7, 0.5)),
    ("sand_kiln|sand", "d1", 3.0, vec3(4.0, 2.2, 0.8)),
    ("marsh_isle", "f1", 2.0, vec3(3.6, 2.6, 1.0)),
];

impl Game {
    /// 灯台底下的中心
    pub(super) fn altar(&self) -> Vec3 {
        let at = self.people.spot("great_lamp").map_or(RIM, |s| s.at);
        vec3(at.x, self.sim.ground(at.x, at.y), at.y)
    }
    /// 放到第 t 秒，远处亮着的灯火：在哪、亮到几成、什么颜色
    pub fn hearths(&self, t: f32) -> Vec<(Vec3, f32, Vec3)> {
        let lit = HEARTHS.iter().filter(|h| self.story.done.iter().any(|d| d == h.1));
        lit.filter_map(|h| h.0.split('|').find_map(|n| self.people.spot(n)).map(|s| (s.at, h)))
            .enumerate()
            .map(|(n, (at, h))| {
                let since = t - FIRST - n as f32 * EVERY;
                (vec3(at.x, self.sim.ground(at.x, at.y).max(0.0) + h.2, at.y), smooth(0.0, 0.9, since), h.3)
            })
            .filter(|h| h.1 > 0.0)
            .collect()
    }
    /// 镜头：先看着灯亮，再越过灯升起来，望见整个岛
    pub(super) fn overlook(&self, t: f32) -> (Vec3, Vec3, f32) {
        let p = self.altar();
        // 五个地方的正中间
        let to = vec3(-0.50, 0.0, -0.866);
        let right = to.cross(Vec3::Y);
        let k = smooth(1.8, 5.5, t);
        let eye = p - to * (5.5 + 8.0 * k) + right * (1.6 - 1.0 * k) + Vec3::Y * (2.0 + 5.2 * k);
        let look = (p + Vec3::Y * HIGH).lerp(eye + to * 100.0 - Vec3::Y * 9.0, k);
        (eye, look, 46.0 + 4.0 * k)
    }
    /// 大灯照亮灯台四周
    pub(super) fn great_light(&self) -> Option<Light> {
        let k = smooth(FLARE, FLARE + 0.8, self.film.time(Reel::Great)?);
        Some(Light { p: self.altar() + Vec3::Y * (HIGH + 0.2), r: 30.0, c: vec3(1.7, 1.30, 0.70) * 5.0 * k })
    }
    /// 真的灯台还没有时，搭一个样子：三根木料撑着一块透镜
    pub(super) fn stand(&self, out: &mut Vec<Extra>) {
        let Some(t) = self.film.time(Reel::Great).filter(|_| self.people.spot("great_lamp").is_none()) else { return };
        let (p, lit) = (self.altar(), smooth(FLARE, FLARE + 0.6, t));
        let mut add = |kind, at: Vec3, rot, size, color, look, glow, taper| out.push(Extra { kind, pos: p + at, rot, size, color, look, glow, t: 20.0, wet: 0.0, char: 0.0, taper });
        for n in 0..3 {
            let turn = Quat::from_rotation_y(n as f32 * 2.094 + 0.5);
            add(0, turn * vec3(0.0, 1.05, 0.62), turn * Quat::from_rotation_x(-0.30), vec3(0.09, 1.20, 0.09), [0.46, 0.30, 0.17], 1, 0.0, 0.0);
        }
        add(0, vec3(0.0, 2.12, 0.0), Quat::IDENTITY, vec3(0.42, 0.06, 0.42), [0.24, 0.24, 0.26], 3, 0.0, 0.0);
        add(2, vec3(0.0, HIGH, 0.0), Quat::IDENTITY, Vec3::splat(0.40), [1.0, 0.90, 0.62], 11, lit, 3.0);
    }
    /// 大灯的光柱和远处的灯火
    pub(super) fn answer(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let Some(t) = self.film.time(Reel::Great) else { return };
        let mut spot = |p: Vec3, s: f32, c: Vec3, a: f32| out.push(FxInst { ps: [p.x, p.y, p.z, s], c: [c.x, c.y, c.z, a], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        let (lamp, k) = (self.altar() + Vec3::Y * HIGH, smooth(FLARE, FLARE + 0.8, t));
        spot(lamp, 1.1 + lamp.distance(eye) * 0.05, vec3(4.0, 3.0, 1.5), 0.55 * k);
        for (n, (p, a, c)) in self.hearths(t).into_iter().enumerate() {
            // 往镜头这边挪一点，光晕才不会被灯脚下的山切掉一半
            let p = eye.lerp(p, 0.86);
            let d = p.distance(eye);
            // 刚亮的一下最亮，然后稳住，火一样轻轻地晃
            let since = t - FIRST - n as f32 * EVERY;
            let a = a * (0.86 + 0.14 * (self.time * 5.0 + n as f32 * 2.0).sin()) * (1.0 + 0.8 * (-(since - 0.9).abs() * 2.2).exp());
            spot(p, d * 0.0062, c * 2.0, (a * 0.95).min(1.4));
            spot(p, d * 0.034, c * 0.55, a * 0.45);
        }
        // 光柱从最左边扫过去，扫到哪里，哪里就亮
        let turn = (t - FLARE) * 0.42;
        for s in [0.0, std::f32::consts::PI] {
            let d = vec3((turn + s + 2.6).cos(), 0.015, (turn + s + 2.6).sin());
            for (w, c) in [(1.1, 0.14), (4.0, 0.05)] {
                let m = lamp + d * 150.0;
                out.push(FxInst { ps: [m.x, m.y, m.z, w], c: [2.0, 1.6, 1.0, c * k], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 158.0] });
            }
        }
    }
}
