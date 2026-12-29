//! 音乐：谱子写在这里，每个音用真乐器的录音来放（见 bank.rs），录音用不了时现场合成。
//! 换曲在小节线上接；危险踩着半拍闯进来，走的时候留一个悬着的和弦慢慢松开；短曲跟着正在放的曲子换调。
//! 同一首回来时从上次离开的段落接着走；每一遍的配器和伴奏都会换。
use super::bank::{Bank, Take, RATE};
use super::dsp::*;
use crate::base::math::Rng;
use std::f32::consts::TAU;

/// 现在该放哪段音乐。由玩法决定
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tune {
    /// 不放音乐，只留环境声
    #[default]
    Quiet,
    /// 平静探索
    Calm,
    /// 桦溪：三拍子的乡下小调
    Birch,
    /// 白牙山：空旷，隔很久才有一个音
    Peak,
    /// 赤砂：手鼓和长笛，音阶里有半音的弯
    Sand,
    /// 雾沼：低而慢，走走停停
    Marsh,
    Night,
    Danger,
    Ending,
}
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    /// 拇指琴：短、圆
    Thumb,
    /// 八音盒：亮、长
    Chime,
    Flute,
    /// 弦乐长音
    Strings,
    /// 铺底的长音
    Pad,
    Bass,
    /// 低音弦的短促重复
    Pulse,
    Horn,
    Drum,
    Tick,
}
/// 正在响的一个音
struct Tone {
    tool: Tool,
    f: f32,
    /// 负数表示还没到时候
    t: f32,
    len: f32,
    gain: f32,
    pan: f32,
    phase: [f32; 2],
    lp: [Soft; 2],
    /// 用的哪段录音、放到哪里、每秒走多少个采样。响起来的那一刻才挑
    take: Option<(Take, f64, f32)>,
}
impl Tool {
    /// 录音里叫什么；和合成的一样响要放大多少；起音、收尾各几秒
    fn real(self) -> (&'static str, f32, f32, f32) {
        match self {
            Tool::Thumb => ("thumb", 3.6, 0.0, 0.0),
            Tool::Chime => ("chime", 3.0, 0.0, 0.0),
            Tool::Flute => ("flute", 3.4, 0.02, 0.18),
            Tool::Strings => ("strings", 2.3, 0.16, 0.7),
            Tool::Pad => ("pad", 2.4, 0.8, 1.6),
            Tool::Bass => ("bass", 4.0, 0.0, 0.35),
            Tool::Pulse => ("pulse", 1.4, 0.0, 0.12),
            Tool::Horn => ("horn", 2.5, 0.03, 0.30),
            Tool::Drum => ("drum", 3.6, 0.0, 0.0),
            Tool::Tick => ("tick", 0.5, 0.0, 0.0),
        }
    }
}
impl Tone {
    fn new(tool: Tool, f: f32, wait: f32, len: f32, gain: f32, pan: f32) -> Tone {
        Tone { tool, f, t: -wait, len, gain, pan, phase: [0.0, 0.37], lp: Default::default(), take: None }
    }
    /// 有录音就放录音，没有就现场合成
    fn next(&mut self, bank: Option<&Bank>, rng: &mut Rng, dt: f32) -> f32 {
        let first = self.t < 0.0 || self.t == 0.0;
        self.t += dt;
        let t = self.t;
        if t < 0.0 {
            return 0.0;
        }
        let f = self.f;
        if let Some(b) = bank {
            let (name, loud, up, down) = self.tool.real();
            if first {
                let note = 69.0 + 12.0 * (f / 440.0).log2();
                // 同一个音每次差一点点，不像机器
                self.take = b.pick(name, note, rng.f()).map(|k| (k, 0.0, ((note - k.root + rng.r(-0.04, 0.04)) / 12.0).exp2() * RATE));
            }
            if let Some((k, pos, speed)) = &mut self.take {
                let on = if up > 0.0 { (t / up).min(1.0) } else { 1.0 };
                let off = if down > 0.0 { (1.0 - (t - self.len) / down).clamp(0.0, 1.0) } else { 1.0 };
                return b.read(k, pos, *speed * dt) * loud * on * off * off * self.gain;
            }
        }
        for (p, d) in self.phase.iter_mut().zip([1.0, 1.0045]) {
            *p = (*p + f * d * dt).fract();
        }
        let [a, b] = self.phase;
        let (w, v) = (a * TAU, b * TAU);
        // 长音的包络：起音多久、收尾多久
        let hold = |up: f32, down: f32| (t / up).min(1.0) * (1.0 - (t - self.len) / down).clamp(0.0, 1.0).powi(2);
        let on = (t * 700.0).min(1.0);
        let s = match self.tool {
            Tool::Thumb => {
                let d = 0.75 * (330.0 / f).powf(0.35);
                on * (w.sin() * (-t / d).exp() + (w * 2.0).sin() * 0.16 * (-t / (d * 0.5)).exp() + (w * 5.42).sin() * 0.20 * (-t * 26.0).exp())
            }
            Tool::Chime => {
                let d = 1.5 * (660.0 / f).powf(0.4);
                on * (w.sin() * (-t / d).exp() * 0.8 + (w * 3.01).sin() * 0.20 * (-t / (d * 0.32)).exp() + (w * 6.27).sin() * 0.10 * (-t * 14.0).exp())
            }
            Tool::Flute => {
                // 颤音慢慢加进来
                let vib = (TAU * 5.1 * t).sin() * 0.0035 * ((t - 0.35) * 2.0).clamp(0.0, 1.0);
                self.phase[0] = (a + f * vib * dt).fract();
                let air = self.lp[0].go(rng.r(-1.0, 1.0), f * 2.0, dt) * 0.10;
                (w.sin() + (w * 2.0).sin() * 0.20 + (w * 3.0).sin() * 0.07 + air) * hold(0.075, 0.22) * (0.88 + 0.12 * (TAU * 5.1 * t).sin().abs()) * 0.8
            }
            Tool::Strings | Tool::Horn | Tool::Pulse => {
                let saw = (a - 0.5) + (b - 0.5);
                let (up, down, open) = match self.tool {
                    Tool::Strings => (0.40, 0.9, 1500.0),
                    Tool::Horn => (0.07, 0.35, 700.0 + 900.0 * (-t * 5.0).exp()),
                    _ => (0.006, 0.09, 260.0 + 900.0 * (-t * 22.0).exp()),
                };
                let x = self.lp[0].go(saw, open, dt);
                self.lp[1].go(x, open * 1.3, dt) * hold(up, down) * 0.9
            }
            Tool::Pad => {
                let slow = 0.5 + 0.5 * (TAU * 0.11 * t + f).sin();
                (w.sin() + v.sin() + ((w * 2.0).sin() + (v * 2.0).sin()) * 0.22 * slow + (w * 3.0).sin() * 0.10 * slow) * hold(1.1, 1.8) * 0.45
            }
            Tool::Bass => (w.sin() + (w * 2.0).sin() * 0.30 * (-t * 3.0).exp()) * (t * 90.0).min(1.0) * hold(0.01, 0.3) * (-t * 0.7).exp(),
            Tool::Drum => {
                // 音高一下子掉下来的鼓皮
                let p = f * t + f * 0.9 / 24.0 * (1.0 - (-t * 24.0).exp());
                let skin = self.lp[0].go(rng.r(-1.0, 1.0), 900.0, dt) * (-t * 45.0).exp();
                ((TAU * p).sin() * (-t * 5.5).exp() + skin * 0.9) * on
            }
            Tool::Tick => {
                let n = rng.r(-1.0, 1.0);
                (n - self.lp[0].go(n, 5200.0, dt)) * (t * 90.0).min(1.0) * (-t * 42.0).exp() * 0.7
            }
        };
        s * self.gain
    }
    fn over(&self) -> bool {
        self.t > match self.tool {
            Tool::Thumb => 4.0,
            Tool::Chime => 6.0,
            Tool::Drum => 1.3,
            Tool::Tick => 0.2,
            Tool::Pad => self.len + 1.8,
            Tool::Strings => self.len + 0.9,
            _ => self.len + 0.36,
        }
    }
}

