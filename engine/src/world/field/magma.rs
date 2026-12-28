//! 熔岩：地底下一直有热供上来，敞着就保持滚烫；浇水、喷寒气，面上先结一层黑壳，厚了能站人；
//! 放着不管，底下的热又慢慢把壳化开。壳有多厚只看面上多热，不另外记。
use super::*;
use crate::content::pool::warm;

/// 面上凉到这么多度，壳最厚
const COOL: f32 = 150.0;
const THICK: f32 = 0.4;
/// 壳多厚能站人（米）
pub const CRUST: f32 = 0.08;
/// 地底下的热每平方米每度供上来多快（kW）；壳越厚隔得越严
const RISE: f32 = 0.10;
/// 又稠又重，流得只有水的几成，坡太缓就不流
const SLOW: f32 = 0.4;
const SLOPE: f32 = 0.03;
/// 最稠的液体，相邻两格差这么高才往下流；摊到这么薄就不再流（米）
const HEAP: f32 = 0.05;
const LAYER: f32 = 0.03;
/// 化开的蜡、奶酪摊到这么薄就停住（米）
const SKIM: f32 = 0.008;

impl Field {
    /// 第 i 格里自带热源的液体（熔岩）：是哪种、多少度结壳
    fn fed(&self, i: usize) -> Option<(usize, f32)> {
        self.fed.iter().copied().find(|l| self.liq[l.0][i] > 0.004)
    }
    /// 第 i 格是不是熔岩
    pub fn molten(&self, i: usize) -> bool {
        self.fed(i).is_some()
    }
    /// 熔岩比平常暗多少：1 是一直敞着的样子，结了壳就暗下去。不是熔岩也算 1
    pub(crate) fn glare(&self, i: usize) -> f32 {
        self.fed(i).map_or(1.0, |l| ((self.t[i] + 273.0) / (warm(l.1) + 273.0)).powi(4))
    }
    /// 熔岩面上的壳有多厚（米）。不是熔岩、没有结壳都是 0
    pub fn crust(&self, i: usize) -> f32 {
        let Some((l, skin)) = self.fed(i) else { return 0.0 };
        (THICK * (skin - self.t[i]) / (skin - COOL)).clamp(0.0, THICK).min(self.liq[l][i])
    }
    /// 液面结得够厚，能站人：水上的冰，熔岩上的壳
    pub fn holds(&self, i: usize) -> bool {
        self.ice[i] >= ICE_HOLD || self.crust(i) >= CRUST
    }
    /// 边上薄薄一层熔岩，整个冻透了：和地面一样踩得
    pub fn baked(&self, i: usize) -> bool {
        self.fed(i).is_some_and(|l| self.liq[l.0][i] < CRUST && self.crust(i) >= self.liq[l.0][i])
    }
    /// 往第 i 格填了 up 米厚的土：熔岩被土盖住、凝在里头，不会浮到土上面来
    pub(crate) fn smother(&mut self, i: usize, up: f32) {
        if let Some((l, _)) = self.fed(i).filter(|_| up > 0.0) {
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
        if let Some(l) = self.fed(i) {
            warm(l.1)
        } else if depth <= WET {
            self.air[i]
        } else {
            // 冻不上的（油、浓盐水）跟着空气一直冷下去
            self.icing(i).map_or(self.air[i], |x| lull(self.air[i], depth, x.1))
        }
    }
    /// 地底下的热供上来：负的散热（kW）
    pub(super) fn rise(&self, i: usize) -> f32 {
        let feed = self.fed(i).map_or(self.t[i], |l| warm(l.1));
        RISE * (self.t[i] - feed) / (1.0 + self.crust(i) / 0.2) * AREA * 8.0
    }
    /// 这一步从 i 流到 j 多深：熔岩稠，慢
    pub(super) fn ooze(&self, i: usize, j: usize, diff: f32, mv: f32, drawn: bool) -> f32 {
        if !self.molten(i) && !self.molten(j) {
            let (g, sets) = self.stiff(i);
            // 越稠流得越慢，薄到一定、坡缓到一定就停住，不会一直摊下去。
            // 会凝的贴着凉地皮，流到前头的那一线先凝住，再稀也摊不成一张纸；
            // 要漫进还干着的一格，得先攒厚一点
            if sets && self.depth(i) < if self.depth(j) < 0.1 * SKIM { 1.6 * SKIM } else { SKIM } {
                0.0
            } else if g <= 0.05 {
                mv
            // 极面局部的压差远大于整格均值，能拉开缓坡上堆住的稠液
            } else if !drawn && diff < g * HEAP || self.depth(i) < g * LAYER {
                0.0
            } else {
                mv * (1.0 - g) * (1.0 - g)
            }
        } else if diff < SLOPE {
            0.0
        } else {
            mv * SLOW
        }
    }
}
/// 熔岩烘热空气的地方，多大一块算一处（格）
const PLOT: usize = 8;
impl Field {
    /// 敞着的熔岩按四米见方的地块并成一处一处：编号、中心、相当于多少平方米全敞着的
    pub(crate) fn lava_heat(&self) -> Vec<((i32, i32), Vec3, f32)> {
        if self.fed.iter().all(|l| self.liq[l.0].is_dry()) {
            return vec![];
        }
        let mut out = vec![];
        for z in (0..N).step_by(PLOT) {
            for x in (0..N).step_by(PLOT) {
                // 隔一格看一格就够了
                let cells = (z..(z + PLOT).min(N)).step_by(2).flat_map(|z| (x..(x + PLOT).min(N)).step_by(2).map(move |x| z * N + x));
                let (at, m2) = cells.filter(|i| self.molten(*i)).fold((Vec3::ZERO, 0.0), |s, i| {
                    let (p, a) = (self.pos(i), self.glare(i) * AREA * 4.0);
                    (s.0 + vec3(p.x, self.h[i] + self.depth(i), p.y) * a, s.1 + a)
                });
                if m2 > 0.5 {
                    out.push(((self.at.0 / PLOT as i32 + (x / PLOT) as i32, self.at.1 / PLOT as i32 + (z / PLOT) as i32), at / m2, m2));
                }
            }
        }
        out
    }
}
