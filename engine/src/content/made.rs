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
}
pub const PARTS: [&str; 10] = ["water", "fat", "protein", "fiber", "sugar", "salt", "lime", "rock", "metal", "carbon"];

/// 每一样自己的脾气
struct Trait {
    cp: f32,
    /// 烧一公斤：用多少氧气，出多少水汽，放多少热（千焦），留下多少炭，几度着火
    air: f32,
    steam: f32,
    heat: f32,
    coal: f32,
    at: f32,
}
const fn fuel(cp: f32, air: f32, steam: f32, heat: f32, coal: f32, at: f32) -> Trait {
    Trait { cp, air, steam, heat, coal, at }
}
const fn inert(cp: f32) -> Trait {
    fuel(cp, 0.0, 0.0, 0.0, 0.0, 0.0)
}
#[rustfmt::skip]
const TRAITS: [Trait; 10] = [
    inert(4.18),
    fuel(2.0, 3.40, 1.30, 42000.0, 0.00, 250.0),
    fuel(1.6, 1.50, 0.60, 22000.0, 0.20, 330.0),
    fuel(1.6, 1.25, 0.55, 19920.0, 0.15, 300.0),
    fuel(1.3, 1.07, 0.60, 16000.0, 0.20, 320.0),
    inert(0.9), inert(0.9), inert(0.85), inert(0.45),
    COAL,
];
/// 炭再烧掉一公斤的量，留下来没烧的要从上面扣掉
const COAL: Trait = fuel(1.0, 2.67, 0.0, 32800.0, 0.0, 350.0);
/// 从草那样松到木头那样实（每立方米多少公斤）。松的火钻得进去：着得早，不成炭，有一部分没烧透就成了烟
const LOOSE: f32 = 60.0;
const DENSE: f32 = 600.0;
/// 最松的纤维有几成成了烟
const SMOKE: f32 = 0.26;
/// 水占到这么多，要先烤干才烧得起来
const MOIST: f32 = 0.12;
/// 水占到这么多，化开以后又晾得干
const DAMP: f32 = 0.02;
/// 溶得进水的占到这么多，整块都会化掉
const SOLUBLE: f32 = 0.8;
/// 烤到多少度，里头的水往外跑、蛋白凝住
const ROAST: f32 = 75.0;