/// 一个段落的谱子。和弦一小节一个，第一个音是低音，后面是上面的声部
#[derive(Clone, Copy)]
struct Part {
    chords: &'static str,
    /// 主旋律：音名和拍数轮流写，“-”是休止
    lead: &'static str,
}
/// 段落里用哪些乐器
#[derive(Clone, Copy)]
struct Dress {
    part: usize,
    /// 谁来唱主旋律
    lead: Option<Tool>,
    lead_gain: f32,
    pad: f32,
    strings: f32,
    /// 分解和弦由谁弹、多响
    arp: Option<(Tool, f32)>,
    bass: f32,
    beat: f32,
    /// 整段升高几个半音
    up: f32,
}
const BARE: Dress = Dress { part: 0, lead: None, lead_gain: 0.0, pad: 0.0, strings: 0.0, arp: None, bass: 0.0, beat: 0.0, up: 0.0 };
struct Score {
    bpm: f32,
    /// 一小节几拍
    beats: usize,
    parts: &'static [Part],
    form: &'static [Dress],
    /// 整首走完后安静多久（秒）
    rest: (f32, f32),
    /// 淡入、淡出（秒）
    fade: (f32, f32),
    gain: f32,
}
use Tool::*;
const CALM: Score = Score {
    bpm: 76.0,
    beats: 4,
    parts: &[
        Part {
            chords: "D2 A3 D4 E4 F#4|B1 A3 D4 F#4 A4|G1 B3 D4 F#4 A4|A1 A3 C#4 E4 A4|F#1 A3 D4 E4 A4|B1 B3 D4 F#4 A4|E2 B3 D4 G4 B4|A1 A3 D4 E4 A4",
            lead: "A4 1 D5 1 F#5 2 E5 1 D5 1 B4 2 B4 1 D5 1 E5 1 D5 1 A4 3 - 1 A4 1 D5 1 F#5 1 A5 1 F#5 1.5 E5 .5 D5 2 E5 1 G5 1 F#5 1 E5 1 E5 3 - 1",
        },
        Part {
            chords: "G1 B3 D4 F#4 B4|A1 A3 C#4 E4 A4|F#1 A3 C#4 F#4 A4|B1 B3 D4 F#4 B4|G1 B3 D4 G4 B4|A1 A3 C#4 E4 G4|D2 A3 D4 F#4 A4|D2 A3 D4 E4 A4",
            lead: "B5 2 A5 1 G5 1 A5 1.5 G5 .5 E5 2 F#5 1 A5 1 C#6 1 A5 1 B5 3 - 1 G5 1 F#5 1 E5 1 D5 1 E5 1 F#5 1 E5 1 C#5 1 D5 4 - 4",
        },
        // 中间换到小调，云飘过来一会儿
        Part {
            chords: "E2 B3 D4 G4 B4|B1 B3 D4 F#4 A4|C2 G3 C4 E4 B4|G1 B3 D4 G4 A4|E2 G3 B3 E4 G4|F#1 A3 C#4 E4 A4|G1 B3 D4 F#4 B4|A1 A3 D4 E4 A4",
            lead: "- 2 G5 1 F#5 1 D5 3 - 1 E5 1 G5 1 B5 2 A5 3 - 1 - 2 G5 1 E5 1 C#5 3 - 1 D5 1 F#5 1 A5 2 E5 3 - 1",
        },
    ],
    form: &[
        Dress { pad: 0.7, arp: Some((Thumb, 0.7)), ..BARE },
        Dress { lead: Some(Flute), lead_gain: 0.8, pad: 0.8, arp: Some((Thumb, 0.75)), bass: 0.7, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.8, pad: 0.8, strings: 0.35, arp: Some((Thumb, 0.75)), bass: 0.8, beat: 0.35, ..BARE },
        Dress { part: 2, lead: Some(Chime), lead_gain: 0.65, pad: 1.0, bass: 0.5, ..BARE },
        Dress { lead: Some(Thumb), lead_gain: 1.0, pad: 0.7, strings: 0.40, arp: Some((Thumb, 0.5)), bass: 0.8, beat: 0.35, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.75, pad: 0.8, strings: 0.5, arp: Some((Chime, 0.35)), bass: 0.8, ..BARE },
    ],
    rest: (45.0, 80.0),
    fade: (4.0, 3.5),
    gain: 0.68,
};
const BIRCH: Score = Score {
    bpm: 98.0,
    beats: 3,
    parts: &[
        Part {
            chords: "G1 B3 D4 G4 A4|C2 G3 C4 E4 G4|G1 B3 D4 G4 B4|D2 A3 D4 F#4 A4|E2 G3 B3 E4 G4|C2 G3 C4 E4 G4|D2 A3 C4 F#4 A4|G1 B3 D4 G4 B4",
            lead: "D5 1 G5 1 B5 1 A5 .5 G5 .5 E5 2 D5 1 G5 1 A5 1 F#5 2 D5 1 G5 1 B5 1 G5 1 E5 1.5 D5 .5 C5 1 A4 1 D5 1 F#5 1 G5 2 - 1",
        },
        Part {
            chords: "E2 G3 B3 E4 G4|B1 F#3 B3 D4 F#4|C2 G3 C4 E4 G4|G1 B3 D4 G4 B4|A1 A3 C4 E4 G4|D2 A3 D4 F#4 A4|G1 B3 D4 G4 B4|D2 A3 D4 G4 A4",
            lead: "B5 1.5 A5 .5 G5 1 F#5 2 D5 1 E5 1 G5 1 C6 1 B5 3 C6 1 B5 .5 A5 .5 E5 1 F#5 1 A5 1 D5 1 G5 3 - 3",
        },
    ],
    form: &[
        Dress { arp: Some((Thumb, 0.75)), pad: 0.4, ..BARE },
        Dress { lead: Some(Flute), lead_gain: 0.75, arp: Some((Thumb, 0.75)), pad: 0.5, bass: 0.7, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.75, arp: Some((Thumb, 0.7)), pad: 0.6, bass: 0.8, beat: 0.25, ..BARE },
        Dress { lead: Some(Thumb), lead_gain: 0.95, pad: 0.6, strings: 0.35, bass: 0.7, beat: 0.25, ..BARE },
        Dress { part: 1, lead: Some(Thumb), lead_gain: 0.9, arp: Some((Chime, 0.3)), pad: 0.6, strings: 0.35, bass: 0.6, ..BARE },
    ],
    rest: (45.0, 80.0),
    fade: (4.0, 3.5),
    gain: 0.66,
};
const PEAK: Score = Score {
    bpm: 54.0,
    beats: 4,
    parts: &[
        Part {
            chords: "B1 F#3 B3 D4 F#4|G1 G3 B3 D4 F#4|E2 G3 B3 E4 F#4|F#1 F#3 A3 C#4 E4|B1 F#3 B3 C#4 F#4|G1 G3 B3 D4 A4|A1 A3 C#4 E4 A4|B1 F#3 B3 D4 F#4",
            lead: "F#5 3 E5 1 D5 2 B4 2 E5 3 G5 1 F#5 4 B5 3 A5 1 F#5 2 D5 2 E5 2 C#5 2 B4 3 - 1",
        },
        Part {
            chords: "G1 G3 B3 D4 B4|D2 A3 D4 F#4 A4|E2 G3 B3 E4 G4|B1 F#3 B3 D4 F#4",
            lead: "D5 1 G5 1 B5 2 A5 3 F#5 1 G5 1 F#5 1 E5 2 F#5 3 - 1",
        },
    ],
    form: &[
        Dress { lead: Some(Chime), lead_gain: 0.7, pad: 0.8, ..BARE },
        Dress { part: 1, lead: Some(Horn), lead_gain: 0.35, pad: 0.9, strings: 0.3, ..BARE },
        Dress { lead: Some(Flute), lead_gain: 0.45, pad: 0.9, bass: 0.5, ..BARE },
        Dress { part: 1, lead: Some(Chime), lead_gain: 0.65, pad: 0.9, strings: 0.4, bass: 0.5, ..BARE },
    ],
    rest: (55.0, 95.0),
    fade: (5.0, 4.0),
    gain: 0.70,
};
const SAND: Score = Score {
    bpm: 84.0,
    beats: 4,
    parts: &[
        Part {
            chords: "D2 A3 D4 F#4 A4|D2 A3 D4 G4 A4|G1 G3 Bb3 D4 G4|D2 A3 D4 F#4 A4|Eb2 G3 Bb3 Eb4 G4|D2 A3 D4 F#4 A4|C2 G3 C4 Eb4 G4|D2 A3 D4 F#4 A4",
            lead: "A4 1.5 Bb4 .5 A4 1 G4 1 F#4 2 G4 1 A4 1 Bb4 1.5 C5 .5 D5 1 Bb4 1 A4 3 - 1 G4 1 Bb4 1 Eb5 1 D5 1 C5 1 Bb4 .5 A4 .5 F#4 2 G4 1 A4 .5 G4 .5 Eb4 2 D4 3 - 1",
        },
        Part {
            chords: "G1 G3 Bb3 D4 G4|G1 G3 Bb3 D4 F4|Eb2 G3 Bb3 D4 G4|D2 A3 D4 F#4 A4|G1 G3 Bb3 D4 G4|C2 G3 C4 Eb4 G4|Eb2 Bb3 Eb4 G4 Bb4|D2 A3 D4 F#4 A4",
            lead: "D5 2 Eb5 .5 D5 .5 C5 1 Bb4 2 D5 2 C5 1 Bb4 1 G4 1 Bb4 1 A4 3 - 1 D5 1 F5 1 G5 1 F5 .5 Eb5 .5 Eb5 1 D5 1 C5 2 Bb4 1 C5 .5 Bb4 .5 G4 2 A4 1 F#4 1 D4 2",
        },
    ],
    form: &[
        Dress { arp: Some((Thumb, 0.7)), pad: 0.5, beat: 0.25, ..BARE },
        Dress { lead: Some(Flute), lead_gain: 0.75, arp: Some((Thumb, 0.55)), pad: 0.6, bass: 0.7, beat: 0.4, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.75, arp: Some((Thumb, 0.55)), pad: 0.6, bass: 0.8, beat: 0.45, ..BARE },
        Dress { lead: Some(Thumb), lead_gain: 1.0, pad: 0.8, bass: 0.5, ..BARE },
        Dress { part: 1, lead: Some(Thumb), lead_gain: 0.95, pad: 0.6, strings: 0.35, bass: 0.8, beat: 0.4, ..BARE },
    ],
    rest: (50.0, 85.0),
    fade: (4.0, 3.5),
    gain: 0.66,
};
const MARSH: Score = Score {
    bpm: 50.0,
    beats: 4,
    parts: &[
        Part {
            chords: "E2 B3 D4 F#4 G4|E2 B3 C#4 E4 G4|C2 G3 B3 E4 F#4|B1 F#3 A3 D4 E4|A1 G3 C4 E4 B4|E2 B3 D4 E4 G4|F#1 A3 C4 E4 A4|B1 F#3 A3 Eb4 F#4",
            lead: "- 1 B4 1 E5 2 D5 1.5 C#5 .5 B4 2 G4 1 B4 1 F#5 2 E5 3 - 1 - 1 E5 1 C5 1 B4 1 G4 3 - 1 A4 1 C5 1 E5 1 A4 1 F#4 3 - 1",
        },
        Part {
            chords: "C2 G3 C4 E4 G4|G1 G3 B3 D4 F#4|A1 E3 A3 C4 E4|B1 F#3 A3 D4 F#4",
            lead: "G5 2 F#5 1 E5 1 D5 3 - 1 C5 1 E5 1 A5 1 G5 1 F#5 3 - 1",
        },
    ],
    form: &[
        Dress { lead: Some(Thumb), lead_gain: 0.85, pad: 0.8, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.5, pad: 0.9, bass: 0.6, ..BARE },
        Dress { lead: Some(Strings), lead_gain: 0.5, pad: 0.8, arp: Some((Thumb, 0.35)), bass: 0.6, ..BARE },
        Dress { part: 1, lead: Some(Thumb), lead_gain: 0.8, pad: 0.9, strings: 0.3, bass: 0.5, ..BARE },
    ],
    rest: (55.0, 95.0),
    fade: (5.0, 4.0),
    gain: 0.70,
};
const NIGHT: Score = Score {
    bpm: 60.0,
    beats: 3,
    parts: &[
        Part {
            chords: "A1 E3 A3 B3 C4|F1 F3 A3 C4 E4|C2 E3 G3 C4 D4|E1 E3 G3 B3 D4|D2 F3 A3 C4 E4|A1 E3 A3 C4 E4|F1 F3 A3 C4 G4|E1 E3 A3 B3 E4",
            lead: "E5 2 A5 1 C6 2 A5 1 G5 3 - 1 B4 1 E5 1 F5 2 E5 1 C5 2 E5 1 A4 3 - 3",
        },
        Part {
            chords: "F1 F3 A3 C4 E4|G1 G3 B3 D4 E4|A1 E3 A3 C4 E4|A1 E3 G3 B3 E4|D2 F3 A3 C4 D4|G1 F3 G3 B3 D4|C2 E3 G3 B3 E4|E1 E3 A3 B3 E4",
            lead: "C5 1 F5 1 A5 1 B5 2 G5 1 A5 3 - 3 F5 1 A5 1 D6 1 C6 1 B5 1 G5 1 E5 3 - 1 B4 2",
        },
    ],
    form: &[
        Dress { lead: Some(Chime), lead_gain: 0.75, pad: 0.8, ..BARE },
        Dress { part: 1, lead: Some(Chime), lead_gain: 0.75, pad: 0.9, bass: 0.5, ..BARE },
        Dress { pad: 0.9, arp: Some((Chime, 0.35)), bass: 0.4, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.5, pad: 0.9, strings: 0.3, bass: 0.5, ..BARE },
    ],
    rest: (50.0, 95.0),
    fade: (5.0, 3.5),
    gain: 0.72,
};
const DANGER: Score = Score {
    bpm: 132.0,
    beats: 4,
    parts: &[
        Part {
            chords: "C2 G3 C4 Eb4 G4|C2 G3 C4 Eb4 F#4|Ab1 Ab3 C4 Eb4 G4|G1 G3 B3 D4 F4|C2 G3 C4 Eb4 G4|C2 Ab3 C4 Eb4 F#4|Db2 Ab3 Db4 F4 Ab4|G1 G3 B3 D4 F4",
            lead: "C4 1.5 Eb4 .5 D4 1 C4 1 G4 3 F#4 1 Ab4 2 G4 1 Eb4 1 D4 3 - 1 C4 1.5 Eb4 .5 G4 1 C5 1 Bb4 1 Ab4 1 F#4 2 F4 2 Ab4 1 F4 1 D4 3 - 1",
        },
        Part {
            chords: "F1 Ab3 C4 F4 Ab4|C2 G3 C4 Eb4 G4|F1 Ab3 C4 F4 Ab4|C2 G3 C4 Eb4 G4|Db2 Ab3 Db4 F4 Ab4|Ab1 Ab3 C4 Eb4 Ab4|D2 Ab3 C4 D4 F#4|G1 G3 B3 D4 F4",
            lead: "- 4 - 2 G4 1 C5 1 Ab4 3 G4 1 Eb4 4 F4 1 F4 .5 Ab4 .5 Db5 2 C5 2 Ab4 2 F#4 2 A4 2 G4 3 - 1",
        },
    ],
    form: &[
        Dress { bass: 1.0, beat: 1.0, strings: 0.35, ..BARE },
        Dress { lead: Some(Horn), lead_gain: 0.9, bass: 1.0, beat: 1.0, strings: 0.5, ..BARE },
        Dress { part: 1, lead: Some(Horn), lead_gain: 0.9, bass: 1.0, beat: 1.0, strings: 0.7, ..BARE },
        Dress { bass: 0.8, beat: 0.6, strings: 0.6, up: 2.0, ..BARE },
        Dress { part: 1, lead: Some(Horn), lead_gain: 1.0, bass: 1.0, beat: 1.0, strings: 0.8, up: 2.0, ..BARE },
    ],
    rest: (0.0, 0.0),
    fade: (0.25, 2.6),
    gain: 0.80,
};
/// 结局用的是平静探索的旋律，从一架八音盒慢慢长成整个乐队，最后升一个调
const ENDING: Score = Score {
    bpm: 72.0,
    beats: 4,
    parts: &[
        CALM.parts[0],
        CALM.parts[1],
        Part { chords: "G1 B3 D4 F#4 B4|A1 A3 C#4 E4 A4|D2 A3 D4 F#4 A4|D2 A3 D4 F#4 D5", lead: "B5 1 A5 1 G5 1 F#5 1 E5 2 C#5 2 D5 4 - 4" },
    ],
    form: &[
        Dress { lead: Some(Chime), lead_gain: 0.85, pad: 0.5, ..BARE },
        Dress { part: 1, lead: Some(Flute), lead_gain: 0.85, pad: 0.8, strings: 0.5, arp: Some((Thumb, 0.7)), bass: 0.8, ..BARE },
        Dress { lead: Some(Strings), lead_gain: 0.9, pad: 0.8, strings: 0.8, arp: Some((Chime, 0.45)), bass: 1.0, beat: 0.6, up: 2.0, ..BARE },
        Dress { part: 1, lead: Some(Strings), lead_gain: 1.0, pad: 0.9, strings: 1.0, arp: Some((Chime, 0.45)), bass: 1.0, beat: 0.7, up: 2.0, ..BARE },
        Dress { part: 2, lead: Some(Chime), lead_gain: 0.8, pad: 1.0, strings: 0.6, bass: 0.7, up: 2.0, ..BARE },
    ],
    rest: (14.0, 20.0),
    fade: (1.2, 4.0),
    gain: 0.90,
};
/// 只响一次的短句：大场面和做完的任务。旋律都从平静探索的那一句里来，雷击除外
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sting {
    /// 平常的完成
    Done,
    /// 在沙滩上醒来
    Wake,
    /// 营火着了
    Fire,
    /// 桥通了
    Bridge,
    /// 矿口开了
    Gate,
    /// 灯座铸成，前面留出三锤的位置
    Cast,
    /// 雷劈下来
    Bolt,
    /// 草垛的火灭了
    Quench,
    /// 灯塔亮了，接着就是结局的曲子
    Light,
    /// 羊都回来了
    Flock,
    /// 汤热了
    Soup,
    /// 船长的船靠岸
    Ashore,
    /// 桦溪的灯架、白牙山的灯轴装上了船
    Frame,
    Axle,
    Lens,
    Oil,
}
impl Sting {
    pub const ALL: [Sting; 16] = [Sting::Done, Sting::Wake, Sting::Fire, Sting::Bridge, Sting::Gate, Sting::Cast, Sting::Bolt, Sting::Quench, Sting::Light, Sting::Flock, Sting::Soup, Sting::Ashore, Sting::Frame, Sting::Axle, Sting::Lens, Sting::Oil];
    /// 谱子：乐器、多响，后面是“第几秒 几秒长 音名”。最后是音乐让开几秒
    fn score(self) -> (&'static [(Tool, f32, &'static str)], f32) {
        match self {
            Sting::Done => (&[
                (Thumb, 0.20, "0 .5 D5 .105 .5 F#5 .21 .5 A5 .315 .5 D6"),
                (Chime, 0.17, "0.44 1 F#5 .452 1 A5 .464 1 D6"),
                (Strings, 0.085, "0.36 .9 D3 .36 .9 D4 .36 .9 F#4 .36 .9 A4"),
                (Bass, 0.20, "0.44 1.2 D3"),
            ], 2.2),
            Sting::Wake => (&[
                (Pad, 0.085, "0 4.6 D3 .3 4.4 A3 .8 3.9 E4 1.6 3.2 F#4"),
                (Chime, 0.20, "1.1 1 A4 1.9 1 D5 2.7 1.5 F#5 4.2 1 E5 4.7 1 D5"),
                (Strings, 0.080, "2.4 2.8 D4 2.4 2.8 F#4 2.7 2.6 A4"),
                (Thumb, 0.15, "3.4 .5 D4 3.8 .5 A4"),
            ], 5.4),
            Sting::Fire => (&[
                (Thumb, 0.18, "0 .5 D5 .2 .5 E5 .4 .5 F#5 .8 .6 A5"),
                (Strings, 0.070, "0.3 1.6 D4 .5 1.5 F#4 .7 1.3 A4"),
                (Bass, 0.17, "0.3 1.2 D3"),
            ], 2.4),
            Sting::Bridge => (&[
                (Thumb, 0.13, "0 .4 D4 .2 .4 A4 .4 .4 D5 .6 .4 F#5 1.6 .4 G4 1.8 .4 B4 2 .4 D5 2.2 .4 G5"),
                (Flute, 0.14, "0.8 .75 A5 1.6 .75 B5 2.4 1.5 D6"),
                (Strings, 0.080, "0 1.6 D4 0 1.6 F#4 1.6 .9 G4 1.6 .9 B4 2.4 1.6 F#4 2.4 1.6 A4 2.4 1.6 D5"),
                (Bass, 0.20, "0 1.4 D3 1.6 .7 G2 2.4 1.6 D3"),
                (Drum, 0.24, "0 .5 A1 1.6 .5 A1 2.4 .5 A1"),
            ], 4.2),
            Sting::Gate => (&[
                (Drum, 0.38, "0 .5 A1 .9 .5 A1 1.8 .5 A1"),
                (Horn, 0.17, "0.1 .75 B3 .9 .85 F#4 1.8 1.7 B4"),
                (Strings, 0.085, "0 1.8 B3 0 1.8 D4 1.8 2 E4 1.8 2 F#4 1.8 2 B4"),
                (Bass, 0.22, "0 1.6 B2 1.8 1.8 G2"),
                (Chime, 0.11, "2.4 1 F#5 2.65 1 B5 2.9 1.2 C#6"),
            ], 4.4),
            Sting::Cast => (&[
                (Bass, 0.17, "0.55 .6 D3 1.25 .6 D3 1.95 .6 A2"),
                (Horn, 0.15, "0.55 .55 D4 1.25 .55 F#4 1.95 .5 A4 2.45 1.5 D5"),
                (Strings, 0.085, "2.45 1.6 D4 2.45 1.6 F#4 2.45 1.6 A4"),
                (Chime, 0.15, "2.45 1 D6 2.6 1 F#6 2.75 1.2 A6"),
                (Bass, 0.20, "2.45 1.5 D3"),
            ], 4.4),
            Sting::Bolt => (&[
                (Drum, 0.42, "0 .5 G1 .55 .5 A1 1 .5 A1 1.4 .5 A1 1.75 .5 A1 2.05 .5 B1 2.3 .5 B1 2.5 .5 C2"),
                (Strings, 0.10, "0 2.8 C4 0 2.8 Db4 .5 2.3 F#4 1.2 1.7 G4"),
                (Horn, 0.17, "0.5 .4 C4 1 .4 Eb4 1.5 1.3 F#4"),
                (Pulse, 0.24, "0.55 .2 C3 .8 .2 C3 1.05 .2 C3 1.3 .2 C3 1.55 .2 C3 1.8 .2 C3 2.05 .2 Db3 2.3 .2 Db3 2.55 .2 Db3"),
            ], 3.0),
            Sting::Quench => (&[
                (Pad, 0.060, "0 2.6 G3 0 2.6 B3 0 2.6 D4"),
                (Flute, 0.13, "0.2 .6 B5 .8 .6 A5 1.4 1.4 F#5"),
                (Strings, 0.065, "1.4 1.6 D4 1.4 1.6 F#4 1.4 1.6 A4"),
                (Bass, 0.17, "0 1.2 G2 1.4 1.4 D3"),
            ], 3.2),
            Sting::Light => (&[
                (Strings, 0.10, "0 1.1 E4 0 1.1 A4 0 1.1 D5 .9 2.4 F#4 .9 2.4 A4 .9 2.4 D5"),
                (Thumb, 0.15, "0.1 .3 A3 .2 .3 D4 .3 .3 E4 .4 .3 A4 .5 .3 D5 .6 .3 E5 .7 .3 A5"),
                (Chime, 0.18, "0.9 1.4 D6 1.02 1.4 F#6 1.14 1.6 A6"),
                (Horn, 0.17, "0.9 1.8 D4 .9 1.8 A4"),
                (Drum, 0.42, "0.9 .5 A1"),
                (Bass, 0.24, "0 .8 A2 .9 2 D3"),
            ], 2.9),
            Sting::Flock => (&[
                (Thumb, 0.18, "0 .3 F#5 .15 .3 A5 .3 .3 F#5 .6 .3 F#5 .75 .3 A5 .9 .3 F#5 1.2 .3 F#5 1.35 .3 A5 1.5 .8 D6"),
                (Bass, 0.17, "0 .4 D3 .6 .4 A2 1.2 1 D3"),
                (Chime, 0.09, "1.5 1 D5 1.52 1 F#5"),
            ], 2.6),
            Sting::Soup => (&[
                (Flute, 0.12, "0 .3 D5 .3 .3 E5 .6 .3 F#5 .9 1.1 B5"),
                (Thumb, 0.13, "0 .4 G4 .3 .4 B4 .6 .4 D5 .9 .4 F#4 1.2 .4 B4 1.5 .4 D5"),
                (Pad, 0.050, "0 2 G3 0 2 B3 0 2 D4"),
                (Bass, 0.16, "0 .8 G2 .9 1 G2"),
            ], 2.6),
            // 船歌的摇晃；第五秒多船碰上栈桥，和弦落定
            Sting::Ashore => (&[
                (Strings, 0.075, "0 1.9 D4 0 1.9 A4 1.8 1.9 G4 1.8 1.9 B4 3.6 1.9 E4 3.6 1.9 A4 5.4 3.6 D4 5.4 3.6 F#4 5.4 3.6 A4"),
                (Bass, 0.19, "0 .8 D3 .9 .8 A2 1.8 .8 G2 2.7 .8 D3 3.6 .8 A2 4.5 .8 E3 5.4 3 D3"),
                (Flute, 0.13, "0.3 .5 A5 .9 .3 F#5 1.2 .5 A5 1.8 .8 B5 2.7 .3 A5 3 .5 G5 3.6 .5 E5 4.2 .3 F#5 4.5 .8 G5 5.4 1.8 F#5"),
                (Horn, 0.14, "3.6 .8 E4 4.5 .8 A4 5.4 2 D5"),
                (Thumb, 0.10, "0 .4 D4 .3 .4 F#4 .6 .4 A4 .9 .4 D5 1.2 .4 A4 1.5 .4 F#4 6.6 .4 D5 6.9 .4 F#5 7.2 .4 A5 7.8 .8 D6"),
                (Drum, 0.22, "0 .5 A1 1.8 .5 A1 3.6 .5 A1 5.4 .5 A1"),
            ], 8.8),
            // 三根木料一根根架起来，一次比一次高
            Sting::Frame => (&[
                (Drum, 0.26, "0.4 .4 D2 1.2 .4 D2 2 .4 D2"),
                (Thumb, 0.15, "0.4 .5 G4 .6 .5 B4 1.2 .5 A4 1.4 .5 C#5 2 .5 B4 2.2 .5 D5 2.4 .5 G5"),
                (Flute, 0.13, "0.4 .7 D5 1.2 .7 E5 2 1.7 G5"),
                (Strings, 0.080, "0.4 .8 G4 1.2 .8 A4 2 2 G4 2 2 B4 2 2 D5"),
                (Bass, 0.20, "0.4 .7 G2 1.2 .7 A2 2 1.8 G2"),
            ], 4.2),
            // 冷而高，最后铁轴落进箱里，暖回来
            Sting::Axle => (&[
                (Pad, 0.060, "0 2.2 B3 0 2.2 F#4 2.2 2.4 D4 2.2 2.4 A4"),
                (Chime, 0.15, "0 1 B5 .35 1 F#5 .7 1 D6 1.05 1.2 C#6 2.3 1 D6 2.45 1.2 F#6"),
                (Horn, 0.16, "1.1 .5 F#4 1.6 .5 A4 2.2 2 D5"),
                (Strings, 0.080, "1.1 1 B3 1.1 1 E4 2.2 2.2 F#4 2.2 2.2 A4"),
                (Bass, 0.21, "0 1 B2 1.1 1 A2 2.2 2 D3"),
                (Drum, 0.34, "2.2 .5 A1"),
            ], 4.4),
            // 亮晶晶地转一圈，屏住气往下放，落稳了才松开
            Sting::Lens => (&[
                (Chime, 0.15, "0 .8 E5 .25 .8 A5 .5 .8 C#6 .75 1.4 E6 2.2 1 A5 2.35 1 C#6 2.5 1.6 E6"),
                (Pad, 0.060, "0 2.1 A3 0 2.1 E4 2.2 2.4 D4 2.2 2.4 F#4 2.2 2.4 A4"),
                (Flute, 0.13, "1.2 .5 E5 1.6 .5 D5 2.2 2 C#5"),
                (Bass, 0.19, "0 1 A2 1.2 .8 E2 2.2 2 A2"),
            ], 4.6),
            // 沉、稳，最后松一口气
            Sting::Oil => (&[
                (Horn, 0.15, "0.2 .6 D4 .8 .5 E4 1.3 1.6 G4 3 1.2 A4"),
                (Thumb, 0.13, "1.3 .5 G4 1.6 .5 B4 2.1 .5 D5 2.4 .5 E5 3 .8 A5"),
                (Strings, 0.080, "0.2 1 D3 1.3 1.6 G3 1.3 1.6 B3 3 1.4 D4 3 1.4 A4"),
                (Bass, 0.21, "0.2 .9 D2 1.3 1.5 G2 3 1.3 D2"),
                (Drum, 0.30, "1.3 .5 G1"),
            ], 4.6),
        }
    }
}
/// 分解和弦的几种走法，一小节八个，数字是第几个声部，9 是不弹
const ROLLS: [[usize; 8]; 5] = [[0, 2, 3, 1, 2, 3, 1, 2], [0, 1, 2, 3, 9, 2, 1, 2], [0, 9, 2, 1, 3, 9, 2, 9], [3, 2, 1, 0, 9, 1, 2, 3], [0, 2, 9, 3, 1, 9, 2, 3]];

