//! 从成分推出表现。材料只写自己由什么做成、几度变软几度化，
//! 化开、凝住、烤干、焦化、燃烧、冻脆、怕酸、溶不溶于水，都在这里按同一套规则算出来。
//! 这里不认任何一种材料的名字，只认反应最后会剩下的几样公共产物。
//! 材料自己写明的数、反应表里专门写的反应，都比推出来的优先。
use super::matter::*;

/// 一公斤里各有几成。没写的全是零，当作不知道，不去推
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Made {
    pub water: f32,
    /// 油脂、蜡
    pub fat: f32,
    pub protein: f32,
    /// 木头、草、布、纸
    pub fiber: f32,
    /// 糖和淀粉
    pub sugar: f32,
    pub salt: f32,
    /// 石灰质：石灰石、骨头、贝壳
    pub lime: f32,
    /// 别的矿物
    pub rock: f32,
    pub metal: f32,
    /// 炭、煤
    pub carbon: f32,
    /// 胶质：塑料、橡胶、漆、松脂
    pub resin: f32,
    /// 会挥发、一点就着的：酒精、汽油、溶剂
    pub spirit: f32,
}
/// 有几样成分
const N: usize = 12;
pub const PARTS: [&str; N] = ["water", "fat", "protein", "fiber", "sugar", "salt", "lime", "rock", "metal", "carbon", "resin", "spirit"];

/// 每一样自己的脾气
struct Trait {
    cp: f32,
    k: f32,
    density: f32,
    /// 烧一公斤：用多少氧气，出多少水汽，放多少热（千焦），留下多少炭，几度着火
    air: f32,
    steam: f32,
    heat: f32,
    coal: f32,
    at: f32,
}
const fn fuel([cp, k, density]: [f32; 3], air: f32, steam: f32, heat: f32, coal: f32, at: f32) -> Trait {
    Trait { cp, k, density, air, steam, heat, coal, at }
}
const fn inert(cp: f32, k: f32, density: f32) -> Trait {
    fuel([cp, k, density], 0.0, 0.0, 0.0, 0.0, 0.0)
}
/// 照 PARTS 的次序，前三个数是比热、接触导热、实心密度
#[rustfmt::skip]
const TRAITS: [Trait; N] = [
    inert(4.18, 0.6, 1000.0),
    fuel([2.0, 0.20,  900.0], 3.40, 1.30, 42000.0, 0.00, 250.0),
    fuel([1.6, 0.18, 1300.0], 1.50, 0.60, 22000.0, 0.20, 330.0),
    fuel([1.6, 0.18, 1500.0], 1.25, 0.55, 19920.0, 0.15, 300.0),
    fuel([1.3, 0.15, 1500.0], 1.07, 0.60, 16000.0, 0.20, 320.0),
    inert(0.9, 0.5, 2200.0),
    inert(0.9, 0.5, 2600.0),
    inert(0.85, 0.5, 2500.0),
    inert(0.45, 3.0, 7800.0),
    COAL,
    fuel([1.9, 0.15, 1000.0], 3.00, 1.00, 38000.0, 0.05, 340.0),
    fuel([2.4, 0.16,  800.0], 2.10, 1.17, 27000.0, 0.00, 365.0),
];
/// 炭再烧掉一公斤的量，留下来没烧的要从上面扣掉
const COAL: Trait = fuel([1.0, 0.15, 1800.0], 2.67, 0.0, 32800.0, 0.0, 350.0);
/// 从草那样松到木头那样实（每立方米多少公斤）。松的火钻得进去：着得早，不成炭，有一部分没烧透就成了烟
const LOOSE: f32 = 60.0;
const DENSE: f32 = 600.0;
/// 最松的纤维有几成成了烟
const SMOKE: f32 = 0.26;
/// 水占到这么多，要先烤干才烧得起来
const MOIST: f32 = 0.12;
/// 水占到这么多，化开以后又晾得干
const DAMP: f32 = 0.02;
/// 可燃的占到这么多，才烧得动
const LEAN: f32 = 0.05;
/// 溶得进水的占到这么多，整块都会化掉
const SOLUBLE: f32 = 0.8;
/// 烤到多少度，里头的水往外跑、蛋白凝住
const ROAST: f32 = 75.0;