impl Made {
    pub fn list(&self) -> [f32; 10] {
        [self.water, self.fat, self.protein, self.fiber, self.sugar, self.salt, self.lime, self.rock, self.metal, self.carbon]
    }
    fn of(l: [f32; 10]) -> Made {
        let [water, fat, protein, fiber, sugar, salt, lime, rock, metal, carbon] = l;
        Made { water, fat, protein, fiber, sugar, salt, lime, rock, metal, carbon }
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
        self.fat + self.protein + self.fiber + self.sugar + self.carbon
    }
    /// 水全跑掉以后
    fn dried(&self) -> Made {
        let k = 1.0 / (1.0 - self.water).max(0.05);
        let mut l = self.list().map(|x| x * k);
        l[0] = 0.0;
        Made::of(l)
    }
    /// 各样按占比平均
    fn mean(&self, f: impl Fn(&Trait) -> f32) -> f32 {
        self.list().iter().zip(&TRAITS).map(|(x, t)| x * f(t)).sum()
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
    /// 冻得脆了几成。里头有水的冻成冰碴，油脂冻硬
    pub fn brittle(&self, t: f32) -> f32 {
        (self.made.water * 2.0 + self.made.fat * 0.8).min(1.0) * part(-t, 0.0, 18.0)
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
    /// 现在比平常韧几倍
    pub fn firm(&self, t: f32) -> f32 {
        (1.0 + 4.0 * self.give(t)) * (1.0 - 0.75 * self.brittle(t))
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
        let (good, bad) = (m.fat + m.protein + m.sugar, m.fiber + m.lime + m.rock + m.metal + m.salt + m.carbon);
        if self.phase == Phase::Gas || good < 0.2 || bad > 0.25 || m.fat > 0.9 {
            return 0.0;
        }
        m.fat * 9000.0 + (m.protein + m.sugar) * 4000.0
    }
}
impl Material {
    /// 还是生的，要弄熟了吃：水多、蛋白也多，像肉、鱼、蛋
    pub fn raw(&self) -> bool {
        self.made.water >= 0.6 && self.made.protein >= 0.1
    }
}
/// 由别的材料变来的那几种，名字怎么接
const MELT: &str = "~melt";
const DRY: &str = "~dry";
const SOL: &str = "~sol";

impl Matter {
    /// 刚登记了 id：看它的成分，把将来会变成的几种也登记上，排在它后面。返回添了几种。
    /// 排在紧后面，以后在材料表末尾添新的，前面的编号都不动
    pub fn sprout(&mut self, id: MatId, num: impl Fn(&str) -> Option<f32>) -> usize {
        let made = Made::of(PARTS.map(|k| num(k).unwrap_or(0.0)));
        if !made.known() || num("phase").is_some() {
            return 0;
        }
        let (name, title) = (self.get(id).name.clone(), self.get(id).title.clone());
        let was = self.mats.len();
        if num("melt").is_some() && num("melts").is_none() {
            self.add(&(name.clone() + MELT), &format!("化开的{title}"));
        }
        if made.fuel() > 0.0 && made.water >= DAMP {
            self.add(&(name.clone() + DRY), &format!("烤干的{title}"));
        }
        if made.sugar + made.salt >= SOLUBLE {
            self.add(&(name + SOL), &format!("{title}水"));
        }
        self.mats.len() - was
    }
    /// 反应表读完以后，把没写的都推出来
    pub fn derive(&mut self) -> Vec<(MatId, String)> {
        let mut bad = vec![];
        for id in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(id);
            if m.made.sum() > 1.001 {
                bad.push((id, format!("成分加起来是 {:.2}，不能超过 1", m.made.sum())));
            } else if m.made.known() && !m.name.contains('~') {
                self.unfold(id);
            }
        }
        if bad.is_empty() {
            for id in (0..self.mats.len() as u16).map(MatId).filter(|i| self.get(*i).made.known()).collect::<Vec<_>>() {
                self.behave(id);
            }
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
        let m = &mut self.mats[id.0 as usize];
        if !has("cp") {
            m.cp = made.mean(|t| t.cp) / made.sum();
        }
        if !has("latent") {
            m.latent = 334.0 * made.water + 160.0 * made.fat + 120.0 * made.sugar + 200.0 * made.metal + 60.0;
        }
        if !has("soften") && m.melt.is_finite() && made.fat + made.sugar > 0.15 {
            m.soften = m.melt - 20.0;
        }
        let base = m.clone();
        if let Some(k) = dry {
            let made = made.dried();
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: brown(base.color),
                phase: Phase::Solid,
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
            let wet = dry.is_some() && steam.is_some();
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                phase: Phase::Liquid,
                friction: 0.2,
                look: 0,
                melt: f32::INFINITY,
                soften: f32::INFINITY,
                freeze: base.melt - 4.0,
                freezes: Some(id),
                boil: if wet { 106.0 } else { f32::INFINITY },
                boils: steam.filter(|_| wet),
                latent_boil: 2257.0 * base.made.water.max(DAMP),
                leaves: dry.filter(|_| wet),
                leave: if wet { 1.0 - base.made.water } else { 0.0 },
                ..base.clone()
            };
            self.mats[id.0 as usize].melts = Some(k);
        }
        if let (Some(k), Some(water)) = (sol, self.find("water")) {
            let w = self.get(water).clone();
            self.mats[k.0 as usize] = Material {
                name: self.get(k).name.clone(),
                title: self.get(k).title.clone(),
                color: std::array::from_fn(|i| w.color[i] * 0.75 + base.color[i] * 0.25),
                density: 1120.0,
                cp: 3.4,
                freeze: f32::NEG_INFINITY,
                freezes: None,
                boil: 102.0,
                boils: steam,
                latent_boil: 2257.0 * (1.0 - SOLVED),
                base: Some(water),
                leaves: Some(id),
                leave: SOLVED,
                conducts: base.made.salt > 0.1,
                made: Made { water: 1.0 - SOLVED, ..Made::of(base.made.list().map(|x| x * SOLVED)) },
                ..w
            };
        }
    }
    /// 会发生哪些反应
    fn behave(&mut self, id: MatId) {
        let m = self.get(id).clone();
        let find = |n: &str| self.find(n);
        let (Some(steam), Some(co2), Some(coal), Some(ash)) = (find("steam"), find("co2"), find("charcoal"), find("ash")) else { return };
        let (water, acid, salt, pulp, sand) = (find("water"), find("acid"), find("salt"), find("pulp"), find("sand"));
        let (made, dry) = (m.made, self.find(&(m.name.clone() + DRY)));
        if !self.solo.contains_key(&id) && made.fuel() > 0.05 && m.phase != Phase::Gas && m.base.is_none() {
            match dry {
                // 先烤干，烤干的才烧得起来
                Some(d) if made.water >= MOIST && m.phase == Phase::Solid => self.react(Reaction {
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
                _ if made.water < MOIST || m.phase == Phase::Liquid => self.react(burning(id, &m, [steam, co2, coal, ash])),
                _ => {}
            }
        }
        let Some(acid) = acid.filter(|a| *a != id && !self.pair.contains_key(&(id, *a)) && m.phase != Phase::Gas) else { return };
        if let (Some(salt), Some(water), Some(rest)) = (salt, water, if made.fuel() > made.rock { pulp } else { sand }) {
            // 石灰质冒泡化掉；蛋白慢慢泡烂；油脂、木头、石头不怕
            let left = 1.0 - made.lime;
            if made.lime >= 0.05 {
                let (x, a) = (0.578 / made.lime, 0.422);
                self.react(Reaction {
                    name: "acid_lime".into(),
                    title: format!("酸蚀{}", m.title),
                    input: norm(vec![(id, x), (acid, a)], x + a),
                    out: norm(vec![(salt, 0.642), (water, 0.104), (co2, 0.254), (rest, x * left)], x + a),
                    air: 0.0,
                    at: -273.0,
                    heat: 60.0 * made.lime,
                    rate: 0.35 * made.lime.max(0.3),
                    flame: 900.0,
                    blast: false,
                });
            } else if made.protein >= 0.1 && made.fat < 0.7 {
                self.react(Reaction {
                    name: format!("{}~acid", m.name),
                    title: format!("酸泡烂了{}", m.title),
                    input: vec![(id, 0.7), (acid, 0.3)],
                    out: vec![(rest, 1.0)],
                    air: 0.0,
                    at: -273.0,
                    heat: 40.0,
                    rate: 0.12 * made.protein,
                    flame: 900.0,
                    blast: false,
                });
            }
        }
        if let (Some(water), Some(sol)) = (water, self.find(&(m.name.clone() + SOL))) {
            if m.phase != Phase::Liquid && !self.pair.contains_key(&(id, water)) {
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
/// 溶到头，一公斤溶液里有多少
const SOLVED: f32 = 0.3;

fn norm(v: Vec<(MatId, f32)>, k: f32) -> Vec<(MatId, f32)> {
    v.into_iter().filter(|x| x.1 > 1e-4).map(|(m, x)| (m, x / k)).collect()
}
/// 烤成焦黄
fn brown(c: [f32; 3]) -> [f32; 3] {
    let to = [0.34, 0.17, 0.07];
    std::array::from_fn(|i| c[i] * 0.45 + to[i] * 0.55)
}
/// 烧掉一公斤会怎样：各样成分烧的加起来，炭和灰留下
fn burning(id: MatId, m: &Material, [steam, co2, coal, ash]: [MatId; 4]) -> Reaction {
    let made = m.made;
    // 松的不成炭
    let thick = ((m.density - LOOSE) / (DENSE - LOOSE)).clamp(0.0, 1.0);
    let left = if m.phase == Phase::Liquid { 0.0 } else { made.mean(|t| t.coal) * thick };
    let fuel = made.fuel();
    let lost = made.fiber * SMOKE * (1.0 - thick);
    let burnt = |f: fn(&Trait) -> f32| made.mean(f) - left * f(&COAL) - lost * f(&TRAITS[3]);
    let (air, vapor) = (burnt(|t| t.air).max(0.0), made.mean(|t| t.steam) + made.water);
    // 没写明的那几成算杂质，和矿物一样留成灰
    let dust = 1.0 - fuel - made.water;
    let gas = 1.0 + air - left - vapor - dust;
    let at = made.mean(|t| if t.heat > 0.0 { t.at } else { 0.0 }) / fuel - 80.0 * (1.0 - thick);
    Reaction {
        name: format!("burn_{}", m.name),
        title: format!("{}燃烧", m.title),
        input: vec![(id, 1.0)],
        out: norm(vec![(coal, left), (ash, dust), (co2, gas), (steam, vapor)], 1.0),
        air,
        at: if m.ignite.is_finite() { m.ignite } else { at },
        heat: (burnt(|t| t.heat) - 2257.0 * made.water).max(1000.0),
        rate: if m.burn > 0.0 { m.burn } else { 0.018 + 0.002 * (1.0 - thick) + 0.012 * made.fat / fuel },
        flame: 850.0 + 100.0 * thick + (100.0 * made.fat + 287.0 * made.carbon) / fuel,
        blast: false,
    }
}