/// 音名变成半音编号，A4 是 69
fn pitch(s: &str) -> Option<f32> {
    let b = s.as_bytes();
    let base = match b[0] {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let shift = match b[1] {
        b'#' => 1,
        b'b' => -1,
        _ => 0,
    };
    let oct = (b[b.len() - 1] - b'0') as i32;
    Some((base + shift + 12 * (oct + 1)) as f32)
}
fn hz(n: f32) -> f32 {
    440.0 * ((n - 69.0) / 12.0).exp2()
}
struct Ready {
    /// 每小节：低音，和上面的声部
    bars: Vec<(f32, Vec<f32>)>,
    /// 第几拍开始、几拍长、什么音
    lead: Vec<(f32, f32, f32)>,
}
fn read(p: &Part) -> Ready {
    let bars = p.chords.split('|').map(|b| {
        let v: Vec<f32> = b.split_whitespace().filter_map(pitch).collect();
        (v[0], v[1..].to_vec())
    });
    let (mut lead, mut at) = (vec![], 0.0);
    let mut w = p.lead.split_whitespace();
    while let (Some(n), Some(l)) = (w.next(), w.next()) {
        let l: f32 = l.parse().unwrap_or(1.0);
        if let Some(n) = pitch(n) {
            lead.push((at, l, n));
        }
        at += l;
    }
    Ready { bars: bars.collect(), lead }
}
/// 一首正在放、正在淡出或者停着的曲子
struct Deck {
    score: &'static Score,
    parts: Vec<Ready>,
    tones: Vec<Tone>,
    gain: Glide,
    /// 这一次淡出要快些：多少秒
    out: Option<f32>,
    /// 在走谱子
    going: bool,
    /// 走到第几段、第几小节，离下一小节还有多久
    form: usize,
    bar: usize,
    left: f32,
    roll: usize,
    lead: Option<Tool>,
}
impl Deck {
    fn new(score: &'static Score) -> Deck {
        Deck { score, parts: score.parts.iter().map(read).collect(), tones: vec![], gain: Glide::default(), out: None, going: false, form: 0, bar: 0, left: 0.0, roll: 0, lead: None }
    }
    fn add(&mut self, tool: Tool, note: f32, wait: f32, len: f32, gain: f32, pan: f32) {
        if self.tones.len() < 64 {
            self.tones.push(Tone::new(tool, hz(note), wait.max(0.0), len, gain, pan));
        }
    }
    /// 把下一小节的音都排好
    fn play_bar(&mut self, rng: &mut Rng) {
        let sc = self.score;
        let d = sc.form[self.form];
        let beat = 60.0 / sc.bpm;
        let n = sc.beats as f32;
        if self.bar == 0 {
            self.roll = (rng.f() * ROLLS.len() as f32) as usize % ROLLS.len();
            // 主旋律偶尔换个乐器来唱
            self.lead = match d.lead {
                Some(Flute) if rng.f() < 0.25 => Some(Thumb),
                Some(Thumb) if rng.f() < 0.35 => Some(Chime),
                l => l,
            };
        }
        let (bass, chord) = self.parts[d.part].bars[self.bar].clone();
        let last = self.bar + 1 == self.parts[d.part].bars.len();
        let long = beat * n;
        for (i, c) in chord.iter().enumerate() {
            let pan = [-0.5, 0.4, -0.2, 0.6][i % 4];
            if d.pad > 0.0 {
                self.add(Pad, c + d.up, 0.0, long * 0.96, d.pad * 0.052, pan);
            }
            if d.strings > 0.0 && i > 0 {
                self.add(Strings, c + d.up, 0.02 * i as f32, long * 0.94, d.strings * 0.070, -pan);
            }
        }
        if sc.bpm > 110.0 {
            // 紧张的低音：八分音符不停，重音错开
            for i in 0..8 {
                let hit = matches!(i, 0 | 3 | 6);
                let up = if i == 7 || (i == 5 && self.bar % 2 == 1) { 12.0 } else { 0.0 };
                self.add(Pulse, bass + 12.0 + up + d.up, i as f32 * beat * 0.5, beat * 0.30, d.bass * if hit { 0.30 } else { 0.17 }, 0.0);
            }
        } else if d.bass > 0.0 {
            self.add(Bass, bass + 12.0 + d.up, 0.0, long * 0.8, d.bass * 0.17, 0.0);
            if rng.f() < 0.45 && sc.beats == 4 {
                self.add(Bass, bass + 19.0 + d.up, beat * 2.5, beat * 1.2, d.bass * 0.10, 0.0);
            }
        }
        if let Some((tool, g)) = d.arp {
            for i in 0..sc.beats * 2 {
                let k = ROLLS[self.roll][i];
                if k < chord.len() && rng.f() < 0.92 {
                    let late = rng.r(0.0, 0.012);
                    self.add(tool, chord[k] + 12.0 + d.up, i as f32 * beat * 0.5 + late, 0.5, g * rng.r(0.085, 0.125), [-0.45, -0.15, 0.2, 0.5][k]);
                }
            }
        }
        if let Some(tool) = self.lead {
            let from = (self.bar * sc.beats) as f32;
            let g = d.lead_gain * match tool { Flute => 0.155, Thumb => 0.25, Chime => 0.19, Horn => 0.20, _ => 0.16 };
            let up = d.up + if tool == Horn { 0.0 } else if tool == Strings { -12.0 } else { 0.0 };
            for (at, len, note) in self.parts[d.part].lead.clone() {
                if at < from || at >= from + n {
                    continue;
                }
                let wait = (at - from) * beat + rng.r(0.0, 0.015);
                self.add(tool, note + up, wait, len * beat * 0.92, g * rng.r(0.85, 1.05), 0.08);
                if tool == Strings {
                    self.add(Strings, note + up + 12.0, wait, len * beat * 0.92, g * 0.55, -0.15);
                } else if matches!(tool, Thumb | Chime) && len >= 2.0 && rng.f() < 0.4 {
                    // 长音后面轻轻应一声
                    self.add(tool, note + up + 12.0, wait + beat, 0.5, g * 0.30, -0.4);
                }
            }
        }
        if d.beat > 0.0 {
            let g = d.beat;
            if sc.bpm > 110.0 {
                let hits: &[(f32, f32, f32)] = match (last, self.bar % 2) {
                    (true, _) => &[(0.0, 58.0, 0.42), (1.0, 72.0, 0.26), (2.0, 82.0, 0.28), (2.5, 82.0, 0.30), (3.0, 96.0, 0.33), (3.25, 96.0, 0.28), (3.5, 96.0, 0.36), (3.75, 96.0, 0.30)],
                    (_, 0) => &[(0.0, 58.0, 0.42), (1.5, 58.0, 0.28), (2.0, 82.0, 0.26), (3.0, 58.0, 0.34)],
                    _ => &[(0.0, 58.0, 0.42), (0.75, 82.0, 0.18), (1.5, 58.0, 0.30), (2.0, 82.0, 0.26), (3.0, 58.0, 0.30), (3.5, 82.0, 0.22)],
                };
                for (at, f, v) in hits {
                    self.add(Drum, 69.0 + 12.0 * (f / 440.0f32).log2(), at * beat, 0.5, v * g, if *f > 60.0 { 0.35 } else { -0.05 });
                }
                for i in 0..16 {
                    self.add(Tick, 60.0, i as f32 * beat * 0.25, 0.1, g * if i % 4 == 2 { 0.10 } else { 0.04 }, 0.4);
                }
            } else {
                for (at, f, v) in [(0.0, 58.0, 0.30), (2.5, 58.0, 0.17)] {
                    self.add(Drum, 69.0 + 12.0 * (f / 440.0f32).log2(), at * beat, 0.5, v * g, 0.0);
                }
                for i in 0..sc.beats * 2 {
                    self.add(Tick, 60.0, i as f32 * beat * 0.5 + rng.r(0.0, 0.01), 0.1, g * if i % 2 == 1 { 0.11 } else { 0.05 }, -0.4);
                }
            }
        }
        self.left += long;
        self.bar += 1;
        if last {
            self.bar = 0;
            self.form += 1;
            if self.form == sc.form.len() {
                // 走完一遍，歇一歇，留给风声和鸟叫
                self.form = if sc.bpm > 110.0 { 1 } else { 0 };
                self.left += rng.r(sc.rest.0, sc.rest.1);
            }
        }
    }
}
pub(super) struct Music {
    decks: Vec<Deck>,
    now: Tune,
    /// 完成曲单独放，不受换曲影响
    sting: Vec<Tone>,
    /// 危险过去时留下的那个和弦，和它有多响
    tail: Vec<Tone>,
    ease: Glide,
    /// 完成曲响的时候把音乐压低
    duck: Glide,
    quiet: f32,
}
/// 短曲都写在 D 大调上。放哪首曲子的时候，要挪几个半音才合得上：
/// 小调的曲子挪到和它同一组音的大调去
fn shift(t: Tune) -> f32 {
    match t {
        Tune::Birch | Tune::Marsh => 5.0,
        Tune::Night => -2.0,
        Tune::Danger => 1.0,
        Tune::Quiet | Tune::Calm | Tune::Peak | Tune::Sand | Tune::Ending => 0.0,
    }
}
/// 短曲里的一个音，放在这首曲子里该是哪个音
fn blend(t: Tune, n: f32) -> f32 {
    // 赤砂的音阶也从 D 起，只是有三个音低半格，跟着弯下去
    let bent = t == Tune::Sand && matches!((n as i32).rem_euclid(12), 1 | 4 | 11);
    n + shift(t) - bent as u8 as f32
}
/// 危险前面垫的几下鼓，挤在这么多秒里
const PICK: f32 = 0.16;
fn slot(t: Tune) -> Option<usize> {
    match t {
        Tune::Quiet => None,
        Tune::Calm => Some(0),
        Tune::Night => Some(1),
        Tune::Danger => Some(2),
        Tune::Ending => Some(3),
        Tune::Birch => Some(4),
        Tune::Peak => Some(5),
        Tune::Sand => Some(6),
        Tune::Marsh => Some(7),
    }
}
impl Music {
    pub fn new() -> Music {
        const ALL: [&Score; 8] = [&CALM, &NIGHT, &DANGER, &ENDING, &BIRCH, &PEAK, &SAND, &MARSH];
        Music { decks: ALL.into_iter().map(Deck::new).collect(), now: Tune::Quiet, sting: vec![], tail: vec![], ease: Glide { now: 1.0, to: 1.0 }, duck: Glide { now: 1.0, to: 1.0 }, quiet: 0.0 }
    }
    pub fn switch(&mut self, to: Tune) {
        if to == self.now {
            return;
        }
        // 等旧曲子走到小节线再起新的；危险来了不等
        let mut wait = 0.0f32;
        if let Some(i) = slot(self.now) {
            let d = &mut self.decks[i];
            d.gain.to = 0.0;
            d.going = false;
            d.out = None;
            let beat = 60.0 / d.score.bpm;
            wait = d.left.clamp(0.0, beat * d.score.beats as f32);
            if to == Tune::Danger {
                // 踩着旧曲子的半拍进来，留得下几声垫鼓就行，不等小节线
                let grid = if beat > 0.8 { beat / 4.0 } else { beat / 2.0 };
                wait = if d.tones.is_empty() { PICK } else { d.left.rem_euclid(grid) };
                wait += if wait < PICK { grid } else { 0.0 };
                // 旧曲子排好还没响的音不要了，两首的调合不到一起
                d.tones.retain(|t| t.t > -wait);
                d.out = Some(0.5);
            } else if self.now == Tune::Danger {
                // 等这一拍落下，鼓停住，留一个悬着的和弦，哪首曲子都接得上
                let at = d.left.rem_euclid(beat);
                d.tones.retain(|t| t.t > -at);
                d.out = Some(0.7);
                wait = at + 2.8;
                self.tail.clear();
                self.ease = Glide { now: 1.0, to: 1.0 };
                for (tool, note, len, gain, pan) in [(Drum, "A1", 0.5, 0.30, 0.0), (Bass, "G2", 3.0, 0.17, 0.0), (Strings, "G3", 2.6, 0.085, -0.4), (Strings, "D4", 3.0, 0.085, 0.4), (Pad, "D4", 3.4, 0.055, -0.3), (Pad, "G4", 3.4, 0.050, 0.3), (Pad, "A4", 3.8, 0.050, 0.0)] {
                    self.tail.push(Tone::new(tool, hz(pitch(note).unwrap()), at, len, gain, pan));
                }
            }
            // 没走完的那一小节，回来时重新走
        }
        if to == Tune::Ending {
            wait = 0.0;
        }
        if to == Tune::Danger {
            self.ease.to = 0.0;
        }
        if let Some(i) = slot(to) {
            let d = &mut self.decks[i];
            d.out = None;
            // 还在淡出就被叫回来：接着放，不从头
            if d.gain.now < 0.05 {
                d.tones.clear();
                d.gain.now = if to == Tune::Danger { 0.5 } else { 0.0 };
                d.bar = 0;
                if to == Tune::Danger || to == Tune::Ending {
                    d.form = 0;
                }
                d.left = wait;
                if to == Tune::Danger && wait > 0.0 {
                    // 三下越敲越重的鼓，把第一拍引出来
                    for (k, g) in [(1.0, 0.16), (0.62, 0.24), (0.30, 0.34)] {
                        let at = wait * (1.0 - k);
                        d.add(Drum, 45.0 + 6.0 * (1.0 - k), at, 0.3, g, 0.2);
                        d.add(Pulse, 43.0, at, 0.10, g * 0.9, 0.0);
                    }
                }
            } else {
                d.left = d.left.clamp(0.0, 60.0 / d.score.bpm * d.score.beats as f32);
            }
            d.gain.to = 1.0;
            d.going = true;
        }
        self.now = to;
    }
    /// 放一句短曲，原来那句没放完就换掉
    pub fn sting(&mut self, k: Sting) {
        self.sting.clear();
        let (score, quiet) = k.score();
        // 雷不讲调子；灯亮以后接的就是结局，本来就合
        let free = matches!(k, Sting::Bolt | Sting::Light);
        let (now, up) = (self.now, self.up());
        for (tool, gain, line) in score {
            let mut w = line.split_whitespace();
            let mut n = 0;
            while let (Some(at), Some(len), Some(note)) = (w.next(), w.next(), w.next()) {
                let (Ok(at), Ok(len), Some(f)) = (at.parse::<f32>(), len.parse::<f32>(), pitch(note)) else { continue };
                let pan = if matches!(tool, Bass | Drum | Pulse) { 0.0 } else { [-0.3, 0.1, 0.3, -0.1][n % 4] };
                self.sting.push(Tone::new(*tool, hz(if free || *tool == Drum { f } else { blend(now, f) + up }), at, len, *gain, pan));
                n += 1;
            }
        }
        self.quiet = quiet;
    }
    /// 正在放的这一段整体升了几个半音
    fn up(&self) -> f32 {
        let Some(d) = slot(self.now).map(|i| &self.decks[i]) else { return 0.0 };
        // 刚排完一段的最后一小节，form 已经指到下一段了
        let k = if d.bar == 0 { (d.form + d.score.form.len() - 1) % d.score.form.len() } else { d.form };
        if d.tones.is_empty() { 0.0 } else { d.score.form[k].up }
    }
    /// 每 256 个采样调用一次：排下一小节，收掉响完的音
    pub fn tick(&mut self, secs: f32, rng: &mut Rng) {
        self.quiet -= secs;
        self.duck.to = if self.quiet > 0.0 { 0.30 } else { 1.0 };
        self.sting.retain(|t| !t.over());
        self.tail.retain(|t| !t.over());
        for d in &mut self.decks {
            if d.going {
                d.left -= secs;
                if d.left <= 0.0 {
                    d.play_bar(rng);
                }
            } else if d.gain.now < 1e-3 {
                d.tones.clear();
                d.left = 0.0;
            }
            d.tones.retain(|t| !t.over());
        }
    }
    /// 返回左右声道和送去混响的量
    pub fn next(&mut self, bank: Option<&Bank>, rng: &mut Rng, dt: f32) -> ([f32; 2], f32) {
        let (mut o, mut wet) = ([0.0; 2], 0.0);
        // 让得快，回来得慢：完成的那句余音里，音乐一点点浮上来
        let duck = self.duck.go(if self.duck.to < self.duck.now { 0.12 } else { 0.9 }, dt);
        for d in &mut self.decks {
            let secs = if d.gain.to > d.gain.now { d.score.fade.0 } else { d.out.unwrap_or(d.score.fade.1) } * 0.4;
            let g = d.gain.go(secs, dt) * d.score.gain * duck;
            for t in &mut d.tones {
                let s = t.next(bank, rng, dt) * g;
                if s != 0.0 {
                    let p = spread(t.pan);
                    (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
                    wet += s * if matches!(t.tool, Bass | Pulse | Drum) { 0.08 } else { 0.34 };
                }
            }
        }
        let ease = self.ease.go(0.15, dt) * duck * DANGER.gain;
        for t in &mut self.tail {
            let s = t.next(bank, rng, dt) * ease;
            let p = spread(t.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
            wet += s * 0.34;
        }
        for t in &mut self.sting {
            let s = t.next(bank, rng, dt) * 0.75;
            let p = spread(t.pan);
            (o[0], o[1]) = (o[0] + s * p[0], o[1] + s * p[1]);
            wet += s * 0.3;
        }
        (o, wet)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 谱子写错一拍，后面就全错位了
    #[test]
    fn scores_add_up() {
        for (name, s) in [("平静", &CALM), ("夜晚", &NIGHT), ("危险", &DANGER), ("结局", &ENDING)] {
            for (i, p) in s.parts.iter().enumerate() {
                let r = read(p);
                let w: Vec<&str> = p.lead.split_whitespace().collect();
                let beats: f32 = w.chunks(2).map(|c| c[1].parse::<f32>().unwrap()).sum();
                assert_eq!(beats, (r.bars.len() * s.beats) as f32, "{name}第 {i} 段的旋律和小节数对不上");
                assert!(r.bars.iter().all(|b| b.1.len() == 4), "{name}第 {i} 段有和弦缺音");
                assert!(w.chunks(2).all(|c| c[0] == "-" || pitch(c[0]).is_some()), "{name}第 {i} 段有不认识的音名");
            }
            assert!(s.form.iter().all(|d| d.part < s.parts.len()));
        }
    }
    /// 短曲挪过调以后，绝大多数音都是正在放的曲子里有的；不挪就对不上
    #[test]
    fn stings_fit_the_tune() {
        let class = |n: f32| (n as i32).rem_euclid(12) as usize;
        for (t, s) in [(Tune::Calm, &CALM), (Tune::Birch, &BIRCH), (Tune::Peak, &PEAK), (Tune::Sand, &SAND), (Tune::Marsh, &MARSH), (Tune::Night, &NIGHT), (Tune::Danger, &DANGER)] {
            let mut has = [false; 12];
            for r in s.parts.iter().map(read) {
                r.bars.iter().flat_map(|b| b.1.iter().chain([&b.0])).chain(r.lead.iter().map(|l| &l.2)).for_each(|n| has[class(*n)] = true);
            }
            let fit = |to: &dyn Fn(f32) -> f32| {
                let (mut n, mut good) = (0, 0);
                for k in Sting::ALL.into_iter().filter(|k| !matches!(k, Sting::Bolt | Sting::Light)) {
                    for (tool, _, line) in k.score().0 {
                        for p in line.split_whitespace().filter_map(|w| pitch_like(w)).filter(|_| *tool != Drum) {
                            (n, good) = (n + 1, good + has[class(to(p))] as usize);
                        }
                    }
                }
                good as f32 / n as f32
            };
            let (new, old) = (fit(&|p| blend(t, p)), fit(&|p| p));
            println!("{t:?} 挪过合得上 {:.0}%，不挪 {:.0}%", new * 100.0, old * 100.0);
            assert!(new >= old && new > 0.95, "{t:?}");
        }
    }
    fn pitch_like(w: &str) -> Option<f32> {
        w.as_bytes()[0].is_ascii_uppercase().then(|| pitch(w)).flatten()
    }
    /// 每件乐器的录音和合成的差不多响，曲子里谁主谁次不变
    #[test]
    fn takes_are_as_loud_as_before() {
        let b = super::super::bank::get();
        for (tool, notes, len) in [(Thumb, "D4 A4 D5 F#5 D6", 0.5), (Chime, "A4 D5 F#5 A5 D6", 0.5), (Flute, "A4 D5 F#5 A5 D6", 1.0), (Strings, "D4 F#4 A4 D5 B5", 2.0), (Pad, "A3 D4 F#4 A4 D5", 3.0), (Bass, "E2 G2 A2 D3 E3", 2.0), (Pulse, "C2 G2 B2 C3 D3", 0.2), (Horn, "A3 D4 F#4 A4 D5", 1.0), (Drum, "A1 A#1 C2 E2 F#2", 0.5), (Tick, "C4", 0.1)] {
            for note in notes.split_whitespace() {
                // 最响的 0.15 秒
                let [made, real] = [None, b].map(|b| {
                    let (mut t, mut rng) = (Tone::new(tool, hz(pitch(note).unwrap()), 0.0, len, 1.0, 0.0), Rng::new(3));
                    let v: Vec<f32> = (0..96000).map(|_| t.next(b, &mut rng, 1.0 / 48000.0)).collect();
                    v.chunks(7200).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / 7200.0).sqrt()).fold(0.0, f32::max)
                });
                let name = tool.real().0;
                assert!((0.5..1.7).contains(&(real / made)), "{name} {note}：合成 {made:.3}，录音 {real:.3}");
            }
        }
    }
}
