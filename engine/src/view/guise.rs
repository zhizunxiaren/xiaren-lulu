//! 材料没指定外观时，它的样子和声音由特性推出来：由什么构成、多硬、多重、含多少水、现在多软多脆。
//! 指定了外观的照旧。没写成分的不知道是什么，也照旧。
use crate::content::matter::{Break, MatId, Material, Matter, Phase};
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
    m.look != 0 || !m.made.known()
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 里头有多浑，挡住多少光：蛋白、纤维、矿物本来就不透，油里混着水或糖也发白不透；纯的油、蜡、糖浆是清的
fn murk(m: &Material) -> f32 {
    let d = m.made;
    (d.protein * 3.0 + d.fiber * 5.0 + (d.lime + d.rock + d.metal + d.carbon) * 4.0 + d.fat.min(d.water + d.sugar) * 2.0).clamp(0.0, 1.0)
}
/// 化开的这种液体该不该照它凝住以后的材料来画：样子由特性推出来的才算。
/// 水、油、酸、铁水、玻璃液各有各的画法，不归这里
pub fn paste(lib: &Matter, m: MatId) -> bool {
    let m = lib.get(m);
    m.phase == Phase::Liquid && m.freezes.is_some_and(|k| !unknown(lib.get(k)))
}
/// 一摊化开的浆在 t 度时怎么画，一个数带两件事：0 到 1 是有多不透，1 到 2 是表面凝得多哑。
/// 离凝固还有十几度时开始挂不住光
pub fn curd(m: &Material, t: f32) -> f32 {
    let set = smooth(m.freeze + 14.0, m.freeze, t);
    let thick = 0.5 + 0.5 * murk(m);
    thick + (2.0 - thick) * set
}
/// 烧焦以后往哪变：石灰质多的先黑后白，糖多的熬成焦糖，别的成炭。加在焦了几成上，着色器里拆开
pub fn scorch(m: &Material) -> f32 {
    let d = m.made;
    let dry = (1.0 - d.water).max(0.05);
    let q = |x: f32| (x * 7.0).round();
    2.0 * (q(smooth(0.25, 0.6, d.lime / dry)) + 8.0 * q(smooth(0.55, 0.9, d.sugar / dry)))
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
        let eat = water * 1.3 + d.fat * 1.3 + d.protein * 1.0 + (d.fiber + d.carbon) * 0.72 + d.sugar * 0.5 + mineral * if sleek { 0.12 } else { 0.86 };
        let deaf = (eat * (1.0 - 0.45 * stiff) * (1.0 - 0.9 * d.metal)).max(slump).max(if powder { 0.95 } else { 0.0 }).clamp(0.0, 1.0);
        Guise {
            gloss: (d.fat * 1.1 + water * 0.45 + d.sugar * 0.25 + if sleek { 0.7 } else { 0.0 } + slump * 0.6 - stiff * 0.3 - d.fiber * 0.3).clamp(0.0, 1.0),
            fiber: (d.fiber * 1.1 + d.protein * d.water * 0.5).clamp(0.0, 1.0) * (1.0 - slump),
            grain: if powder { 1.0 } else { (if sleek { 0.0 } else { mineral * 0.9 } + d.sugar * 0.35).clamp(0.0, 1.0) * (1.0 - slump) },
            // 浑的只有薄薄一层透光
            lucid: (1.0 - 0.75 * murk(m)) * (water * 0.7 + d.fat * 0.5 + if sleek { 0.5 } else { 0.0 } - mineral * if sleek { 0.0 } else { 0.8 } - d.fiber * 0.6 - d.metal).clamp(0.0, 1.0),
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
    /// 盛在锅里的一摊浆：油亮的一面，不透的和半透的都照它自己的颜色
    pub fn broth(m: &Material) -> Guise {
        Guise { gloss: 1.0, lucid: 1.0 - murk(m), ..Default::default() }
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
    /// 化开的浆：混着水、糖的不透，纯油脂的半透；快凝住时变哑。水、油、铁水不归这里管
    #[test]
    fn melts_are_thick_and_turn_dull() {
        let mut l = Matter::default();
        let mut add = |name: &str, liquid: bool, props: &[(&str, f64)]| {
            let id = l.add(name, name);
            props.iter().for_each(|(k, v)| l.set(id, k, &Val::Num(*v)).unwrap());
            if liquid {
                l.set(id, "phase", &Val::Str("liquid".into())).unwrap();
            }
            id
        };
        let cheese = [("water", 0.40), ("fat", 0.30), ("protein", 0.25), ("freeze", 61.0)];
        let wax = [("fat", 1.0), ("freeze", 58.0)];
        let (hard, solid) = (add("cheese", false, &cheese), add("wax", false, &wax));
        let (soup, clear) = (add("cheese~melt", true, &cheese), add("wax~melt", true, &wax));
        let (oil, water, ice) = (add("oil", true, &[("fat", 1.0)]), add("water", true, &[("freeze", 0.0)]), add("ice", false, &[]));
        for (a, b) in [(soup, hard), (clear, solid), (water, ice)] {
            l.mats[a.0 as usize].freezes = Some(b);
        }
        assert!(paste(&l, soup) && paste(&l, clear) && !paste(&l, oil) && !paste(&l, water) && !paste(&l, hard));
        let at = |m: MatId, t: f32| curd(l.get(m), t);
        assert!(at(soup, 95.0) > 0.95 && at(soup, 95.0) <= 1.0, "奶酪浆不透");
        assert!(at(clear, 95.0) < 0.6, "化开的蜡半透");
        for m in [soup, clear] {
            assert!(at(m, 50.0) == 2.0 && at(m, 66.0) > at(m, 72.0), "凝住是全哑的，慢慢变过去");
        }
    }
    /// 烧焦以后的颜色跟着成分走：骨头发白，糖成焦糖，皮革、木头成炭
    #[test]
    fn burning_shows_what_it_is_made_of() {
        let q = |p: &[(&str, f64)]| {
            let k = (scorch(&made(p, "crumble")) / 2.0).round() as u32;
            (k % 8, k / 8)
        };
        assert_eq!(q(&[("lime", 0.6), ("protein", 0.3), ("water", 0.1)]), (7, 0));
        assert_eq!(q(&[("sugar", 1.0)]), (0, 7));
        assert_eq!(q(&[("protein", 0.8), ("fat", 0.1), ("water", 0.1)]), (0, 0));
        assert_eq!(q(&[("fiber", 0.95), ("rock", 0.05)]), (0, 0));
    }
}
