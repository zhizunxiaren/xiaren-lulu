//! 一个人站在世界里，身上会受到什么：冷热、火、水、电、烟。引擎只如实说，人怎么反应由游戏决定。
use crate::base::math::*;
use crate::content::matter::MatId;
use crate::world::sim::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    /// 身边空气的温度 ℃
    pub air: f32,
    /// 火和热的东西传到身上的热量 kW/m²。站在营火一米外大约 2，手伸进火里超过 20
    pub heat: f32,
    /// 火焰直接挨着身体
    pub flame: bool,
    /// 液体没过脚底多深（米），是哪一种，多烫
    pub depth: f32,
    pub liquid: Option<MatId>,
    pub liquid_t: f32,
    /// 淋到身上的雨，0..1
    pub rain: f32,
    /// 这一步身体里走过的电 J
    pub shock: f32,
    /// 呛人的烟和毒气有多浓，0..1
    pub smoke: f32,
}
impl Sim {
    /// feet：脚底；tall：身高
    pub fn touch(&self, feet: Vec3, tall: f32) -> Touch {
        let mut t = Touch { air: self.air(feet), ..Default::default() };
        let Some(c) = self.field.cell(feet.x, feet.z) else { return t };
        let f = &self.field;
        let top = f.h[c] + f.depth(c);
        if top > feet.y {
            (t.depth, t.liquid, t.liquid_t) = ((top - feet.y).min(f.depth(c)), f.main_liquid(c), f.t[c]);
        }
        if f.fire[c] > 0.05 && feet.y < f.h[c] + 0.5 {
            (t.flame, t.heat) = (true, 25.0 * f.fire[c].min(1.0));
        }
        if f.rain > 0.05 && self.open_sky(feet + Vec3::Y * (tall + 0.1)) {
            t.rain = f.rain.min(1.0);
        }
        t
    }
}
