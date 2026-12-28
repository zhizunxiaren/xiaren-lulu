//! 软硬、弹性、热胀冷缩：没写的按成分推。磁性推不出来（成分只说“金属”），要写明；
//! 写了剩磁的，失了磁照样是能磁化的料，这一样推得出来。
//! 每一样大约多少，照实物的数量级定；这里不认任何一种材料的名字。
use super::made::Made;
use super::matter::*;

/// 照 PARTS 的次序：热一度长百万分之几（线胀系数）
const SWELL: [f32; 12] = [70.0, 100.0, 60.0, 5.0, 40.0, 40.0, 8.0, 8.0, 14.0, 5.0, 100.0, 300.0];
/// 照 PARTS 的次序：压扁几成以内还弹得回来
const LIMIT: [f32; 12] = [1.0, 0.03, 0.5, 0.01, 0.03, 0.02, 0.02, 0.02, 0.00125, 0.01, 0.04, 1.0];
/// 蓬松的纤维（草、棉花）压下去是一根根弯了，松手又撑回来：比密实的多耐压几倍
const FLUFF: f32 = 50.0;
/// 含水多一成，软到原来的几分之一（以 10 为底的对数）
const SOGGY: f32 = 3.3;
/// 冻透、脆透了和冰差不多硬挺（兆帕）
const FROZEN: f32 = 5000.0;
/// 铁最多磁化到这么强（特斯拉）
const FULL: f32 = 2.1;
/// 比这还软的胶质是橡胶一类，拉得很长也回得来
const RUBBERY: f32 = 0.15;
/// 绷着的能量是打碎所需的几倍才裂。按两厘米的玻璃里外差一百度就裂定的
const SPLIT: f32 = 12.0;

/// 第 k 样成分、硬度 h，实心、干的时候有多硬挺（兆帕）
fn stiffness(k: usize, h: f32) -> f32 {
    match k {
        // 水、酒精：另算
        0 | 11 => 1.0,
        1 => 2e3 * h + 1.0,
        2 => 2e4 * h * h + 10.0,
        3 => 3e4 * h + 1.0,
        4 => 5e4 * h + 1.0,
        // 一捏就散的泥土也有几兆帕，照实土
        5..=7 => 8e4 * h + 5.0,
        8 => 2e5 * h + 100.0,
        9 => 1e4 * h + 10.0,
        _ => 3e6 * h.powi(4) + 0.5,
    }
}
/// 胶质有几成像橡胶
fn rubbery(h: f32) -> f32 {
    ((RUBBERY - h) / 0.1).clamp(0.0, 1.0)
}
/// 没写成分的，看它怎么碎，当作差不多的东西
fn guess(m: &Material) -> Made {
    let one = Made::default();
    match m.brk {
        Break::Ductile => Made { metal: 1.0, ..one },
        Break::Splinter => Made { fiber: 1.0, ..one },
        _ => Made { rock: 1.0, ..one },
    }
}

