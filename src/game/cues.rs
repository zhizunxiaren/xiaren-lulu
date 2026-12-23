//! 提示音：玩法只说“出了什么事”，听起来怎样都写在这里，归表现路线调。
//! 跟着动作走的声音（脚步、用力）在 scene.rs，物理自己发出的声音在引擎的 fx.rs。
use engine::view::audio::{Crunch, Knock, Puff, Stuff, Voice};

use super::Game;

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
    /// 从路碑走到了另一处
    Travel,
}
impl Game {
    pub(super) fn cue(&self, c: Cue) {
        let au = &self.audio;
        let knock = |stuff, size, hard, gain, wait| au.knock(Knock { stuff, size, hard, gain, pan: 0.0, far: 0.6, wait });
        let crunch = |freq, grains, time, gain| au.crunch(Crunch { freq, grains, time, gain, pan: 0.0, far: 0.6, wait: 0.0 });
        match c {
            Cue::Done => au.done(),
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
