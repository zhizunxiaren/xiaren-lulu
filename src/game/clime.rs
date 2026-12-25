//! 一个地方有一个地方的样子：桦溪金黄、飘落叶，白牙山冷蓝、飘雪末，赤砂沙尘贴着地跑，雾沼灰绿、雾气一团团趴在水上，夜里有萤火；音乐也跟着换。
//! 只看镜头在哪，不动世界。光线怎么调在引擎的 render/sky.rs，声音怎么响在 audio/nature.rs。
use engine::base::math::*;
use engine::view::audio::Tune;
use engine::view::render::{Extra, FxInst};

use super::{Game, Mode};
use crate::hero::smooth;

/// 桦溪往外多远开始淡出、到多远没有
const BIRCH: (f32, f32) = (130.0, 240.0);
/// 火山口的中心（世界坐标 x、z），和 wilds.lulu 里烬山的湖同一处
const CRATER: Vec2 = vec2(590.0, 570.0);
/// 烟柱由多少团烟接成
const PUFFS: u32 = 18;
/// 落叶和雪末在镜头周围多大一块里循环：多宽、多高
const ROOM: Vec3 = vec3(15.0, 8.0, 15.0);

/// 走到了哪种地方。进去和出来的界线错开，站在边上时音乐不来回换
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Land {
    #[default]
    Home,
    Birch,
    Peak,
    Sand,
    Marsh,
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
    /// 站在 p 处，桦溪的秋色、雪山的冷、沙漠的沙尘、沼泽的瘴气各有几成
    pub fn clime(&self, p: Vec3) -> [f32; 4] {
        if self.mode != Mode::Island {
            return [0.0; 4];
        }
        let here = vec2(p.x, p.z);
        let [snow, sand, ash, marsh] = self.sim.wild_spot(here).zone;
        let near = self.people.spot("birch").map_or(0.0, |s| 1.0 - smooth(BIRCH.0, BIRCH.1, s.at.distance(here)));
        [near * (1.0 - snow.max(sand).max(ash).max(marsh)), snow, sand, marsh]
    }
    /// 桦溪的草是黄的：中心在哪，黄到多远、多远以外不黄
    pub(super) fn golden(&self) -> Vec4 {
        let at = self.people.spot("birch").filter(|_| self.mode == Mode::Island);
        at.map_or(Vec4::ZERO, |s| vec4(s.at.x, s.at.y, BIRCH.0, BIRCH.1))
    }
    /// 每帧看一眼走到哪种地方了
    pub(super) fn settle(&mut self) {
        let [birch, snow, sand, marsh] = self.clime(self.me.pos);
        let stay = |l: Land| if self.land == l { 0.30 } else { 0.65 };
        self.land = if snow > stay(Land::Peak) {
            Land::Peak
        } else if birch > stay(Land::Birch) {
            Land::Birch
        } else if sand > stay(Land::Sand) {
            Land::Sand
        } else if marsh > stay(Land::Marsh) {
            Land::Marsh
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
            Land::Sand => Tune::Sand,
            Land::Marsh => Tune::Marsh,
        }
    }
    /// 桦溪的落叶：打着转，顺着风飘下来
    pub(super) fn leaves(&self, eye: Vec3, out: &mut Vec<Extra>) {
        let k = self.clime(eye)[0];
        if k < 0.05 || self.sim.field.rain > 0.4 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        for n in 0..(k * 150.0) as u32 {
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
            let color = [[0.90, 0.68, 0.20], [0.82, 0.48, 0.15], [0.72, 0.68, 0.26]][n as usize % 3];
            let big = 0.75 + 0.5 * h(7);
            out.push(Extra { kind: 2, pos: p, rot: q, size: vec3(0.021, 0.0025, 0.032) * big, color, look: 5, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper: 1.0 });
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
    /// 沙漠：风贴着地面推着沙子跑，一道道的；没风时不动
    pub fn drift(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let k = self.clime(eye)[2] * (1.0 - self.sim.field.rain).max(0.0);
        if k < 0.05 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        let gale = smooth(0.8, 6.0, w.length());
        let run = ROOM.x * 2.2;
        let few = if self.fx.tier == 0 { 0.4 } else { 1.0 };
        // 贴着地跑的细沙：拉长的一粒粒，一阵密一阵疏
        for n in 0..(k * few * 420.0 * gale) as u32 {
            let h = |a| dice(n + 3000, a);
            let v = w * (0.9 + 0.8 * h(3));
            let o = vec2(h(1), h(2)) * run + v * t - vec2(eye.x, eye.z);
            let q = vec2(o.x.rem_euclid(run), o.y.rem_euclid(run)) - run / 2.0;
            let (x, z) = (eye.x + q.x, eye.z + q.y);
            let d = q.length();
            let gust = 0.5 + 0.5 * (x * 0.23 + z * 0.17 + t * 0.7 + h(6)).sin();
            let y = self.sim.field.ground(x, z) + 0.09 + 0.55 * h(4) * h(4) * gale;
            let a = 0.75 * gust * smooth(1.2, 2.5, d) * (1.0 - smooth(run * 0.35, run * 0.5, d));
            if a > 0.02 && self.roof(vec3(x, y + 0.3, z)) <= y + 0.3 {
                out.push(FxInst { ps: [x, y, z, 0.013 + 0.010 * h(5)], c: [1.0, 0.90, 0.70, a], k: [3.0, 0.0, 0.5, 0.0], vel: [v.x, 0.0, v.y, 0.020 + 0.030 * gale] });
            }
        }
        for n in 0..(k * few * gale * 8.0) as u32 {
            let h = |a| dice(n + 1900, a);
            let o = vec2(h(1), h(2)) * run + w * (0.8 + 0.3 * h(3)) * t - vec2(eye.x, eye.z);
            let q = vec2(o.x.rem_euclid(run), o.y.rem_euclid(run)) - run / 2.0;
            let (x, z, d) = (eye.x + q.x, eye.z + q.y, q.length());
            let a = 0.40 * gale * (1.0 - (d / (run / 2.0)).min(1.0)) * smooth(2.0, 5.0, d);
            if a > 0.01 {
                out.push(FxInst { ps: [x, self.sim.field.ground(x, z) + 0.65, z, 1.7], c: [1.0, 0.86, 0.64, a], k: [1.0, 0.45, h(4), t * 0.4 + h(5) * 9.0], vel: [0.0; 4] });
            }
        }
    }
    /// 沼泽：雾气一团团趴在水面和洼地上慢慢挪，水上飞着小虫，夜里是一明一暗的萤火
    pub fn miasma(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let k = self.clime(eye)[3];
        if k < 0.05 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        let few = if self.fx.tier == 0 { 0.4 } else { 1.0 };
        let dim = 1.0 - 0.55 * self.dusk();
        let run = ROOM.x * 3.0;
        for n in 0..(k * few * 16.0) as u32 {
            let h = |a| dice(n + 5000, a);
            let o = vec2(h(1), h(2)) * run + (w * 0.22 + vec2((t * 0.05 + h(6) * 6.0).sin(), (t * 0.04 + h(7) * 6.0).cos()) * 0.3) * t.min(1e5) - vec2(eye.x, eye.z);
            let q = vec2(o.x.rem_euclid(run), o.y.rem_euclid(run)) - run / 2.0;
            let (x, z, d) = (eye.x + q.x, eye.z + q.y, q.length());
            let g = self.sim.field.ground(x, z).max(self.sim.field.level(x, z).map_or(f32::MIN, |l| l.0));
            let low = 1.0 - smooth(1.5, 5.0, g - 0.5);
            let a = 0.30 * k * low * smooth(3.0, 8.0, d) * (1.0 - smooth(run * 0.32, run * 0.5, d));
            if a > 0.01 {
                out.push(FxInst { ps: [x, g + 0.55, z, 2.2 + 1.2 * h(3)], c: [0.66 * dim, 0.72 * dim, 0.60 * dim, a], k: [1.0, 0.35, h(4), t * 0.12 + h(5) * 9.0], vel: [0.0; 4] });
            }
        }
        let night = self.dusk();
        for n in 0..(k * few * 46.0) as u32 {
            let h = |a| dice(n + 7000, a);
            let turn = t * (0.25 + 0.35 * h(5)) + h(6) * 6.28;
            let p = wrap(vec3(h(1), 0.0, h(2)) * ROOM, eye) + vec3(turn.sin(), 0.0, (turn * 1.3).cos()) * 1.1;
            let g = self.sim.field.ground(p.x, p.z).max(self.sim.field.level(p.x, p.z).map_or(f32::MIN, |l| l.0));
            let p = p.with_y(g + 0.5 + 1.3 * h(3) + (turn * 1.9).sin() * 0.25);
            let d = p.distance(eye);
            if d < 1.0 || self.roof(p) > p.y || self.sim.field.rain > 0.3 {
                continue;
            }
            if night < 0.4 {
                // 白天的小虫：一个个暗点，飞得急
                let j = vec3((t * 9.0 + h(7) * 9.0).sin(), (t * 11.0 + h(8) * 9.0).sin(), (t * 8.0 + h(9) * 9.0).cos()) * 0.10;
                out.push(FxInst { ps: [p.x + j.x, p.y + j.y, p.z + j.z, 0.010], c: [0.10, 0.11, 0.07, 0.8 * (1.0 - d / 9.0).max(0.0)], k: [3.0, 0.0, 0.5, 0.0], vel: [0.0, 0.01, 0.0, 0.0] });
                continue;
            }
            let blink = ((t * (0.35 + 0.25 * h(7)) + h(8)).fract() * std::f32::consts::PI).sin().powi(6);
            let a = night * blink;
            if a > 0.02 {
                out.push(FxInst { ps: [p.x, p.y, p.z, 0.055], c: [2.2, 3.8, 0.6, a], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            }
        }
    }
    /// 站在 p 处，烬山的火山灰有几成
    pub fn scorch(&self, p: Vec3) -> f32 {
        if self.mode == Mode::Island { self.sim.wild_spot(vec2(p.x, p.z)).zone[2] } else { 0.0 }
    }
    /// 烬山：灰片慢慢往下落，夹着几点没灭的火星
    pub fn cinders(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let k = self.scorch(eye);
        if k < 0.05 {
            return;
        }
        let (t, w) = (self.time, self.sim.field.wind);
        let few = if self.fx.tier == 0 { 0.4 } else { 1.0 };
        for n in 0..(k * few * 150.0) as u32 {
            let h = |a| dice(n + 11000, a);
            let turn = t * (0.4 + 0.5 * h(5)) + h(6) * 6.28;
            let v = vec3(w.x * 0.5, -0.22 - 0.2 * h(4), w.y * 0.5);
            let p = wrap(vec3(h(1), h(2), h(3)) * ROOM + v * t, eye) + vec3(turn.sin(), 0.0, turn.cos()) * 0.4;
            let d = p.distance(eye);
            if d < 1.4 || p.y < self.sim.field.ground(p.x, p.z) || p.y < self.roof(p) {
                continue;
            }
            let a = (1.0 - d / (ROOM.x * 0.6)).clamp(0.0, 1.0);
            let (c, solid) = if n % 9 == 0 { ([3.4, 0.9, 0.16], 0.0) } else { ([0.40, 0.38, 0.37], 0.5) };
            let a = if n % 9 == 0 { a * (0.4 + 0.6 * (turn * 3.0).sin().max(0.0)) } else { a * 0.7 };
            out.push(FxInst { ps: [p.x, p.y, p.z, 0.010 + 0.012 * h(7)], c: [c[0], c[1], c[2], a], k: [3.0, 0.0, solid, 0.0], vel: [0.0; 4] });
        }
    }
    /// 火山口上一直冒着的烟柱，隔着半个岛也看得见；夜里底下映着红光
    pub fn plume(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        let far = vec2(eye.x, eye.z).distance(CRATER);
        // 结局的镜头就在火山口上，烟会糊住整个画面
        if self.mode != Mode::Island || far > 1100.0 || self.film.time(super::film::Reel::Great).is_some() {
            return;
        }
        let (t, w, night) = (self.time, self.sim.field.wind, self.dusk());
        let foot = vec3(CRATER.x, 46.0, CRATER.y);
        for n in 0..PUFFS {
            let age = (n as f32 / PUFFS as f32 + t * 0.010).fract();
            let h = |a| dice(n + 12000, a);
            // 越往上越散，顺着风斜过去；风再大也不把烟柱吹平
            let bend = w.clamp_length_max(6.0) * 14.0 * age * age;
            let p = foot + vec3(bend.x + (h(1) - 0.5) * 30.0 * age, 150.0 * age, bend.y + (h(2) - 0.5) * 30.0 * age);
            let a = 0.85 * smooth(0.0, 0.08, age) * (1.0 - smooth(0.45, 1.0, age)) * (1.0 - 0.6 * smooth(500.0, 1100.0, far));
            let red = (1.0 - age * 2.2).max(0.0) * (0.15 + 0.85 * night);
            // 夜里底下的红光
            if n == 0 && night > 0.05 {
                out.push(FxInst { ps: [foot.x, foot.y + 22.0, foot.z, 62.0], c: [1.5, 0.30, 0.05, 0.40 * night], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            }
            out.push(FxInst { ps: [p.x, p.y, p.z, 17.0 + 46.0 * age], c: [0.27 + 5.0 * red, 0.24 + 1.0 * red, 0.23 + 0.12 * red, a], k: [1.0, t * 0.02 + h(3), h(4), t * 0.25 + h(5) * 9.0], vel: [0.0, 0.0, 0.0, 0.25 + 0.4 * age] });
        }
    }
}
