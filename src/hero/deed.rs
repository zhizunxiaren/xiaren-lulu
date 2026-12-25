//! 手上做的事：捡、收进背包、绑、吃、喝、坐下歇着。玩法只说在做哪件、做到几成，样子全在这里。
//! 和身上的状况一样只改画出来的身体。站着做的事走动时照做，只是不弯那么深。
use super::{ease, smooth, Beat, Deed, TAU};
use engine::base::math::*;

pub struct Doing {
    /// 检查用：不管玩法怎么说，一直重复做这件事，每遍这么多秒
    pub force: Option<(Deed, f32)>,
    /// 正在做的，或者刚放下、手还没收回来的
    pub what: Deed,
    /// 做到几成，跟着玩法给的数走，不会一跳一跳
    pub k: f32,
    /// 投入的程度：开始时手伸过去，结束后收回来
    pub on: f32,
    /// 坐下去的程度，直线走
    rest: f32,
    /// 这件事做了多久
    time: f32,
    active: bool,
}
/// 这一刻身体怎么配合。hand 里 0 是闲着的那只手，1 是干活的那只
#[derive(Clone, Copy, Default)]
pub(super) struct Chore {
    pub on: f32,
    pub lean: f32,
    pub sink: f32,
    pub twist: f32,
    pub nod: f32,
    pub sit: f32,
    /// 弯下去够低处的程度
    pub bend: f32,
}
/// 几成的时候出声
fn marks(d: Deed) -> &'static [f32] {
    match d {
        Deed::Pick => &[0.48],
        Deed::Bag => &[0.20, 0.62],
        Deed::Lash => &[0.88],
        Deed::Eat => &[0.22, 0.48, 0.74],
        Deed::Drink => &[0.28, 0.50, 0.62, 0.74],
        Deed::Rest | Deed::Talk | Deed::Wave | Deed::Cheer => &[],
    }
}
/// 绑一圈要多久
const LOOP: f32 = 0.44;
impl Doing {
    pub fn new() -> Doing {
        Doing { force: None, what: Deed::Pick, k: 0.0, on: 0.0, rest: 0.0, time: 0.0, active: false }
    }
    pub fn update(&mut self, to: Option<(Deed, f32)>, dt: f32, beats: &mut Vec<Beat>) {
        self.time += dt;
        let to = match self.force {
            Some((d, len)) => Some((d, (self.time / len.max(0.1)).fract())),
            None => to,
        };
        let was = (self.k, self.time - dt);
        if let Some((d, k)) = to {
            let k = if k.is_finite() { k.clamp(0.0, 1.0) } else { 0.0 };
            // 换了一件事，或者同一件事又从头做起
            if !self.active || d != self.what || k + 0.4 < self.k {
                if d != self.what || !self.active {
                    self.time = 0.0;
                }
                (self.what, self.k) = (d, k.min(0.1));
            } else {
                let k = k.max(self.k);
                ease(&mut self.k, k, 26.0, dt);
                for (n, m) in marks(d).iter().enumerate() {
                    if was.0 < *m && self.k >= *m {
                        beats.push(Beat::Chore { deed: d, part: n });
                    }
                }
                if d == Deed::Lash && self.k < 0.84 && (was.1 / LOOP).floor() != (self.time / LOOP).floor() {
                    beats.push(Beat::Chore { deed: d, part: 1 });
                }
            }
        }
        self.active = to.is_some();
        let sat = self.rest;
        let rest = self.active && self.what == Deed::Rest;
        self.rest = (self.rest + if rest { dt / 0.75 } else { -dt / 0.6 }).clamp(0.0, 1.0);
        if sat < 0.8 && self.rest >= 0.8 {
            beats.push(Beat::Chore { deed: Deed::Rest, part: 0 });
        }
        // 坐稳了长出一口气
        if rest && was.1 < 1.6 && self.time >= 1.6 {
            beats.push(Beat::Chore { deed: Deed::Rest, part: 1 });
        }
        ease(&mut self.on, self.active as u32 as f32, if self.active { 13.0 } else { 9.0 }, dt);
        if !self.active && self.on < 0.01 {
            self.on = 0.0;
        }
    }
    /// 坐下的程度
    pub(super) fn sat(&self) -> f32 {
        smooth(0.0, 1.0, self.rest)
    }
    /// 两只手都要用，手里的工具得先收起来
    pub(super) fn both(&self) -> bool {
        self.rest > 0.3 || self.on > 0.3 && matches!(self.what, Deed::Lash | Deed::Rest)
    }
    /// 咬一口、喝一口时手举到嘴边的程度
    pub(super) fn sip(&self) -> f32 {
        let k = self.k;
        match self.what {
            Deed::Eat => marks(Deed::Eat).iter().map(|m| smooth(m - 0.13, m - 0.02, k) * (1.0 - smooth(m + 0.03, m + 0.12, k))).fold(0.0, f32::max),
            Deed::Drink => smooth(0.28, 0.46, k) * (1.0 - smooth(0.86, 1.0, k)),
            _ => 0.0,
        }
    }
    /// 绑绳子时手绕到哪了；最后往两边一勒
    pub(super) fn wind(&self) -> (f32, f32) {
        (self.time / LOOP * TAU, smooth(0.84, 0.92, self.k))
    }
    /// 第一人称时手摆在眼前哪里（视线坐标，相对两肩中间）。这件事用不着这只手就是 None
    pub(super) fn close(&self, s: f32, tooled: bool) -> Option<Vec3> {
        let busy = if tooled { s < 0.0 } else { s > 0.0 };
        let k = self.k;
        let rest = vec3(s * 0.15, -0.13, -0.44);
        match self.what {
            Deed::Pick if busy => Some(rest.lerp(vec3(s * 0.08, -0.06, -0.50), smooth(0.0, 0.42, k) * (1.0 - smooth(0.52, 0.8, k)))),
            Deed::Bag if busy => Some(rest.lerp(vec3(s * 0.42, -0.02, -0.10), smooth(0.18, 0.52, k) * (1.0 - smooth(0.74, 1.0, k)))),
            Deed::Lash => {
                let (turn, tug) = self.wind();
                let round = if s > 0.0 { vec3(0.05 + 0.055 * turn.cos(), 0.075 * turn.sin(), 0.055 * turn.cos()) } else { vec3(-0.075, -0.01, 0.0) };
                Some(vec3(0.0, -0.07, -0.44) + round.lerp(vec3(s * 0.21, 0.03, 0.03), tug))
            }
            Deed::Eat if busy => Some(rest.lerp(vec3(s * 0.05, -0.02, -0.34), self.sip())),
            Deed::Drink if busy || !tooled => Some(vec3(s * 0.060, -0.14, -0.44).lerp(vec3(s * 0.060, 0.02, -0.34), self.sip())),
            _ => None,
        }
    }
    /// high 是要够的东西离脚底多高，go 是走动的程度
    pub(super) fn pose(&self, high: f32, go: f32) -> Chore {
        let mut o = Chore { on: self.on, sit: self.sat(), ..Default::default() };
        if self.on < 0.005 && self.rest <= 0.0 {
            return o;
        }
        let (k, on) = (self.k, self.on * (1.0 - o.sit));
        let low = (1.0 - smooth(0.55, 1.05, high)) * (1.0 - 0.55 * go);
        match self.what {
            Deed::Pick => {
                let dip = smooth(0.0, 0.42, k) * (1.0 - smooth(0.55, 0.98, k)) * on;
                o.bend = dip * low;
                o.twist = 0.16 * dip;
                o.nod = 0.12 * dip;
            }
            Deed::Drink => {
                o.bend = smooth(0.0, 0.20, k) * (1.0 - smooth(0.30, 0.50, k)) * low * on;
                o.nod = -0.34 * self.sip() * on;
            }
            Deed::Lash => {
                let (a, tug) = self.wind();
                o.bend = 0.72 * low * on;
                o.lean = -0.14 * on + 0.10 * tug * on;
                o.nod = 0.30 * on;
                o.twist = 0.05 * a.sin() * (1.0 - tug) * on;
            }
            Deed::Bag => {
                let back = smooth(0.18, 0.55, k) * (1.0 - smooth(0.72, 1.0, k)) * on;
                o.twist = -0.30 * back;
                o.lean = -0.07 * back;
                o.nod = 0.10 * back;
            }
            Deed::Eat => {
                // 嚼的时候头一点一点
                o.nod = (0.05 - 0.06 * self.sip() + 0.022 * (self.time * 15.0).sin() * (1.0 - self.sip())) * self.on;
            }
            Deed::Rest => {}
            Deed::Talk => {
                o.nod = (0.05 + 0.07 * (self.time * 4.1).sin()) * on;
                o.twist = 0.05 * (self.time * 1.7).sin() * on;
            }
            Deed::Wave => o.twist = 0.10 * on,
            Deed::Cheer => (o.lean, o.nod) = (0.08 * on, -0.16 * on),
        }
        o.sink += 0.42 * o.bend;
        o.lean -= 0.86 * o.bend;
        o
    }
}