impl Matter {
    /// 成分、反应都定了以后，把没写的软硬、弹性、胀缩补上
    pub(super) fn stiffen(&mut self) {
        for (i, m) in self.mats.iter_mut().enumerate() {
            let given = self.given.get(&MatId(i as u16));
            let has = |k: &str| given.is_some_and(|g| g.iter().any(|x| x == k));
            let known = m.made.known();
            let mut made = if known { m.made } else { guess(m) };
            // 几度就化的多半是水：现在是一块冰，水不再让它软，和别的矿物一样算
            if known && made.water > 0.3 && m.phase == Phase::Solid && m.melts.is_some() && m.melt < 10.0 {
                (made.rock, made.water) = (made.rock + made.water, 0.0);
            }
            let sum = made.sum();
            if !has("swell") {
                m.swell = made.mean_by(|k| SWELL[k]) / sum;
            }
            if !has("magnetic") && m.magnet > 0.0 {
                m.magnetic = (m.magnet / FULL).min(1.0);
            }
            if !matches!(m.phase, Phase::Solid | Phase::Powder) {
                continue;
            }
            let wet = (made.water + made.spirit) / sum;
            let solid = (sum - made.water - made.spirit).max(1e-3);
            // 软硬差好几个数量级，按倍数平均
            let mean = |f: &dyn Fn(usize) -> f32| (made.mean_by(|k| if matches!(k, 0 | 11) { 0.0 } else { f(k).log10() }) / solid).ten();
            if !has("stiff") {
                let full = if known { 1.0 - made.pores(m.density) } else { 1.0 };
                m.stiff = (mean(&|k| stiffness(k, m.hard)) * (-SOGGY * wet).ten() * full).max(1e-4);
            }
            if !has("yields") {
                // 八成以上是空的才算蓬松
                let loose = if known { ((made.pores(m.density) - 0.8) / 0.15).clamp(0.0, 1.0) } else { 0.0 };
                let bend = mean(&|k| match k {
                    3 => LIMIT[k] * FLUFF.powf(loose),
                    10 => LIMIT[k] * 75f32.powf(rubbery(m.hard)),
                    _ => LIMIT[k],
                });
                m.yields = m.stiff * bend;
            }
            if !has("bounce") {
                let gum = made.resin / sum;
                let hard = ((m.hard - 0.7) / 0.3).clamp(0.0, 1.0) * (made.metal + made.rock + made.lime) / sum;
                m.bounce = if !known {
                    0.05
                } else if made.resin > 0.3 {
                    // 不热就快软了的（沥青）是黏的，力气都化在里头；离变软还远的、化不开的（橡胶）才弹
                    gum * ((m.soften.min(m.melt) - 45.0) / 35.0).clamp(0.0, 1.0) * (1.0 - m.hard) * (0.5 + 0.4 * (1.0 - m.hard / RUBBERY).max(0.0))
                } else {
                    0.05 + 0.45 * hard
                };
            }
        }
    }
}
trait Ten {
    fn ten(self) -> f32;
}
impl Ten for f32 {
    /// 十的几次方
    fn ten(self) -> f32 {
        10f32.powf(self)
    }
}

impl Material {
    /// 现在比平常软或硬几倍：烤软了一千倍，冻透了和冰差不多
    fn set(&self, t: f32) -> f32 {
        let (soft, cold) = (self.give(t), self.brittle(t));
        10f32.powf(-3.0 * soft) * (FROZEN / self.stiff.max(1e-4)).max(1.0).powf(cold)
    }
    /// 现在压同样一下要多大的劲（兆帕）
    pub fn stiff_at(&self, t: f32) -> f32 {
        self.stiff * self.set(t)
    }
    /// 现在压到多大的劲就回不去了（兆帕）
    pub fn yields_at(&self, t: f32) -> f32 {
        self.yields * self.set(t)
    }
    /// 现在弹回几成：软塌了、冻硬了都不弹
    pub fn bounce_at(&self, t: f32) -> f32 {
        let cold = self.brittle(t);
        self.bounce * (1.0 - self.give(t)) * (1.0 - 0.8 * cold)
    }
    /// 从二十度到 t 度，长了几成（冷了是负的）
    pub fn swollen(&self, t: f32) -> f32 {
        self.swell * 1e-6 * (t - 20.0)
    }
    /// 里外差多少度就裂。绷着的能量是 ½·stiff·(swell·温差)²，超过打碎它的能量就裂
    pub fn shock(&self) -> f32 {
        let e = self.stiff * 1e6;
        if e <= 0.0 || self.swell <= 0.0 {
            return f32::INFINITY;
        }
        (SPLIT * self.tough * self.density / e).sqrt() / (self.swell * 1e-6)
    }
    /// 磁性还剩几成：越热越弱，到居里点没了
    pub fn lure(&self, t: f32) -> f32 {
        let x = ((t + 273.0) / (self.curie + 273.0).max(1.0)).clamp(0.0, 1.0);
        (1.0 - x.powi(4)).max(0.0).sqrt()
    }
}
