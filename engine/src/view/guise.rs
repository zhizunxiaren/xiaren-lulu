//! 材料没指定外观时，它的样子和声音由特性推出来：由什么构成、多硬、多重、含多少水、现在多软多脆。
//! 指定了外观的照旧。没写成分的不知道是什么，也照旧。
use crate::content::matter::{Break, MatId, Material, Matter, Phase};
use crate::base::math::*;
use crate::world::sim::Sim;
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
pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 里头有多浑，挡住多少光：蛋白、纤维、矿物本来就不透，油里混着水或糖也发白不透；塑料、橡胶半清不清；纯的油、蜡、糖浆是清的
fn murk(m: &Material) -> f32 {
    let d = m.made;
    (d.protein * 3.0 + d.fiber * 5.0 + (d.lime + d.rock + d.metal + d.carbon) * 4.0 + d.fat.min(d.water + d.sugar) * 2.0 + d.resin * 0.55).clamp(0.0, 1.0)
}
/// 化开的这种液体该不该照它凝住以后的材料来画：样子由特性推出来的才算。
/// 水、油、酸、铁水、玻璃液各有各的画法，不归这里；冷到结冰才硬的牛奶、果汁、酒精也还是水的样子
pub fn paste(lib: &Matter, m: MatId) -> bool {
    let m = lib.get(m);
    m.congeals() && m.freezes.is_some_and(|k| !unknown(lib.get(k)))
}
pub const MIRROR: f32 = 512.0;
/// 倒成一池时有多浑，0 到 255，藏进颜色里一起传给着色器。只管样子由特性推出来、里头有水或酒精的，和掺着碎末的：
/// 1 是清的，只有自己的颜色；越大越像牛奶，浅浅一层就看不见底。0 是各有画法的水、油、酸和烧化的东西。
/// 不烫就是液态的金属（水银、化开的锡）是 MIRROR，亮得照人
pub fn haze(lib: &Matter, id: MatId) -> f32 {
    let m = lib.get(id);
    if m.made.metal > 0.5 && !(m.freeze >= 400.0 && m.freeze.is_finite()) {
        return MIRROR;
    }
    let thin = m.made.water + m.made.spirit > 0.0 || m.made.fuel() < 1.0 && murk(m) > 0.9;
    if unknown(m) || m.congeals() || !thin { 0.0 } else { 1.0 + (murk(m) * 254.0).round() }
}
/// 一摊化开的浆在 t 度时怎么画，一个数带两件事：0 到 1 是有多不透，1 到 2 是表面凝得多哑。
/// 离凝固还有十几度时开始挂不住光，share 是已经凝住了几成，凝透了就全哑
pub fn curd(m: &Material, t: f32, share: f32) -> f32 {
    let cool = 0.45 * smooth(m.freeze + 14.0, m.freeze, t);
    let set = cool + (1.0 - cool) * share.clamp(0.0, 1.0);
    let thick = 0.5 + 0.5 * murk(m);
    thick + (2.0 - thick) * set
}
/// 裂成片的东西里，没掺蛋白、纤维，又化得开的（石英、有机玻璃、松香、糖块），和极硬的炭（金刚石），是透明的。
/// 瓷不化，里头全是小晶粒，不透
pub fn clear(m: &Material) -> bool {
    let d = m.made;
    let milky = d.protein + d.fiber + d.metal + d.lime + d.fat.min(d.water + d.sugar) * 2.0;
    let gem = d.carbon > 0.9 && m.hard > 0.95;
    !unknown(m) && m.phase == Phase::Solid && m.brk == Break::Shatter && milky < 0.05 && (gem || d.carbon < 0.02 && m.melt.is_finite())
}
/// 这块金属锈了几成，锈是什么颜色、本来是什么颜色。锈一层，部件的颜色就往锈色挪一点，倒着算回来；
/// 涂了别的颜色的不在这条线上，不算
pub fn rust(lib: &Matter, id: MatId, now: [f32; 3]) -> Option<(f32, [f32; 3], [f32; 3])> {
    let m = lib.get(id);
    m.nature.active?;
    let own = Vec3::from_array(m.color);
    let gone = Vec3::from_array(now) - own;
    let ores = lib.mats.iter().filter(|o| o.nature.ore_of == Some(id));
    let best = ores.map(|o| {
        let way = Vec3::from_array(o.color) - own;
        let k = (gone.dot(way) / way.length_squared().max(1e-4)).clamp(0.0, 1.0);
        ((gone - way * k).length(), k, o.color)
    });
    best.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 < 0.02 && b.1 > 0.02).map(|b| (b.1, b.2, m.color))
}
/// 湿了几成、绷了几成、锈了几成挤在一个数里：不到 2 的是湿，往上每 2 一格是绷（8 格），每 16 一格是锈（8 格）
pub fn stamp(wet: f32, tense: f32, rust: f32) -> f32 {
    let q = |x: f32| (x.clamp(0.0, 1.0) * 7.0).ceil();
    wet.clamp(0.0, 1.0) + 2.0 * q(tense) + 16.0 * q(rust)
}
/// 没混匀的一块里，颜色和平均差得最远的是哪样，按体积占几成。混匀的、只有一样的、几样颜色差不多的没有
pub fn odd_one(lib: &Matter, m: &Material) -> Option<(MatId, f32)> {
    if !m.veined || m.blend.len() < 2 {
        return None;
    }
    let own = Vec3::from_array(m.color);
    let room = |x: &(MatId, f32)| x.1 / lib.get(x.0).density;
    let all = m.blend.iter().map(room).sum::<f32>();
    let far = |x: &(MatId, f32)| (Vec3::from_array(lib.get(x.0).color).distance(own), x.0, room(x) / all);
    let (off, id, k) = m.blend.iter().map(far).max_by(|a, b| a.0.total_cmp(&b.0))?;
    (off > 0.03).then_some((id, k.clamp(0.05, 0.95)))
}
/// 上面那样编成一个整数，加在部件的种子上：颜色 12 位、份量八分之几 3 位，见 scene.wgsl 的 dab。没有花纹是 0
pub fn veins(lib: &Matter, m: &Material) -> f32 {
    odd_one(lib, m).map_or(0.0, |(id, k)| (dab(Vec3::from_array(lib.get(id).color)) << 3 | (k * 8.0).round().clamp(1.0, 7.0) as u32) as f32)
}
/// 颜色开方以后每色 4 位
pub fn dab(c: Vec3) -> u32 {
    let q = |x: f32| (x.clamp(0.0, 1.0).sqrt() * 15.0).round() as u32;
    q(c.x) << 8 | q(c.y) << 4 | q(c.z)
}
/// 一撮扬在空中的粉：小、散、离地一截，没落在水里。返回离地多高
pub fn aloft(sim: &Sim, i: usize) -> Option<f32> {
    let p = &sim.parts[i];
    if !p.alive || p.mass > 0.11 || p.level < 2 || p.mix.is_some() || sim.lib().get(p.mat).phase != Phase::Powder {
        return None;
    }
    let at = sim.seen(i).translation;
    let h = at.y - sim.field.level(at.x, at.z).map_or(sim.ground(at.x, at.z), |l| l.0);
    (h > 0.25).then_some(h)
}
/// 烧焦以后往哪变：石灰质多的先黑后白，糖多的熬成焦糖，别的成炭。加在焦了几成上，着色器里拆开
pub fn scorch(m: &Material) -> f32 {
    let d = m.made;
    let dry = (1.0 - d.water).max(0.05);
    let q = |x: f32| (x * 7.0).round();
    2.0 * (q(smooth(0.25, 0.6, d.lime / dry)) + 8.0 * q(smooth(0.55, 0.9, d.sugar / dry)))
}
/// 烧起来什么样：火苗多大，烟多浓。木头那样的都是 1
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blaze {
    pub tall: f32,
    pub smut: f32,
}
/// 木头一平方米放多少热（千瓦）
const WOOD: f32 = 360.0;
/// 火苗跟着放热走。塑料、橡胶、油脂烧起来冒黑烟，酒精、炭几乎没有烟；没写成分的当木头
pub fn blaze(lib: &Matter, m: MatId) -> Blaze {
    let d = lib.get(m).made;
    let Some(r) = lib.burns(m).filter(|_| d.fuel() > 0.0) else { return Blaze { tall: 1.0, smut: 1.0 } };
    let q = r.rate * r.heat / WOOD;
    // 和木头差不多的就当木头，差得多才看得出来
    let tall = if (0.7..1.4).contains(&q) { 1.0 } else { q.powf(0.4).clamp(0.4, 1.5) };
    let smut = (d.fiber + d.protein * 1.4 + d.fat * 1.3 + d.sugar * 0.8 + d.resin * 2.6 + d.carbon * 0.3 + d.spirit * 0.15) / d.fuel();
    Blaze { tall, smut }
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
        // 又轻又软的干蛋白是毛、羽，一丝一丝的；实的是角、甲、皮
        let fluff = d.protein * (1.0 - smooth(150.0, 500.0, m.density)) * (1.0 - smooth(0.05, 0.2, m.hard)) * (1.0 - water);
        // 冻硬了就结实，化开了就没有骨头
        let firm = ((m.hard + (1.0 - m.hard) * 0.55 * stiff) * (1.0 - 0.95 * slump)).clamp(0.0, 1.0);
        // 水、油、蛋白、纤维和颗粒之间的缝都吃声音；冻硬以后吃得少；一块整的玻璃和金属几乎不吃
        let eat = water * 1.3 + d.fat * 1.3 + d.protein * 1.0 + (d.fiber + d.carbon) * 0.72 + d.sugar * 0.5 + d.resin * (0.95 - 1.5 * m.hard).max(0.25) + mineral * if sleek { 0.12 } else { 0.86 };
        let deaf = (eat * (1.0 - 0.45 * stiff) * (1.0 - 0.9 * d.metal)).max(slump).max(if powder { 0.95 } else { 0.0 }).clamp(0.0, 1.0);
        Guise {
            gloss: (d.fat * 1.1 + water * 0.45 + d.sugar * 0.25 + d.resin * (0.30 + 0.9 * m.hard).min(0.65) + if sleek { 0.7 } else { 0.0 } + slump * 0.6 - stiff * 0.3 - d.fiber * 0.3).clamp(0.0, 1.0),
            fiber: (d.fiber * 1.1 + d.protein * d.water * 0.5 + fluff).clamp(0.0, 1.0) * (1.0 - slump),
            grain: if powder { 1.0 } else { (if sleek { 0.0 } else { mineral * 0.9 } + d.sugar * 0.35).clamp(0.0, 1.0) * (1.0 - slump) },
            // 浑的只有薄薄一层透光
            lucid: (1.0 - 0.75 * murk(m)) * (water * 0.7 + d.fat * 0.5 + d.resin * 0.12 + if sleek { 0.5 } else { 0.0 } - mineral * if sleek { 0.0 } else { 0.8 } - d.fiber * 0.6 - d.metal).clamp(0.0, 1.0),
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
/// 一件东西的身板：扁薄几成（0 是一整块，1 是薄片），空心几成，肚子里装了几成满
#[derive(Clone, Copy, Debug, Default)]
pub struct Build {
    pub thin: f32,
    pub hollow: f32,
    pub full: f32,
}
impl Build {
    pub fn of(sim: &Sim, i: usize) -> Build {
        let p = &sim.parts[i];
        let h = sim.girth(i);
        let flat = |h: Vec3| 1.0 - smooth(0.04, 0.35, h.min_element() / h.max_element().max(1e-4));
        // 锅碗瓶罐本来就是空的，装着多少看里头的东西
        if let Some(x) = &p.mix {
            return Build { thin: 0.8, hollow: 1.0, full: x.level(sim.lib()) };
        }
        // 几块板拼成的箱子、桶：合起来占的地方比料多得多，就是空的
        let all = sim.siblings(i);
        if !(4..=40).contains(&all.len()) || sim.is_fixed(i) {
            return Build { thin: flat(h), ..Default::default() };
        }
        let (mut lo, mut hi, mut solid) = (Vec3::MAX, Vec3::MIN, 0.0);
        for j in all {
            let (a, b) = sim.part_aabb(*j);
            (lo, hi) = (lo.min(a), hi.max(b));
            solid += sim.parts[*j].mass / sim.lib().get(sim.parts[*j].mat).density.max(1.0);
        }
        let room = (hi - lo).element_product().max(1e-6);
        Build { thin: flat(h), hollow: 1.0 - smooth(0.10, 0.50, solid / room), full: 0.0 }
    }
}
/// 敲这一件是什么声：材料定底子，软硬和密度定金属的高低长短，薄的、空的响得低而长，装满了就闷
pub fn voice(m: &Material, t: f32, wet: f32, b: Build) -> Stuff {
    let s = stuff(m, t, wet);
    let (pitch, last, firm) = match s {
        Stuff::Made(r) => (r.pitch(), r.last(), r.firm()),
        Stuff::Metal => (520.0, 0.75, 0.95),
        Stuff::Stone => (410.0, 0.030, 0.62),
        Stuff::Wood => (235.0, 0.070, 0.40),
        Stuff::Glass => (1750.0, 0.26, 0.85),
        _ => return s,
    };
    // 声音在里头跑得越快越高（钢约五千米每秒，铅只有一千多）；越硬越不吃声音
    let (k, stay) = if m.made.metal > 0.5 {
        (((m.stiff_at(t) * 1e6 / m.density).sqrt() / 5000.0).clamp(0.22, 1.25).powf(0.7), m.hard.clamp(0.03, 1.0).powf(0.8))
    } else {
        (1.0, 1.0)
    };
    let (k, stay) = if matches!(s, Stuff::Metal) { (k, stay) } else { (1.0, stay.max(0.3)) };
    let open = b.thin.max(b.hollow);
    if open < 0.05 && (k - 1.0).abs() < 0.08 && stay > 0.9 {
        return s;
    }
    let pitch = pitch * k * (1.0 - 0.22 * b.thin) * (1.0 - 0.35 * b.hollow);
    let ring = (1.0 + 4.5 * open * firm) * (1.0 - 0.85 * b.full.min(1.0));
    Stuff::Made(Ring::of(pitch, (last * stay * ring).min(1.3), firm * (1.0 - 0.3 * b.full)))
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
        let at = |m: MatId, t: f32| curd(l.get(m), t, 0.0);
        assert!(at(soup, 95.0) > 0.95 && at(soup, 95.0) <= 1.0, "奶酪浆不透");
        assert!(at(clear, 95.0) < 0.6, "化开的蜡半透");
        for m in [soup, clear] {
            let half = curd(l.get(m), 50.0, 0.5);
            assert!(at(m, 66.0) > at(m, 72.0) && half > at(m, 50.0) && curd(l.get(m), 50.0, 1.0) == 2.0, "先凉得发暗，边凝边哑，凝住是全哑的");
        }
    }
    /// 倒成一池：油和蛋白混在水里的发浑，酒和汽油是清的；水、油、酸和化开的浆还照原来画
    #[test]
    fn pools_are_cloudy_or_clear() {
        let mut l = Matter::default();
        let mut add = |name: &str, props: &[(&str, f64)]| {
            let id = l.add(name, name);
            props.iter().for_each(|(k, v)| l.set(id, k, &Val::Num(*v)).unwrap());
            l.set(id, "phase", &Val::Str("liquid".into())).unwrap();
            haze(&l, id)
        };
        let milk = add("milk", &[("water", 0.87), ("fat", 0.04), ("protein", 0.03), ("sugar", 0.05)]);
        let soy = add("soy", &[("water", 0.93), ("fat", 0.02), ("protein", 0.04)]);
        let wine = add("wine", &[("water", 0.83), ("spirit", 0.12), ("sugar", 0.05)]);
        assert!(milk > 30.0 && soy > 30.0 && milk <= 255.0, "牛奶 {milk}，豆浆 {soy}");
        assert_eq!((wine, add("petrol", &[("spirit", 1.0)])), (1.0, 1.0));
        assert_eq!((add("water", &[]), add("oil", &[("fat", 1.0)])), (0.0, 0.0));
        // 和颜色挤在一个数里，拆得回来
        for c in [0.0f32, 0.136, 0.997] {
            let x = c + 2.0 * milk;
            assert!((x * 0.5).floor() == milk && (x - 2.0 * milk - c).abs() < 1e-4);
        }
    }
    /// 塑料、橡胶、毛、角都只写特性，样子和声音各是各的
    #[test]
    fn plastics_and_hides_tell_apart() {
        let plastic = made(&[("density", 950.0), ("hard", 0.15), ("resin", 1.0)], "crumble");
        let shell = made(&[("density", 1200.0), ("hard", 0.5), ("resin", 1.0)], "crumble");
        let rubber = made(&[("density", 1100.0), ("hard", 0.05), ("resin", 0.95), ("rock", 0.05)], "crumble");
        let wool = made(&[("density", 120.0), ("hard", 0.0), ("protein", 0.95), ("fat", 0.05)], "crumble");
        let horn = made(&[("density", 1300.0), ("hard", 0.4), ("protein", 0.95), ("water", 0.05)], "crumble");
        let g = |m: &Material| Guise::of(m, 18.0, 0.0);
        println!("硬塑料、塑料、橡胶、角、毛的音高和长短：{:?}", [&shell, &plastic, &rubber, &horn, &wool].map(|m| ring(m, 18.0)));
        assert!(g(&shell).gloss > g(&plastic).gloss && g(&plastic).gloss > g(&rubber).gloss, "越硬越光");
        assert!(ring(&shell, 18.0).0 > ring(&rubber, 18.0).0 * 1.5 && ring(&rubber, 18.0).1 < 0.05, "橡胶闷，硬塑料脆");
        assert!(g(&wool).fiber > 0.7 && g(&horn).fiber < 0.1, "毛是一丝丝的，角不是");
        assert!(ring(&horn, 18.0).0 > ring(&wool, 18.0).0 * 1.5);
    }
    /// 火苗跟着放热，烟跟着成分
    #[test]
    fn fires_differ() {
        let mut l = Matter::default();
        let mut add = |name: &str, props: &[(&str, f64)], rate: f32, heat: f32| {
            let id = l.add(name, name);
            props.iter().for_each(|(k, v)| l.set(id, k, &Val::Num(*v)).unwrap());
            l.solo.insert(id, l.reactions.len());
            l.reactions.push(crate::content::matter::Reaction { name: name.into(), title: name.into(), input: vec![(id, 1.0)], out: vec![], air: 1.0, at: 300.0, heat, rate, flame: 900.0, blast: false });
            id
        };
        let wood = add("wood", &[("fiber", 0.95), ("rock", 0.05)], 0.02, 18000.0);
        let plastic = add("plastic", &[("resin", 1.0)], 0.024, 38000.0);
        let bone = add("bone", &[("lime", 0.6), ("protein", 0.3), ("water", 0.1)], 0.006, 6000.0);
        let booze = add("booze", &[("spirit", 1.0)], 0.026, 27000.0);
        let odd = add("odd", &[], 0.1, 90000.0);
        let b = [wood, plastic, bone, booze, odd].map(|m| blaze(&l, m));
        assert_eq!((b[0], b[4]), (Blaze { tall: 1.0, smut: 1.0 }, Blaze { tall: 1.0, smut: 1.0 }));
        assert!(b[1].tall > 1.2 && b[2].tall < 0.6 && b[1].smut > 2.0 && b[3].smut < 0.3, "{b:?}");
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
