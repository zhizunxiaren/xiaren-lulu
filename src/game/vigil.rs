//! 结局：烬山上的大灯亮起来，北岸和灰湾玩家亲手点过的灯火一处处跟着亮。
//! 从大灯背后望出去，五个地方都在一个镜头里，不用切来切去。光扫到哪里，哪里就亮；没点过的地方不亮。
//! 点亮以后大灯一直在转，隔着海也看得见。
use engine::base::math::*;
use engine::view::render::{Extra, FxInst, Light};

use super::film::Reel;
use super::{Game, Mode};
use crate::hero::{cargo, smooth};

/// 大灯的位置还没定下来时，先放在火山口北边最高的那块山头上，望出去没有遮挡
const RIM: Vec2 = vec2(581.0, 534.0);
/// 大灯第几秒点着
pub(super) const FLARE: f32 = 1.6;
pub(super) const END: f32 = 12.5;
/// 光从哪个方向开始扫（度，从东往北数到西是 180 到 360），每秒转多少度
const START: f32 = 190.0;
const SWEEP: f32 = 11.0;
/// 哪里的灯（前一个地名没有就用后一个）、做过哪个任务才亮、灯离地多高、什么颜色
pub(super) const HEARTHS: [(&str, &str, f32, Vec3); 5] = [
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
    /// 大灯现在着到几成；还没有大灯就是 None
    fn burning(&self) -> Option<f32> {
        if let Some(t) = self.film.time(Reel::Great) {
            return Some(smooth(FLARE, FLARE + 0.8, t));
        }
        let did = |q: &str| self.story.done.iter().any(|d| d == q);
        let there = self.mode == Mode::Island && self.people.spot("great_lamp").is_some();
        (there && (did("a2") || did("a3"))).then(|| did("a3") as u8 as f32)
    }
    /// 透镜朝着哪个方向（弧度，x 往 z 转）
    fn bearing(&self) -> f32 {
        match self.film.time(Reel::Great) {
            Some(t) => (START + (t - FLARE).max(0.0) * SWEEP).to_radians(),
            None => self.time * SWEEP.to_radians() * self.burning().unwrap_or(0.0) + START.to_radians(),
        }
    }
    /// 放到第 t 秒，远处亮着的灯火：在哪、扫到它以后过了几秒、什么颜色。按亮的先后排
    pub fn hearths(&self, t: f32) -> Vec<(Vec3, f32, Vec3)> {
        let from = self.altar();
        let lit = HEARTHS.iter().filter(|h| self.story.done.iter().any(|d| d == h.1));
        let mut v: Vec<_> = lit
            .filter_map(|h| h.0.split('|').find_map(|n| self.people.spot(n)).map(|s| (s.at, h)))
            .map(|(at, h)| {
                let a = (at.y - from.z).atan2(at.x - from.x).to_degrees().rem_euclid(360.0);
                let since = t - FLARE - (a - START).rem_euclid(360.0) / SWEEP;
                (vec3(at.x, self.sim.ground(at.x, at.y).max(0.0) + h.2, at.y), since, h.3)
            })
            .filter(|h| h.1 > 0.0)
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }
    /// 镜头：先看清灯是怎么搭的、看着火着起来，再越过灯升起来，望见整个岛
    pub(super) fn overlook(&self, t: f32) -> (Vec3, Vec3, f32) {
        let p = self.altar();
        // 五个地方的正中间
        let to = vec3(-0.50, 0.0, -0.866);
        let right = to.cross(Vec3::Y);
        let k = smooth(2.2, 5.2, t);
        let eye = p - to * (6.4 + 6.0 * k) + right * (1.8 - 1.4 * k) + Vec3::Y * (1.9 + 5.3 * k);
        let look = (p + Vec3::Y * 1.75).lerp(eye + to * 100.0 - Vec3::Y * 9.0, k);
        // 片尾出字的时候慢慢抬头，灯火留在字下面
        let look = look + Vec3::Y * 17.0 * smooth(END, END + 2.6, t);
        (eye, look, 46.0 + 4.0 * k)
    }
    /// 大灯照亮灯台四周
    pub(super) fn great_light(&self) -> Option<Light> {
        let k = self.burning().filter(|k| *k > 0.01)?;
        let p = self.altar() + Vec3::Y * (cargo::FLAME + 0.1);
        let flick = 0.92 + 0.08 * (self.time * 9.0).sin() * (self.time * 5.3).cos();
        (p.distance(self.view().eye) < 90.0).then(|| Light { p, r: 26.0, c: vec3(1.7, 1.02, 0.44) * 4.0 * k * flick })
    }
    /// 灯架、灯轴、透镜和油盆
    pub(super) fn stand(&self, out: &mut Vec<Extra>) {
        let Some(lit) = self.burning().filter(|_| self.altar().distance(self.view().eye) < 260.0) else { return };
        let a = self.bearing();
        out.extend(cargo::lantern(self.altar(), std::f32::consts::FRAC_PI_2 - a, lit));
    }
    /// 油盆里的火、从透镜里射出去的光，和远处的灯火
    pub(super) fn answer(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let Some(k) = self.burning().filter(|k| *k > 0.01) else { return };
        let fire = self.altar() + Vec3::Y * cargo::FLAME;
        let away = fire.distance(eye);
        if away < 260.0 {
            for n in 0..7 {
                let a = n as f32 * 2.4;
                let r = if n == 0 { 0.0 } else { 0.22 };
                let tall = (0.30 + 0.10 * (self.time * 7.0 + a).sin()) * k * if n == 0 { 1.25 } else { 1.0 };
                let p = fire + vec3(a.cos() * r, -0.42, a.sin() * r);
                out.push(FxInst { ps: [p.x, p.y, p.z, tall], c: [4.2, 1.45, 0.32, 0.85 * k], k: [0.0, 0.0, (n as f32 * 0.37).fract(), self.time + a], vel: [0.0; 4] });
            }
        }
        let mut spot = |p: Vec3, s: f32, c: Vec3, a: f32| out.push(FxInst { ps: [p.x, p.y, p.z, s], c: [c.x, c.y, c.z, a], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        let a = self.bearing();
        let d = vec3(a.cos(), 0.012, a.sin());
        let lens = fire + d * cargo::ORBIT;
        // 白天看着淡，夜里亮
        let dark = if self.film.time(Reel::Great).is_some() { 1.0 } else { 0.15 + 0.85 * self.dusk() };
        spot(fire, 0.8 + away * 0.014, vec3(4.0, 2.0, 0.7), 0.42 * k * dark);
        // 透镜把火聚成一团亮，对着人转过来时最晃眼
        let face = d.dot((eye - lens).normalize_or(Vec3::Y)).max(0.0).powi(24);
        spot(lens + d * 0.12, 0.62 + away * (0.004 + 0.03 * face), vec3(4.4, 3.5, 1.9), (0.75 + 0.5 * face) * k * dark);
        if let Some(t) = self.film.time(Reel::Great) {
            for (n, (p, since, c)) in self.hearths(t).into_iter().enumerate() {
                // 往镜头这边挪一点，光晕才不会被灯脚下的山切掉一半
                let p = eye.lerp(p, 0.86);
                let far = p.distance(eye);
                // 刚亮的一下最亮，然后稳住，火一样轻轻地晃
                let a = smooth(0.0, 0.7, since) * (0.86 + 0.14 * (self.time * 5.0 + n as f32 * 2.0).sin()) * (1.0 + 0.8 * (-(since - 0.7).abs() * 2.2).exp());
                spot(p, far * 0.0062, c * 2.0, (a * 0.95).min(1.4));
                spot(p, far * 0.034, c * 0.55, a * 0.45);
            }
        }
        // 光柱：几段长短不同的叠起来，出透镜那头又窄又亮，越远越宽越淡
        for (half, w, c) in [(3.2, 0.40, 0.26), (9.0, 0.62, 0.20), (30.0, 1.0, 0.16), (150.0, 1.7, 0.16), (150.0, 5.0, 0.06)] {
            let m = lens + d * half * 0.94;
            out.push(FxInst { ps: [m.x, m.y, m.z, w], c: [2.2, 1.7, 1.0, c * k * dark], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, half] });
        }
    }
}
