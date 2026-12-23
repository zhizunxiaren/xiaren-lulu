//! 提示音：玩法只说“出了什么事”，听起来怎样都写在这里，归表现路线调。
//! 跟着动作走的声音（脚步、用力）在 scene.rs，物理自己发出的声音在引擎的 fx.rs。
use engine::view::audio::Voice;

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
    /// 从路碑走到了另一处
    Travel,
}
impl Game {
    pub(super) fn cue(&self, c: Cue) {
        // 每一层：频率、噪声占比、衰减、音量
        let layers: &[(f32, f32, f32, f32)] = match c {
            Cue::Done => &[(660.0, 0.0, 0.35, 0.22), (990.0, 0.0, 0.35, 0.18)],
            Cue::Miss => &[(600.0, 1.0, 0.06, 0.2)],
            Cue::Place => &[(220.0, 0.7, 0.05, 0.4)],
            Cue::Blocked => &[(900.0, 0.6, 0.04, 0.3)],
            Cue::Ice => &[(1800.0, 0.8, 0.10, 0.4)],
            Cue::Dig => &[(180.0, 1.0, 0.09, 0.45)],
            Cue::Grab => &[(320.0, 0.9, 0.03, 0.2)],
            Cue::Travel => &[(330.0, 0.1, 0.5, 0.2)],
        };
        for (freq, noise, decay, gain) in layers {
            self.audio.play(Voice { freq: *freq, noise: *noise, decay: *decay, gain: *gain, pan: 0.0 });
        }
    }
}
