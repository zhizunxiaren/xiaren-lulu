//! 背包：收着什么、一共多重、还装不装得下。只管账，东西怎么收进来、拿出去由引擎做。
use engine::base::math::*;
use engine::world::store::Bin;
use engine::world::stream::pocket::Pocketed;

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
        HOLDS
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
