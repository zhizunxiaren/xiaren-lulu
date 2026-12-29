//! 环境声：风、树叶、海浪、溪水、雨、火，和鸟、虫、蛙的叫声。
//! 游戏每帧告诉这里“耳朵周围有什么”（Ambient），声音自己慢慢跟上。
use super::bank::{Bank, RATE};
use super::dsp::*;
use super::struck::dull;
use crate::base::math::Rng;
use std::f32::consts::TAU;

/// 一处声源：多响，在左还是在右
#[derive(Clone, Copy, Default, Debug)]
pub struct Src {
    pub gain: f32,
    pub pan: f32,
}
/// 耳朵周围有什么。都是 0..1，除非另外说明
#[derive(Clone, Copy, Default, Debug)]
pub struct Ambient {
    /// 风速，米每秒
    pub wind: f32,
    /// 树叶多不多、草多不多
    pub leaves: f32,
    pub grass: f32,
    /// 雪原和山顶的呼啸、沙漠的沙沙声、火山地的闷响
    pub snow: f32,
    pub sand: f32,
    pub ash: f32,
    pub sea: Src,
    pub brook: Src,
    pub rain: f32,
    /// 头顶有没有遮挡
    pub roof: f32,
    pub fire: Src,
    /// 法杖的水流和寒气
    pub jet: f32,
    pub hiss: f32,
    /// 带电的东西嗡嗡响；热东西沾水、酸冒泡滋滋响
    pub buzz: Src,
    pub fizz: Src,
    /// 气从口子里喷出来的嘶嘶声，和它中间那个音多高（赫兹）
    pub spout: Src,
    pub spout_hz: f32,
    /// 重东西在地上拖着走、滚着走
    pub drag: Src,
    pub roll: Src,
    /// 白天的鸟、海鸥、夜里的虫、猫头鹰、沼泽的蛙
    pub birds: f32,
    pub gulls: f32,
    pub crickets: f32,
    pub owls: f32,
    pub frogs: f32,
    /// 啄木鸟，雪山上的渡鸦，冰在远处开裂
    pub pecks: f32,
    pub ravens: f32,
    pub ice: f32,
    /// 沙漠上空的鹰，沼泽深处的麻鳽（像吹空瓶子），泥里冒上来的气泡
    pub hawks: f32,
    pub booms: f32,
    pub mud: f32,
    /// 火有多大：0 是一根火把、一小堆柴，1 是一片火海。隔了多少米
    pub blaze: f32,
    pub blaze_far: f32,
    /// 水有多宽、多急：0 是平平的小溪，宽了声音沉，急了哗哗响
    pub wide: f32,
    pub rapid: f32,
    /// 头上的布：绷得多紧，和没了劲、噗噗地拍得多厉害
    pub taut: f32,
    pub flap: f32,
    /// 四周的墙围得多严实，屋里近处的回声
    pub room: f32,
    /// 四周的山壁围得多严实，喊声来回要多少秒
    pub vale: f32,
    pub gap: f32,
}
impl Ambient {
    fn list(&mut self) -> [&mut f32; 47] {
        let Ambient { wind, leaves, grass, snow, sand, ash, sea, brook, rain, roof, fire, jet, hiss, buzz, fizz, spout, spout_hz, drag, roll, birds, gulls, crickets, owls, frogs, pecks, ravens, ice, hawks, booms, mud, blaze, blaze_far, wide, rapid, taut, flap, room, vale, gap } = self;
        [
            wind, leaves, grass, snow, sand, ash, &mut sea.gain, &mut sea.pan, &mut brook.gain, &mut brook.pan, rain, roof, &mut fire.gain, &mut fire.pan, jet, hiss, birds, gulls,
            crickets, owls, frogs, &mut buzz.gain, &mut buzz.pan, &mut fizz.gain, &mut fizz.pan, &mut spout.gain, &mut spout.pan, spout_hz, &mut drag.gain, &mut drag.pan, &mut roll.gain, &mut roll.pan, pecks, ravens, ice, hawks, booms, mud,
            blaze, blaze_far, wide, rapid, taut, flap, room, vale, gap,
        ]
    }
    /// 朝目标走一小步
    pub(super) fn follow(&mut self, mut to: Ambient, k: f32) {
        for (a, b) in self.list().into_iter().zip(to.list()) {
            *a += (*b - *a) * k;
        }
    }
}

