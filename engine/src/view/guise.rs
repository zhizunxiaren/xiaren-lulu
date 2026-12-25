//! 材料没指定外观时，它的样子和声音由特性推出来：由什么构成、多硬、多重、含多少水、现在多软多脆。
//! 指定了外观的照旧。没写成分的不知道是什么，也照旧。
use crate::content::matter::{Break, Material, Phase};
use crate::view::audio::{Ring, Stuff};

/// 由特性画出来的外观编号，见 scene.wgsl
pub const MADE: u32 = 14;

/// 一件东西此刻的样子和手感，全是 0 到 1
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Guise {
    /// 油光、水光
    pub gloss: f32,
    /// 一丝一丝的纹
    pub fiber: f32,
    /// 粗糙的颗粒
    pub grain: f32,
    /// 透不透光：肉、奶酪、果冻里头是亮的
    pub lucid: f32,
    pub metal: f32,
    /// 软塌了几成
    pub slump: f32,
    /// 敲着有多实
    pub firm: f32,
    /// 声音在里头被吃掉几成
    pub deaf: f32,
}
/// 要不要由特性推
pub fn unknown(m: &Material) -> bool {
    let d = m.made;
    m.look != 0 || d.water + d.fat + d.protein + d.fiber + d.sugar + d.salt + d.lime + d.rock + d.metal <= 0.0
}
impl Guise {
    /// t 是温度，wet 是表面湿了几成
    pub fn of(m: &Material, t: f32, wet: f32) -> Guise {
        let d = m.made;
        let (slump, stiff) = (m.give(t).clamp(0.0, 1.0), m.brittle(t).clamp(0.0, 1.0));
        let sleek = m.brk == Break::Shatter;
        let powder = m.phase == Phase::Powder;
        let mineral = d.lime + d.rock + d.salt;
        let water = (d.water + wet * 0.3).min(1.0);
        // 冻硬了就结实，化开了就没有骨头
        let firm = ((m.hard + (1.0 - m.hard) * 0.55 * stiff) * (1.0 - 0.95 * slump)).clamp(0.0, 1.0);
        // 水、油、蛋白、纤维和颗粒之间的缝都吃声音；冻硬以后吃得少；一块整的玻璃和金属几乎不吃
        let eat = water * 1.3 + d.fat * 1.3 + d.protein * 1.0 + d.fiber * 0.72 + d.sugar * 0.5 + mineral * if sleek { 0.12 } else { 0.86 };
        let deaf = (eat * (1.0 - 0.45 * stiff) * (1.0 - 0.9 * d.metal)).max(slump).max(if powder { 0.95 } else { 0.0 }).clamp(0.0, 1.0);
        Guise {
            gloss: (d.fat * 1.1 + water * 0.45 + d.sugar * 0.25 + if sleek { 0.7 } else { 0.0 } + slump * 0.6 - stiff * 0.3 - d.fiber * 0.3).clamp(0.0, 1.0),
            fiber: (d.fiber * 1.1 + d.protein * d.water * 0.5).clamp(0.0, 1.0) * (1.0 - slump),
            grain: if powder { 1.0 } else { (if sleek { 0.0 } else { mineral * 0.9 } + d.sugar * 0.35).clamp(0.0, 1.0) * (1.0 - slump) },
            lucid: (water * 0.7 + d.fat * 0.5 + if sleek { 0.5 } else { 0.0 } - mineral * if sleek { 0.0 } else { 0.8 } - d.fiber * 0.6 - d.metal).clamp(0.0, 1.0),
            metal: d.metal.clamp(0.0, 1.0),
            slump,
            firm,
            deaf,
        }
    }
    /// 敲上去什么声：越硬越高越脆，越吃声音越短越闷；重的比轻的低一些
    pub fn stuff(&self, density: f32) -> Stuff {
        let heavy = (density / 1000.0).clamp(0.05, 9.0).powf(-0.12);
        let pitch = 105.0 * 13.0f32.powf(self.firm.powf(0.8)) * heavy * (1.0 - 0.45 * self.deaf);
        // 响得最久的那一声几秒消下去
        let last = 0.016 * 40.0f32.powf((1.0 - self.deaf) * (0.35 + 0.65 * self.firm)) + 0.012 * (1.0 - self.firm);
        Stuff::Made(Ring::of(pitch, last, self.firm))
    }
    /// 只能认几种现成样子的地方（碎屑、火星），用最像的一种
    pub fn like(&self) -> u32 {
        if self.metal > 0.5 {
            3
        } else if self.grain > 0.5 && self.firm > 0.2 {
            2
        } else if self.grain >= 1.0 {
            8
        } else if self.fiber > 0.5 {
            if self.firm > 0.15 { 1 } else { 6 }
        } else {
            0
        }
    }
    /// 编进外观编号：第 10 位往上，前四样各 3 位，金属 2 位
    pub fn code(&self) -> u32 {
        let q = |x: f32, n: u32| (x.clamp(0.0, 1.0) * n as f32).round() as u32;
        MADE | q(self.gloss, 7) << 10 | q(self.fiber, 7) << 13 | q(self.grain, 7) << 16 | q(self.lucid, 7) << 19 | q(self.metal, 3) << 22
    }
}
/// 这种材料在这个温度敲上去什么声
pub fn stuff(m: &Material, t: f32, wet: f32) -> Stuff {
    if unknown(m) { Stuff::of(m.look) } else { Guise::of(m, t, wet).stuff(m.density) }
}
/// 碎屑和火星按哪种样子出
pub fn like(m: &Material, t: f32) -> u32 {
    if unknown(m) { m.look } else { Guise::of(m, t, 0.0).like() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::lang::Val;
    use crate::content::matter::Matter;
    /// 只写特性，不写外观
    fn made(props: &[(&str, f64)], brk: &str) -> Material {
        let mut l = Matter::default();
        let id = l.add("thing", "东西");
        props.iter().for_each(|(k, v)| l.set(id, k, &Val::Num(*v)).unwrap());
        l.set(id, "break", &Val::Str(brk.into())).unwrap();
        l.get(id).clone()
    }
    fn cheese() -> Material {
        made(&[("density", 1080.0), ("hard", 0.05), ("water", 0.40), ("fat", 0.30), ("protein", 0.25), ("rock", 0.05), ("soften", 40.0), ("melt", 65.0)], "crumble")
    }
    fn ring(m: &Material, t: f32) -> (f32, f32) {
        let Stuff::Made(r) = stuff(m, t, 0.0) else { panic!("没有由特性推出来") };
        (r.pitch(), r.last())
    }
    #[test]
    fn cheese_sounds_like_neither_stone_nor_metal() {
        let bone = made(&[("density", 1900.0), ("hard", 0.45), ("lime", 0.6), ("protein", 0.25), ("water", 0.1)], "splinter");
        let bronze = made(&[("density", 8800.0), ("hard", 0.8), ("metal", 1.0)], "ductile");
        let porcelain = made(&[("density", 2400.0), ("hard", 0.6), ("rock", 1.0)], "shatter");
        let v = [cheese(), bone, porcelain, bronze].map(|m| ring(&m, 18.0));
        println!("奶酪、骨头、瓷、青铜的音高和长短：{v:?}");
        assert!(v[0].0 < 200.0 && v[0].1 < 0.05, "奶酪该是闷闷的一声");
        assert!(v[1].0 > v[0].0 * 1.5 && v[1].1 < 0.08, "骨头短而脆");
        assert!(v[2].0 > v[1].0 && v[2].1 > v[1].1 * 2.0 && v[3].1 > v[2].1, "瓷器和青铜会响，青铜最久");
    }
    #[test]
    fn cold_and_heat_change_it() {
        let c = cheese();
        let (cold, room, hot) = (ring(&c, -30.0), ring(&c, 18.0), ring(&c, 60.0));
        println!("奶酪冻着、常温、快化：{cold:?} {room:?} {hot:?}");
        assert!(cold.0 > room.0 * 1.5 && room.0 > hot.0);
        let (a, b) = (Guise::of(&c, 18.0, 0.0), Guise::of(&c, 62.0, 0.0));
        assert!(a.slump == 0.0 && b.slump > 0.8 && b.gloss > a.gloss, "快化时塌下去，泛油光");
    }
    /// 指定了外观的、没写成分的，都和以前一样
    #[test]
    fn known_materials_keep_their_look() {
        let mut l = Matter::default();
        let id = l.add("wood", "木头");
        l.set(id, "fiber", &Val::Num(0.8)).unwrap();
        l.set(id, "look", &Val::Str("wood_look".into())).unwrap();
        assert_eq!(stuff(l.get(id), 18.0, 0.0), Stuff::Wood);
        let id = l.add("thing", "说不清");
        assert_eq!(stuff(l.get(id), 18.0, 0.0), Stuff::Stone);
    }
    #[test]
    fn codes_fit_and_keep_the_low_bits() {
        let full = Guise { gloss: 1.0, fiber: 1.0, grain: 1.0, lucid: 1.0, metal: 1.0, ..Default::default() };
        for c in [full.code(), Guise::of(&cheese(), 18.0, 0.0).code()] {
            for low in [0, 32, 7 << 5, 256, 512] {
                let v = c | low;
                // 着色器收到的是小数，加半再取整
                assert!(v & 31 == MADE && (v as f32 + 0.5) as u32 == v, "{v}");
            }
        }
    }
}
