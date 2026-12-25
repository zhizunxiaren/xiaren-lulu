//! 撞击、折断、脚步和轰鸣。按材料的共鸣方式合成，不用录音。
use super::dsp::*;
use crate::base::math::Rng;
use std::f32::consts::TAU;

/// 敲上去听起来像什么
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Wood,
    Stone,
    Metal,
    Glass,
    Ice,
    /// 布、叶子、干草、肉
    Soft,
    /// 粉末和沙土
    Grain,
    /// 光面塑料，积木人和积木动物
    Brick,
    /// 没有现成的，音色由特性推出来，见 guise.rs
    Made(Ring),
}
/// 由特性推出来的音色。存成整数，好比较
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ring {
    /// 基准音高（赫兹）
    pitch: u16,
    /// 最久的那个共鸣多久衰减（毫秒的十分之一）
    last: u16,
    /// 多实，千分之几
    firm: u16,
}
impl Ring {
    pub fn of(pitch: f32, last: f32, firm: f32) -> Ring {
        Ring { pitch: pitch.clamp(40.0, 4000.0) as u16, last: (last.clamp(0.004, 1.5) * 1e4) as u16, firm: (firm.clamp(0.0, 1.0) * 1e3) as u16 }
    }
    pub fn pitch(self) -> f32 {
        self.pitch as f32
    }
    pub fn last(self) -> f32 {
        self.last as f32 / 1e4
    }
    pub fn firm(self) -> f32 {
        self.firm as f32 / 1e3
    }
}
impl Stuff {
    /// 由材料的外观编号得到
    pub fn of(look: u32) -> Stuff {
        match look {
            1 => Stuff::Wood,
            3 => Stuff::Metal,
            4 => Stuff::Glass,
            5 | 6 => Stuff::Soft,
            8 => Stuff::Grain,
            9 => Stuff::Ice,
            11 => Stuff::Brick,
            _ => Stuff::Stone,
        }
    }
    /// 基准音高、各共鸣相对音高、各自多久衰减、各自多响、接触噪声的高低、噪声多响、噪声多久
    fn modes(self) -> (f32, [f32; 4], [f32; 4], [f32; 4], f32, f32, f32) {
        match self {
            Stuff::Wood => (235.0, [1.0, 2.57, 4.35, 6.9], [0.070, 0.042, 0.024, 0.014], [0.9, 0.55, 0.30, 0.16], 1500.0, 0.50, 0.010),
            Stuff::Stone => (410.0, [1.0, 1.73, 2.91, 4.7], [0.024, 0.018, 0.012, 0.008], [0.55, 0.50, 0.42, 0.25], 1350.0, 0.95, 0.018),
            Stuff::Metal => (520.0, [1.0, 2.76, 5.40, 8.93], [0.75, 0.48, 0.26, 0.12], [0.42, 0.40, 0.26, 0.18], 4200.0, 0.30, 0.006),
            Stuff::Glass => (1750.0, [1.0, 2.32, 4.25, 6.63], [0.26, 0.17, 0.10, 0.06], [0.42, 0.34, 0.20, 0.10], 6200.0, 0.30, 0.005),
            Stuff::Ice => (1150.0, [1.0, 1.83, 3.2, 5.1], [0.075, 0.055, 0.03, 0.02], [0.45, 0.40, 0.30, 0.2], 4200.0, 0.55, 0.010),
            Stuff::Soft => (120.0, [1.0, 1.6, 2.3, 3.1], [0.030, 0.020, 0.012, 0.01], [0.40, 0.18, 0.08, 0.0], 620.0, 0.85, 0.050),
            Stuff::Grain => (95.0, [1.0, 1.5, 2.2, 3.0], [0.022, 0.014, 0.01, 0.01], [0.30, 0.12, 0.05, 0.0], 1500.0, 0.95, 0.070),
            Stuff::Made(r) => {
                // 实的东西共鸣多、敲击声又短又尖；软的只有一声闷响
                let (f, d, k) = (r.pitch(), r.last(), r.firm().sqrt());
                let up = |a: f32, b: f32| a + (b - a) * k;
                let amp = [up(0.40, 0.46), up(0.16, 0.42), up(0.06, 0.27), up(0.0, 0.17)];
                (f, [1.0, up(1.6, 2.45), up(2.3, 4.6), up(3.1, 7.2)], [d, d * 0.64, d * 0.36, d * 0.2], amp, 600.0 * 8.0f32.powf(k), up(0.90, 0.32), 0.050 * 0.1f32.powf(k))
            }
            Stuff::Brick => (760.0, [1.0, 1.94, 3.3, 5.2], [0.024, 0.016, 0.010, 0.006], [0.60, 0.42, 0.26, 0.12], 3200.0, 0.40, 0.005),
        }
    }
}
/// 一次敲击
#[derive(Clone, Copy)]
pub struct Knock {
    pub stuff: Stuff,
    /// 东西多大（米）。越大声音越低，响得越久
    pub size: f32,
    /// 敲得多重 0..1。越重越亮
    pub hard: f32,
    pub gain: f32,
    pub pan: f32,
    /// 离耳朵多远（米）。越远越闷，回声越多
    pub far: f32,
    /// 过多久才响
    pub wait: f32,
}
/// 细碎的声音：踩草、踩雪、踩沙石、折断的碎屑
#[derive(Clone, Copy)]
pub struct Crunch {
    /// 噪声的中心频率
    pub freq: f32,
    /// 每秒多少粒，越少越脆
    pub grains: f32,
    pub time: f32,
    pub gain: f32,
    pub pan: f32,
    pub far: f32,
    pub wait: f32,
}
/// 雷和爆炸的轰鸣
#[derive(Clone, Copy)]
pub struct Rumble {
    pub gain: f32,
    pub pan: f32,
    pub far: f32,
    /// 拖多长
    pub time: f32,
    /// 开头那一下劈裂声有多响
    pub crack: f32,
    pub wait: f32,
}
/// 越远高音越少
pub(super) fn dull(far: f32) -> f32 {
    (15000.0 / (1.0 + far * 0.055)).max(500.0)
}
/// 越远回声越多
pub(super) fn echo(far: f32) -> f32 {
    (0.05 + far * 0.010).min(0.55)
}

