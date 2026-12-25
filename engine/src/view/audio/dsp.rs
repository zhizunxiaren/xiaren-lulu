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
    /// 每转一圈磨掉多少高音
    cut: f32,
}
impl Hall {
    pub fn new(rate: f32) -> Hall {
        let l = |s: f32| vec![0.0; (s * rate) as usize | 1];
        Hall { lines: [l(0.0437), l(0.0531), l(0.0613), l(0.0719)], at: [0; 4], dull: Default::default(), pre: l(0.021), k: 0, keep: 0.80, cut: 3600.0 }
    }
    /// 小屋子：墙近，回声又密又短，半秒就没了
    pub fn small(rate: f32) -> Hall {
        let l = |s: f32| vec![0.0; (s * rate) as usize | 1];
        Hall { lines: [l(0.0113), l(0.0149), l(0.0187), l(0.0233)], pre: l(0.004), keep: 0.76, cut: 5200.0, ..Hall::new(rate) }
    }
    pub fn go(&mut self, x: f32, dt: f32) -> [f32; 2] {
        let n = self.pre.len();
        let x = std::mem::replace(&mut self.pre[self.k % n], x);
        self.k = self.k.wrapping_add(1);
        let mut y = [0.0; 4];
        for i in 0..4 {
            y[i] = self.dull[i].go(self.lines[i][self.at[i]], self.cut, dt);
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
/// 对面山壁的回声：喊一声，过一会儿远远地还回来。
/// 几个固定的远近，按山有多远各出多少，走动时回声只会淡入淡出，不会变调
pub(super) struct Cliff {
    line: Vec<f32>,
    k: usize,
    dull: [Soft; 2],
    rate: f32,
}
/// 回声隔多少秒回来
const BACK: [f32; 4] = [0.18, 0.32, 0.56, 0.95];
impl Cliff {
    pub fn new(rate: f32) -> Cliff {
        Cliff { line: vec![0.0; (rate * 1.0) as usize], k: 0, dull: Default::default(), rate }
    }
    /// gap 是回声来回要多少秒
    pub fn go(&mut self, x: f32, gap: f32, dt: f32) -> [f32; 2] {
        let n = self.line.len();
        let at = (gap.clamp(BACK[0], BACK[3]) / BACK[0]).ln() / (BACK[3] / BACK[0]).ln() * 3.0;
        let mut o = [0.0; 2];
        for (i, s) in BACK.iter().enumerate() {
            let w = (1.0 - (at - i as f32).abs()).max(0.0);
            if w > 0.0 {
                // 左右两边的山壁不一样远
                for (o, side) in o.iter_mut().zip([1.0, 0.91]) {
                    *o += w * self.line[(self.k + n - (s * side * self.rate) as usize) % n];
                }
            }
        }
        for i in 0..2 {
            o[i] = self.dull[i].go(o[i], 1500.0, dt);
        }
        // 回来的声音撞上这边的山，再走一趟
        self.line[self.k] = x + (o[0] + o[1]) * 0.21;
        self.k = (self.k + 1) % n;
        o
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
