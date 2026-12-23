//! 声音全部实时合成：撞击按材质变调，火、水、寒气是随距离变化的持续噪声。
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::base::math::Rng;

/// 一次性声音：带通噪声加几个衰减的谐振
#[derive(Clone, Copy)]
pub struct Voice {
    pub freq: f32,
    /// 噪声占比，其余为谐振
    pub noise: f32,
    pub decay: f32,
    pub gain: f32,
    pub pan: f32,
}
/// 慢慢起来再落下去的声音：挥动的风声、鞋底搓地、人的喘气和闷哼
#[derive(Clone, Copy)]
pub struct Puff {
    /// 从多高的音滑到多高。风声是噪声的中心频率，人声是嗓音的音高
    pub from: f32,
    pub to: f32,
    /// 总长，和最响的时刻占总长的多少
    pub time: f32,
    pub peak: f32,
    pub gain: f32,
    pub pan: f32,
    /// 过多久才开始
    pub wait: f32,
    /// 人声里嗓音的占比：0 只有气声，1 是闷哼；None 不是人声
    pub throat: Option<f32>,
}
#[derive(Clone, Copy, Default)]
pub struct Loops {
    pub fire: f32,
    pub water: f32,
    pub hiss: f32,
    pub wind: f32,
    pub rain: f32,
}
#[derive(Default)]
struct Shared {
    new: Vec<Voice>,
    puffs: Vec<Puff>,
    loops: Loops,
}
pub struct Audio {
    shared: Arc<Mutex<Shared>>,
    _stream: Option<cpal::Stream>,
}
struct Playing {
    v: Voice,
    t: f32,
    lp: f32,
    bp: f32,
}
/// 状态变量滤波器的两个状态，取带通输出
#[derive(Clone, Copy, Default)]
struct Band {
    lp: f32,
    bp: f32,
}
impl Band {
    fn go(&mut self, x: f32, freq: f32, damp: f32, dt: f32) -> f32 {
        let f = (2.0 * (std::f32::consts::PI * (freq * dt).min(0.15)).sin()).min(0.9);
        let hp = x - self.lp - self.bp * damp;
        self.bp += f * hp;
        self.lp += f * self.bp;
        self.bp
    }
}
struct Puffing {
    p: Puff,
    t: f32,
    phase: f32,
    bands: [Band; 3],
    soft: f32,
}
impl Puffing {
    fn new(p: Puff) -> Puffing {
        Puffing { p, t: -p.wait, phase: 0.0, bands: Default::default(), soft: 0.0 }
    }
    fn next(&mut self, n: f32, dt: f32) -> f32 {
        self.t += dt;
        if self.t < 0.0 {
            return 0.0;
        }
        let k = (self.t / self.p.time).min(1.0);
        let e = if k < self.p.peak { k / self.p.peak } else { (1.0 - k) / (1.0 - self.p.peak) };
        let env = e * e * (3.0 - 2.0 * e) * self.p.gain;
        let f = self.p.from + (self.p.to - self.p.from) * k;
        let Some(throat) = self.p.throat else {
            return self.bands[0].go(n, f, 0.55, dt) * env * 0.9;
        };
        // 嗓音是一串柔和的脉冲，经过口腔的三个共鸣
        self.phase = (self.phase + f * (1.0 + 0.02 * (self.t * 31.0).sin()) * dt).fract();
        let pulse = (1.0 - self.phase).powi(3) - 0.25;
        self.soft += (pulse - self.soft) * (dt * 9000.0).min(1.0);
        let x = self.soft * throat * 0.9 + n * (0.20 - 0.13 * throat);
        let [a, b, c] = &mut self.bands;
        (a.go(x, 560.0, 0.22, dt) + b.go(x, 1080.0, 0.18, dt) * 0.45 + c.go(x, 2450.0, 0.16, dt) * 0.16) * env
    }
}
struct Synth {
    shared: Arc<Mutex<Shared>>,
    on: Vec<Playing>,
    puffs: Vec<Puffing>,
    cur: Loops,
    rate: f32,
    rng: Rng,
    lp: [f32; 4],
    crackle: f32,
    k: u32,
}
impl Synth {
    fn new(shared: Arc<Mutex<Shared>>, rate: f32) -> Synth {
        Synth { shared, on: vec![], puffs: vec![], cur: Loops::default(), rate, rng: Rng::new(7), lp: [0.0; 4], crackle: 0.0, k: 0 }
    }
    fn next(&mut self) -> [f32; 2] {
        if self.k % 256 == 0 {
            if let Ok(mut s) = self.shared.try_lock() {
                for v in s.new.drain(..) {
                    if self.on.len() < 32 {
                        self.on.push(Playing { v, t: 0.0, lp: 0.0, bp: 0.0 });
                    }
                }
                for p in s.puffs.drain(..) {
                    if self.puffs.len() < 16 {
                        self.puffs.push(Puffing::new(p));
                    }
                }
                let (c, l) = (&mut self.cur, s.loops);
                for (a, b) in [
                    (&mut c.fire, l.fire),
                    (&mut c.water, l.water),
                    (&mut c.hiss, l.hiss),
                    (&mut c.wind, l.wind),
                    (&mut c.rain, l.rain),
                ] {
                    *a += (b - *a) * 0.12;
                }
            }
        }
        self.k = self.k.wrapping_add(1);
        let dt = 1.0 / self.rate;
        let mut out = [0.0f32; 2];
        for p in &mut self.on {
            p.t += dt;
            let env = (-p.t / p.v.decay).exp() * (p.t * 900.0).min(1.0);
            let n = self.rng.r(-1.0, 1.0);
            // 状态变量滤波
            let f = (2.0 * (std::f32::consts::PI * (p.v.freq * dt).min(0.15)).sin()).min(0.9);
            let hp = n - p.lp - p.bp * 0.7;
            p.bp += f * hp;
            p.lp += f * p.bp;
            let w = std::f32::consts::TAU * p.v.freq * p.t;
            let tone = w.sin() * 0.6 + (w * 2.76).sin() * 0.3 * env + (w * 5.4).sin() * 0.2 * env * env;
            let s = ((p.bp + p.lp * 0.7) * p.v.noise * 1.6 + tone * (1.0 - p.v.noise)) * env * p.v.gain;
            out[0] += s * (1.0 - p.v.pan.max(0.0) * 0.7);
            out[1] += s * (1.0 + p.v.pan.min(0.0) * 0.7);
        }
        self.on.retain(|p| p.t < p.v.decay * 7.0);
        for p in &mut self.puffs {
            let s = p.next(self.rng.r(-1.0, 1.0), dt);
            out[0] += s * (1.0 - p.p.pan.max(0.0) * 0.7);
            out[1] += s * (1.0 + p.p.pan.min(0.0) * 0.7);
        }
        self.puffs.retain(|p| p.t < p.p.time);
        let n = self.rng.r(-1.0, 1.0);
        let l = &mut self.lp;
        l[0] += (n - l[0]) * 0.015;
        l[1] += (n - l[1]) * 0.18;
        l[2] += (n - l[2]) * 0.004;
        l[3] += (l[2] - l[3]) * 0.02;
        if self.rng.f() < self.cur.fire * 26.0 * dt {
            self.crackle = self.rng.r(0.3, 1.0);
        }
        self.crackle *= 1.0 - 700.0 * dt;
        let s = self.cur.fire * (l[0] * 2.2 + self.crackle * n * 0.35)
            + self.cur.water * l[1] * 0.35
            + self.cur.hiss * (n - l[1]) * 0.09
            + self.cur.wind * l[3] * 5.0
            + self.cur.rain * (l[1] * 0.20 + (n - l[1]) * 0.05);
        [(out[0] + s).tanh() * 0.7, (out[1] + s).tanh() * 0.7]
    }
}