impl Made {
    pub fn list(&self) -> [f32; N] {
        [self.water, self.fat, self.protein, self.fiber, self.sugar, self.salt, self.lime, self.rock, self.metal, self.carbon, self.resin, self.spirit]
    }
    pub(super) fn of(l: [f32; N]) -> Made {
        let [water, fat, protein, fiber, sugar, salt, lime, rock, metal, carbon, resin, spirit] = l;
        Made { water, fat, protein, fiber, sugar, salt, lime, rock, metal, carbon, resin, spirit }
    }
    pub fn sum(&self) -> f32 {
        self.list().iter().sum()
    }
    /// 写了成分没有
    pub fn known(&self) -> bool {
        self.sum() > 0.0
    }
    /// 烧得着的占几成
    pub fn fuel(&self) -> f32 {
        self.fat + self.protein + self.fiber + self.sugar + self.carbon + self.resin + self.spirit
    }
    /// 水和酒精跑掉以后还剩几成
    fn solids(&self) -> f32 {
        (1.0 - self.water - self.spirit).max(0.0)
    }
    /// 一公斤全烧掉要多少氧气，放多少热
    pub(super) fn air(&self) -> f32 {
        self.mean(|t| t.air)
    }
    pub(super) fn heat(&self) -> f32 {
        self.mean(|t| t.heat)
    }
    /// 水全跑掉以后
    fn dried(&self) -> Made {
        // 只写了多少水和酒精、没说别的是什么，剩下的当是矿物
        if self.sum() - self.water - self.spirit < 0.005 {
            return Made { rock: 1.0, ..Made::default() };
        }
        let k = 1.0 / self.solids().max(0.02);
        Made { water: 0.0, spirit: 0.0, ..Made::of(self.list().map(|x| x * k)) }
    }
    /// 化成液体有多稠：蛋白、糖、胶质拉成丝，水一多就稀了；油脂化开和水差不多
    fn thick(&self) -> f32 {
        (self.protein * 3.0 + self.sugar * 1.2 + self.resin + self.fiber * 2.0 + self.rock * 0.5).min(1.0) * (1.0 - self.water * self.water) * 0.95
    }
    /// 几乎全是糖：化得开，化开就焦黄。面粉那样掺着蛋白的不化，直接焦
    fn candy(&self) -> bool {
        self.sugar >= 0.7 && self.protein + self.fiber + self.water < 0.1
    }
    /// 糖浆、蜂蜜：糖占一半以上，里头的水再少也熬得干
    fn syrup(&self) -> bool {
        self.sugar >= 0.5 && self.water >= 0.1 && self.fat < 0.05
    }
    /// 和水混得开的液体：自己里头就化着水、又没有油。酒精、蜂蜜是，汽油、菜油不是。淡的本来就当水用
    fn mixes(&self) -> bool {
        self.water >= 0.02 && self.fat + self.resin < 0.02 && self.sugar + self.spirit >= 0.3
    }
    /// 带着结晶水的盐：胆矾、明矾。一烤水就跑，剩下发白的粉
    fn hydrate(&self) -> bool {
        self.salt >= 0.4 && self.water >= MOIST && self.fuel() < LEAN
    }
    /// 有机质烧光了还立着的骨架：骨头、贝壳
    fn frame(&self) -> f32 {
        let f = self.lime + self.rock;
        if f >= 0.4 && self.metal < 0.1 { f } else { 0.0 }
    }
    /// 走掉 x 成的水
    fn less(&self, x: f32) -> Made {
        let k = 1.0 / (1.0 - x);
        Made { water: (self.water - x).max(0.0) * k, ..Made::of(self.list().map(|v| v * k)) }
    }
    /// 各样按占比平均
    pub(super) fn mean_by(&self, f: impl Fn(usize) -> f32) -> f32 {
        self.list().iter().enumerate().map(|(k, x)| x * f(k)).sum()
    }
    fn mean(&self, f: impl Fn(&Trait) -> f32) -> f32 {
        self.mean_by(|k| f(&TRAITS[k]))
    }
    /// 孔隙占几成。成分按重量写，要把各样占的体积加起来
    pub(super) fn pores(&self, density: f32) -> f32 {
        (1.0 - density * self.mean(|t| 1.0 / t.density) / self.sum()).clamp(0.0, 1.0)
    }
}
/// 从 a 到 b 走了几成
fn part(t: f32, a: f32, b: f32) -> f32 {
    if a.is_finite() && b.is_finite() && b > a { ((t - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 }
}
impl Material {
    /// 热得软了几成：0 照常，1 已经化开。没写几度变软、也推不出来的一直是 0
    pub fn give(&self, t: f32) -> f32 {
        let end = if self.melt.is_finite() { self.melt } else { self.soften + 60.0 };
        part(t, self.soften, end)
    }
    /// 冻得脆了几成。里头有水的冻成冰碴，油脂冻硬，塑料橡胶要冷得多才脆
    pub fn brittle(&self, t: f32) -> f32 {
        ((self.made.water * 2.0 + (self.made.fat + self.made.spirit) * 0.8).min(1.0) * part(-t, 0.0, 18.0)).max(self.glassed(t))
    }
    /// 塑料、橡胶冷到像玻璃一样了几成
    fn glassed(&self, t: f32) -> f32 {
        if self.snap.is_finite() { part(self.snap - t, 0.0, 30.0) } else { 0.0 }
    }
    /// 现在有多硬
    pub fn hard_at(&self, t: f32) -> f32 {
        self.hard * (1.0 - 0.9 * self.give(t)) + 0.25 * self.brittle(t)
    }
    /// 现在是怎么碎的：软了压得扁、拉得长，冻透了一敲就裂
    pub fn brk_at(&self, t: f32) -> Break {
        if self.brittle(t) > 0.5 {
            Break::Shatter
        } else if self.give(t) > 0.3 {
            Break::Ductile
        } else {
            self.brk
        }
    }
    /// 挨一下是扁了、弯了，不是碎了：没写怎么碎的软东西（面团、黄油、湿泥、海绵），和又韧又软的（橡胶、皮子、绳子）。
    /// 多半是水的冻胶一捣就烂，不算；冻透了照样碎
    pub fn dents(&self, t: f32) -> bool {
        let soft = self.pliant && self.hard <= 0.03 && self.made.water < 0.6;
        let limp = self.tough >= 200.0 && self.hard <= 0.1;
        self.phase == Phase::Solid && self.made.known() && (soft || limp) && self.brittle(t) <= 0.5
    }
    /// 现在比平常韧几倍
    pub fn firm(&self, t: f32) -> f32 {
        (1.0 + 4.0 * self.give(t)) * (1.0 - 0.75 * self.brittle(t)) * (1.0 - 0.9 * self.glassed(t))
    }
    /// 现在流起来有多稠：越热越稀，快凝住的时候成了糊
    pub fn thick_at(&self, t: f32) -> f32 {
        let mush = if self.congeals() { 0.5 * (1.0 - part(t, self.freeze, self.freeze + 15.0)) } else { 0.0 };
        (self.thick * (1.0 - 0.6 * part(t, self.freeze, self.freeze + 100.0))).max(mush)
    }
    /// 摊在地上，不等结冰就自己凝得住的：化开的蜡、奶酪、塑料
    pub fn congeals(&self) -> bool {
        self.phase == Phase::Liquid && self.made.known() && self.freezes.is_some() && self.freeze > 10.0 && self.freeze < 400.0
    }
    fn melt_thick(&self) -> f32 {
        if self.thick_given { self.thick } else { self.made.thick() }
    }
    /// 明火对着烧，热有几成当场就把面上化掉：化点越低、化出来越稀、传热越快，越是一层层直接化走。
    /// 冰是一；奶酪化出来又稠又不传热，糊在面上，多半还得慢慢烤；烧红了才化的是零
    pub fn sheds(&self) -> f32 {
        let run = 1.0 - self.melt_thick();
        if self.melts.is_some() { part(-self.melt, -400.0, 0.0) * run * run * (self.k / 0.6).min(1.0) } else { 0.0 }
    }
    /// 又松又薄的一层纤维、绒毛：热和水一下子就透到里头
    pub fn airy(&self) -> bool {
        self.phase == Phase::Solid && self.made.fiber + self.made.protein > 0.5 && self.hard <= 0.05 && self.density <= 500.0
    }
    /// 里头一多半是汁水的固体：土豆、鲜肉。汁水里总有些盐，通得了电
    pub fn juicy(&self) -> bool {
        self.phase == Phase::Solid && self.made.water >= 0.5 && self.made.fuel() >= LEAN && !self.name.ends_with(ICE)
    }
    /// 孔是通着的，水灌得进去：一公斤吸得下一公斤半以上。海绵、钢丝绒
    pub fn open(&self) -> bool {
        self.absorb >= 1.5 && self.phase == Phase::Solid
    }
    /// 木料：硬实的纤维
    pub fn timber(&self) -> bool {
        self.made.fiber > 0.5 && self.hard > 0.2 && self.phase == Phase::Solid
    }
    /// 一把松散的软纤维，搓得成绳
    pub fn wisp(&self) -> bool {
        self.made.fiber > 0.5 && self.hard < 0.05 && self.density < 150.0 && !self.soft && self.phase == Phase::Solid
    }
    /// 填肚子顶不顶用：一公斤多少千卡，零就是不能吃。掺了石头、木头纤维太多的咽不下去
    pub fn food(&self) -> f32 {
        let m = &self.made;
        let (good, bad) = (m.fat + m.protein + m.sugar, m.fiber + m.lime + m.rock + m.metal + m.salt + m.carbon + 3.0 * (m.resin + m.spirit));
        // 几乎全是干蛋白的是毛、角、皮；油脂化得进水的是肥皂
        let hide = m.protein > 0.7 && m.water < 0.2;
        let soap = self.dissolves && m.fat > 0.3;
        if self.barred || self.phase == Phase::Gas || good < 0.05 || good < bad * 0.8 || bad > 0.25 || m.fat > 0.9 || hide || soap {
            return 0.0;
        }
        m.fat * 9000.0 + (m.protein + m.sugar) * 4000.0
    }
}
impl Material {
    /// 吃草的牲口爱不爱吃：松散的草料，或者几乎全是糖的
    pub fn fodder(&self) -> bool {
        let m = &self.made;
        let hay = m.fiber > 0.8 && self.density < 200.0 && self.phase != Phase::Gas;
        hay || m.sugar > 0.8
    }
    /// 一公斤烧出多少一氧化碳、里头有多少硫。塑料、橡胶、松脂烧不干净，总有一点碳没烧透
    fn fouls(&self) -> (f32, f32) {
        let m = &self.made;
        (SOOTY * m.resin, self.nature.sulfide.min((1.0 - m.fuel() - m.water).max(0.0)))
    }
    /// 酸液、碱液：里头多半是水，本身又不是谁的溶液
    fn bath(&self) -> bool {
        self.phase == Phase::Liquid && self.nature.sour + self.nature.alkali > 0.0 && self.made.water < 0.5 && self.base.is_none()
    }
    /// 多半是糖的固体
    fn sweet(&self) -> bool {
        matches!(self.phase, Phase::Solid | Phase::Powder) && self.made.sugar >= 0.5 && !self.name.contains('~')
    }
    /// 还是生的，要弄熟了吃：水多、蛋白也多，像肉、鱼、蛋
    pub fn raw(&self) -> bool {
        self.made.water >= 0.6 && self.made.protein >= 0.1
    }
}
/// 由别的材料变来的那几种，名字怎么接
const MELT: &str = "~melt";
const DRY: &str = "~dry";
const SOL: &str = "~sol";
/// 液体冻上的、烫熟凝住的、烧开跑掉的
const ICE: &str = "~ice";
pub(super) const SET: &str = "~set";
pub(super) const GAS: &str = "~gas";
/// 糖水放成的酒，汤水里凝出来的块
pub(super) const BREWED: &str = "~wine";
pub(super) const CURD: &str = "~curd";
/// 糖至少这么多才发得起来；蛋白至少这么多才结得成块
const SWEET: f32 = 0.06;
const MILKY: f32 = 0.015;
/// 有机质烧光以后剩下的白骨架
const BONE: &str = "~burnt";
/// 糖几度化开
const CANDY: f32 = 160.0;
/// 化开的糖熬到几度焦成炭，一公斤剩下几成炭，别的都是水
const SCORCH: f32 = 230.0;
const CHAR: f32 = 0.42;
/// 液体里水占到这么多，就像水一样结冰、烧开
const WATERY: f32 = 0.3;
/// 蛋白占到这么多，一烫就凝住：蛋液、血
const CURDS: f32 = 0.08;
/// 凝住的时候跑掉几成水
const WEEP: f32 = 0.15;
/// 酒精占到这么多，烧开跑掉的是一团点得着的气
const HEADY: f32 = 0.2;
/// 一公斤净放这么多千焦，液体才烧得起来。牛奶、果汁烧不着
const LIVELY: f32 = 6000.0;
/// 水占到这么多，里头的油就点不着了
const SOGGY: f32 = 0.5;

/// 液体受热以后走哪条路
#[derive(PartialEq)]
enum Boil {
    /// 凝住
    Set,
    /// 跑掉水汽，剩下干的
    Dry,
    /// 变成点得着的气
    Fume,
    No,
}
fn boiling(made: &Made, boils: bool) -> Boil {
    if made.water >= 0.4 && made.protein >= CURDS {
        Boil::Set
    } else if made.spirit >= HEADY || boils && made.water < WATERY && made.fuel() > 0.5 {
        Boil::Fume
    } else if made.water >= WATERY || made.syrup() {
        Boil::Dry
    } else {
        Boil::No
    }
}

impl Matter {
    /// 刚登记了 id：看它的成分，把将来会变成的几种也登记上，排在它后面。返回添了几种。
    /// 排在紧后面，以后在材料表末尾添新的，前面的编号都不动
    pub fn sprout(&mut self, id: MatId, num: impl Fn(&str) -> Option<f32>) -> usize {
        let made = Made::of(PARTS.map(|k| num(k).unwrap_or(0.0)));
        let phase = num("phase").unwrap_or(0.0);
        // 气和自己写明了怎么变的（铁水）不用管
        if !made.known() || phase == 3.0 || num("freezes").is_some() || num("boils").is_some() {
            return 0;
        }
        let (name, title) = (self.get(id).name.clone(), self.get(id).title.clone());
        let was = self.mats.len();
        if phase == 2.0 {
            let way = boiling(&made, num("boil").is_some());
            if made.water >= WATERY || num("freeze").is_some() {
                self.add(&(name.clone() + ICE), &format!("冻住的{title}"));
            }
            if way == Boil::Set {
                self.add(&(name.clone() + SET), &format!("凝住的{title}"));
            } else if made.protein >= MILKY && made.water >= 0.5 {
                self.add(&(name.clone() + CURD), &format!("{title}结的块"));
            } else if made.sugar >= SWEET && made.water >= 0.4 && made.spirit < 0.1 && !made.mixes() {
                self.add(&(name.clone() + BREWED), &format!("{title}酿的酒"));
            }
            if (way == Boil::Set || way == Boil::Dry) && made.solids() >= DAMP {
                self.add(&(name.clone() + DRY), &format!("熬干的{title}"));
            }
            if way == Boil::Fume {
                self.add(&(name.clone() + GAS), &format!("{title}的气"));
            }
            if made.mixes() {
                self.add(&(name.clone() + SOL), &format!("兑水的{title}"));
                if made.sugar >= 0.5 {
                    self.add(&(name + BREWED), &format!("{title}酿的酒"));
                }
            }
            return self.mats.len() - was;
        }
        if (num("melt").is_some() || made.candy()) && num("melts").is_none() {
            self.add(&(name.clone() + MELT), &format!("化开的{title}"));
        }
        if made.candy() {
            self.add(&(name.clone() + DRY), &format!("焦黄的{title}"));
        } else if made.hydrate() && phase != 2.0 || (made.fuel() > 0.0 || made.water >= MOIST && made.frame() > 0.0) && made.water >= DAMP {
            self.add(&(name.clone() + DRY), &format!("烤干的{title}"));
        }
        if made.fuel() >= LEAN && made.frame() > 0.0 && phase == 0.0 {
            self.add(&(name.clone() + BONE), &format!("烧白的{title}"));
        }
        if num("dissolves").map_or(made.sugar + made.salt >= SOLUBLE, |x| x != 0.0) {
            self.add(&(name.clone() + SOL), &format!("{title}水"));
            if made.sugar >= 0.5 {
                self.add(&(name + BREWED), &format!("{title}酿的酒"));
            }
        }
        self.mats.len() - was
    }
    /// 糖一类的东西化在酸液、碱液里的样子：酸和碱多半是水，水里化得掉的，它们也化得掉。
    /// 从化学性格来的几种样子也在这里占名字，见 forms.rs。
    /// 盐不算：浓酸里化不开多少。r 是刚登记的那样在草稿 rough 里的编号，跟排在它前面的配对，后来添的不打乱前面的编号
    pub fn sprout_baths(&mut self, r: MatId, rough: &Matter) -> usize {
        let forms = self.sprout_forms(r, rough);
        let was = self.mats.len();
        for o in (0..r.0).map(MatId) {
            let (a, b) = (rough.get(r), rough.get(o));
            for (x, l) in [(a, b), (b, a)] {
                if x.sweet() && l.bath() && self.find(&(x.name.clone() + SOL)).is_some() {
                    self.add(&format!("{}~{}", x.name, l.name), &format!("化了{}的{}", x.title, l.title));
                }
            }
        }
        self.mats.len() - was + forms
    }
    /// 填好化在酸碱里的样子：还是酸，只是淡了些；熬干了剩下化进去的
    fn solve_in_baths(&mut self) {
        let all = || (0..self.mats.len() as u16).map(MatId);
        let sweets: Vec<MatId> = all().filter(|x| self.get(*x).sweet()).collect();
        let baths: Vec<MatId> = all().filter(|l| self.get(*l).bath()).collect();
        for (x, l) in sweets.iter().flat_map(|x| baths.iter().map(move |l| (*x, *l))) {
            let (s, b) = (self.get(x).clone(), self.get(l).clone());
            let name = format!("{}~{}", s.name, b.name);
            let Some(k) = self.find(&name) else { continue };
            let more = |a: f32, b: f32| a * (1.0 - SOLVED) + b * SOLVED;
            self.mats[k.0 as usize] = Material {
                name: name.clone(),
                title: self.get(k).title.clone(),
                color: std::array::from_fn(|i| more(b.color[i], s.color[i])),
                density: 1.0 / more(1.0 / b.density, 1.0 / s.density),
                cp: more(b.cp, s.cp),
                latent_boil: b.latent_boil * (1.0 - SOLVED),
                base: Some(l),
                leaves: Some(x),
                leave: SOLVED,
                nature: b.nature.thinned(1.0 - SOLVED),
                ..b.clone()
            };
            self.react(Reaction {
                name,
                title: format!("{}化进{}里", s.title, b.title),
                input: vec![(x, SOLVED), (l, 1.0 - SOLVED)],
                out: vec![(k, 1.0)],
                air: 0.0,
                at: 0.0,
                heat: 0.0,
                rate: 0.1,
                flame: 900.0,
                blast: false,
            });
        }
    }
    /// 反应表读完以后，把没写的都推出来
    pub fn derive(&mut self) -> Vec<(MatId, String)> {
        let mut bad = vec![];
        self.ionize();
        for id in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(id);
            if m.made.sum() > 1.001 {
                bad.push((id, format!("成分加起来是 {:.2}，不能超过 1", m.made.sum())));
            } else if m.made.known() && !m.name.contains('~') {
                self.unfold(id);
            }
        }
        if bad.is_empty() {
            self.solve_in_baths();
            self.rehydrate();
            self.kindle();
            self.dissolve();
            self.forms();
            self.laws();
            self.note_gases();
            self.explode();
            for id in (0..self.mats.len() as u16).map(MatId).filter(|i| self.get(*i).made.known()).collect::<Vec<_>>() {
                self.behave(id);
            }
            self.oxidize();
            self.age();
            self.stiffen();
        }
        bad
    }
    /// 填好它自己没写的数，再填它化开、烤干、溶进水里的样子
    fn unfold(&mut self, id: MatId) {
        let (made, steam) = (self.get(id).made, self.find("steam"));
        let given = self.given.get(&id).cloned().unwrap_or_default();
        let has = |k: &str| given.iter().any(|g| g == k);
        let of = |s: &Matter, tail: &str| s.find(&(s.get(id).name.clone() + tail));
        let (melt, dry, sol) = (of(self, MELT), of(self, DRY), of(self, SOL));
        let (ice, set, gas) = (of(self, ICE), of(self, SET), of(self, GAS));
        let (white, coal) = (of(self, BONE), self.find("charcoal"));
        let m = &mut self.mats[id.0 as usize];
        if !has("melt") && made.candy() {
            m.melt = CANDY;
        }
        m.pliant = has("hard") && !has("break");
        if m.phase == Phase::Liquid {
            m.thick = m.melt_thick();
        }
        if !has("conducts") {
            m.conducts = made.metal >= 0.5 || m.phase == Phase::Liquid && made.water >= WATERY;
        }
        // 掺一两成胶粘起来的（软磁片）也是靠胶才软
        if !has("snap") && made.resin >= 0.15 {
            m.snap = -20.0;
        }
        if !has("cp") {
            m.cp = made.mean(|t| t.cp) / made.sum();
        }
        if !has("k") || !has("absorb") {
            let (sum, pores) = (made.sum(), made.pores(m.density));
            if !has("k") {
                m.k = made.mean(|t| t.k) / sum * (1.0 - 0.8 * pores);
            }
            if !has("absorb") && matches!(m.phase, Phase::Solid | Phase::Powder) {
                m.absorb = (pores * (0.2 + 0.8 * made.fiber / sum)).clamp(0.0, 1.0);
            }
        }
        if !has("latent") {
            m.latent = 334.0 * made.water + 160.0 * made.fat + 120.0 * made.sugar + 200.0 * made.metal + 100.0 * made.resin + 60.0;
        }
        if !has("soften") && m.melt.is_finite() && made.fat + made.sugar > 0.15 {
            m.soften = m.melt - 20.0;
        }
        // 塑料、松脂没到化开就早早软了
        if !has("soften") && m.melt.is_finite() && made.resin > 0.3 {
            m.soften = m.melt - 50.0;
        }
        if m.phase == Phase::Liquid {
            let given = [has("freeze"), has("boil"), has("latent_boil")];
            return self.unfold_liquid(id, given, [ice, set, dry, gas]);
        }
        let base = m.clone();
        if let Some(k) = white {
            // 只剩石灰和矿物：发白、发脆，不烧了，酸里还是冒泡
            let all = made.lime + made.rock + made.salt;
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: std::array::from_fn(|i| base.color[i] * 0.2 + [0.93, 0.92, 0.89][i] * 0.8),
                density: base.density * all,
                tough: base.tough * 0.15,
                hard: base.hard * 0.5,
                brk: Break::Crumble,
                melt: f32::INFINITY,
                soften: f32::INFINITY,
                melts: None,
                made: Made { lime: made.lime / all, rock: made.rock / all, salt: made.salt / all, ..Made::default() },
                ..base.clone()
            };
        }
        if let (Some(k), true) = (dry, made.candy()) {
            // 化过一回的糖：焦黄，还化得开
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: caramel(base.color),
                brk: Break::Shatter,
                melts: melt,
                ..base.clone()
            };
        } else if let Some(k) = dry {
            let made = made.dried();
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: if base.made.hydrate() { pale(base.color) } else { brown(base.color) },
                phase: if base.made.hydrate() { base.phase } else { Phase::Solid },
                density: base.density * (1.0 - 0.5 * base.made.water),
                cp: made.mean(|t| t.cp) / made.sum(),
                tough: base.tough * 0.6,
                hard: base.hard.max(0.15),
                absorb: base.absorb.max(0.1),
                melt: f32::INFINITY,
                soften: f32::INFINITY,
                melts: None,
                made,
                ..base.clone()
            };
        }
        if let Some(k) = melt {
            // 有水的烧开了会干掉，剩下烤干的那种
            let wet = dry.is_some() && steam.is_some() && !made.candy();
            // 糖接着熬就焦：水跑光，剩下炭
            let coal = coal.filter(|_| made.candy() && steam.is_some());
            self.mats[k.0 as usize] = Material {
                color: if made.candy() { caramel(base.color) } else { base.color },
                thick: base.melt_thick(),
                absorb: 0.0,
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                phase: Phase::Liquid,
                // 泡沫、绒毛里的空气跑光了，化出来是实的
                density: base.density.max(800.0),
                friction: 0.2,
                look: 0,
                melt: f32::INFINITY,
                soften: f32::INFINITY,
                freeze: base.melt - 4.0,
                freezes: Some(dry.filter(|_| made.candy()).unwrap_or(id)),
                boil: if wet { 106.0 } else if coal.is_some() { SCORCH } else { f32::INFINITY },
                boils: steam.filter(|_| wet || coal.is_some()),
                latent_boil: if coal.is_some() { 1200.0 } else { 2257.0 * base.made.water.max(DAMP) },
                leaves: dry.filter(|_| wet).or(coal),
                leave: if wet { 1.0 - base.made.water } else if coal.is_some() { CHAR } else { 0.0 },
                ..base.clone()
            };
            self.mats[id.0 as usize].melts = Some(k);
        }
        self.solution(id, sol);
    }
    /// 失了水的盐碰着水，又变回原来的颜色，放出热
    fn rehydrate(&mut self) {
        let Some(water) = self.find("water") else { return };
        for id in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(id);
            let Some(dry) = self.find(&(m.name.clone() + DRY)).filter(|_| m.made.hydrate() && m.phase != Phase::Liquid) else { continue };
            let (name, title, w) = (format!("{}~rehydrate", m.name), format!("{}吸了水", self.get(dry).title), m.made.water);
            self.react(Reaction { name, title, input: vec![(dry, 1.0 - w), (water, w)], out: vec![(id, 1.0)], air: 0.0, at: 0.0, heat: 200.0, rate: 0.3, flame: 100.0, blast: false });
        }
    }
    /// 化在水里、兑了水的样子
    pub(super) fn solution(&mut self, id: MatId, sol: Option<MatId>) {
        let (base, steam) = (self.get(id).clone(), self.find("steam"));
        if let (Some(k), Some(water)) = (sol, self.find("water")) {
            let w = self.get(water).clone();
            // 酒精和水一起烧开跑光，不留下什么
            let stays = base.made.spirit < HEADY;
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: std::array::from_fn(|i| w.color[i] * 0.75 + base.color[i] * 0.25),
                density: if base.phase == Phase::Liquid { 1.0 / (SOLVED / base.density + (1.0 - SOLVED) / 1000.0) } else { 1120.0 },
                cp: 3.4,
                freeze: f32::NEG_INFINITY,
                freezes: None,
                boil: 102.0,
                boils: steam,
                latent_boil: 2257.0 * (1.0 - SOLVED),
                base: Some(water),
                leaves: Some(id).filter(|_| stays),
                leave: if stays { SOLVED } else { 0.0 },
                conducts: base.made.salt > 0.1,
                made: Made { water: 1.0 - SOLVED + base.made.water * SOLVED, ..Made::of(base.made.list().map(|x| x * SOLVED)) },
                nature: base.nature.thinned(SOLVED),
                ..w
            };
            self.brew(k, id);
        }
    }
    /// 液体：冷了冻上，热了凝住、熬干或者跑成气
    fn unfold_liquid(&mut self, id: MatId, [freeze, boil, latent]: [bool; 3], [ice, set, dry, gas]: [Option<MatId>; 4]) {
        let steam = self.find("steam");
        let way = boiling(&self.get(id).made, boil);
        let m = &mut self.mats[id.0 as usize];
        let made = m.made;
        let more = |a: f32, b: f32| (1.0 - a) * b;
        if let Some(k) = ice {
            if !freeze {
                m.freeze = -(6.0 * made.sugar + 60.0 * made.salt + 90.0 * made.spirit).min(60.0);
            }
            m.freezes = Some(k);
        }
        let (at, need, to, left, leave) = match way {
            Boil::Set => (72.0, 2257.0 * WEEP, steam, set, 1.0 - WEEP),
            Boil::Dry => (100.5, 2257.0 * made.water, steam, dry, if dry.is_some() { made.solids() } else { 0.0 }),
            Boil::Fume => (78.0 + 22.0 * made.water, 850.0 + 1400.0 * made.water, gas, None, 0.0),
            Boil::No => (f32::INFINITY, 2257.0, None, None, 0.0),
        };
        if way != Boil::No {
            if !boil {
                m.boil = at;
            }
            if !latent {
                m.latent_boil = need;
            }
            (m.boils, m.leaves, m.leave) = (to, left, leave);
        }
        let base = m.clone();
        // 换成另一种样子：名字和自己怎么变都不跟着原来的
        let turn = |s: &Matter, k: MatId| Material {
            name: s.get(k).name.clone(),
            title: s.get(k).title.clone(),
            phase: Phase::Solid,
            friction: 0.6,
            freeze: f32::NEG_INFINITY,
            freezes: None,
            boil: f32::INFINITY,
            boils: None,
            base: None,
            leaves: None,
            leave: 0.0,
            corrodes: false,
            conducts: false,
            ..base.clone()
        };
        if let Some(k) = ice {
            let wet = made.water + made.spirit > 0.5;
            self.mats[k.0 as usize] = Material {
                // 水结冰会胀，浮在面上；油一凉就缩，沉到底下
                density: base.density * if wet { 0.94 } else { 1.05 },
                tough: if wet { 6.0 } else { 30.0 },
                hard: if wet { 0.25 } else { 0.08 },
                friction: 0.1,
                brk: if wet { Break::Shatter } else { Break::Crumble },
                melt: base.freeze,
                melts: Some(id),
                k: if wet { 0.6 } else { base.k },
                ..turn(self, k)
            };
        }
        if let Some(k) = set {
            self.mats[k.0 as usize] = Material {
                color: std::array::from_fn(|i| more(0.4, base.color[i]) + 0.4 * [0.96, 0.92, 0.80][i]),
                tough: 40.0,
                hard: 0.03,
                made: made.less(WEEP),
                ..turn(self, k)
            };
        }
        if let Some(k) = dry {
            let made = made.dried();
            self.mats[k.0 as usize] = Material {
                color: std::array::from_fn(|i| more(0.3, base.color[i]) + 0.3 * [0.34, 0.17, 0.07][i]),
                density: (base.density * 0.6).max(300.0),
                cp: made.mean(|t| t.cp) / made.sum(),
                tough: 15.0,
                hard: 0.1,
                made,
                ..turn(self, k)
            };
        }
        if let Some(k) = self.find(&(self.get(id).name.clone() + CURD)) {
            // 油脂和蛋白聚成块，六成是水
            let sum = (made.fat + made.protein) / (1.0 - super::laws::MOISTURE);
            self.mats[k.0 as usize] = Material {
                color: std::array::from_fn(|i| more(0.5, base.color[i]) + 0.5 * [0.97, 0.94, 0.85][i]),
                density: 1050.0,
                tough: 30.0,
                hard: 0.02,
                made: Made { water: super::laws::MOISTURE, fat: made.fat / sum, protein: made.protein / sum, ..Made::default() },
                nature: Default::default(),
                ..turn(self, k)
            };
        }
        match self.find(&(self.get(id).name.clone() + SOL)) {
            Some(sol) => self.solution(id, Some(sol)),
            None => self.brew(id, id),
        }
        if let Some(k) = gas {
            self.mats[k.0 as usize] = Material { phase: Phase::Gas, density: 1.5, cp: 1.6, ..turn(self, k) };
        }
    }
    /// 糖水 from 放成的酒：糖变成酒精，跑掉一些气。名字跟着 id 走
    fn brew(&mut self, from: MatId, id: MatId) {
        let Some(k) = self.find(&(self.get(id).name.clone() + BREWED)) else { return };
        let (l, own) = (self.get(from).clone(), self.get(k).clone());
        let (s, m) = (l.made.sugar, l.made);
        let left = 1.0 - s * (1.0 - super::laws::TIPPLE);
        let made = Made { sugar: 0.0, spirit: m.spirit + s * super::laws::TIPPLE, ..m };
        self.mats[k.0 as usize] = Material { name: own.name, title: own.title, made: Made::of(made.list().map(|x| x / left)), density: l.density * 0.92, leave: 0.0, leaves: None, base: None, ..l };
    }
    /// 会发生哪些反应
    fn behave(&mut self, id: MatId) {
        let m = self.get(id).clone();
        let find = |n: &str| self.find(n);
        let (Some(steam), Some(co2), Some(coal), Some(ash)) = (find("steam"), find("co2"), find("charcoal"), find("ash")) else { return };
        let bad = [find("monoxide").unwrap_or(co2), find("so2").unwrap_or(co2)];
        let water = find("water");
        // 凝住的蛋接着烤，和蛋液熬干了是同一种东西
        let root = m.name.split('~').next().unwrap_or(&m.name);
        let (made, dry) = (m.made, self.find(&(root.to_owned() + DRY)).filter(|d| *d != id && !m.made.candy() && m.phase != Phase::Liquid && !m.name.ends_with(ICE)));
        if m.phase == Phase::Gas {
            if !self.solo.contains_key(&id) && made.fuel() > 0.2 {
                // 遇到火从一头烧到另一头，和沼气一样
                let rate = if m.burn_given { m.burn } else { 1.0 };
                self.react(Reaction { rate, blast: true, ..burning(id, &m, [steam, co2, coal, ash], bad) });
            }
            return;
        }
        // 冻着的要先化开
        let clay = made.fuel() < LEAN && dry.is_some();
        if !self.solo.contains_key(&id) && (made.fuel() >= LEAN || clay) && m.base.is_none() && !m.name.ends_with(ICE) {
            match dry {
                // 先烤干，烤干的才烧得起来
                Some(d) if made.water >= MOIST => self.react(Reaction {
                    name: format!("{}~roast", m.name),
                    title: format!("{}烤干了", m.title),
                    input: vec![(id, 1.0)],
                    out: vec![(d, 1.0 - made.water), (steam, made.water)],
                    air: 0.0,
                    at: ROAST,
                    heat: -(2257.0 * made.water + 60.0),
                    // 多热就跑多快：水没干，烫不过这个温度多少
                    rate: 3.0,
                    flame: 900.0,
                    blast: false,
                }),
                _ if clay => {}
                _ if m.phase == Phase::Liquid => {
                    // 跑得成气的才在面上着火。糖、蛋白跑不成气，只会焦；
                    // 一多半是水的，油裹在水里也跑不出来，得先把水烧干
                    let out = if made.water < SOGGY { 1.0 } else { 0.0 };
                    let airs = Made { fat: made.fat * out, resin: made.resin * out, spirit: made.spirit, ..Made::default() };
                    if airs.mean(|t| t.heat) - 2257.0 * made.water >= LIVELY {
                        self.react(burning(id, &m, [steam, co2, coal, ash], bad));
                    }
                }
                _ if made.water < MOIST => match self.find(&(m.name.clone() + BONE)) {
                    Some(white) => self.react(skeleton(&m, burning(id, &m, [steam, co2, coal, ash], bad), [white, steam, co2], bad)),
                    None => self.react(burning(id, &m, [steam, co2, coal, ash], bad)),
                },
                _ => {}
            }
        }
        if let (Some(water), Some(sol)) = (water, self.find(&(m.name.clone() + SOL))) {
            if !self.pair.contains_key(&(id, water)) {
                self.react(Reaction {
                    name: format!("{}~sol", m.name),
                    title: format!("{}化进水里", m.title),
                    input: vec![(id, SOLVED), (water, 1.0 - SOLVED)],
                    out: vec![(sol, 1.0)],
                    air: 0.0,
                    at: 0.0,
                    heat: 0.0,
                    rate: 0.1,
                    flame: 900.0,
                    blast: false,
                });
            }
        }
    }
}
/// 一公斤胶质冒出多少一氧化碳；每公斤一氧化碳比烧透了少用多少氧、少放多少热；硫一公斤放多少热
const SOOTY: f32 = 0.08;
const CO_AIR: f32 = 0.571;
const CO_HEAT: f32 = 10100.0;
const BRIM: f32 = 9300.0;
/// 溶到头，一公斤溶液里有多少
pub(super) const SOLVED: f32 = 0.3;

