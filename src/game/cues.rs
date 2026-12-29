//! 提示音：玩法只说“出了什么事”，听起来怎样都写在这里，归表现路线调。
//! 身上的状况（咳嗽、磕牙、触电……）的声音也在这里，主角和村民共用。
//! 跟着动作走的声音（脚步、用力）在 scene.rs，物理自己发出的声音在引擎的 fx.rs。
use engine::base::math::*;
use engine::view::audio::{Audio, Crunch, Knock, Puff, Stuff, Voice};
use engine::view::fx::Effects;

use super::Game;
use crate::hero::{Beat, Deed};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Cue {
    /// 完成了任务或实验
    Done,
    /// 锤子落空
    Miss,
    /// 摆下一件东西
    Place,
    /// 这里挖不动
    Blocked,
    /// 砸开冰面
    Ice,
    /// 挖土、填土
    Dig,
    /// 拿起东西
    Grab,
    /// 砍断绳子、撕开布
    Snap,
    /// 铁生打灯座的第几锤
    Clang(usize),
    /// 船靠岸：敲一下船钟，船身碰上栈桥，跳板落在桥上
    Bell,
    Moor,
    Plank,
    /// 从路碑走到了另一处
    Travel,
    /// 隔空手：伸出去、松开、转一格、粘上
    Reach,
    Let,
    Turn,
    Join,
    /// 抓着崖壁往下蹭，多猛（0 到 1）
    Skid(f32),
}
impl Game {
    /// 船边的木头、铁件碰一下
    pub(super) fn thud(&self, stuff: Stuff, size: f32, gain: f32, wait: f32) {
        let e = self.dockside();
        // 离得不远才听得见，近处也不会太响
        let near = (e.near * 9.0).min(1.0);
        self.audio.knock(Knock { stuff, size, hard: 0.6, gain: gain * near, pan: e.pan, far: e.far * 0.4, wait });
    }
    /// 镜头跟前的一声碰响
    pub(super) fn knock_near(&self, stuff: Stuff, size: f32, gain: f32, wait: f32) {
        self.audio.knock(Knock { stuff, size, hard: 0.6, gain, pan: 0.0, far: 3.0, wait });
    }
    /// 远处海上的一声船钟
    pub(super) fn far_bell(&self) {
        for (freq, decay, gain) in [(784.0, 1.7, 0.050), (1866.0, 0.7, 0.014), (392.0, 2.0, 0.030)] {
            self.audio.play(Voice { freq, noise: 0.0, decay, gain, pan: -0.15 });
        }
    }
    pub(super) fn cue(&self, c: Cue) {
        let au = &self.audio;
        let knock = |stuff, size, hard, gain, wait| au.knock(Knock { stuff, size, hard, gain, pan: 0.0, far: 0.6, wait });
        let crunch = |freq, grains, time, gain| au.crunch(Crunch { freq, grains, time, gain, pan: 0.0, far: 0.6, wait: 0.0 });
        match c {
            Cue::Done => au.done(),
            Cue::Skid(k) => au.puff(Puff { from: 700.0 + 900.0 * k, to: 420.0, time: 0.12, peak: 0.25, gain: 0.10 + 0.22 * k, pan: 0.0, wait: 0.0, throat: None }),
            Cue::Miss => au.puff(Puff { from: 900.0, to: 380.0, time: 0.14, peak: 0.25, gain: 0.16, pan: 0.0, wait: 0.0, throat: None }),
            // 先碰到，再坐稳
            Cue::Place => {
                knock(Stuff::Wood, 0.40, 0.5, 0.34, 0.0);
                knock(Stuff::Brick, 0.30, 0.6, 0.16, 0.045);
            }
            Cue::Blocked => {
                knock(Stuff::Stone, 0.30, 0.9, 0.34, 0.0);
                knock(Stuff::Metal, 0.12, 0.4, 0.07, 0.0);
            }
            Cue::Snap => {
                knock(Stuff::Wood, 0.18, 0.9, 0.26, 0.0);
                au.puff(Puff { from: 1500.0, to: 500.0, time: 0.10, peak: 0.2, gain: 0.14, pan: 0.0, wait: 0.0, throat: None });
            }
            Cue::Ice => {
                knock(Stuff::Ice, 0.7, 1.0, 0.45, 0.0);
                crunch(3600.0, 380.0, 0.30, 0.30);
            }
            Cue::Dig => {
                knock(Stuff::Grain, 0.40, 0.7, 0.40, 0.0);
                crunch(850.0, 900.0, 0.24, 0.34);
            }
            Cue::Grab => knock(Stuff::Brick, 0.16, 0.5, 0.16, 0.0),
            // 红铁软，一锤比一锤硬，声音也一锤比一锤亮
            Cue::Clang(n) => {
                let k = n as f32;
                knock(Stuff::Metal, 0.62 - 0.12 * k, 0.75 + 0.1 * k, 0.55, 0.0);
                knock(Stuff::Metal, 0.30, 1.0, 0.16, 0.012);
                crunch(4200.0, 500.0, 0.25, 0.16);
            }
            Cue::Bell => {
                let e = self.dockside();
                let near = (e.near * 20.0).min(1.0);
                for (freq, decay, gain) in [(1046.0, 1.5, 0.075), (2093.0 * 1.19, 0.7, 0.030), (523.0, 1.9, 0.040)] {
                    au.play(Voice { freq, noise: 0.0, decay, gain: gain * near, pan: e.pan });
                }
                self.thud(Stuff::Metal, 0.25, 0.12, 0.0);
            }
            Cue::Moor => {
                self.thud(Stuff::Wood, 0.95, 0.55, 0.0);
                self.thud(Stuff::Wood, 0.70, 0.25, 0.22);
            }
            Cue::Plank => {
                self.thud(Stuff::Wood, 0.55, 0.45, 0.0);
                self.thud(Stuff::Wood, 0.45, 0.18, 0.13);
            }
            Cue::Reach => {
                for (freq, gain, pan) in [(440.0, 0.06, -0.1), (659.3, 0.05, 0.1)] {
                    au.play(Voice { freq, noise: 0.04, decay: 0.22, gain, pan });
                }
                au.puff(Puff { from: 500.0, to: 1100.0, time: 0.22, peak: 0.5, gain: 0.08, pan: 0.0, wait: 0.0, throat: None });
            }
            Cue::Let => {
                au.play(Voice { freq: 330.0, noise: 0.04, decay: 0.18, gain: 0.06, pan: 0.0 });
                au.puff(Puff { from: 900.0, to: 400.0, time: 0.16, peak: 0.3, gain: 0.06, pan: 0.0, wait: 0.0, throat: None });
            }
            Cue::Turn => knock(Stuff::Wood, 0.14, 0.8, 0.12, 0.0),
            // 先啪地贴上，再亮一声
            Cue::Join => {
                knock(Stuff::Wood, 0.35, 0.3, 0.30, 0.0);
                for (freq, decay, gain) in [(587.3, 0.35, 0.07), (880.0, 0.45, 0.07)] {
                    au.play(Voice { freq, noise: 0.02, decay, gain, pan: 0.0 });
                }
            }
            // 三个越来越高的音，像石碑醒过来
            Cue::Travel => {
                for (i, freq) in [293.7, 440.0, 587.3].into_iter().enumerate() {
                    au.play(Voice { freq, noise: 0.05, decay: 0.45 + 0.1 * i as f32, gain: 0.11, pan: 0.3 * (i as f32 - 1.0) });
                }
                au.puff(Puff { from: 300.0, to: 1300.0, time: 0.9, peak: 0.6, gain: 0.14, pan: 0.0, wait: 0.0, throat: None });
            }
        }
    }
}

