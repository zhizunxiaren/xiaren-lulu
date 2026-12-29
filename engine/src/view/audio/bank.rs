//! 录音：音乐用的单个音，和环境声里转着圈放的几段。
//! 文件由 tools/sound/bake.py 切好，出处和许可写在 engine/assets/sound/出处.md。
//! 第一次出声前解开，解不开就当没有，音乐和环境声退回现场合成。
use std::io::Cursor;
use std::sync::OnceLock;

use lewton::inside_ogg::OggStreamReader;

/// 录音每秒多少个采样
pub(super) const RATE: f32 = 32000.0;

/// 一件乐器的一个音
#[derive(Clone, Copy, Debug)]
pub(super) struct Take {
    /// 录的时候是什么音，半音编号
    pub root: f32,
    at: usize,
    len: usize,
    /// 长音到了头从哪里转回去。短音没有
    back: Option<usize>,
}
/// 一段可以一直转圈的环境声，左右两声道
pub(super) struct Loop(Vec<[i16; 2]>);

pub(super) struct Bank {
    wave: Vec<i16>,
    takes: Vec<(&'static str, Take)>,
    pub wind: Loop,
    pub sea: Loop,
    pub brook: Loop,
    pub rain: Loop,
    pub birds: Loop,
    pub crickets: Loop,
}

/// 四个点之间画一条平滑的线
fn curve([a, b, c, d]: [f32; 4], k: f32) -> f32 {
    b + 0.5 * k * (c - a + k * (2.0 * a - 5.0 * b + 4.0 * c - d + k * (3.0 * (b - c) + d - a)))
}
/// 解开一段 ogg，声道交错排着
fn unpack(data: &[u8], ch: usize) -> Option<Vec<i16>> {
    let mut r = OggStreamReader::new(Cursor::new(data)).ok()?;
    if r.ident_hdr.audio_channels as usize != ch || r.ident_hdr.audio_sample_rate != RATE as u32 {
        return None;
    }
    let mut v = vec![];
    while let Some(p) = r.read_dec_packet_itl().ok()? {
        v.extend(p);
    }
    (v.len() > ch * 8).then_some(v)
}
impl Loop {
    fn open(data: &[u8]) -> Option<Loop> {
        Some(Loop(unpack(data, 2)?.chunks_exact(2).map(|c| [c[0], c[1]]).collect()))
    }
    #[cfg(test)]
    fn secs(&self) -> f32 {
        self.0.len() as f32 / RATE
    }
    /// 从 pos 读一下，再往前走 step 个采样
    pub fn read(&self, pos: &mut f64, step: f32) -> [f32; 2] {
        let n = self.0.len();
        let i = *pos as usize % n;
        let k = pos.fract() as f32;
        *pos = (*pos + step as f64) % n as f64;
        let p = [self.0[(i + n - 1) % n], self.0[i], self.0[(i + 1) % n], self.0[(i + 2) % n]];
        [0, 1].map(|c| curve(p.map(|v| v[c] as f32 / 32768.0), k))
    }
}
impl Bank {
    fn open() -> Option<Bank> {
        let wave = unpack(include_bytes!("../../../assets/sound/music.ogg"), 1)?;
        let mut takes = vec![];
        for l in include_str!("../../../assets/sound/music.txt").lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&'static str> = l.split_whitespace().collect();
            let n = |i: usize| w.get(i)?.parse::<usize>().ok();
            let (at, len, back) = (n(2)?, n(3)?, n(4)?);
            if at + len > wave.len() || back >= len || len < 8 {
                return None;
            }
            takes.push((w[0], Take { root: w[1].parse().ok()?, at, len, back: (back > 0).then_some(back) }));
        }
        Some(Bank {
            wave,
            takes,
            wind: Loop::open(include_bytes!("../../../assets/sound/wind.ogg"))?,
            sea: Loop::open(include_bytes!("../../../assets/sound/sea.ogg"))?,
            brook: Loop::open(include_bytes!("../../../assets/sound/brook.ogg"))?,
            rain: Loop::open(include_bytes!("../../../assets/sound/rain.ogg"))?,
            birds: Loop::open(include_bytes!("../../../assets/sound/birds.ogg"))?,
            crickets: Loop::open(include_bytes!("../../../assets/sound/crickets.ogg"))?,
        })
    }
    /// 这件乐器里离要的音最近的一个。一样近的有好几个时，dice（0 到 1）决定用哪个
    pub fn pick(&self, tool: &str, note: f32, dice: f32) -> Option<Take> {
        let near = |t: &Take| (t.root - note).abs();
        let all = || self.takes.iter().filter(|(n, _)| *n == tool).map(|(_, t)| *t);
        let best = all().map(|t| near(&t)).fold(f32::MAX, f32::min);
        let same: Vec<Take> = all().filter(|t| near(t) < best + 0.01).collect();
        same.get((dice * same.len() as f32) as usize % same.len().max(1)).copied()
    }
    /// 从 pos 读一下，再往前走 step 个采样。短音放完了是 0
    pub fn read(&self, t: &Take, pos: &mut f64, step: f32) -> f32 {
        let mut i = *pos as usize;
        if let (Some(b), true) = (t.back, i >= t.len) {
            *pos -= (t.len - b) as f64;
            i = *pos as usize;
        }
        let k = pos.fract() as f32;
        *pos += step as f64;
        let at = |i: usize| match t.back {
            _ if i < t.len => self.wave[t.at + i] as f32 / 32768.0,
            Some(b) => self.wave[t.at + (b + i - t.len).min(t.len - 1)] as f32 / 32768.0,
            None => 0.0,
        };
        curve([at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2)], k)
    }
}
/// 全部录音。只解开一次，约半秒，别在画面那条线上第一个调用
pub(super) fn get() -> Option<&'static Bank> {
    static B: OnceLock<Option<Bank>> = OnceLock::new();
    B.get_or_init(|| {
        let b = Bank::open();
        if b.is_none() {
            log::error!("录音解不开，音乐和环境声改用合成的");
        }
        b
    })
    .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 每段录音都在，长音和环境声转回去的地方听不出接头
    #[test]
    fn loops_have_no_seam() {
        let b = get().expect("录音解不开");
        let worst = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        for (name, t) in &b.takes {
            let Some(back) = t.back else { continue };
            let mut pos = (t.len - 4000) as f64;
            let v: Vec<f32> = (0..8000).map(|_| b.read(t, &mut pos, 1.0)).collect();
            assert!((pos - (back + 4000) as f64).abs() < 1.0, "{name} 没有转回去");
            assert!(worst(&v[3990..4010]) <= worst(&v[..3900]) * 1.3, "{name} {} 转回去的地方有一下", t.root);
        }
        for (name, l) in [("风", &b.wind), ("海", &b.sea), ("溪", &b.brook), ("雨", &b.rain), ("鸟", &b.birds), ("虫", &b.crickets)] {
            let mut pos = (l.0.len() - 16000) as f64;
            let v: Vec<f32> = (0..32000).map(|_| l.read(&mut pos, 1.0)[0]).collect();
            println!("{name} {:.0} 秒，接头 {:.4}，别处 {:.4}", l.secs(), worst(&v[15990..16010]), worst(&v));
            assert!(l.secs() > 10.0 && worst(&v[15990..16010]) <= worst(&v[..15900]).max(worst(&v[16100..])) * 1.1, "{name} 接头听得出来");
            let part = |r: std::ops::Range<usize>| (v[r.clone()].iter().map(|x| x * x).sum::<f32>() / r.len() as f32).sqrt();
            let (a, z) = (part(0..16000), part(16000..32000));
            assert!(a < z * 5.0 && z < a * 5.0, "{name} 转一圈忽大忽小：{z:.4} 接 {a:.4}");
        }
    }
    /// 音高对得上：标的是什么音，录音里就是什么音
    #[test]
    fn takes_are_in_tune() {
        let b = get().unwrap();
        for (name, t) in b.takes.iter().filter(|(n, _)| !matches!(*n, "drum" | "tick")) {
            // 泛音可能比本来的音响，所以把前三个加在一起比
            let mut pos = 1500.0;
            let v: Vec<f32> = (0..16000.min(t.len - 1600)).map(|_| b.read(t, &mut pos, 1.0)).collect();
            let power = |cents: f32| {
                let f = 440.0 * ((t.root + cents / 100.0 - 69.0) / 12.0).exp2();
                (1..4).map(|h| {
                    let (mut x, mut y) = (0.0f32, 0.0f32);
                    for (i, s) in v.iter().enumerate() {
                        let w = std::f32::consts::TAU * (f * h as f32 * i as f32 / RATE).fract();
                        let win = (std::f32::consts::PI * i as f32 / v.len() as f32).sin();
                        (x, y) = (x + s * win * w.cos(), y + s * win * w.sin());
                    }
                    x.hypot(y)
                }).sum::<f32>()
            };
            let here = power(0.0);
            assert!([-100.0, -50.0, 50.0, 100.0].iter().all(|c| power(*c) < here), "{name} {} 的音高标错了", t.root);
        }
    }
}
