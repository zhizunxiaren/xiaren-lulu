//! 声音：撞击、水、火、风帆这些跟着材料和力气变的现场合成；音乐的每个音和风、浪、溪、雨、鸟、虫用录音（见 bank.rs）。
//! 这里是混音台和对外接口：
//! - `play`、`puff`、`knock`、`crunch`、`rumble` 发一次就完的声音；
//! - `around` 每帧说一次耳朵周围有什么，风、浪、雨、鸟虫自己跟上；
//! - `music` 换音乐，`done` 放完成曲，`volume` 调音量；
//! - `tape` 不用声卡，把同样的声音录成一段数字，给测试和导出用。
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::base::math::Rng;

mod bank;
mod dsp;
mod music;
mod nature;
mod struck;
pub use music::{Sting, Tune};
pub use nature::{Ambient, Src};
pub use struck::{Crunch, Knock, Ring, Rumble, Stuff};

use dsp::*;
use struck::Sound;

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
/// 音量，都是 0 到 1。环境声算在 sound 里
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub all: f32,
    pub music: f32,
    pub sound: f32,
}
impl Default for Volume {
    fn default() -> Volume {
        Volume { all: 1.0, music: 1.0, sound: 1.0 }
    }
}
#[derive(Default)]
struct Shared {
    new: Vec<Voice>,
    puffs: Vec<Puff>,
    knocks: Vec<Knock>,
    crunches: Vec<Crunch>,
    rumbles: Vec<Rumble>,
    around: Ambient,
    tune: Tune,
    sting: Option<Sting>,
    volume: Volume,
    /// 不用录音，现场合成：音乐、环境声
    made: [bool; 2],
}
pub struct Audio {
    shared: Arc<Mutex<Shared>>,
    /// 守着声卡的线程，扔掉这个它就收工
    _guard: Option<Sender<()>>,
}
struct Playing {
    v: Voice,
    t: f32,
    band: Band,
}
/// 按材料合成的声音，外面套上远近带来的发闷和回声
struct Struck {
    s: Box<dyn Sound>,
    soft: [Soft; 2],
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
    struck: Vec<Struck>,
    nature: nature::Nature,
    music: music::Music,
    hall: Hall,
    /// 屋里的墙，外面的山
    walls: Hall,
    cliff: Cliff,
    /// 刚刚有没有声音要回，没有就省着
    ring: [f32; 2],
    limit: Limit,
    around: Ambient,
    /// 音乐和音效各自的音量，已经乘上总音量
    level: [Glide; 2],
    /// 音乐和环境声各用的录音。要求合成，或者解不开的时候没有
    bank: [Option<&'static bank::Bank>; 2],
    rate: f32,
    rng: Rng,
    k: u32,
}
/// 每隔多少个采样看一次有没有新声音
const POLL: u32 = 256;
impl Synth {
    fn new(shared: Arc<Mutex<Shared>>, rate: f32) -> Synth {
        let v = shared.lock().map(|s| s.volume).unwrap_or_default();
        let g = |x: f32| Glide { now: x * v.all, to: x * v.all };
        Synth {
            shared,
            on: vec![],
            puffs: vec![],
            struck: vec![],
            nature: nature::Nature::new(),
            music: music::Music::new(),
            hall: Hall::new(rate),
            walls: Hall::small(rate),
            cliff: Cliff::new(rate),
            ring: [0.0; 2],
            limit: Limit::new(),
            around: Ambient::default(),
            level: [g(v.music), g(v.sound)],
            // 在这里解开：这时在声卡那条线上，还没开始出声
            bank: [bank::get(); 2],
            rate,
            rng: Rng::new(7),
            k: 0,
        }
    }
    fn poll(&mut self) {
        let dt = 1.0 / self.rate;
        if let Ok(mut s) = self.shared.try_lock() {
            for v in s.new.drain(..) {
                if self.on.len() < 32 {
                    self.on.push(Playing { v, t: 0.0, band: Band::default() });
                }
            }
            for p in s.puffs.drain(..) {
                if self.puffs.len() < 16 {
                    self.puffs.push(Puffing::new(p));
                }
            }
            let mut add = |b: Box<dyn Sound>| {
                if self.struck.len() < 40 {
                    self.struck.push(Struck { s: b, soft: Default::default() });
                }
            };
            for r in s.rumbles.drain(..) {
                add(Box::new(struck::Rumbling::new(r)));
            }
            for k in s.knocks.drain(..) {
                add(Box::new(struck::Knocking::new(k, &mut self.rng, dt)));
            }
            for c in s.crunches.drain(..) {
                add(Box::new(struck::Crunching::new(c)));
            }
            self.around = s.around;
            self.bank = s.made.map(|m| if m { None } else { bank::get() });
            self.music.switch(s.tune);
            if let Some(k) = s.sting.take() {
                self.music.sting(k);
            }
            self.level[0].to = s.volume.music * s.volume.all;
            self.level[1].to = s.volume.sound * s.volume.all;
        }
        let secs = POLL as f32 * dt;
        self.nature.tick(self.around, secs, self.bank[1].is_some(), &mut self.rng);
        self.music.tick(secs, &mut self.rng);
    }
    fn next(&mut self) -> [f32; 2] {
        if self.k % POLL == 0 {
            self.poll();
        }
        self.k = self.k.wrapping_add(1);
        let dt = 1.0 / self.rate;
        let mut out = [0.0f32; 2];
        let mut wet = 0.0;
        // 送给四面墙的，和送给远处山壁的：离得近的小声音传不到山上
        let (mut near, mut wide) = (0.0, 0.0);
        for p in &mut self.on {
            p.t += dt;
            let env = (-p.t / p.v.decay).exp() * (p.t * 900.0).min(1.0);
            p.band.go(self.rng.r(-1.0, 1.0), p.v.freq, 0.7, dt);
            let w = std::f32::consts::TAU * p.v.freq * p.t;
            let tone = w.sin() * 0.6 + (w * 2.76).sin() * 0.3 * env + (w * 5.4).sin() * 0.2 * env * env;
            let s = ((p.band.bp + p.band.lp * 0.7) * p.v.noise * 1.6 + tone * (1.0 - p.v.noise)) * env * p.v.gain;
            out[0] += s * (1.0 - p.v.pan.max(0.0) * 0.7);
            out[1] += s * (1.0 + p.v.pan.min(0.0) * 0.7);
            wet += s * 0.06;
            near += s;
            wide += s * 0.35;
        }
        self.on.retain(|p| p.t < p.v.decay * 7.0);
        for p in &mut self.puffs {
            let s = p.next(self.rng.r(-1.0, 1.0), dt);
            out[0] += s * (1.0 - p.p.pan.max(0.0) * 0.7);
            out[1] += s * (1.0 + p.p.pan.min(0.0) * 0.7);
            near += s;
            wide += s * if p.p.throat.is_some() { 0.5 } else { 0.1 };
        }
        self.puffs.retain(|p| p.t < p.p.time);
        for p in &mut self.struck {
            let cut = struck::dull(p.s.far());
            let s = p.s.next(&mut self.rng, dt);
            let s = p.soft[0].go(s, cut, dt);
            let s = p.soft[1].go(s, cut * 1.6, dt);
            let g = spread(p.s.pan());
            out[0] += s * g[0];
            out[1] += s * g[1];
            wet += s * struck::echo(p.s.far());
            near += s;
            wide += s * (p.s.gain() * 2.0).min(1.0);
        }
        self.struck.retain(|p| !p.s.over());
        let (n, nw) = self.nature.next(self.bank[1], &mut self.rng, dt);
        let (m, mw) = self.music.next(self.bank[0], &mut self.rng, dt);
        let [gm, gs] = [self.level[0].go(0.08, dt), self.level[1].go(0.08, dt)];
        let h = self.hall.go((wet + nw * 1.3) * gs + mw * gm, dt);
        let [room, vale, gap] = self.nature.walls();
        let mut back = [0.0f32; 2];
        // 墙和山不在，又没有余音的时候不算
        for (i, (on, keep)) in [(room, 1.0), (vale, 4.0)].into_iter().enumerate() {
            self.ring[i] = if on > 0.01 { keep } else { self.ring[i] - dt };
        }
        if self.ring[0] > 0.0 {
            let r = self.walls.go((near + nw * 0.4) * room, dt);
            back = [0, 1].map(|i| back[i] + r[i] * 0.80);
        }
        if self.ring[1] > 0.0 {
            let r = self.cliff.go((wide + nw * 0.8) * vale, gap, dt);
            back = [0, 1].map(|i| back[i] + r[i] * 0.60);
        }
        let mix = |i: usize| ((out[i] + n[i] * 1.3 + back[i]) * gs + m[i] * gm + h[i]) * 0.7;
        self.limit.go([mix(0), mix(1)], dt)
    }
}
/// 不经过声卡，直接把声音录下来
pub struct Tape(Synth);
impl Tape {
    /// 每秒多少个采样
    pub const RATE: u32 = 48000;
    /// 接着往下录几秒，左右声道
    pub fn roll(&mut self, secs: f32) -> Vec<[f32; 2]> {
        (0..(secs * Tape::RATE as f32) as usize).map(|_| self.0.next()).collect()
    }
}

/// 守着声卡：设备拔掉了、系统换了默认的一个，或者一开始就没有，都隔一会儿重新打开。
/// 声音常从显示器里出，拔插显示器、睡眠唤醒以后也要接得上
fn guard(shared: Arc<Mutex<Shared>>) -> Option<Sender<()>> {
    let (tx, rx) = channel::<()>();
    let job = move || {
        let pick = || cpal::default_host().default_output_device();
        let id = |d: Option<cpal::Device>| d.and_then(|d| d.id().ok());
        loop {
            // 没有声卡时攒下的声音不补放
            if let Ok(mut s) = shared.lock() {
                (s.new, s.puffs, s.knocks, s.crunches, s.rumbles) = Default::default();
            }
            let bad = Arc::new(AtomicBool::new(false));
            let on = id(pick());
            let s = pick().and_then(|d| open(d, shared.clone(), bad.clone()));
            // 没有声卡的电脑不必老去问
            let wait = std::time::Duration::from_secs(if s.is_some() { 2 } else { 10 });
            loop {
                if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(wait) {
                    return;
                }
                if s.is_none() || bad.load(Ordering::Relaxed) || id(pick()) != on {
                    break;
                }
            }
        }
    };
    std::thread::Builder::new().name("sound".into()).spawn(job).ok().map(|_| tx)
}
fn open(dev: cpal::Device, shared: Arc<Mutex<Shared>>, bad: Arc<AtomicBool>) -> Option<cpal::Stream> {
    let cfg = dev.default_output_config().ok()?;
    fn run<T: cpal::SizedSample + cpal::FromSample<f32>>(
        dev: &cpal::Device,
        cfg: cpal::StreamConfig,
        shared: Arc<Mutex<Shared>>,
        bad: Arc<AtomicBool>,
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
                move |e| {
                    use cpal::ErrorKind as K;
                    // 这几种还在出声
                    if !matches!(e.kind(), K::Xrun | K::RealtimeDenied | K::DeviceChanged) {
                        bad.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
            .ok()?;
        st.play().ok()?;
        Some(st)
    }
    let c = cfg.config();
    match cfg.sample_format() {
        cpal::SampleFormat::F32 => run::<f32>(&dev, c, shared, bad),
        cpal::SampleFormat::I16 => run::<i16>(&dev, c, shared, bad),
        cpal::SampleFormat::U16 => run::<u16>(&dev, c, shared, bad),
        cpal::SampleFormat::I32 => run::<i32>(&dev, c, shared, bad),
        _ => None,
    }
}

impl Audio {
    /// 没有声卡时返回一个不出声的实例
    pub fn new(enable: bool) -> Audio {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let g = if enable { guard(shared.clone()) } else { None };
        Audio { shared, _guard: g }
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
    /// 敲、撞、断
    pub fn knock(&self, k: Knock) {
        if let Ok(mut s) = self.shared.lock() {
            if s.knocks.len() < 16 {
                s.knocks.push(k);
            }
        }
    }
    /// 踩碎、散落的细响
    pub fn crunch(&self, c: Crunch) {
        if let Ok(mut s) = self.shared.lock() {
            if s.crunches.len() < 12 {
                s.crunches.push(c);
            }
        }
    }
    /// 雷和爆炸
    pub fn rumble(&self, r: Rumble) {
        if let Ok(mut s) = self.shared.lock() {
            if s.rumbles.len() < 6 {
                s.rumbles.push(r);
            }
        }
    }
    /// 耳朵周围有什么。每帧说一次
    pub fn around(&self, a: Ambient) {
        if let Ok(mut s) = self.shared.lock() {
            s.around = a;
        }
    }
    /// 上一次说的周围是什么样，给测试和截图程序看
    pub fn heard(&self) -> Ambient {
        self.shared.lock().map(|s| s.around).unwrap_or_default()
    }
    /// 现在该放哪段音乐。每帧调用也没关系，和上次相同就什么都不变
    pub fn music(&self, t: Tune) {
        if let Ok(mut s) = self.shared.lock() {
            s.tune = t;
        }
    }
    /// 放一小段完成曲，正在放的音乐会自己让开
    pub fn done(&self) {
        self.sting(Sting::Done);
    }
    /// 大场面和各个任务自己的那一句，正在放的音乐会让开
    pub fn sting(&self, k: Sting) {
        if let Ok(mut s) = self.shared.lock() {
            s.sting = Some(k);
        }
    }
    pub fn volume(&self, v: Volume) {
        let c = |x: f32| if x.is_finite() { x.clamp(0.0, 1.0) } else { 1.0 };
        if let Ok(mut s) = self.shared.lock() {
            s.volume = Volume { all: c(v.all), music: c(v.music), sound: c(v.sound) };
        }
    }
    /// 不用录音，音乐、环境声也现场合成。用来比较两种做法
    pub fn made(&self, music: bool, around: bool) {
        if let Ok(mut s) = self.shared.lock() {
            s.made = [music, around];
        }
    }
    /// 录音机：同样的声音，不经过声卡
    pub fn tape(&self) -> Tape {
        Tape(Synth::new(self.shared.clone(), Tape::RATE as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 渲染一段声音，返回左声道
    fn hear(a: &Audio, secs: f32) -> Vec<f32> {
        a.tape().roll(secs).into_iter().map(|v| v[0]).collect()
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
    /// 每一句短曲都听得见、不爆音、自己会停，句句不同
    #[test]
    fn stings_sound_and_stop() {
        let mut seen: Vec<Vec<f32>> = vec![];
        for k in Sting::ALL {
            let a = Audio::new(false);
            a.sting(k);
            let v = hear(&a, 12.0);
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let (on, off) = (loud(&v[..96000]), loud(&v[528000..]));
            println!("{k:?} 前两秒 {:.1} 分贝，最响 {peak:.2}，最后一秒 {off:.5}", 20.0 * on.log10());
            assert!(on > 0.008 && peak < 0.8, "{k:?} 太轻或者爆音");
            assert!(off < 0.002, "{k:?} 停不下来");
            let shape: Vec<f32> = v[..144000].chunks(4800).map(loud).collect();
            assert!(seen.iter().all(|o| o.iter().zip(&shape).any(|(a, b)| (a - b).abs() > 0.004)), "{k:?} 和别的一样");
            seen.push(shape);
        }
    }
    fn all(v: &[[f32; 2]]) -> (f32, f32, f32) {
        let sum = |i: usize| (v.iter().map(|x| x[i] * x[i]).sum::<f32>() / v.len() as f32).sqrt();
        (sum(0), sum(1), v.iter().map(|x| x[0].abs().max(x[1].abs())).fold(0.0, f32::max))
    }
    /// 音量推到 0 就真的没有声音，音乐和音效互不影响
    #[test]
    fn volume_is_obeyed() {
        let one = |music, sound, all_v| {
            let a = Audio::new(false);
            a.volume(Volume { all: all_v, music, sound });
            a.around(Ambient { wind: 6.0, rain: 0.8, ..Default::default() });
            a.music(Tune::Danger);
            all(&a.tape().roll(3.0)).0
        };
        let (none, m, s, off) = (one(0.0, 0.0, 1.0), one(1.0, 0.0, 1.0), one(0.0, 1.0, 1.0), one(1.0, 1.0, 0.0));
        println!("全关 {none:.5}，只有音乐 {m:.4}，只有音效 {s:.4}，总音量关 {off:.5}");
        assert!(none < 1e-4 && off < 1e-4 && m > 0.01 && s > 0.01);
    }
    /// 所有声音一起来也不削顶
    #[test]
    fn never_clips() {
        let a = Audio::new(false);
        a.around(Ambient { wind: 14.0, taut: 1.0, flap: 1.0, leaves: 1.0, rain: 1.0, fire: Src { gain: 1.2, pan: 0.0 }, sea: Src { gain: 1.0, pan: 0.5 }, jet: 1.0, ..Default::default() });
        a.music(Tune::Danger);
        let mut t = a.tape();
        let mut worst = 0.0f32;
        for i in 0..24 {
            for stuff in [Stuff::Stone, Stuff::Metal, Stuff::Wood] {
                a.knock(Knock { stuff, size: 1.0, hard: 1.0, gain: 1.4, pan: 0.0, far: 1.0, wait: 0.0 });
            }
            if i % 6 == 0 {
                a.rumble(Rumble { gain: 2.0, pan: 0.0, far: 4.0, time: 2.0, crack: 1.0, wait: 0.0 });
            }
            worst = worst.max(all(&t.roll(0.2)).2);
        }
        println!("最响 {worst:.3}");
        assert!(worst > 0.4 && worst <= CEIL, "{worst}");
    }
    /// 左边的声音在左边响
    #[test]
    fn sides_are_right() {
        for pan in [-0.8, 0.8] {
            let a = Audio::new(false);
            a.around(Ambient { sea: Src { gain: 1.0, pan }, ..Default::default() });
            let (l, r, _) = all(&a.tape().roll(12.0));
            println!("浪在 {pan}：左 {l:.4} 右 {r:.4}");
            assert!(if pan < 0.0 { l > r * 1.4 } else { r > l * 1.4 });
        }
    }
    /// 铁响得久，石头和积木响得短，布最闷
    #[test]
    fn stuff_sounds_different() {
        let one = |stuff| {
            let a = Audio::new(false);
            a.knock(Knock { stuff, size: 0.35, hard: 0.8, gain: 0.6, pan: 0.0, far: 1.0, wait: 0.0 });
            let v = hear(&a, 1.0);
            // 能量过去九成要多久；每秒过零多少次
            let e: f32 = v.iter().map(|x| x * x).sum();
            let mut s = 0.0;
            let long = v.iter().position(|x| { s += x * x; s > e * 0.9 }).unwrap() as f32 / 48000.0;
            let n = (long * 48000.0) as usize;
            let bright = v[..n].windows(2).filter(|w| w[0] * w[1] < 0.0).count() as f32 / long / 2.0;
            println!("{stuff:?} 长 {long:.3} 亮 {bright:.0}");
            (long, bright)
        };
        let [wood, stone, metal, glass, soft, brick] = [Stuff::Wood, Stuff::Stone, Stuff::Metal, Stuff::Glass, Stuff::Soft, Stuff::Brick].map(one);
        assert!(metal.0 > wood.0 * 3.0 && metal.0 > stone.0 * 3.0 && wood.0 > stone.0);
        assert!(glass.1 > stone.1 * 1.3 && stone.1 > wood.1 && brick.1 > wood.1 && [stone.1, metal.1, glass.1, brick.1].iter().all(|b| *b > soft.1 * 1.3));
    }
    /// 电是低低的嗡嗡声，沾水的热东西是高高的滋滋声；都没有就安静
    #[test]
    fn buzz_is_low_and_fizz_is_high() {
        let one = |buzz: f32, fizz: f32| {
            let a = Audio::new(false);
            a.around(Ambient { buzz: Src { gain: buzz, pan: 0.0 }, fizz: Src { gain: fizz, pan: 0.0 }, ..Default::default() });
            let v = hear(&a, 2.0).split_off(48000);
            (loud(&v), v.windows(2).filter(|w| w[0] * w[1] < 0.0).count() as f32 / 2.0)
        };
        let ((none, _), (hum, low), (sizzle, high)) = (one(0.0, 0.0), one(1.0, 0.0), one(0.0, 1.0));
        println!("安静 {none:.5}，嗡嗡 {hum:.4} 音高 {low:.0}，滋滋 {sizzle:.4} 音高 {high:.0}");
        assert!(none < 1e-4 && (0.01..0.2).contains(&hum) && (0.005..0.2).contains(&sizzle));
        assert!(low < 900.0 && high > 3000.0);
    }
    /// 布绷紧了只是低低地嗡，失速时一下下拍，比绷着响；没有布就没有声
    #[test]
    fn cloth_hums_then_flaps() {
        let one = |taut: f32, flap: f32| {
            let a = Audio::new(false);
            a.around(Ambient { taut, flap, ..Default::default() });
            let v = hear(&a, 4.0).split_off(48000);
            // 每二十毫秒量一次响度，看它是一直响还是一下一下
            let e: Vec<f32> = v.chunks(960).map(loud).collect();
            let mean = e.iter().sum::<f32>() / e.len() as f32;
            let beats = e.windows(3).filter(|w| w[1] > w[0] * 1.3 && w[1] >= w[2] && w[1] > mean).count() as f32 / 3.0;
            (loud(&v), beats)
        };
        let ((none, _), (hum, still), (slap, beats)) = (one(0.0, 0.0), one(1.0, 0.0), one(0.2, 1.0));
        println!("安静 {none:.5}，绷紧 {hum:.4} 每秒 {still:.1} 下，拍打 {slap:.4} 每秒 {beats:.1} 下");
        assert!(none < 1e-4 && (0.003..0.1).contains(&hum) && slap > hum * 1.5 && slap < 0.25);
        assert!((5.0..16.0).contains(&beats) && beats > still * 1.5);
    }
    /// 滚动是低低的隆隆声，拖动是粗粗的摩擦声；停下来就没有
    #[test]
    fn rolling_is_low_and_dragging_is_rough() {
        let one = |drag: f32, roll: f32| {
            let a = Audio::new(false);
            a.around(Ambient { drag: Src { gain: drag, pan: 0.0 }, roll: Src { gain: roll, pan: 0.0 }, ..Default::default() });
            let v = hear(&a, 2.0).split_off(48000);
            (loud(&v), v.windows(2).filter(|w| w[0] * w[1] < 0.0).count() as f32 / 2.0)
        };
        let ((none, _), (rub, rough), (rumble, low)) = (one(0.0, 0.0), one(1.0, 0.0), one(0.0, 1.0));
        println!("安静 {none:.5}，拖 {rub:.4} 音高 {rough:.0}，滚 {rumble:.4} 音高 {low:.0}");
        assert!(none < 1e-4 && (0.01..0.2).contains(&rub) && (0.01..0.2).contains(&rumble));
        assert!(low < 500.0 && rough > low * 2.0);
    }
    /// 敲一下：空地上响完就完，屋里跟着一小片回声，山谷里隔一会儿还回来一声
    #[test]
    fn walls_and_cliffs_answer() {
        let one = |a: Ambient| {
            let au = Audio::new(false);
            au.around(a);
            let mut t = au.tape();
            // 先让耳朵适应一下周围
            t.roll(4.0);
            au.knock(Knock { stuff: Stuff::Stone, size: 0.4, hard: 0.8, gain: 0.8, pan: 0.0, far: 1.0, wait: 0.0 });
            let v: Vec<f32> = t.roll(2.5).into_iter().map(|x| x[0]).collect();
            [(0.0, 0.08), (0.12, 0.30), (0.34, 0.50), (0.53, 0.75), (2.2, 2.5)].map(|(a, b)| loud(&v[(a * 48000.0) as usize..(b * 48000.0) as usize]))
        };
        let open = one(Ambient::default());
        let room = one(Ambient { room: 1.0, roof: 1.0, ..Default::default() });
        let vale = one(Ambient { vale: 1.0, gap: 0.56, ..Default::default() });
        println!("空地 {open:.4?}\n屋里 {room:.4?}\n山谷 {vale:.4?}");
        assert!(room[1] > open[1] * 2.5 && room[1] < room[0] * 0.5, "屋里听不出墙，或者回声盖过了本来的声音");
        assert!(vale[3] > open[3] * 3.0 && vale[3] > vale[2] * 2.0 && vale[3] < vale[0] * 0.5, "山谷没有隔一会儿的回声");
        assert!(room[4] < 1e-3 && vale[4] < 2e-3, "回声停不下来");
    }
    /// 火越大越沉越响，隔远了发闷；急水比平水亮，宽河比小溪沉
    #[test]
    fn size_and_distance_change_the_sound() {
        let one = |a: Ambient| {
            let au = Audio::new(false);
            au.around(a);
            let v = hear(&au, 9.0).split_off(4 * 48000);
            // 一千五百赫兹上下各有多少
            let mut low = Soft::default();
            let l: Vec<f32> = v.iter().map(|x| low.go(*x, 1500.0, 1.0 / 48000.0)).collect();
            let h: Vec<f32> = v.iter().zip(&l).map(|(x, l)| x - l).collect();
            (loud(&v), loud(&h) / loud(&l))
        };
        let fire = |blaze, blaze_far| one(Ambient { fire: Src { gain: 0.5, pan: 0.0 }, blaze, blaze_far, ..Default::default() });
        let brook = |gain, wide, rapid| one(Ambient { brook: Src { gain, pan: 0.0 }, wide, rapid, ..Default::default() });
        let (small, big, away) = (fire(0.0, 2.0), fire(1.0, 2.0), fire(0.0, 60.0));
        println!("小火 {small:.4?}，大火 {big:.4?}，远处 {away:.4?}");
        assert!(big.0 > small.0 * 1.15 && big.1 < small.1 * 0.7 && away.1 < small.1 * 0.8);
        let (calm, river, rush, far) = (brook(0.8, 0.0, 0.0), brook(0.8, 1.0, 0.0), brook(0.8, 0.0, 1.0), brook(0.05, 0.0, 0.0));
        println!("小溪 {calm:.4?}，大河 {river:.4?}，急水 {rush:.4?}，远处的溪 {far:.4?}");
        assert!(river.1 < calm.1 * 0.8 && rush.0 > calm.0 * 1.4 && far.1 < calm.1);
        assert!([small.0, big.0, calm.0, river.0, rush.0].iter().all(|v| (0.004..0.3).contains(v)));
    }
    /// 换曲时声音不断开、不跳变
    #[test]
    fn tunes_hand_over() {
        let a = Audio::new(false);
        let mut t = a.tape();
        a.music(Tune::Calm);
        let calm = t.roll(14.0);
        a.music(Tune::Danger);
        let danger = t.roll(6.0);
        a.music(Tune::Calm);
        let back = t.roll(12.0);
        let (c, d, b) = (all(&calm[8 * 48000..]).0, all(&danger[2 * 48000..]).0, all(&back[7 * 48000..]).0);
        println!("平静 {c:.4}，危险 {d:.4}，回来 {b:.4}");
        assert!(c > 0.008 && d > c && b > 0.004);
        // 危险一秒内就要听得出来
        assert!(all(&danger[..48000]).0 > c * 1.3);
        let v: Vec<f32> = calm.iter().chain(&danger).chain(&back).map(|x| x[0]).collect();
        let jump = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        println!("相邻采样最大跳变 {jump:.3}");
        assert!(jump < 0.25, "换曲有爆音 {jump}");
    }
    /// 危险来的时候旧曲子不拖着，过去的时候不断开也不突然静掉
    #[test]
    fn danger_comes_on_the_beat_and_lets_go_slowly() {
        for (name, from) in [("平静", Tune::Calm), ("桦溪", Tune::Birch), ("雾沼", Tune::Marsh), ("夜里", Tune::Night)] {
            let a = Audio::new(false);
            let mut t = a.tape();
            a.music(from);
            let was = all(&t.roll(20.0)[12 * 48000..]).0;
            a.music(Tune::Danger);
            let on = t.roll(8.0);
            let half = |v: &[[f32; 2]]| v.chunks(24000).map(|c| all(c).0).collect::<Vec<_>>();
            let up = half(&on[..4 * 48000]);
            a.music(from);
            let down = half(&t.roll(9.0));
            println!("{name} 原来 {was:.4}\n  进来每半秒 {up:.3?}\n  退去每半秒 {down:.3?}");
            assert!(up[..3].iter().fold(0.0f32, |m, v| m.max(*v)) > was * 1.3, "{name}：危险来得太慢");
            assert!(down[..10].iter().all(|v| *v > 0.003), "{name}：退去时断了一下");
            assert!(down[3] < up[4] * 0.8 && down[5] < up[4] * 0.6, "{name}：危险过去了还没松下来");
        }
    }
    /// 两处地方各有自己的曲子和叫声：都听得见，不比平静的那首响太多，也不爆音
    #[test]
    fn places_have_their_own_voice() {
        let tune = |k: Tune| {
            let a = Audio::new(false);
            let mut t = a.tape();
            a.music(k);
            let v = t.roll(40.0);
            let (l, r, peak) = all(&v[10 * 48000..]);
            println!("{k:?} {:.4} 最响 {peak:.2}", l.max(r));
            assert!(peak < 0.7, "{k:?} 爆音");
            l.max(r)
        };
        let (calm, birch, peak) = (tune(Tune::Calm), tune(Tune::Birch), tune(Tune::Peak));
        assert!((0.5..1.6).contains(&(birch / calm)) && (0.35..1.4).contains(&(peak / calm)));
        let (sand, marsh) = (tune(Tune::Sand), tune(Tune::Marsh));
        assert!((0.5..1.6).contains(&(sand / calm)) && (0.35..1.4).contains(&(marsh / calm)));
        let wild = |a: Ambient| {
            let au = Audio::new(false);
            au.around(a);
            let v = hear(&au, 90.0);
            // 半秒一段，最响的那一段
            v.chunks(24000).map(loud).fold(0.0f32, f32::max)
        };
        let still = wild(Ambient::default());
        for (name, a) in [("啄木鸟", Ambient { pecks: 1.0, ..Default::default() }), ("渡鸦", Ambient { ravens: 1.0, ..Default::default() }), ("冰裂", Ambient { ice: 1.0, ..Default::default() }), ("鹰", Ambient { hawks: 1.0, ..Default::default() }), ("麻鳽", Ambient { booms: 1.0, ..Default::default() }), ("泥泡", Ambient { mud: 1.0, ..Default::default() })] {
            let on = wild(a);
            println!("{name} {on:.4}");
            assert!(still < 1e-4 && (0.0015..0.15).contains(&on), "{name} 听不见或者太响：{on}");
        }
    }
    /// 环境声换成录音以后，每一样都和原来合成的差不多响，风火雷和说话的轻重搭配不会乱
    #[test]
    fn recordings_are_as_loud_as_before() {
        let s = |g| Src { gain: g, pan: 0.0 };
        for (name, secs, a) in [
            ("微风", 40.0, Ambient { wind: 3.0, ..Default::default() }),
            ("大风", 40.0, Ambient { wind: 9.0, ..Default::default() }),
            ("海浪", 48.0, Ambient { sea: s(0.8), ..Default::default() }),
            ("小溪", 20.0, Ambient { brook: s(0.8), ..Default::default() }),
            ("大河", 20.0, Ambient { brook: s(0.8), wide: 1.0, ..Default::default() }),
            ("急水", 20.0, Ambient { brook: s(0.8), rapid: 1.0, ..Default::default() }),
            ("下雨", 20.0, Ambient { rain: 0.8, ..Default::default() }),
            ("屋檐下听雨", 20.0, Ambient { rain: 0.8, roof: 1.0, ..Default::default() }),
            ("林鸟", 62.0, Ambient { birds: 1.0, ..Default::default() }),
            ("虫鸣", 20.0, Ambient { crickets: 1.0, ..Default::default() }),
        ] {
            let [made, real] = [true, false].map(|m| {
                let au = Audio::new(false);
                au.made(m, m);
                au.around(a);
                loud(&hear(&au, secs).split_off(96000))
            });
            println!("{name}：合成 {made:.4}，录音 {real:.4}");
            assert!((0.6..1.6).contains(&(real / made)), "{name}：合成 {made:.4}，录音 {real:.4}");
        }
    }
}