/// 从耳朵听过去：剩多响、偏左还是偏右、多远
#[derive(Clone, Copy)]
pub(super) struct Ear {
    pub near: f32,
    pub pan: f32,
    pub far: f32,
}
impl Ear {
    pub fn of(p: Vec3, eye: Vec3, right: Vec3) -> Ear {
        let (d, l) = (p - eye, p.distance(eye));
        Ear { near: 1.0 / (1.0 + l * l * 0.04), pan: d.dot(right) / (l + 1.0), far: l }
    }
}
/// 谁在出声：听起来多远，嗓子高还是低（1 是主角）
#[derive(Clone, Copy)]
pub(super) struct Voicing {
    pub ear: Ear,
    pub pitch: f32,
}
/// 身上的状况带来的声音，和从嘴里、身上冒出来的那一口气
pub(super) fn ailment(fx: &mut Effects, au: &Audio, b: Beat, (mouth, ahead): (Vec3, Vec3), who: Voicing) {
    let Ear { near, pan, far } = who.ear;
    let tune = fx.roll(0.93, 1.08);
    let breath = |from: f32, to: f32, time, peak, gain: f32, wait, throat| {
        let k = who.pitch * tune;
        au.puff(Puff { from: from * k, to: to * k, time, peak, gain: gain * near, pan, wait, throat: Some(throat) });
    };
    let knock = |stuff, size, hard, gain: f32, wait| au.knock(Knock { stuff, size, hard, gain: gain * near, pan, far, wait });
    let crunch = |freq, grains, time, gain: f32| au.crunch(Crunch { freq, grains, time, gain: gain * near, pan, far, wait: 0.0 });
    match b {
        // 咳：先是一下爆开的气，嗓子跟着哑哑地响一声
        Beat::Cough { hard } => {
            breath(230.0, 125.0, 0.17, 0.10, 0.34 * hard, 0.0, 0.45);
            crunch(1500.0, 2600.0, 0.07, 0.20 * hard);
            fx.wisp(mouth, 0.045, ahead * 0.9 + Vec3::Y * 0.1, 0.30, 0.20 * hard, 0.9);
        }
        // 积木牙齿磕得哒哒响，呼出一口白气
        Beat::Shiver { cold } => {
            for i in 0..6 {
                knock(Stuff::Brick, 0.07 + 0.01 * (i % 2) as f32, 0.5, 0.17 * cold, i as f32 * 0.068);
            }
            breath(210.0, 160.0, 0.42, 0.3, 0.12 * cold, 0.40, 0.20);
            fx.wisp(mouth, 0.05, ahead * 0.45 + Vec3::Y * 0.15, 0.96, 0.24 * cold, 1.3);
        }
        Beat::Drip => {
            let freq = fx.roll(1100.0, 2100.0);
            au.play(Voice { freq, noise: 0.05, decay: 0.022, gain: 0.055 * near, pan });
        }
        Beat::Zap { hard } => {
            crunch(fx.roll(3200.0, 6200.0), 460.0, 0.07, 0.24 * hard);
            au.play(Voice { freq: 100.0, noise: 0.35, decay: 0.05, gain: 0.16 * hard * near, pan });
        }
        Beat::Pant { hot } => {
            breath(900.0, 700.0, 0.34, 0.45, 0.20 * hot, 0.0, 0.04);
            breath(260.0, 190.0, 0.42, 0.25, 0.24 * hot, 0.44, 0.12);
        }
        Beat::Ouch => {
            breath(250.0, 330.0, 0.13, 0.35, 0.20, 0.0, 0.80);
            breath(330.0, 205.0, 0.24, 0.15, 0.20, 0.13, 0.80);
            crunch(1400.0, 1800.0, 0.35, 0.22);
        }
        Beat::Doused => {
            crunch(5200.0, 5200.0, 0.75, 0.30);
            for i in 0..7 {
                let j = vec3(fx.roll(-0.2, 0.2), -0.25 - 0.13 * i as f32, fx.roll(-0.2, 0.2));
                fx.wisp(mouth + j, 0.12, vec3(j.x, 0.9, j.z), 0.93, 0.26, 1.5);
            }
        }
        // 抽一口冷气，再闷哼一声
        Beat::Wince { hard } => {
            breath(1500.0, 2100.0, 0.11, 0.6, 0.12 + 0.10 * hard, 0.0, 0.02);
            breath(215.0, 150.0, 0.22, 0.18, 0.18 + 0.16 * hard, 0.10, 0.70);
        }
        // 只有自己听得见的心跳：咚、咚
        Beat::Heart { hard } if far < 1.0 => {
            for (wait, k, freq) in [(0.0, 1.0, 62.0), (0.17, 0.7, 54.0)] {
                au.puff(Puff { from: freq * 1.5, to: freq, time: 0.12, peak: 0.12, gain: 0.34 * k * hard, pan: 0.0, wait, throat: Some(0.0) });
            }
        }
        Beat::Fall => {
            knock(Stuff::Soft, 0.8, 0.6, 0.55, 0.0);
            knock(Stuff::Brick, 0.45, 0.5, 0.34, 0.03);
            knock(Stuff::Brick, 0.25, 0.4, 0.18, 0.13);
            for i in 0..4 {
                let a = i as f32 * 1.6;
                fx.wisp(mouth + vec3(a.cos() * 0.3, 0.05, a.sin() * 0.3), 0.10, vec3(a.cos() * 0.5, 0.25, a.sin() * 0.5), 0.55, 0.20, 0.9);
            }
        }
        // 猛吸一口气，再慢慢吐出来
        Beat::Wake => {
            breath(500.0, 1100.0, 0.55, 0.75, 0.22, 0.25, 0.04);
            breath(230.0, 150.0, 0.70, 0.2, 0.18, 1.0, 0.25);
        }
        Beat::Chore { deed, part } => match (deed, part) {
            (Deed::Pick, _) => {
                knock(Stuff::Brick, 0.13, 0.5, 0.20, 0.0);
                crunch(2300.0, 700.0, 0.09, 0.12);
            }
            // 掀开包盖，再落进去、扣上
            (Deed::Bag, 0) => crunch(1700.0, 1500.0, 0.16, 0.14),
            (Deed::Bag, _) => {
                knock(Stuff::Soft, 0.35, 0.4, 0.34, 0.0);
                crunch(1100.0, 1100.0, 0.12, 0.14);
                knock(Stuff::Metal, 0.06, 0.5, 0.05, 0.16);
            }
            (Deed::Lash, 0) => {
                crunch(620.0, 240.0, 0.24, 0.30);
                knock(Stuff::Wood, 0.16, 0.8, 0.24, 0.10);
                breath(190.0, 165.0, 0.16, 0.2, 0.12, 0.0, 0.45);
            }
            (Deed::Lash, _) => crunch(900.0, 420.0, 0.17, 0.17),
            (Deed::Eat, _) => {
                crunch(1500.0, 420.0, 0.13, 0.34);
                for i in 1..4 {
                    knock(Stuff::Soft, 0.12, 0.3, 0.10, 0.18 + 0.19 * i as f32);
                }
            }
            (Deed::Drink, 0) => {
                crunch(1900.0, 420.0, 0.22, 0.20);
                (0..3).for_each(|_| fx.drip(mouth - Vec3::Y * 0.35 + ahead * 0.12, ahead * 0.3));
            }
            (Deed::Drink, _) => breath(170.0, 300.0, 0.09, 0.5, 0.24, 0.0, 0.12),
            (Deed::Rest, 0) => {
                knock(Stuff::Soft, 0.6, 0.3, 0.36, 0.0);
                crunch(1300.0, 1500.0, 0.18, 0.10);
            }
            (Deed::Rest, _) => breath(330.0, 170.0, 0.85, 0.25, 0.15, 0.0, 0.10),
            (Deed::Talk | Deed::Wave | Deed::Cheer, _) => {}
        },
        _ => {}
    }
}
