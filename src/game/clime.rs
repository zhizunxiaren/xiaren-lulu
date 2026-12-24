//! 一个地方有一个地方的样子：桦溪金黄、飘落叶，白牙山冷蓝、飘雪末；音乐也跟着换。
//! 只看镜头在哪，不动世界。光线怎么调在引擎的 render/sky.rs，声音怎么响在 audio/nature.rs。
use engine::base::math::*;
use engine::view::audio::Tune;
use engine::view::render::{Extra, FxInst};

use super::{Game, Mode};
use crate::hero::smooth;

/// 桦溪往外多远开始淡出、到多远没有
const BIRCH: (f32, f32) = (130.0, 240.0);
/// 落叶和雪末在镜头周围多大一块里循环：多宽、多高
const ROOM: Vec3 = vec3(15.0, 8.0, 15.0);

/// 走到了哪种地方。进去和出来的界线错开，站在边上时音乐不来回换
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Land {
    #[default]
    Home,
    Birch,
    Peak,
}
/// 不相干的几个随机数，k 是第几片
fn dice(k: u32, a: u32) -> f32 {
    let mut x = k.wrapping_mul(2654435761) ^ a.wrapping_mul(0x9E3779B1);
    x = (x ^ x >> 15).wrapping_mul(0x85EBCA6B);
    x = (x ^ x >> 13).wrapping_mul(0xC2B2AE35);
    (x >> 16) as f32 / 65536.0
}
/// 绕着镜头循环：走到哪都有，又不跟着镜头跑
fn wrap(o: Vec3, eye: Vec3) -> Vec3 {
    let q = o - eye;
    eye + vec3(q.x.rem_euclid(ROOM.x), q.y.rem_euclid(ROOM.y), q.z.rem_euclid(ROOM.z)) - ROOM / 2.0
}
impl Game {
    /// 站在 p 处，桦溪的秋色有几成、雪山的冷有几成
    pub fn clime(&self, p: Vec3) -> [f32; 2] {
        if self.mode != Mode::Island {
            return [0.0; 2];
        }
        let here = vec2(p.x, p.z);
        let [snow, sand, ash, marsh] = self.sim.wild_spot(here).zone;
        let near = self.people.spot("birch").map_or(0.0, |s| 1.0 - smooth(BIRCH.0, BIRCH.1, s.at.distance(here)));
        [near * (1.0 - snow.max(sand).max(ash).max(marsh)), snow]
    }
    /// 每帧看一眼走到哪种地方了
    pub(super) fn settle(&mut self) {
        let [birch, snow] = self.clime(self.me.pos);
        let stay = |l: Land| if self.land == l { 0.30 } else { 0.65 };
        self.land = if snow > stay(Land::Peak) {
            Land::Peak
        } else if birch > stay(Land::Birch) {
            Land::Birch
        } else {
            Land::Home
        };
    }
    /// 白天平静时放哪一首
    pub(super) fn local(&self) -> Tune {
        match self.land {
            Land::Home => Tune::Calm,
            Land::Birch => Tune::Birch,
            Land::Peak => Tune::Peak,
        }
    }
    /// 桦溪的落叶：打着转，顺着风飘下来
    pub(super) fn leaves(&self, eye: Vec3, out: &mut Vec<Extra>) {
        let k = self.clime(eye)[0];
        if k < 0.05 || self.sim.field.rain > 0.4 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        for n in 0..(k * 90.0) as u32 {
            let h = |a| dice(n, a);
            let fall = 0.55 + 0.35 * h(4);
            let turn = t * (0.9 + h(5)) + h(6) * 6.28;
            let sway = vec3(turn.sin(), 0.0, (turn * 0.8).cos()) * 0.55;
            let p = wrap(vec3(h(1), h(2), h(3)) * ROOM + vec3(w.x * 0.32, -fall, w.y * 0.32) * t, eye) + sway;
            let g = self.sim.field.ground(p.x, p.z).max(0.0);
            // 太高的没有树可落，到地上就没了，贴着镜头的会糊住画面
            if p.y < g + 0.05 || p.y > g + 7.5 || p.distance(eye) < 1.2 || p.y < self.roof(p) {
                continue;
            }
            let q = Quat::from_rotation_y(turn) * Quat::from_rotation_x((turn * 1.7).sin() * 1.1) * Quat::from_rotation_z((turn * 1.3).cos() * 0.8);
            let color = [[0.93, 0.72, 0.18], [0.90, 0.56, 0.14], [0.80, 0.78, 0.26]][n as usize % 3];
            let big = 0.75 + 0.5 * h(7);
            out.push(Extra { kind: 0, pos: p, rot: q, size: vec3(0.042, 0.003, 0.056) * big, color, look: 11, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper: 2.0 });
        }
    }
    /// 雪山上的雪末：平常零星地飘，风大时贴着地面成片地扫过去
    pub(super) fn powder(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let k = self.clime(eye)[1];
        if k < 0.05 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        let gale = smooth(1.0, 7.0, w.length());
        let few = if self.fx.tier == 0 { 0.4 } else { 1.0 };
        for n in 0..(k * few * (240.0 + 260.0 * gale)) as u32 {
            let h = |a| dice(n, a);
            let turn = t * (0.5 + h(5)) + h(6) * 6.28;
            let v = vec3(w.x * 0.75, -0.35 - 0.3 * h(4), w.y * 0.75);
            let p = wrap(vec3(h(1), h(2), h(3)) * ROOM + v * t, eye) + vec3(turn.sin(), 0.0, turn.cos()) * 0.25;
            let d = p.distance(eye);
            if d < 1.6 || p.y < self.sim.field.ground(p.x, p.z) || p.y < self.roof(p) {
                continue;
            }
            let a = 0.85 * (1.0 - d / (ROOM.x * 0.6)).clamp(0.0, 1.0);
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.014 + 0.012 * h(7)], c: [0.95, 0.98, 1.0, a], k: [3.0, 0.0, 0.5, 0.0], vel: [v.x, v.y, v.z, 0.004 + 0.010 * gale] });
        }
        for n in 0..(gale * k * few * 9.0) as u32 {
            let h = |a| dice(n + 900, a);
            let run = ROOM.x * 1.9;
            let o = vec2(h(1), h(2)) * run + w * (0.9 + 0.3 * h(3)) * t - vec2(eye.x, eye.z);
            let q = vec2(o.x.rem_euclid(run), o.y.rem_euclid(run)) - run / 2.0;
            let (x, z) = (eye.x + q.x, eye.z + q.y);
            let y = self.sim.field.ground(x, z) + 0.25;
            // 边上淡进淡出，不会突然冒出来
            let a = 0.16 * gale * (1.0 - (q.length() / (run / 2.0)).min(1.0)) * smooth(1.5, 4.0, q.length());
            if a > 0.01 {
                out.push(FxInst { ps: [x, y, z, 1.3], c: [0.86, 0.91, 0.98, a], k: [1.0, 0.45, h(4), t * 0.4 + h(5) * 9.0], vel: [0.0; 4] });
            }
        }
    }
}