fn open(shared: Arc<Mutex<Shared>>) -> Option<cpal::Stream> {
    let dev = cpal::default_host().default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    fn run<T: cpal::SizedSample + cpal::FromSample<f32>>(
        dev: &cpal::Device,
        cfg: cpal::StreamConfig,
        shared: Arc<Mutex<Shared>>,
    ) -> Option<cpal::Stream> {
        let ch = cfg.channels as usize;
        let mut s = Synth::new(shared, cfg.sample_rate as f32);
        let st = dev
            .build_output_stream(
                cfg,
                move |d: &mut [T], _: &cpal::OutputCallbackInfo| {
                    for f in d.chunks_mut(ch) {
                        let v = s.next();
                        for (i, x) in f.iter_mut().enumerate() {
                            *x = T::from_sample(if ch == 1 { (v[0] + v[1]) * 0.5 } else if i < 2 { v[i] } else { 0.0 });
                        }
                    }
                },
                |_| {},
                None,
            )
            .ok()?;
        st.play().ok()?;
        Some(st)
    }
    let c = cfg.config();
    match cfg.sample_format() {
        cpal::SampleFormat::F32 => run::<f32>(&dev, c, shared),
        cpal::SampleFormat::I16 => run::<i16>(&dev, c, shared),
        cpal::SampleFormat::U16 => run::<u16>(&dev, c, shared),
        cpal::SampleFormat::I32 => run::<i32>(&dev, c, shared),
        _ => None,
    }
}