/// 一种叫声：几个音节，每个音节从多高滑到多高
#[derive(Clone, Copy)]
struct Note {
    at: f32,
    len: f32,
    from: f32,
    to: f32,
    /// 颤音：每秒几下、多深
    trill: (f32, f32),
}
struct Call {
    notes: Vec<Note>,
    t: f32,
    phase: f32,
    gain: f32,
    pan: f32,
    far: f32,
    /// 二次谐波多少，0 是纯哨音，大了发粗
    rough: f32,
}
impl Call {
    fn next(&mut self, dt: f32) -> f32 {
        self.t += dt;
        let t = self.t;
        let Some(n) = self.notes.iter().find(|n| t >= n.at && t < n.at + n.len) else { return 0.0 };
        let k = (t - n.at) / n.len;
        let f = n.from + (n.to - n.from) * k + n.from * n.trill.1 * (TAU * n.trill.0 * t).sin();
        self.phase = (self.phase + f * dt).fract();
        let w = TAU * self.phase;
        let env = (k * 8.0).min(1.0) * ((1.0 - k) * 4.0).min(1.0);
        (w.sin() + (2.0 * w).sin() * self.rough + (3.0 * w).sin() * self.rough * self.rough) * env * env * self.gain
    }
    fn over(&self) -> bool {
        self.notes.last().is_none_or(|n| self.t > n.at + n.len)
    }
}
/// 一只鸟一辈子只会几种唱法：由种子决定，听久了能认出它
fn bird(kind: usize, rng: &mut Rng) -> Vec<Note> {
    let mut v = vec![];
    let mut at = 0.0;
    let mut add = |at: &mut f32, len: f32, from: f32, to: f32, trill: (f32, f32), gap: f32| {
        v.push(Note { at: *at, len, from, to, trill });
        *at += len + gap;
    };
    let p = rng.r(0.94, 1.07);
    match kind {
        // 山雀：高低两声，重复几遍
        0 => {
            for _ in 0..2 + (rng.f() * 2.5) as usize {
                add(&mut at, 0.13, 4300.0 * p, 4150.0 * p, (0.0, 0.0), 0.05);
                add(&mut at, 0.17, 3350.0 * p, 3250.0 * p, (0.0, 0.0), 0.12);
            }
        }
        // 莺：先慢后快，一串往下滑
        1 => {
            let n = 7 + (rng.f() * 4.0) as usize;
            for i in 0..n {
                let k = i as f32 / n as f32;
                let f = (5200.0 - 1700.0 * k) * p;
                add(&mut at, 0.085 - 0.03 * k, f, f * 0.80, (0.0, 0.0), 0.055 - 0.025 * k);
            }
            add(&mut at, 0.16, 3100.0 * p, 4300.0 * p, (0.0, 0.0), 0.0);
        }
        // 画眉：几个圆润的长音，每次顺序不同
        2 => {
            for _ in 0..3 + (rng.f() * 3.0) as usize {
                let f = [2100.0, 2360.0, 2650.0, 3150.0, 1880.0][(rng.f() * 4.99) as usize] * p;
                let t = if rng.f() < 0.3 { (28.0, 0.035) } else { (0.0, 0.0) };
                let (len, bend, gap) = (rng.r(0.12, 0.26), rng.r(0.93, 1.10), rng.r(0.05, 0.13));
                add(&mut at, len, f, f * bend, t, gap);
            }
        }
        // 布谷：远远的两声
        3 => {
            for _ in 0..2 + (rng.f() * 2.0) as usize {
                add(&mut at, 0.20, 720.0 * p, 700.0 * p, (0.0, 0.0), 0.13);
                add(&mut at, 0.32, 570.0 * p, 560.0 * p, (0.0, 0.0), 0.85);
            }
        }
        // 短促的叽喳
        _ => {
            for _ in 0..2 + (rng.f() * 4.0) as usize {
                let f = rng.r(3600.0, 5200.0);
                let gap = rng.r(0.04, 0.16);
                add(&mut at, 0.045, f, f * 1.28, (0.0, 0.0), gap);
            }
        }
    }
    v
}

