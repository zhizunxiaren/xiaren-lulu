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
struct Synth {
    shared: Arc<Mutex<Shared>>,
    on: Vec<Playing>,
    cur: Loops,
    rate: f32,
    rng: Rng,
    lp: [f32; 4],
    crackle: f32,
    k: u32,
}
impl Synth {
    fn next(&mut self) -> [f32; 2] {
        if self.k % 256 == 0 {
            if let Ok(mut s) = self.shared.try_lock() {
                for v in s.new.drain(..) {
                    if self.on.len() < 32 {
                        self.on.push(Playing { v, t: 0.0, lp: 0.0, bp: 0.0 });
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
        let mut s = Synth {
            shared,
            on: vec![],
            cur: Loops::default(),
            rate: cfg.sample_rate as f32,
            rng: Rng::new(7),
            lp: [0.0; 4],
            crackle: 0.0,
            k: 0,
        };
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
    pub fn loops(&self, l: Loops) {
        if let Ok(mut s) = self.shared.lock() {
            s.loops = l;
        }
    }
}