fn norm(v: Vec<(MatId, f32)>, k: f32) -> Vec<(MatId, f32)> {
    v.into_iter().filter(|x| x.1 > 1e-4).map(|(m, x)| (m, x / k)).collect()
}
/// 有机质烧掉，骨架留着：先焦黑，烧透了变白，火小，也不那么烫
fn skeleton(m: &Material, r: Reaction, [white, steam, co2]: [MatId; 3], bad: [MatId; 2]) -> Reaction {
    let made = m.made;
    let (co, sulfur) = m.fouls();
    let (left, air) = (made.lime + made.rock + made.salt, made.mean(|t| t.air) - CO_AIR * co + sulfur);
    let vapor = made.mean(|t| t.steam) + made.water;
    Reaction { out: norm(vec![(white, left), (co2, 1.0 + air - left - vapor - co - 2.0 * sulfur), (steam, vapor), (bad[0], co), (bad[1], 2.0 * sulfur)], 1.0), air, rate: if m.burn > 0.0 { m.burn } else { 0.025 }, ..r }
}
/// 糖熬成的琥珀色
fn caramel(c: [f32; 3]) -> [f32; 3] {
    let to = [0.62, 0.30, 0.06];
    std::array::from_fn(|i| c[i] * 0.2 + to[i] * 0.8)
}
/// 失了结晶水，发白
fn pale(c: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| c[i] * 0.15 + [0.93, 0.93, 0.92][i] * 0.85)
}
/// 烤成焦黄
fn brown(c: [f32; 3]) -> [f32; 3] {
    let to = [0.34, 0.17, 0.07];
    std::array::from_fn(|i| c[i] * 0.45 + to[i] * 0.55)
}
/// 烧掉一公斤会怎样：各样成分烧的加起来，炭和灰留下
fn burning(id: MatId, m: &Material, [steam, co2, coal, ash]: [MatId; 4], bad: [MatId; 2]) -> Reaction {
    let made = m.made;
    // 松的不成炭
    let thick = ((m.density - LOOSE) / (DENSE - LOOSE)).clamp(0.0, 1.0);
    let left = if m.phase == Phase::Liquid { 0.0 } else { made.mean(|t| t.coal) * thick };
    let fuel = made.fuel();
    // 掺着很多石头、石灰的，火小，也没那么烫
    let rich = ((fuel + made.water) / 0.9).min(1.0);
    let lost = made.fiber * SMOKE * (1.0 - thick);
    let burnt = |f: fn(&Trait) -> f32| made.mean(f) - left * f(&COAL) - lost * f(&TRAITS[3]);
    let (co, sulfur) = m.fouls();
    let (air, vapor) = ((burnt(|t| t.air) - CO_AIR * co + sulfur).max(0.0), made.mean(|t| t.steam) + made.water);
    // 没写明的那几成算杂质，和矿物一样留成灰
    let dust = 1.0 - fuel - made.water - sulfur;
    let gas = 1.0 + air - left - vapor - dust - co - 2.0 * sulfur;
    let at = made.mean(|t| if t.heat > 0.0 { t.at } else { 0.0 }) / fuel - 80.0 * (1.0 - thick);
    // 会挥发的，快烧开时面上那层气先着
    let at = if m.boils.is_some() && made.water < WATERY.max(made.spirit) && m.phase == Phase::Liquid { at.min(m.boil - 10.0) } else { at };
    Reaction {
        name: format!("burn_{}", m.name),
        title: format!("{}燃烧", m.title),
        input: vec![(id, 1.0)],
        out: norm(vec![(coal, left), (ash, dust), (co2, gas), (steam, vapor), (bad[0], co), (bad[1], 2.0 * sulfur)], 1.0),
        air,
        at: if m.ignite.is_finite() { m.ignite } else { at },
        heat: (burnt(|t| t.heat) - 2257.0 * made.water - CO_HEAT * co + BRIM * sulfur).max(1000.0),
        rate: if m.burn > 0.0 { m.burn } else { rich * (0.018 + 0.002 * (1.0 - thick) + (0.012 * made.fat + 0.004 * made.resin + 0.006 * made.spirit) / fuel) },
        flame: (850.0 + 100.0 * thick + (100.0 * (made.fat + made.resin) + 287.0 * made.carbon) / fuel) * rich.powf(0.35),
        blast: false,
    }
}
