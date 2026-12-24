//! 背包：收着什么、一共多重、还装不装得下。只管账，东西怎么收进来、拿出去由引擎做。
use engine::base::math::*;
use engine::content::lang::{Def, Program};
use engine::world::store::Bin;
use engine::world::stream::pocket::Pocketed;
use engine::world::touch::Touch;

/// 平常的背包装得下多重（公斤）。一块三米的木板约 50
pub const HOLDS: f32 = 60.0;
/// 半长超过这个就背不了（米）
const LONG: f32 = 1.6;
/// 比这烫的不能往身上背（度）
const WARM: f32 = 60.0;

#[derive(Clone, Default)]
pub struct Bag {
    pub items: Vec<Pocketed>,
    /// 穿戴着的东西
    pub worn: Vec<Pocketed>,
    /// 穿着的这些合起来挡得住什么，换一次算一次
    pub guard: Guard,
}
/// 身上穿戴的东西合起来的作用
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard {
    /// 暖和多少度
    pub warm: f32,
    /// 电、烟、火各挡掉几成
    pub shock: f32,
    pub smoke: f32,
    pub fire: f32,
    /// 攀爬省几成力
    pub climb: f32,
    /// 多背多少公斤
    pub hold: f32,
}
impl Guard {
    pub fn of(d: &Def) -> Guard {
        let n = |k: &str| d.num(k, 0.0);
        Guard { warm: n("warm"), shock: n("shock"), smoke: n("smoke"), fire: n("fire"), climb: n("climb"), hold: n("hold") }
    }
    fn and(self, o: Guard) -> Guard {
        // 挡两回，每回挡掉剩下的几成
        let both = |a: f32, b: f32| 1.0 - (1.0 - a) * (1.0 - b);
        Guard { warm: self.warm + o.warm, shock: both(self.shock, o.shock), smoke: both(self.smoke, o.smoke), fire: both(self.fire, o.fire), climb: both(self.climb, o.climb), hold: self.hold + o.hold }
    }
    /// 隔着穿戴的东西，身上实际受到的
    pub fn shield(&self, t: &mut Touch) {
        // 只挡冷，不会把人捂热
        t.air = t.air.max((t.air + self.warm).min(12.0));
        t.shock *= 1.0 - self.shock;
        t.smoke *= 1.0 - self.smoke;
        t.heat *= 1.0 - self.fire;
        t.flame &= self.fire < 0.7;
    }
}
/// 这件东西能穿戴时，它的说明
pub fn gear<'a>(pg: &'a Program, p: &Pocketed) -> Option<&'a Def> {
    pg.defs("gear").find(|d| d.title == p.title)
}
/// 倒下时留在原地的背包
#[derive(Clone, Default)]
pub struct Left {
    pub at: Vec3,
    pub items: Vec<Pocketed>,
}
impl Bag {
    pub fn kg(&self) -> f32 {
        self.items.iter().map(|p| p.kg).sum()
    }
    pub fn holds(&self) -> f32 {
        HOLDS + self.guard.hold
    }
    /// 这样一件东西能不能收。不能时说明原因
    pub fn takes(&self, kg: f32, half: Vec3, t: f32) -> Result<(), String> {
        if t > WARM {
            Err("还烫手，放凉了再收".into())
        } else if half.max_element() > LONG {
            Err("太长了，背不了".into())
        } else if kg > self.holds() {
            Err(format!("它有 {kg:.0} 公斤，背包最多装 {:.0} 公斤", self.holds()))
        } else if self.kg() + kg > self.holds() {
            Err(format!("装不下了，它有 {kg:.0} 公斤，背包只剩 {:.0} 公斤", (self.holds() - self.kg()).max(0.0)))
        } else {
            Ok(())
        }
    }
    /// 重新算一遍穿戴的作用
    pub fn fit(&mut self, pg: &Program) {
        self.guard = self.worn.iter().filter_map(|p| gear(pg, p)).map(Guard::of).fold(Guard::default(), Guard::and);
    }
    /// 把第 k 件穿上；同一处原来穿着的换下来，收进背包
    pub fn wear(&mut self, k: usize, pg: &Program) {
        let Some(slot) = self.items.get(k).and_then(|p| gear(pg, p)).map(|d| d.str("slot").to_string()) else { return };
        let new = self.items.remove(k);
        let old: Vec<Pocketed> = self.worn.extract_if(.., |p| gear(pg, p).is_none_or(|d| d.str("slot") == slot)).collect();
        self.items.extend(old);
        self.worn.push(new);
        self.fit(pg);
    }
    pub fn take_off(&mut self, k: usize, pg: &Program) {
        if k < self.worn.len() {
            self.items.push(self.worn.remove(k));
            self.fit(pg);
        }
    }
    /// 背着这些走得多快，1 是平常。装到一半以上才觉得沉，捡回丢下的背包时可能超重
    pub fn pace(&self) -> f32 {
        1.0 - (0.3 * (self.kg() / self.holds() - 0.5)).clamp(0.0, 0.35)
    }
}
pub(crate) fn keep(b: &mut Bin, v: &mut Vec<Pocketed>) {
    let n = b.len(v.len());
    v.resize_with(n, Default::default);
    v.iter_mut().for_each(|p| p.keep(b));
}
pub(crate) fn keep_left(b: &mut Bin, v: &mut Vec<Left>) {
    let n = b.len(v.len());
    v.resize_with(n, Default::default);
    for l in v {
        b.v3(&mut l.at);
        keep(b, &mut l.items);
    }
}
