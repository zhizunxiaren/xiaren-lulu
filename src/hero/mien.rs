//! 脸上的神气，和受惊时身子的反应。游戏只说现在是哪种，怎么变过去都在这里。
use super::{ease, smooth};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mien {
    /// 平常：嘴角微微翘着
    #[default]
    Calm,
    /// 干活：眉毛压着，嘴抿直
    Work,
    /// 高兴：眼睛弯着，嘴张开笑
    Glad,
    /// 吓着了：眉毛挑高，眼睛瞪圆，嘴张着
    Fright,
    /// 发愁：眉头往上皱，嘴角往下
    Worry,
}
/// 画出来的脸
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Face {
    /// 眼睛睁多大，1 是平常
    pub eye: f32,
    /// 眉毛压下来、眉心皱着
    pub frown: f32,
    /// 眉毛挑起来
    pub brow: f32,
    /// 眉心往上抬，发愁的样子
    pub plead: f32,
    /// 嘴角：1 是笑，-1 是往下撇
    pub smile: f32,
    /// 嘴张开多少
    pub open: f32,
}
#[derive(Default)]
pub struct Mood {
    pub mien: Mien,
    /// 正说着话，嘴跟着动
    pub talking: bool,
    /// 吓得缩着身子的程度，由游戏给；跑着时是举着手
    pub fear: f32,
    pub(super) face: Face,
    /// 猛地一惊过去多久了
    jolt: f32,
    was: bool,
    afraid: f32,
}
impl Mood {
    pub(super) fn new() -> Mood {
        Mood { face: Face { eye: 1.0, smile: 0.5, ..Default::default() }, jolt: 9.0, ..Default::default() }
    }
    pub(super) fn update(&mut self, dt: f32, time: f32) {
        self.jolt += dt;
        let scared = self.mien == Mien::Fright;
        if scared && !self.was {
            self.jolt = 0.0;
        }
        self.was = scared;
        let quick = if self.fear > self.afraid { 16.0 } else { 4.0 };
        ease(&mut self.afraid, self.fear, quick, dt);
        let f = |eye, frown, brow, plead, smile, open| Face { eye, frown, brow, plead, smile, open };
        let to = match self.mien {
            Mien::Calm => f(1.0, 0.0, 0.0, 0.0, 0.5, 0.0),
            Mien::Work => f(0.9, 0.45, 0.0, 0.0, 0.1, 0.0),
            Mien::Glad => f(0.62, 0.0, 0.7, 0.0, 1.0, 0.45),
            Mien::Fright => f(1.5, 0.0, 1.0, 0.7, -0.5, 0.75),
            Mien::Worry => f(1.0, 0.0, 0.2, 1.0, -0.7, 0.0),
        };
        // 一个字一个字地开合，偶尔停一下换气
        let talk = if self.talking { ((time * 13.0).sin().abs() * (0.6 + 0.4 * (time * 3.1).sin()) - 0.12).max(0.0) } else { 0.0 };
        let k = if scared { 26.0 } else { 8.0 };
        let c = &mut self.face;
        for (a, b) in [(&mut c.eye, to.eye), (&mut c.frown, to.frown), (&mut c.brow, to.brow), (&mut c.plead, to.plead), (&mut c.smile, to.smile)] {
            ease(a, b, k, dt);
        }
        ease(&mut c.open, to.open.max(talk), 28.0, dt);
    }
    /// 一惊：往上一缩再落回来
    pub(super) fn start(&self) -> f32 {
        smooth(0.0, 0.05, self.jolt) * (1.0 - smooth(0.12, 0.42, self.jolt))
    }
    pub(super) fn afraid(&self) -> f32 {
        self.afraid
    }
}
