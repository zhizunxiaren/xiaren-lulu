//! 手里东西的分量带给身子的感觉：拿起来、放下去时身子跟着东西弯，重的起得慢，扔出去以后收势。
//! 只改画出来的身体。东西什么时候到手、什么时候出手由玩法定，这里从不让操作等动作。
use super::{ease, mix, smooth};
use engine::base::math::*;

/// 东西整个有多大：中心、朝向、半边长
pub type Girth = (Vec3, Quat, Vec3);

pub struct Heft {
    /// 刚放手、手还扶着送到地上的那件，由游戏每帧告诉
    pub lay: Option<Girth>,
    /// 手搭在送下去的那件上的程度，它最后在哪
    pub(super) tend: f32,
    pub(super) rest: Girth,
    /// 弯下去多少 0..1
    pub(super) stoop: f32,
    /// 手里的东西有多吃力 0..1，放下后慢慢松
    pub(super) load: f32,
    /// 扔出去的那件有多重，扔出去多久了
    pub(super) thrown: f32,
    pub(super) toss: f32,
    /// 抱着重东西走时左右摇
    pub(super) sway: f32,
}
/// 多重算多吃力：两公斤以内不费劲，七十公斤顶到头
pub(super) fn effort(kg: f32) -> f32 {
    ((kg - 2.0) / 68.0).clamp(0.0, 1.0).sqrt()
}
/// 一只手就扔得出去的
pub(super) fn light(kg: f32) -> f32 {
    1.0 - smooth(2.0, 4.0, kg)
}
/// 这一刻身子怎么配合
#[derive(Clone, Copy, Default)]
pub(super) struct Toil {
    pub lean: f32,
    pub sink: f32,
    pub twist: f32,
    /// 胯往后撤，头往下看
    pub back: f32,
    pub nod: f32,
    pub roll: f32,
}
impl Heft {
    pub(super) fn new() -> Heft {
        Heft { lay: None, tend: 0.0, rest: (Vec3::ZERO, Quat::IDENTITY, Vec3::splat(0.1)), stoop: 0.0, load: 0.0, thrown: 0.0, toss: 9.0, sway: 0.0 }
    }
    pub(super) fn throw(&mut self, kg: f32) {
        (self.thrown, self.toss, self.lay, self.tend) = (kg, 0.0, None, 0.0);
    }
    /// 扔完收势有多长
    pub(super) fn follow(&self) -> f32 {
        mix(0.42, 0.75, effort(self.thrown))
    }
    /// grip 是手里抓着的，kg 是它多重，heave 是抓住多久了，stride 是右腿往前摆的程度
    pub(super) fn update(&mut self, grip: Option<Girth>, kg: f32, heave: f32, feet: Vec3, stride: f32, dt: f32) {
        self.toss += dt;
        let holds = kg > 0.0;
        if holds {
            (self.lay, self.load) = (None, effort(kg));
        } else {
            ease(&mut self.load, 0.0, 5.0, dt);
        }
        if let Some(g) = self.lay {
            self.rest = g;
        }
        // 一放手就搭上去，送到了再松开
        let on = self.lay.is_some();
        ease(&mut self.tend, on as u32 as f32, if on { 40.0 } else { 9.0 }, dt);
        // 东西的中间比腰低多少，身子就弯多少
        let low = |g: &Girth| ((0.82 - (g.0.y - feet.y)) / 0.62).clamp(0.0, 1.0);
        // 刚抓住时整个身子下去够；端稳了以后低头看地上就不再弯那么深
        let fresh = 1.0 - smooth(0.9, 1.5, heave);
        let want = match (grip, self.lay) {
            (Some(g), _) if holds => low(&g) * mix(0.08, 1.0, fresh) * mix(0.55, 1.0, self.load),
            (_, Some(g)) => low(&g) * mix(0.55, 1.0, self.load),
            _ => 0.0,
        };
        // 下去都快；起来时轻的一下就直了，重的慢慢顶起来
        let rate = if want > self.stoop { 17.0 } else { mix(15.0, 2.0, self.load) };
        ease(&mut self.stoop, want, rate, dt);
        ease(&mut self.sway, stride * self.load * holds as u32 as f32, 12.0, dt);
    }
    pub(super) fn pose(&self, holds: f32, time: f32) -> Toil {
        let k = self.load;
        let mut o = Toil::default();
        // 弯腰：背放平，屁股往后，膝盖跟着弯
        // 拿起来那一下腿本来就在往下蹲：轻的少蹲，重的才蹲到底
        o.lean -= mix(0.92, mix(0.26, 0.46, k), holds) * self.stoop;
        o.sink += mix(0.17, mix(-0.20, 0.03, k), holds) * self.stoop;
        o.back += mix(0.19, 0.10, holds) * self.stoop;
        // 抱稳以后重的往后仰，拿肚子顶着，两腿微弯，走起来左右摇
        let up = (1.0 - self.stoop) * holds;
        o.lean += 0.17 * k * up;
        o.sink += 0.045 * k * holds;
        o.roll += 0.085 * self.sway;
        // 顶起来的那一阵使着劲，身子微微打颤
        o.lean += (time * 33.0).sin() * 0.008 * smooth(0.35, 0.9, k) * self.stoop;
        // 出手：重的整个身子送出去，再往回坐一下；轻的只拧腰
        let (t, all) = (self.toss, self.follow());
        if t < all {
            let (h, one) = (effort(self.thrown), light(self.thrown));
            let out = smooth(0.0, 0.09, t) * (1.0 - smooth(0.14, all * 0.72, t));
            let sit = smooth(all * 0.35, all * 0.6, t) * (1.0 - smooth(all * 0.65, all, t));
            o.lean += -(0.20 + 0.34 * h) * out + 0.12 * h * sit;
            o.sink += (0.03 + 0.10 * h) * out;
            o.twist += one * mix(-0.35, 0.55, smooth(0.0, 0.16, t)) * (1.0 - smooth(0.20, all, t));
            o.nod += 0.10 * h * out;
        }
        o
    }
}
/// 单手扔：出手后胳膊顺着劲甩到身子另一边。视线坐标，相对两肩中间；第二个是投入的程度
pub(super) fn fling(t: f32, all: f32) -> (Vec3, f32) {
    let k = smooth(0.0, 0.22, t);
    let (a, m, b) = (vec3(0.24, 0.30, -0.30), vec3(0.12, 0.06, -0.52), vec3(-0.10, -0.34, -0.30));
    (a.lerp(m, k).lerp(m.lerp(b, k), k), smooth(0.0, 0.03, t) * (1.0 - smooth(all * 0.55, all, t)))
}