/// 一道浪：涌起、拍下、沙沙地退回去
#[derive(Clone, Copy, Default)]
struct Wave {
    t: f32,
    len: f32,
    big: f32,
    pan: f32,
    cut: Soft,
    fizz: Soft,
}
/// 几段录音各放大多少，和原来合成的差不多响
const WIND: f32 = 0.8;
const SEA: f32 = 0.48;
const BROOK: f32 = 0.5;
const RAIN: f32 = 0.5;
const BIRDS: f32 = 0.2;
const CRICKETS: f32 = 0.1;
/// 有左右的录音偏到一边去：越偏，两边越合成一个
fn pan2(s: [f32; 2], pan: f32) -> [f32; 2] {
    let (p, k, mid) = (spread(pan), pan.abs().min(1.0), (s[0] + s[1]) * 0.5);
    [0, 1].map(|i| (s[i] + (mid - s[i]) * k) * p[i])
}
/// 几段录音各放到了哪里
#[derive(Default)]
struct Beds {
    /// 同一段风用两个不同的快慢放，跟着两股阵风起落，听不出十几秒一圈
    wind: [f64; 2],
    sea: f64,
    brook: f64,
    rain: f64,
    birds: f64,
    crickets: f64,
    /// 远了、隔着屋顶就发闷
    dull: [[Soft; 2]; 3],
    /// 鸟现在愿意叫多大声
    sing: Glide,
}
pub(super) struct Nature {
    now: Ambient,
    calls: Vec<Call>,
    waves: [Wave; 3],
    /// 左右各一套噪声，听起来才开阔
    wind: [[Band; 2]; 2],
    low: [Soft; 2],
    leaf: [Band; 2],
    gust: [Glide; 3],
    clock: [f32; 3],
    rain: [Soft; 4],
    drip: [(f32, f32, f32); 2],
    fire: [Soft; 2],
    pop: (f32, f32),
    bubble: [(f32, f32, f32, f32); 3],
    brook: Soft,
    /// 急水的白沫声，和远了以后整个发闷
    foam: [Soft; 3],
    ash: [Soft; 2],
    jet: Soft,
    far: Soft,
    /// 火苗的抖动，和两群虫各自的音高、振翅、停歇。各记各的相位，放多久都不会走音
    flick: f32,
    bugs: [[f32; 3]; 2],
    /// 电的嗡嗡声：相位和闷声滤波；滋滋声的滤波和起伏
    volt: (f32, Soft),
    fry: (Soft, f32),
    /// 喷气：两道带通、底下的闷吼、细碎的抖
    blow: ([Band; 2], Soft, Glide),
    /// 拖动：两道滤波，时紧时松；滚动：闷响和一下下的颠
    rub: ([Soft; 2], Glide),
    trundle: ([Soft; 2], Glide),
    /// 布：绷着时的嗡声和细碎的抖；拍一下的时刻、轻重、离下一下多久，和拍打声的滤波
    hum: [Band; 2],
    clap: (f32, f32, f32),
    cloth: [Soft; 2],
    shiver: f32,
    bed: Beds,
}
impl Nature {
    pub fn new() -> Nature {
        let w = |t: f32| Wave { t, len: 9.0, big: 0.8, ..Default::default() };
        Nature {
            now: Ambient::default(),
            calls: vec![],
            waves: [w(0.0), w(3.4), w(6.6)],
            wind: Default::default(),
            low: Default::default(),
            leaf: Default::default(),
            gust: [Glide { now: 0.6, to: 0.6 }; 3],
            clock: [0.0; 3],
            rain: Default::default(),
            drip: [(0.0, 0.0, 0.0); 2],
            fire: Default::default(),
            pop: (0.0, 0.0),
            bubble: [(0.0, 0.0, 600.0, 0.0); 3],
            brook: Soft::default(),
            foam: Default::default(),
            ash: Default::default(),
            jet: Soft::default(),
            far: Soft::default(),
            flick: 0.0,
            bugs: [[0.0, 0.0, 0.0], [0.0, 0.5, 0.3]],
            volt: (0.0, Soft::default()),
            fry: (Soft::default(), 0.0),
            blow: ([Band::default(); 2], Soft::default(), Glide { now: 0.8, to: 0.8 }),
            rub: ([Soft::default(); 2], Glide { now: 0.5, to: 0.5 }),
            trundle: ([Soft::default(); 2], Glide { now: 0.5, to: 0.5 }),
            hum: Default::default(),
            clap: (9.0, 0.0, 0.0),
            cloth: Default::default(),
            shiver: 0.0,
            bed: Beds::default(),
        }
    }
    /// 每 256 个采样调用一次：跟上周围的变化，决定谁该叫了
    pub fn tick(&mut self, to: Ambient, secs: f32, real: bool, rng: &mut Rng) {
        self.now.follow(to, (secs / 0.7).min(1.0));
        // 火和法杖要跟得快
        let k = (secs / 0.09).min(1.0);
        for (a, b) in [(&mut self.now.fire.gain, to.fire.gain), (&mut self.now.jet, to.jet), (&mut self.now.hiss, to.hiss), (&mut self.now.buzz.gain, to.buzz.gain), (&mut self.now.fizz.gain, to.fizz.gain), (&mut self.now.drag.gain, to.drag.gain), (&mut self.now.roll.gain, to.roll.gain), (&mut self.now.flap, to.flap), (&mut self.now.spout.gain, to.spout.gain), (&mut self.now.spout_hz, to.spout_hz)] {
            *a += (b - *a) * k;
        }
        for i in 0..3 {
            self.clock[i] -= secs;
            if self.clock[i] < 0.0 {
                self.clock[i] = rng.r(0.9, 3.6);
                self.gust[i].to = rng.r(0.25, 1.0);
            }
        }
        let n = self.now;
        let hush = (1.0 - n.rain * 1.6).max(0.0) * (1.0 - (n.wind - 4.0).max(0.0) * 0.25).max(0.0);
        self.bed.sing.to = if real { n.birds * hush } else { 0.0 };
        if self.calls.len() >= 6 {
            return;
        }
        let mut call = |rng: &mut Rng, rate: f32, notes: &mut dyn FnMut(&mut Rng) -> Vec<Note>, gain: f32, rough: f32, near: f32| {
            // 这里没有的不去抽，免得打乱别的声音
            if rate > 0.0 && rng.f() < rate * secs {
                let far = near * rng.r(1.0, 4.5);
                let (v, pan) = (notes(rng), rng.r(-0.9, 0.9));
                self.calls.push(Call { notes: v, t: 0.0, phase: 0.0, gain: gain * near / (near + far * 0.6), pan, far, rough });
            }
        };
        // 林子里的鸟有录音时就不再合成
        call(rng, if real { 0.0 } else { n.birds * hush * 0.75 }, &mut |r| { let k = (r.f() * 7.0) as usize; bird(match k { 0 | 1 => 0, 2 => 1, 3 | 4 => 2, 5 if r.f() < 0.4 => 3, _ => 4 }, r) }, 0.085, 0.05, 14.0);
        call(rng, n.gulls * hush * 0.13, &mut |r| {
            let (p, m) = (r.r(0.9, 1.1), 2 + (r.f() * 4.0) as usize);
            (0..m).map(|i| Note { at: i as f32 * 0.42, len: 0.33, from: 1500.0 * p, to: 980.0 * p, trill: (17.0, 0.02) }).collect()
        }, 0.075, 0.55, 26.0);
        call(rng, n.owls * hush * 0.045, &mut |r| {
            let p = r.r(0.93, 1.05);
            [(0.0, 0.42), (0.85, 0.16), (1.08, 0.60)].map(|(at, len)| Note { at, len, from: 372.0 * p, to: 350.0 * p, trill: (5.5, 0.012) }).to_vec()
        }, 0.16, 0.10, 24.0);
        // 啄木鸟：一串越敲越轻的笃笃声
        call(rng, n.pecks * hush * 0.075, &mut |r| {
            let (p, m) = (r.r(0.88, 1.12), 10 + (r.f() * 8.0) as usize);
            (0..m).map(|i| Note { at: i as f32 * (0.052 + 0.0006 * i as f32), len: 0.022, from: 1250.0 * p, to: 820.0 * p, trill: (0.0, 0.0) }).collect()
        }, 0.16, 0.75, 20.0);
        call(rng, n.ravens * hush.max(0.35) * 0.055, &mut |r| {
            let (p, m) = (r.r(0.9, 1.1), 1 + (r.f() * 3.0) as usize);
            (0..m).map(|i| Note { at: i as f32 * 0.48, len: 0.30, from: 640.0 * p, to: 500.0 * p, trill: (74.0, 0.13) }).collect()
        }, 0.085, 0.85, 26.0);
        // 冰裂：先脆响一下，再往下沉
        call(rng, n.ice * 0.035, &mut |r| {
            let p = r.r(0.8, 1.2);
            vec![Note { at: 0.0, len: 0.05, from: 1900.0 * p, to: 700.0 * p, trill: (0.0, 0.0) }, Note { at: 0.05, len: 1.5, from: 230.0 * p, to: 70.0 * p, trill: (11.0, 0.05) }]
        }, 0.085, 0.45, 40.0);
        // 鹰：一声拖长的哨，往下滑
        call(rng, n.hawks * hush.max(0.3) * 0.05, &mut |r| {
            let p = r.r(0.92, 1.08);
            vec![Note { at: 0.0, len: 0.16, from: 2300.0 * p, to: 3050.0 * p, trill: (0.0, 0.0) }, Note { at: 0.16, len: 0.95, from: 3050.0 * p, to: 1950.0 * p, trill: (31.0, 0.035) }]
        }, 0.060, 0.40, 34.0);
        call(rng, n.booms * hush * 0.05, &mut |r| {
            let (p, m) = (r.r(0.92, 1.08), 2 + (r.f() * 2.0) as usize);
            (0..m).map(|i| Note { at: i as f32 * 1.7, len: 0.75, from: 150.0 * p, to: 138.0 * p, trill: (0.0, 0.0) }).collect()
        }, 0.10, 0.22, 26.0);
        // 一串气泡顶破泥面，越小的越尖
        call(rng, n.mud * 0.45, &mut |r| {
            let m = 1 + (r.f() * 4.0) as usize;
            let mut at = 0.0;
            (0..m).map(|_| {
                let f = r.r(170.0, 420.0);
                at += r.r(0.09, 0.30);
                Note { at, len: r.r(0.05, 0.10), from: f, to: f * r.r(1.7, 2.4), trill: (0.0, 0.0) }
            }).collect()
        }, 0.11, 0.12, 8.0);
        call(rng, n.frogs * (1.0 - n.wind * 0.05).max(0.0) * 0.8, &mut |r| {
            let (p, m) = (r.r(0.75, 1.25), 1 + (r.f() * 4.0) as usize);
            (0..m).map(|i| Note { at: i as f32 * 0.36, len: 0.24, from: 330.0 * p, to: 410.0 * p, trill: (46.0, 0.30) }).collect()
        }, 0.075, 0.6, 9.0);
    }
    /// 返回左右两声道，和送去混响的量
    /// 这会儿的墙和山：屋里多严实、山谷多严实、回声隔多久
    pub fn walls(&self) -> [f32; 3] {
        [self.now.room, self.now.vale, self.now.gap]
    }
    pub fn next(&mut self, bank: Option<&Bank>, rng: &mut Rng, dt: f32) -> ([f32; 2], f32) {
        let a = self.now;
        let (mut o, mut wet) = ([0.0f32; 2], 0.0);
        let n = [rng.r(-1.0, 1.0), rng.r(-1.0, 1.0)];
        let gust = [self.gust[0].go(1.1, dt), self.gust[1].go(1.1, dt)];
        let whistle = self.gust[2].go(1.6, dt);
        let inside = 1.0 - 0.55 * a.roof;
        // ── 风 ──
        let blow = (a.wind.min(1.0) * 0.10 + a.wind * 0.085) * (1.0 + 0.7 * a.snow + 0.3 * a.sand) * inside;
        if let Some(b) = bank.filter(|_| a.wind > 0.01) {
            // 风越大，声音越尖
            let fast = RATE * dt * (0.82 + a.wind.min(20.0) * 0.022);
            for (i, k) in [1.0, 0.83].into_iter().enumerate() {
                let s = b.wind.read(&mut self.bed.wind[i], fast * k);
                let g = blow * gust[i] * WIND;
                // 两股风各靠一边
                (o[0], o[1]) = (o[0] + s[0] * g * [1.0, 0.6][i], o[1] + s[1] * g * [0.6, 1.0][i]);
            }
        }
        for i in 0..2 {
            let g = gust[i];
            let x = self.low[i].go(n[i], 900.0, dt);
            if bank.is_none() {
                let body = self.wind[i][0].go(x, 150.0 + 190.0 * g + a.wind * 14.0, 0.75, dt);
                o[i] += body * blow * g * 1.05;
            }
            if a.snow > 0.01 {
                o[i] += self.wind[i][1].go(x, 520.0 + 420.0 * whistle, 0.09, dt) * blow * a.snow * whistle * whistle * 0.55;
            }
            // 树叶和草沙沙响，跟着阵风走
            let rustle = (a.leaves * 0.75 + a.grass * 0.20 + a.sand * 0.45) * (0.04 + a.wind * 0.050) * g * g;
            if rustle > 1e-4 {
                self.leaf[i].go(n[i], if a.sand > 0.5 { 2700.0 } else { 3600.0 }, 1.1, dt);
                o[i] += self.leaf[i].bp * rustle * 0.42 * inside;
            }
        }
        // ── 头上的布 ──
        if a.taut > 1e-3 || a.flap > 1e-3 {
            // 绷紧：低低的一声嗡，风越快越高；布边细碎地抖，像一面拉紧的旗
            self.shiver = (self.shiver + (17.0 + a.wind * 0.9) * dt).fract();
            let edge = (0.5 + 0.5 * (TAU * self.shiver).sin()).powi(3) * (0.35 + 0.65 * gust[0]);
            for i in 0..2 {
                let x = self.hum[i].go(n[i], 95.0 + 9.0 * a.wind, 0.16, dt);
                o[i] += (x * 0.090 + (n[i] - x).clamp(-1.0, 1.0) * 0.028 * edge) * a.taut * (0.35 + a.wind * 0.055);
            }
            // 没了劲：整片布一下一下拍，时快时慢，每一下闷闷的“噗”
            if a.flap > 1e-3 {
                self.clap.0 += dt;
                if self.clap.0 > self.clap.2 {
                    self.clap = (0.0, rng.r(0.45, 1.0), rng.r(0.065, 0.150) * (1.25 - 0.35 * a.flap));
                }
                let t = self.clap.0;
                let e = (t * 420.0).min(1.0) * (-t * 34.0).exp() * self.clap.1;
                let x = self.cloth[0].go(n[0], 330.0 + 900.0 * (-t * 60.0).exp(), dt);
                let s = (self.cloth[1].go(x, 700.0, dt) * 2.6 + (TAU * 74.0 * t).sin() * 0.30) * e * a.flap;
                let p = spread((self.clap.1 - 0.72) * 1.4);
                (o[0], o[1]) = (o[0] + s * 0.42 * p[0], o[1] + s * 0.42 * p[1]);
            }
        }
        // ── 海浪 ──
        if let Some(b) = bank.filter(|_| a.sea.gain > 1e-3) {
            let s = b.sea.read(&mut self.bed.sea, RATE * dt);
            // 远处的浪只剩低的那一半
            let cut = 1100.0 + 13000.0 * a.sea.gain.clamp(0.0, 1.0);
            let s = [0, 1].map(|i| self.bed.dull[0][i].go(s[i], cut, dt) * a.sea.gain * SEA * inside);
            let side = pan2(s, a.sea.pan * 0.8);
            (o[0], o[1]) = (o[0] + side[0], o[1] + side[1]);
        } else if a.sea.gain > 1e-3 {
            for w in &mut self.waves {
                w.t += dt;
                if w.t > w.len {
                    *w = Wave { t: 0.0, len: rng.r(7.5, 12.5), big: rng.r(0.5, 1.0), pan: rng.r(-0.45, 0.45), cut: w.cut, fizz: w.fizz };
                }
                let k = w.t / w.len;
                let up = (k / 0.36).min(1.0);
                let swell = if k < 0.36 { up * up * up } else { (-(k - 0.36) * 6.5).exp() };
                let fizz = if k < 0.33 { 0.0 } else { ((k - 0.33) * 9.0).min(1.0) * (1.0 - k).powi(2) };
                let x = rng.r(-1.0, 1.0);
                let low = w.cut.go(x, 260.0 + 1500.0 * swell, dt);
                let hi = x - w.fizz.go(x, 2600.0, dt);
                let s = (low * swell * 0.95 + hi * fizz * 0.085 * a.sea.gain.sqrt().min(1.0)) * w.big * a.sea.gain * 0.55 * inside;
                let p = spread(a.sea.pan * 0.8 + w.pan * (1.0 - a.sea.pan.abs()));
                (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
            }
        }
        // ── 溪水：许多大小不一的气泡 ──
        if a.brook.gain > 1e-3 {
            let (wide, rapid) = (a.wide.clamp(0.0, 1.0), a.rapid.clamp(0.0, 1.0));
            let mut s = 0.0;
            if let Some(b) = bank {
                // 大河放得慢，声音就沉；急水放得快
                let fast = RATE * dt * (1.0 - 0.38 * wide + 0.12 * rapid);
                let w = b.brook.read(&mut self.bed.brook, fast);
                let cut = (9000.0 - 6500.0 * wide) * (0.12 + 0.88 * a.brook.gain.clamp(0.0, 1.0));
                let w = [0, 1].map(|i| self.bed.dull[1][i].go(w[i], cut, dt) * a.brook.gain * BROOK * (1.0 + 0.5 * wide + 0.9 * rapid));
                let side = pan2(w, a.brook.pan * (1.0 - 0.4 * wide));
                (o[0], o[1]) = (o[0] + side[0], o[1] + side[1]);
            } else {
                s = self.brook.go(n[0], 900.0 - 450.0 * wide, dt) * (0.10 + 0.13 * wide + 0.16 * rapid);
            }
            for b in self.bubble.iter_mut().filter(|_| bank.is_none()) {
                if rng.f() < (11.0 + 16.0 * rapid) * dt {
                    *b = (0.0, rng.r(0.3, 1.0), rng.r(420.0, 1350.0) * (1.0 - 0.45 * wide), rng.r(0.018, 0.055) * (1.0 + wide));
                }
                if b.1 > 0.0 {
                    b.0 += dt;
                    let e = (-b.0 / b.3.max(0.01)).exp() * (b.0 * 900.0).min(1.0);
                    s += (TAU * b.2 * b.0 * (1.0 + b.0 * 3.0)).sin() * e * b.1 * 0.13;
                }
            }
            if rapid > 0.01 {
                // 急水打出白沫：一片哗哗声，时强时弱
                let x = self.foam[0].go(n[1], 3800.0 - 1700.0 * wide, dt);
                s += (x - self.foam[1].go(x, 380.0, dt)) * rapid * (0.15 + 0.05 * gust[1]);
            }
            // 离得远，高的那一半先没了
            let s = self.foam[2].go(s, 500.0 + 11000.0 * a.brook.gain.clamp(0.0, 1.0), dt);
            let p = spread(a.brook.pan * (1.0 - 0.4 * wide));
            (o[0], o[1]) = (o[0] + s * a.brook.gain * p[0], o[1] + s * a.brook.gain * p[1]);
        }
        // ── 雨：外面是一片沙沙声，屋檐下变成顶上的闷响和滴答 ──
        if a.rain > 1e-3 {
            let wet = bank.map(|b| b.rain.read(&mut self.bed.rain, RATE * dt * (0.92 + 0.16 * a.rain)));
            for i in 0..2 {
                if let Some(w) = wet {
                    // 屋檐下高的那一半进不来，顶上多一层闷响
                    let m = self.bed.dull[2][i].go(w[i], 700.0, dt);
                    o[i] += ((w[i] - m) * (1.0 - 0.72 * a.roof) + m * (1.0 + 2.2 * a.roof)) * a.rain * RAIN;
                } else {
                    let l = self.rain[i].go(n[i], 5200.0, dt);
                    let m = self.rain[i + 2].go(n[i], 700.0, dt);
                    o[i] += ((l - m) * (0.125 * (1.0 - 0.62 * a.roof)) + m * (0.10 + 0.42 * a.roof)) * a.rain;
                }
                let d = &mut self.drip[i];
                if rng.f() < (10.0 + 26.0 * a.roof) * a.rain * dt {
                    *d = (0.0, rng.r(0.2, 1.0), if a.roof > 0.5 { rng.r(320.0, 900.0) } else { rng.r(1400.0, 4200.0) });
                }
                d.0 += dt;
                o[i] += (TAU * d.2 * d.0).sin() * (-d.0 * 90.0).exp() * d.1 * 0.045 * (d.0 * 2000.0).min(1.0);
            }
        }
        // ── 火：低低的呼呼声，加上噼啪 ──
        if a.fire.gain > 1e-3 {
            let big = a.blaze.clamp(0.0, 1.0);
            let roar = self.fire[0].go(n[0], 190.0 - 95.0 * big, dt);
            self.flick = (self.flick + 3.1 * dt).fract();
            let roar = self.fire[1].go(roar, 420.0 - 200.0 * big, dt) * (1.0 + 1.0 * big) * (0.75 + 0.25 * (TAU * self.flick).sin() * gust[0]);
            if rng.f() < (4.0 + a.fire.gain * 20.0) * dt {
                self.pop = (rng.r(0.12, 1.0).powi(2) * (1.0 - 0.45 * big), rng.r(260.0, 1100.0) * (1.0 - 0.6 * big));
            }
            self.pop.0 *= 1.0 - self.pop.1 * dt;
            let s = (roar * 2.3 + self.pop.0 * n[1] * 0.42) * a.fire.gain;
            let s = self.far.go(s, dull(a.blaze_far * 5.0), dt);
            // 火一大，满耳朵都是，分不出左右
            let p = spread(a.fire.pan * (0.8 - 0.45 * big));
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
        }
        if a.ash > 1e-3 {
            let s = self.ash[0].go(n[0], 46.0, dt);
            let s = self.ash[1].go(s, 60.0, dt) * (0.4 + 0.6 * whistle) * a.ash * 3.6;
            (o[0], o[1]) = (o[0] + s, o[1] + s);
        }
        let l = self.jet.go(n[0], 1500.0, dt);
        let s = a.jet * l * 0.42 + a.hiss * (n[0] - l) * 0.075;
        (o[0], o[1]) = (o[0] + s, o[1] + s);
        // ── 电：一百赫兹的嗡嗡声，削尖了带一点毛刺 ──
        if a.buzz.gain > 1e-3 {
            self.volt.0 = (self.volt.0 + 100.0 * dt).fract();
            let w = TAU * self.volt.0;
            let x = (w.sin() + 0.5 * (2.0 * w).sin() + 0.35 * (3.0 * w).sin() + 0.25 * (6.0 * w).sin()) * 2.2;
            let x = x.clamp(-1.0, 1.0) * (0.85 + 0.15 * n[0]);
            let s = self.volt.1.go(x, 1700.0, dt) * a.buzz.gain * 0.10;
            let p = spread(a.buzz.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
        }
        // ── 滋滋：高频噪声，忽大忽小 ──
        if a.fizz.gain > 1e-3 {
            if rng.f() < 90.0 * dt {
                self.fry.1 = rng.r(0.25, 1.0);
            }
            let s = (n[1] - self.fry.0.go(n[1], 3400.0, dt)) * self.fry.1 * a.fizz.gain * 0.22;
            let p = spread(a.fizz.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
        }
        // ── 喷气：一片嘶声，中间的音跟着口子和速度走；劲大了底下带一股吼 ──
        if a.spout.gain > 1e-3 {
            let (b, low, g) = &mut self.blow;
            if rng.f() < 60.0 * dt {
                g.to = rng.r(0.70, 1.0);
            }
            let hz = a.spout_hz.clamp(150.0, 6000.0);
            // 声音太小的只剩嘶嘶，大的才听得出吼
            let roar = low.go(n[1], (hz * 0.22).clamp(60.0, 900.0), dt) * (a.spout.gain * 1.2).min(1.0);
            let x = b[0].go(n[1], hz, 1.0, dt) * 0.9 + b[1].go(n[0], hz * 1.7, 0.9, dt) * 0.18;
            let s = (x * 0.30 + roar * 1.1) * g.go(0.02, dt) * a.spout.gain;
            let p = spread(a.spout.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
            wet += s * 0.12;
        }
        // ── 拖着走：粗糙的摩擦，一会儿紧一会儿松 ──
        if a.drag.gain > 1e-3 {
            let (f, g) = &mut self.rub;
            if rng.f() < 26.0 * dt {
                g.to = rng.r(0.15, 1.0);
            }
            g.now += (g.to - g.now) * (dt * 70.0).min(1.0);
            let x = f[0].go(n[1], 1100.0, dt);
            let s = (x - f[1].go(x, 210.0, dt)) * g.now * a.drag.gain * 0.62;
            let p = spread(a.drag.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
        }
        // ── 滚着走：低低的隆隆声，压过不平的地方颠一下 ──
        if a.roll.gain > 1e-3 {
            let (f, g) = &mut self.trundle;
            if rng.f() < 9.0 * dt {
                g.to = rng.r(0.25, 1.0).powi(2) + 0.2;
            }
            g.now += (g.to - g.now) * (dt * 28.0).min(1.0);
            let x = f[0].go(n[0], 190.0, dt);
            let s = f[1].go(x, 150.0, dt) * g.now * a.roll.gain * 3.4;
            let p = spread(a.roll.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
        }
        // ── 虫：左右两群，快慢略微不同 ──
        if let Some(b) = bank {
            let night = a.crickets * (1.0 - a.rain * 3.3).max(0.0);
            if night > 1e-3 {
                let s = b.crickets.read(&mut self.bed.crickets, RATE * dt).map(|s| s * night * CRICKETS);
                (o[0], o[1]) = (o[0] + s[0], o[1] + s[1]);
                wet += (s[0] + s[1]) * 0.2;
            }
            let sing = self.bed.sing.go(0.8, dt);
            if sing > 1e-3 {
                let s = b.birds.read(&mut self.bed.birds, RATE * dt).map(|s| s * sing * BIRDS);
                (o[0], o[1]) = (o[0] + s[0], o[1] + s[1]);
                wet += (s[0] + s[1]) * 0.2;
            }
        } else if a.crickets > 1e-3 && a.rain < 0.3 {
            for (i, (f, r, slow)) in [(4350.0, 15.2, 0.37), (4720.0, 13.4, 0.29)].into_iter().enumerate() {
                let [tone, wing, rest] = &mut self.bugs[i];
                for (p, f) in [(&mut *tone, f), (&mut *wing, r), (&mut *rest, slow)] {
                    *p = (*p + f * dt).fract();
                }
                let on = ((TAU * *rest).sin() * 3.0 + 1.2).clamp(0.0, 1.0);
                let pulse = (TAU * *wing).sin().max(0.0).powi(2);
                let s = (TAU * *tone).sin() * pulse * on * a.crickets * 0.042;
                o[i] += s;
                o[1 - i] += s * 0.35;
                wet += s * 0.3;
            }
        }
        for c in &mut self.calls {
            let s = c.next(dt);
            let p = spread(c.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
            wet += s * (0.25 + c.far * 0.012).min(0.9);
        }
        self.calls.retain(|c| !c.over());
        (o, wet)
    }
}