/// 正在响的一个声音：下一个采样，和是不是响完了
pub(super) trait Sound: Send {
    fn next(&mut self, rng: &mut Rng, dt: f32) -> f32;
    fn over(&self) -> bool;
    fn pan(&self) -> f32;
    fn far(&self) -> f32;
    /// 本来有多响
    fn gain(&self) -> f32;
}
pub(super) struct Knocking {
    k: Knock,
    t: f32,
    /// 每个共鸣是一个自己衰减的转动向量，比反复算正弦省
    s: [[f32; 2]; 4],
    turn: [[f32; 2]; 4],
    noise: Band,
    skin: Soft,
    tone: f32,
    hiss: (f32, f32),
}
impl Knocking {
    pub fn new(k: Knock, rng: &mut Rng, dt: f32) -> Knocking {
        let (f, ratio, decay, amp, nf, na, nt) = k.stuff.modes();
        let big = (0.35 / k.size.clamp(0.04, 3.0)).powf(0.42);
        let f = f * big * rng.r(0.90, 1.12);
        let hard = k.hard.clamp(0.0, 1.0);
        let mut s = [[0.0; 2]; 4];
        let mut turn = s;
        for i in 0..4 {
            let w = f * ratio[i] * rng.r(0.985, 1.015);
            // 敲得轻，高的共鸣起不来；太高的直接不要
            let a = amp[i] * (0.35 + 0.65 * hard).powi(i as i32) * if w > 9000.0 { 0.0 } else { 1.0 };
            let d = (-dt / (decay[i] / big.sqrt())).exp();
            s[i] = [0.0, a];
            turn[i] = [(TAU * w * dt).cos() * d, (TAU * w * dt).sin() * d];
        }
        Knocking { k, t: -k.wait, s, turn, noise: Band::default(), skin: Soft::default(), tone: nf * (0.6 + 0.6 * hard), hiss: (na, nt / big.sqrt()) }
    }
}
impl Sound for Knocking {
    fn next(&mut self, rng: &mut Rng, dt: f32) -> f32 {
        self.t += dt;
        if self.t < 0.0 {
            return 0.0;
        }
        let mut o = 0.0;
        for (s, w) in self.s.iter_mut().zip(self.turn) {
            *s = [s[0] * w[0] + s[1] * w[1], s[1] * w[0] - s[0] * w[1]];
            o += s[0];
        }
        let e = (-self.t / self.hiss.1).exp() * (self.t * 4000.0).min(1.0);
        let n = if e > 1e-3 {
            let x = self.noise.go(rng.r(-1.0, 1.0), self.tone, 0.9, dt);
            self.skin.go(x, self.tone * 1.3, dt) * e * self.hiss.0 * 2.3
        } else {
            0.0
        };
        (o * 0.75 + n) * self.k.gain
    }
    fn over(&self) -> bool {
        self.t > 0.02 && self.t > self.hiss.1 * 7.0 && self.s.iter().map(|s| s[0].abs() + s[1].abs()).sum::<f32>() < 1.5e-3
    }
    fn pan(&self) -> f32 {
        self.k.pan
    }
    fn far(&self) -> f32 {
        self.k.far
    }
    fn gain(&self) -> f32 {
        self.k.gain
    }
}
pub(super) struct Crunching {
    c: Crunch,
    t: f32,
    e: f32,
    b: [Band; 2],
}
impl Crunching {
    pub fn new(c: Crunch) -> Crunching {
        Crunching { c, t: -c.wait, e: 0.0, b: Default::default() }
    }
}
impl Sound for Crunching {
    fn next(&mut self, rng: &mut Rng, dt: f32) -> f32 {
        self.t += dt;
        if self.t < 0.0 {
            return 0.0;
        }
        let k = (self.t / self.c.time).min(1.0);
        // 两头轻中间重
        let shape = (k * 5.0).min(1.0) * (1.0 - k).powf(0.8);
        if rng.f() < self.c.grains * dt {
            self.e = rng.r(0.35, 1.0);
        }
        self.e *= 1.0 - 190.0 * dt;
        let n = rng.r(-1.0, 1.0) * (self.e + 0.10);
        let x = self.b[0].go(n, self.c.freq, 0.8, dt) + self.b[1].go(n, self.c.freq * 2.3, 0.9, dt) * 0.45;
        x * shape * self.c.gain * 1.3
    }
    fn over(&self) -> bool {
        self.t > self.c.time
    }
    fn pan(&self) -> f32 {
        self.c.pan
    }
    fn far(&self) -> f32 {
        self.c.far
    }
    fn gain(&self) -> f32 {
        self.c.gain
    }
}
pub(super) struct Rumbling {
    r: Rumble,
    t: f32,
    low: [Soft; 3],
    crack: Band,
    snap: Soft,
    roll: Glide,
    next: f32,
}
impl Rumbling {
    pub fn new(r: Rumble) -> Rumbling {
        Rumbling { r, t: -r.wait, low: Default::default(), crack: Band::default(), snap: Soft::default(), roll: Glide { now: 1.0, to: 1.0 }, next: 0.12 }
    }
}
impl Sound for Rumbling {
    fn next(&mut self, rng: &mut Rng, dt: f32) -> f32 {
        self.t += dt;
        if self.t < 0.0 {
            return 0.0;
        }
        let n = rng.r(-1.0, 1.0);
        // 轰鸣一阵一阵地滚
        self.next -= dt;
        if self.next < 0.0 {
            self.next = rng.r(0.10, 0.34);
            self.roll.to = rng.r(0.25, 1.0);
        }
        let roll = self.roll.go(0.07, dt);
        let k = self.t / self.r.time;
        let env = (self.t * 160.0).min(1.0) * (-k * 3.6).exp() * roll;
        let cut = 60.0 + 420.0 * (-self.t * 5.0).exp();
        let a = self.low[0].go(n, cut, dt);
        let b = self.low[1].go(a, cut * 1.4, dt);
        let body = (b - self.low[2].go(b, 28.0, dt)) * 13.0;
        // 胸口能感到的那一下
        let f = 34.0 + 60.0 * (-self.t * 14.0).exp();
        let thump = (TAU * f * self.t).sin() * (-self.t * 6.0).exp() * 0.8;
        let snap = self.crack.go(n, 1500.0, 1.1, dt);
        let snap = self.snap.go(snap, 2400.0, dt) * (-self.t * 26.0).exp() * self.r.crack * 2.4;
        (body * env + thump * (self.t * 400.0).min(1.0) + snap) * self.r.gain
    }
    fn over(&self) -> bool {
        self.t > self.r.time * 1.6
    }
    fn pan(&self) -> f32 {
        self.r.pan
    }
    fn far(&self) -> f32 {
        self.r.far
    }
    fn gain(&self) -> f32 {
        self.r.gain
    }
}