impl Audio {
    /// 没有声卡时返回一个不出声的实例
    pub fn new(enable: bool) -> Audio {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let s = if enable { open(shared.clone()) } else { None };
        Audio { shared, _stream: s }
    }
    pub fn play(&self, v: Voice) {
        if let Ok(mut s) = self.shared.lock() {
            if s.new.len() < 24 {
                s.new.push(v);
            }
        }
    }
    pub fn puff(&self, p: Puff) {
        if let Ok(mut s) = self.shared.lock() {
            if s.puffs.len() < 12 {
                s.puffs.push(p);
            }
        }
    }
    pub fn loops(&self, l: Loops) {
        if let Ok(mut s) = self.shared.lock() {
            s.loops = l;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 渲染一段声音，返回左声道
    fn hear(a: &Audio, secs: f32) -> Vec<f32> {
        let mut s = Synth::new(a.shared.clone(), 48000.0);
        (0..(secs * 48000.0) as usize).map(|_| s.next()[0]).collect()
    }
    fn loud(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }
    /// 某个频率上的强度
    fn tone(v: &[f32], f: f32) -> f32 {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, x) in v.iter().enumerate() {
            let w = std::f32::consts::TAU * f * i as f32 / 48000.0;
            a += x * w.cos();
            b += x * w.sin();
        }
        (a * a + b * b).sqrt() / v.len() as f32
    }
    #[test]
    fn puffs_swell_and_fade() {
        let whoosh = Puff { from: 300.0, to: 1100.0, time: 0.2, peak: 0.6, gain: 0.5, pan: 0.0, wait: 0.1, throat: None };
        let a = Audio::new(false);
        a.puff(whoosh);
        let v = hear(&a, 0.6);
        let part = |s: f32, e: f32| loud(&v[(s * 48000.0) as usize..(e * 48000.0) as usize]);
        println!("风声 {:.4} {:.4} {:.4} {:.4}", part(0.0, 0.09), part(0.1, 0.14), part(0.19, 0.24), part(0.4, 0.6));
        assert!(part(0.0, 0.09) < 1e-3 && part(0.4, 0.6) < 1e-3, "没到时间就响，或者停不下来");
        assert!(part(0.19, 0.24) > 0.02 && part(0.19, 0.24) > part(0.1, 0.14) * 1.5, "风声没有先弱后强");
        assert!(v.iter().all(|x| x.abs() < 0.7), "爆音");
    }
    #[test]
    fn grunt_has_a_pitch() {
        let one = |throat| {
            let a = Audio::new(false);
            a.puff(Puff { from: 150.0, to: 150.0, time: 0.4, peak: 0.2, gain: 0.3, pan: 0.0, wait: 0.0, throat: Some(throat) });
            hear(&a, 0.4)
        };
        let (hum, air) = (one(1.0), one(0.0));
        println!("闷哼 {:.4}，气声 {:.4}", loud(&hum), loud(&air));
        assert!(loud(&hum) > 0.01 && loud(&air) > 0.002 && loud(&hum) < 0.3);
        // 闷哼在音高的整数倍上有能量，气声没有
        let ratio = |v: &[f32]| tone(v, 450.0) / tone(v, 525.0);
        assert!(ratio(&hum) > 4.0, "听不出音高 {}", ratio(&hum));
    }
}
