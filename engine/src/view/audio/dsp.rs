//! 合成声音用的小零件：滤波、混响、限幅。
use std::f32::consts::{PI, TAU};

/// 状态变量滤波器。damp 越小共鸣越尖
#[derive(Clone, Copy, Default)]
pub(super) struct Band {
    pub lp: f32,
    pub bp: f32,
}
impl Band {
    /// 返回带通输出，低通留在 lp 里
    pub fn go(&mut self, x: f32, freq: f32, damp: f32, dt: f32) -> f32 {
        let f = (2.0 * (PI * (freq * dt).min(0.15)).sin()).min(0.9);
        let hp = x - self.lp - self.bp * damp;
        self.bp += f * hp;
        self.lp += f * self.bp;
        self.bp
    }
}
/// 一阶低通
#[derive(Clone, Copy, Default)]
pub(super) struct Soft(pub f32);
impl Soft {
    pub fn go(&mut self, x: f32, freq: f32, dt: f32) -> f32 {
        self.0 += (x - self.0) * (TAU * freq * dt).min(1.0);
        self.0
    }
}
/// 慢慢走向目标的数，每个采样走一步
#[derive(Clone, Copy, Default)]
pub(super) struct Glide {
    pub now: f32,
    pub to: f32,
}
impl Glide {
    pub fn go(&mut self, secs: f32, dt: f32) -> f32 {
        self.now += (self.to - self.now) * (dt / secs).min(1.0);
        self.now
    }
}
/// 左右声道的音量。居中时两边一样，总能量不随左右变化
pub(super) fn spread(pan: f32) -> [f32; 2] {
    let a = (pan.clamp(-0.92, 0.92) + 1.0) * PI / 4.0;
    [a.cos() * 1.35, a.sin() * 1.35]
}

/// 立体声混响：四条互相喂的延迟线，前面有一小段预延迟
pub(super) struct Hall {
    lines: [Vec<f32>; 4],
    at: [usize; 4],
    dull: [Soft; 4],
    pre: Vec<f32>,
    k: usize,
    keep: f32,
}
impl Hall {
    pub fn new(rate: f32) -> Hall {
        let l = |s: f32| vec![0.0; (s * rate) as usize | 1];
        Hall { lines: [l(0.0437), l(0.0531), l(0.0613), l(0.0719)], at: [0; 4], dull: Default::default(), pre: l(0.021), k: 0, keep: 0.80 }
    }
    pub fn go(&mut self, x: f32, dt: f32) -> [f32; 2] {
        let n = self.pre.len();
        let x = std::mem::replace(&mut self.pre[self.k % n], x);
        self.k = self.k.wrapping_add(1);
        let mut y = [0.0; 4];
        for i in 0..4 {
            y[i] = self.dull[i].go(self.lines[i][self.at[i]], 3600.0, dt);
        }
        // 哈达玛矩阵：互相混合又不增加能量
        let (a, b, c, d) = (y[0] + y[1], y[0] - y[1], y[2] + y[3], y[2] - y[3]);
        let m = [a + c, b + d, a - c, b - d].map(|v| v * 0.5 * self.keep);
        for i in 0..4 {
            self.lines[i][self.at[i]] = m[i] + if i % 2 == 0 { x } else { -x };
            self.at[i] = (self.at[i] + 1) % self.lines[i].len();
        }
        [y[0] + y[2], y[1] + y[3]].map(|v| v * 0.45)
    }
}
/// 限幅：平时不动声音，快要过头时把整体压下来，不会削出杂音
pub(super) struct Limit {
    env: f32,
}
pub(super) const CEIL: f32 = 0.86;
impl Limit {
    pub fn new() -> Limit {
        Limit { env: 0.0 }
    }
    pub fn go(&mut self, x: [f32; 2], dt: f32) -> [f32; 2] {
        let p = x[0].abs().max(x[1].abs());
        let rate = if p > self.env { 0.0012 } else { 0.22 };
        self.env += (p - self.env) * (dt / rate).min(1.0);
        let g = (CEIL * 0.82 / self.env.max(1e-6)).min(1.0);
        // 起音比限幅器快的那一小截，用平滑曲线兜住
        x.map(|v| {
            let v = v * g;
            let a = v.abs();
            let k = CEIL * 0.82;
            if a <= k { v } else { v.signum() * (k + (CEIL - k) * ((a - k) / (CEIL - k)).tanh()) }
        })
    }
}
