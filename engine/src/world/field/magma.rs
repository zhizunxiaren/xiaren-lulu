//! 熔岩：地底下一直有热供上来，敞着就保持滚烫；浇水、喷寒气，面上先结一层黑壳，厚了能站人；
//! 放着不管，底下的热又慢慢把壳化开。壳有多厚只看面上多热，不另外记。
use super::*;

/// 没人动它的时候多热
pub const FEED: f32 = 1150.0;
/// 面上凉到这么多度开始结壳；凉到 COOL 时最厚
const SKIN: f32 = 950.0;
const COOL: f32 = 150.0;
const THICK: f32 = 0.4;
/// 壳多厚能站人（米）
pub const CRUST: f32 = 0.08;
/// 地底下的热每平方米每度供上来多快（kW）；壳越厚隔得越严
const RISE: f32 = 0.10;
/// 又稠又重，流得只有水的几成，坡太缓就不流
const SLOW: f32 = 0.4;
const SLOPE: f32 = 0.03;

/// 这个区块第 k 格原样是多少度
pub(crate) fn calm(t: &Tile, k: usize) -> f32 {
    if t.lava[k] > 0.004 { FEED } else { settled(t.air[k], t.water[k]) }
}

impl Field {
    /// 第 i 格是不是熔岩
    pub fn molten(&self, i: usize) -> bool {
        self.lava.is_some_and(|l| self.liq[l][i] > 0.004)
    }
    /// 熔岩面上的壳有多厚（米）。不是熔岩、没有结壳都是 0
    pub fn crust(&self, i: usize) -> f32 {
        if !self.molten(i) {
            return 0.0;
        }
        (THICK * (SKIN - self.t[i]) / (SKIN - COOL)).clamp(0.0, THICK).min(self.liq[self.lava.unwrap()][i])
    }
    /// 液面结得够厚，能站人：水上的冰，熔岩上的壳
    pub fn holds(&self, i: usize) -> bool {
        self.ice[i] >= ICE_HOLD || self.crust(i) >= CRUST
    }
    /// 边上薄薄一层熔岩，整个冻透了：和地面一样踩得
    pub fn baked(&self, i: usize) -> bool {
        self.molten(i) && self.liq[self.lava.unwrap()][i] < CRUST && self.crust(i) >= self.liq[self.lava.unwrap()][i]
    }
    /// 往第 i 格填了 up 米厚的土：熔岩被土盖住、凝在里头，不会浮到土上面来
    pub(crate) fn smother(&mut self, i: usize, up: f32) {
        if let Some(l) = self.lava.filter(|_| up > 0.0 && self.molten(i)) {
            let left = self.liq[l][i] - up;
            // 剩下薄薄一层，也跟着土凉了
            self.liq[l][i] = if left < 0.06 { 0.0 } else { left };
            if left < 0.06 {
                self.t[i] = self.t[i].min(200.0);
            }
        }
    }
    /// 没人动它的时候，这一格会停在多少度
    pub(super) fn rest(&self, i: usize, depth: f32) -> f32 {
        if self.molten(i) { FEED } else { settled(self.air[i], depth) }
    }
    /// 地底下的热供上来：负的散热（kW）
    pub(super) fn rise(&self, i: usize) -> f32 {
        RISE * (self.t[i] - FEED) / (1.0 + self.crust(i) / 0.2) * AREA * 8.0
    }
    /// 这一步从 i 流到 j 多深：熔岩稠，慢
    pub(super) fn ooze(&self, i: usize, j: usize, diff: f32, mv: f32) -> f32 {
        if !self.molten(i) && !self.molten(j) {
            mv
        } else if diff < SLOPE {
            0.0
        } else {
            mv * SLOW
        }
    }
}
