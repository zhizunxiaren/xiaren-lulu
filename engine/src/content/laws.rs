//! 化学的通用规律：从材料的化学性格（nature.rs）和成分（made.rs）推出两样东西碰到一起会怎样。
//! 这里不认任何一种材料的名字，只认反应最后会剩下的几样公共产物。反应表里专门写了的优先。
//! 一切按“份”算：各要多少克由性格定，热量由两边的差定，所以质量和能量都有来处。
use super::matter::*;
use super::nature::Nature;
use super::made::{BREWED, CURD, GAS, SET};

/// 一份活泼度（伏）值多少热（千焦）
const VOLT: f32 = 96.5;
/// 比氢活泼这么多，在碱水里才换得出氢
const BASIC: f32 = 0.83;
/// 这么活泼的见水就烧起来：钠、钾、钙
const WILD: f32 = 2.5;
/// 从这么活泼起，强碱也蚀得动：铝、锌
const BOTH: f32 = 0.7;
/// 一份酸碱中和放多少热；一份石灰质遇酸放多少热
const NEUTRAL: f32 = 56.0;
const CHALK: f32 = 5.2;
/// 一公斤石灰质算多少份碱，遇酸冒多少二氧化碳
const LIME: f32 = 20.0;
const LIME_GAS: f32 = 0.44;
/// 炭：一份多少克，抓住一份氧放多少热，几度才抢得动
const COAL: (f32, f32, f32) = (3.0, 98.4, 1000.0);
/// 金属粉几度开始抢别人的氧
const SEIZE: f32 = 900.0;
/// 一公斤油脂要多少份碱才全成皂
const SOAP: f32 = 3.5;
/// 供氧的够烧掉这么多成，混匀了一点就炸
const ENOUGH: f32 = 0.3;
/// 炸开时，烧掉的和放出的氧连同氮气，一共变成多少倍的烟
const PUFF: f32 = 1.25;
/// 铁泡在水里每平方米每秒锈掉多少公斤；盐水里快几倍
const RUSTING: f32 = 2e-5;
const BRINY: f32 = 5.0;
/// 抓氧这么紧的，锈一层就把里头护住了：铝、锌
const SEALED: f32 = 170.0;
/// 凝出来的块里水占几成；点一公斤奶要多少份酸
pub(super) const MOISTURE: f32 = 0.6;
const DROP: f32 = 0.05;
/// 冒氢气要多使的那点电势（伏）
const SHY: f32 = 0.12;
/// 糖变成酒的有几成，别的成了气跑掉
pub(super) const TIPPLE: f32 = 0.51;
/// 一秒变掉几成：糖水发酵，奶自己酸了结块，生鲜烂掉（水占一半的）
const BREW: f32 = 1.0 / 300.0;
const TURN: f32 = 1.0 / 900.0;
/// 樟脑、碘在屋里慢慢跑成气
const AIRS: f32 = 1.0 / 1200.0;
const ROT: f32 = 1.0 / 1500.0;

/// 公共产物
#[derive(Clone, Copy)]
struct Common {
    water: MatId,
    salt: MatId,
    co2: MatId,
    hydrogen: Option<MatId>,
    pulp: MatId,
    sand: MatId,
    soap: Option<MatId>,
    ash: MatId,
    coal: MatId,
    steam: MatId,
    smoke: MatId,
    /// 硝酸冒的气
    brown: Option<MatId>,
}
/// 弱酸的盐里头那种酸有多强：碳酸、硫化氢、亚硫酸依次强起来
fn driven(n: &super::nature::Nature) -> f32 {
    match n.minus.map(|a| a.sign) {
        // 光遇水就冒气的，什么酸都赶得动
        _ if n.hydrolyzes => 0.0,
        Some("SO3") => 0.2,
        Some("S") => 0.05,
        _ => 0.02,
    }
}
impl Matter {
    /// 把规律推得出的反应都登记上
    pub(super) fn laws(&mut self) {
        let find = |n: &str| self.find(n);
        let (Some(water), Some(salt), Some(co2)) = (find("water"), find("salt"), find("co2")) else { return };
        let (Some(pulp), Some(sand), Some(ash)) = (find("pulp"), find("sand"), find("ash")) else { return };
        let c = Common { water, salt, co2, hydrogen: find("hydrogen"), pulp, sand, soap: find("soap"), ash, coal: find("charcoal").unwrap_or(ash), steam: find("steam").unwrap_or(water), smoke: find("smoke").unwrap_or(ash), brown: find("nitrogen_dioxide") };
        let all: Vec<MatId> = (0..self.mats.len() as u16).map(MatId).filter(|m| self.get(*m).phase != Phase::Gas || self.get(*m).nature.sour + self.get(*m).nature.alkali > 0.0).collect();
        let pick = |s: &Matter, f: &dyn Fn(&Material) -> bool| -> Vec<MatId> { all.iter().copied().filter(|m| f(s.get(*m))).collect() };
        let acids = pick(self, &|m| m.nature.sour > 0.0);
        let bases = pick(self, &|m| m.nature.alkali > 0.0);
        let metals = pick(self, &|m| m.nature.active.is_some());
        let ores = pick(self, &|m| m.nature.ore_of.is_some());
        for ore in &ores {
            for x in &all {
                self.seize(*ore, *x, c);
            }
        }
        for a in &acids {
            for m in &all {
                self.sour(*a, *m, c);
            }
        }
        let pools = pick(self, &|m| m.phase == Phase::Liquid);
        for m in &metals {
            for l in &pools {
                self.in_water(*m, *l, c);
                self.displace(*m, *l, c);
                self.corrode(*m, *l, c);
            }
        }
        for b in &bases {
            for m in &all {
                self.caustic(*b, *m, c);
            }
        }
        self.swap_ions();
        for m in pick(self, &|m| m.nature.hydrolyzes) {
            self.wet_fizz(m, c);
        }
    }
    /// 登记两样东西的反应。各要多少克、出多少克；进出对不上的差额记在 rest 头上
    pub(super) fn meet(&mut self, [a, b]: [(MatId, f32); 2], out: Vec<(MatId, f32)>, rest: MatId, r: Reaction) {
        if a.0 == b.0 || self.pair.contains_key(&(a.0, b.0)) || !(a.1 > 0.0 && b.1 > 0.0) {
            return;
        }
        let sum = a.1 + b.1;
        let left = sum - out.iter().map(|o| o.1).sum::<f32>();
        if left < -1e-3 * sum {
            return;
        }
        // 酸里化着的糖不参加，酸用掉了它就析出来
        let held = |x: (MatId, f32)| {
            let l = self.get(x.0);
            l.leaves.filter(|_| l.nature.sour + l.nature.alkali > 0.0).map(|s| (s, (x.1 * l.leave).min(left.max(0.0) / 2.0)))
        };
        let solute: Vec<(MatId, f32)> = [a, b].into_iter().filter_map(held).collect();
        let left = left - solute.iter().map(|o| o.1).sum::<f32>();
        let mut all: Vec<(MatId, f32)> = vec![];
        for (m, g) in out.into_iter().chain(solute).chain([(rest, left)]).filter(|o| o.1 > 1e-4 * sum) {
            match all.iter_mut().find(|o| o.0 == m) {
                Some(o) => o.1 += g / sum,
                None => all.push((m, g / sum)),
            }
        }
        // 每份放的热换成每公斤的
        self.react(Reaction { input: vec![(a.0, a.1 / sum), (b.0, b.1 / sum)], out: all, heat: r.heat / sum * 1000.0, ..r });
    }
    /// 抢氧：抓氧力气大的抢力气小的。铝热、炼铁都是它
    fn seize(&mut self, ore: MatId, x: MatId, c: Common) {
        let (o, m) = (self.get(ore).nature, self.get(x));
        let Some(metal) = o.ore_of.filter(|_| ore != x) else { return };
        let held = self.get(metal).nature.pull();
        // 含一份氧（八克）的矿
        let need = 8.0 / o.bound;
        let freed = (metal, need - 8.0);
        if m.nature.active.is_some() && m.nature.pull() > held + 10.0 {
            let n = m.nature;
            // 它自己的氧化物。没有就当是一撮渣
            let to = self.mats.iter().position(|k| k.nature.ore_of == Some(x)).map_or(c.ash, |k| MatId(k as u16));
            let title = format!("{}夺走{}里的氧", m.title, self.get(ore).title);
            let heat = n.pull() - held;
            let flame = (900.0 + 0.38 * heat * 1000.0 / (need + n.share)).min(2400.0);
            self.meet([(ore, need), (x, n.share)], vec![freed], to, Reaction { at: SEIZE, heat, rate: 0.5, flame, ..plain("thermite", title) });
        } else if m.made.carbon >= 0.7 && held < 180.0 {
            let carbon = m.made.carbon;
            let title = format!("{}炼{}", m.title, self.get(metal).title);
            // 抓得越紧，要烧得越烫
            let at = (COAL.2 + 6.0 * (held - 137.0)).max(600.0);
            self.meet([(ore, need), (x, COAL.0 / carbon)], vec![freed, (c.co2, COAL.0 + 8.0)], c.ash, Reaction { at, heat: COAL.1 - held, rate: 0.3, ..plain("smelt", title) });
        }
    }
    /// 酸碰上别的：碱中和，石灰质冒泡，活泼金属冒氢，锈化掉，蛋白泡烂
    fn sour(&mut self, acid: MatId, id: MatId, c: Common) {
        let (a, m) = (self.get(acid).clone(), self.get(id).clone());
        let (n, made, s) = (m.nature, m.made, a.nature.strong);
        // 一份酸多少克，里头带着多少水
        let one = 1000.0 / a.nature.sour;
        let wet = one * a.made.water;
        let rx = |name: String, title: String, heat: f32, rate: f32| Reaction { heat, rate: rate * s.max(0.1), ..plain(&name, title) };
        let eats = format!("{}蚀{}", a.title, m.title);
        let gas = a.phase == Phase::Gas;
        if acid == id || n.sour > 0.0 || gas && n.alkali <= 0.0 || n.fizz > 0.0 && s <= driven(&n) || a.nature.minus.is_some() && a.nature.minus == n.minus {
            // 气只和碱中和；弱酸赶不走比它强的酸，也不和自己的盐反应
        } else if a.nature.dehydrates && made.sugar + made.fiber >= 0.5 && m.phase != Phase::Liquid {
            // 夺走里头的水，剩下炭
            let dry = made.sugar + made.fiber;
            let r = rx(format!("{}~blacken", m.name), format!("{}把{}变成了炭", a.title, m.title), 300.0, 0.2);
            self.meet([(id, 1000.0), (acid, 500.0)], vec![(c.coal, 420.0 * dry), (c.steam, 100.0)], c.water, r);
        } else if let (Some(v), Some(gas), true) = (n.active, c.brown, a.nature.minus.is_some_and(|x| x.sign == "NO3")) {
            // 硝酸连铜、银也蚀得动，冒的是红棕色的气，不是氢
            if v > -1.0 {
                let r = rx(format!("acid_{}", m.name), eats, (v + 0.8).max(0.1) * VOLT, 0.3);
                self.meet([(id, n.share), (acid, 2.0 * one)], vec![(gas, 46.0), (c.water, 2.0 * wet + 18.0)], c.salt, Reaction { flame: 100.0, ..r });
            }
        } else if n.alkali > 0.0 {
            let need = 1000.0 / n.alkali;
            let gas = need * n.fizz;
            let heat = if n.fizz > 0.0 { CHALK } else { NEUTRAL * n.strong.max(0.5) };
            let mut out = vec![(n.fizzes.unwrap_or(c.co2), gas), (c.water, wet + need * made.water + 18.0)];
            let mut rest = self.left_salt(acid, id, c.salt);
            // 两种气碰上，结成的细末飘成白烟
            if a.phase == Phase::Gas && m.phase == Phase::Gas {
                (out, rest) = (vec![], c.smoke);
            }
            self.meet([(id, need), (acid, one)], out, rest, rx("neutral".into(), format!("{}和{}中和", a.title, m.title), heat, 0.5 * n.strong.max(0.3)));
        } else if let (Some(v), Some(h)) = (n.active, c.hydrogen) {
            if v > 0.0 {
                // 比氢活泼得有限的，气冒不大出来：铅泡在酸里几乎不动
                // 酸水最多烧开，冒的氢气带走热
                let r = rx(format!("acid_{}", m.name), eats, v * VOLT, 0.18 * ((v - SHY) / (0.44 - SHY)).clamp(0.02, 4.0));
                self.meet([(id, n.share), (acid, one)], vec![(h, 1.0), (c.water, wet)], c.salt, Reaction { flame: 90.0, ..r });
            }
        } else if let Some(metal) = n.ore_of {
            // 活泼金属的氧化物结实，蚀不动；铁锈、铜绿化得掉
            if self.get(metal).nature.pull() < 200.0 && s >= 0.2 {
                let r = rx(format!("{}~pickle", m.name), format!("{}洗掉{}", a.title, m.title), 25.0, 0.1);
                self.meet([(id, 8.0 / n.bound), (acid, one)], vec![(c.water, wet + 9.0)], c.salt, Reaction { flame: 90.0, ..r });
            }
        } else if made.lime >= 0.05 {
            let need = 1000.0 / (LIME * made.lime);
            // 剩下的：有机的成了软渣，别的成砂
            let rest = if made.fuel() > made.rock { c.pulp } else { c.sand };
            let out = vec![(c.co2, need * made.lime * LIME_GAS), (c.water, wet + 9.0), (rest, need * (1.0 - made.lime))];
            self.meet([(id, need), (acid, one)], out, c.salt, rx("acid_lime".into(), eats, CHALK, 0.35 * made.lime.max(0.3)));
        } else if let Some((curd, k)) = self.curd(id).or_else(|| self.clot(id)) {
            // 酸一点就结块，剩下清汤
            let milk = 1000.0;
            let sour = one * DROP;
            let r = Reaction { heat: 1.0, rate: 0.3, ..plain(&format!("{}~curdle", m.name), format!("{}遇{}结块", m.title, a.title)) };
            let whey = milk * (made.water - k * self.get(curd).made.water) + wet * DROP;
            self.meet([(id, milk), (acid, sour)], vec![(curd, milk * k), (c.water, whey.max(0.0))], c.salt, r);
        } else if made.protein >= 0.1 && made.fat < 0.7 && s >= 0.5 && m.phase != Phase::Liquid {
            self.rot(id, acid, c, format!("{}泡烂了{}", a.title, m.title));
        }
    }
    /// 电石一类：抓着的那份酸比水还弱，见了水就放出来，变成气；剩下的是渣
    fn wet_fizz(&mut self, id: MatId, c: Common) {
        let m = self.get(id);
        let (n, title) = (m.nature, format!("{}遇水冒气", m.title));
        let gas = n.fizzes.unwrap_or(c.co2);
        let need = 1000.0 / n.alkali.max(1.0);
        let r = Reaction { heat: NEUTRAL, rate: 0.3, ..plain(&format!("{}_water", m.name), title) };
        self.meet([(id, need), (c.water, 18.0)], vec![(gas, need * n.fizz)], c.ash, r);
    }
    /// 含蛋白的汤水能凝出什么块、每公斤凝出多少
    pub(super) fn curd(&self, id: MatId) -> Option<(MatId, f32)> {
        let m = self.get(id);
        let curd = self.find(&(m.name.clone() + CURD))?;
        Some((curd, ((m.made.fat + m.made.protein) / (1.0 - MOISTURE)).min(m.made.water / MOISTURE).min(0.95)))
    }
    /// 一烫就凝住的（蛋液、血）遇酸也凝住
    pub(super) fn clot(&self, id: MatId) -> Option<(MatId, f32)> {
        let m = self.get(id);
        let set = self.find(&(m.name.clone() + SET)).filter(|s| m.phase == Phase::Liquid && self.get(*s).phase == Phase::Solid)?;
        Some((set, m.leave))
    }
    /// 放久了自己变的：糖水成酒，奶酸了结块，沾了土的生鲜烂掉
    pub(super) fn age(&mut self) {
        let (Some(water), Some(pulp), Some(co2)) = (self.find("water"), self.find("pulp"), self.find("co2")) else { return };
        for id in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(id).clone();
            let made = m.made;
            if let Some(gas) = m.nature.sublimes.then(|| self.find(&(m.name.clone() + GAS))).flatten() {
                self.slow.insert(id, Slow { name: format!("{}~sublime", m.name), out: vec![(gas, 1.0)], rate: AIRS, low: 5.0, high: 400.0 });
                continue;
            }
            let root = m.name.split('~').next().unwrap_or(&m.name);
            let slow = if let Some(wine) = self.find(&(root.to_owned() + BREWED)).filter(|w| *w != id && m.phase == Phase::Liquid && made.water >= 0.4) {
                Slow { name: format!("{root}~ferment"), out: vec![(wine, 1.0 - made.sugar * (1.0 - TIPPLE)), (co2, made.sugar * (1.0 - TIPPLE))], rate: BREW, low: 12.0, high: 45.0 }
            } else if let Some((curd, k)) = self.curd(id) {
                Slow { name: format!("{root}~sour"), out: vec![(curd, k), (water, 1.0 - k)], rate: TURN, low: 8.0, high: 50.0 }
            } else if m.phase == Phase::Solid && made.water >= 0.3 && made.protein + made.sugar >= 0.08 && made.salt < 0.08 && m.melt > 5.0 {
                // 越湿烂得越快；冒一点气，剩下软渣
                let gas = (made.sugar + made.protein + made.fiber).min(0.4) * 0.5;
                Slow { name: format!("{root}~rot"), out: vec![(pulp, 1.0 - gas), (co2, gas)], rate: ROT * ((made.water - 0.25) * 4.0), low: 5.0, high: 55.0 }
            } else {
                continue;
            };
            self.slow.insert(id, slow);
        }
    }
    /// 强酸强碱都泡得烂蛋白
    fn rot(&mut self, id: MatId, by: MatId, c: Common, title: String) {
        let m = self.get(id);
        let rest = if m.made.fuel() > m.made.rock { c.pulp } else { c.sand };
        let r = Reaction { heat: 40.0, rate: 0.12 * m.made.protein, ..plain(&format!("{}~acid", m.name), title) };
        self.meet([(id, 700.0), (by, 300.0)], vec![], rest, r);
    }
    /// 太活泼的金属见水就烧起来，水变成碱
    fn in_water(&mut self, id: MatId, wet: MatId, c: Common) {
        let (m, l) = (self.get(id).clone(), self.get(wet).clone());
        // 盐水、牛奶里的水也是水；酸和碱液另有说法
        let part = if self.base(wet) == c.water { 1.0 - l.leave } else { l.made.water };
        if part < 0.5 || l.nature.sour + l.nature.alkali > 0.0 {
            return;
        }
        let (n, v) = (m.nature, m.nature.active.unwrap());
        let Some(h) = c.hydrogen.filter(|_| v >= WILD) else { return };
        let lye = self.mats.iter().enumerate().filter(|k| k.1.phase == Phase::Liquid && k.1.nature.alkali > 0.0);
        let Some(lye) = lye.max_by(|a, b| a.1.nature.alkali.total_cmp(&b.1.nature.alkali)).map(|k| MatId(k.0 as u16)) else { return };
        let r = Reaction { heat: (v - BASIC) * VOLT, rate: 1.2, ..plain(&if wet == c.water { format!("{}_water", m.name) } else { format!("{}~{}", m.name, l.name) }, format!("{}遇{}", m.title, l.title)) };
        let need = 18.0 / part;
        self.meet([(id, n.share), (wet, need)], vec![(h, 1.0), (l.leaves.unwrap_or(c.pulp), need - 18.0)], lye, r);
    }
    /// 置换：活泼的金属放进不活泼金属的盐水里，把它析出来
    fn displace(&mut self, id: MatId, brine: MatId, c: Common) {
        let (m, l) = (self.get(id), self.get(brine));
        let (n, v) = (m.nature, m.nature.active.unwrap());
        // 游戏里没有这种金属的，换出来的细末是黑灰色的一层
        let ion = l.nature.plus.filter(|x| x.active.is_some() && x.sign != "Fe3");
        let Some(metal) = l.nature.salt_of.or_else(|| self.find("black_lees").filter(|_| ion.is_some())) else { return };
        let mut other = self.get(metal).nature;
        if let (None, Some(x)) = (l.nature.salt_of, ion) {
            (other.active, other.share) = (x.active, x.share);
        }
        let Some(w) = other.active.filter(|w| v > w + 0.1 && v < WILD) else { return };
        let need = other.share / l.nature.held;
        let title = format!("{}换出{}", m.title, self.get(metal).title);
        let r = Reaction { heat: (v - w) * VOLT, rate: 0.03, flame: 90.0, ..plain(&format!("{}~swap", m.name), title) };
        self.meet([(id, n.share), (brine, need)], vec![(metal, other.share), (c.water, need * l.made.water)], c.salt, r);
    }
    /// 生锈：比氢活泼的金属泡在水里慢慢锈，盐水里快得多。氧从空气里来
    fn corrode(&mut self, id: MatId, wet: MatId, c: Common) {
        let n = self.get(id).nature;
        let v = n.active.unwrap();
        let (pure, briny) = (wet == c.water, self.base(wet) == c.water && wet != c.water);
        let rust = self.mats.iter().position(|k| k.nature.ore_of == Some(id));
        let (Some(rust), true) = (rust, pure || briny) else { return };
        if !(0.0..WILD).contains(&v) || n.pull() > SEALED || self.pair.contains_key(&(id, wet)) {
            return;
        }
        // 一公斤锈里氧占几成
        let b = self.mats[rust].nature.bound;
        let title = format!("{}生锈", self.get(id).title);
        // 水只是帮忙，用不掉多少
        self.react(Reaction {
            input: vec![(id, 0.999), (wet, 0.001)],
            out: vec![(MatId(rust as u16), 0.999 / (1.0 - b)), (wet, 0.001)],
            air: 0.999 * b / (1.0 - b),
            rate: RUSTING * if briny { BRINY } else { 1.0 },
            ..plain(&format!("rust_{}", self.get(id).name), title)
        });
    }
    /// 溶液写明了是什么化进什么里、占几成，倒过来就是怎么化
    pub(super) fn dissolve(&mut self) {
        for id in (0..self.mats.len() as u16).map(MatId) {
            let l = self.get(id);
            let (Some(base), Some(solid), k) = (l.base, l.leaves, l.leave) else { continue };
            if l.name.contains('~') || self.pair.contains_key(&(solid, base)) || !(0.01..0.99).contains(&k) {
                continue;
            }
            let s = self.get(solid);
            let r = Reaction { at: 0.0, heat: s.nature.solve * k, ..plain(&format!("melt_{}", s.name), format!("{}化进{}里", s.title, self.get(base).title)) };
            self.react(Reaction { input: vec![(solid, k), (base, 1.0 - k)], out: vec![(id, 1.0)], ..r });
        }
    }
    /// 单质烧成什么写明了：一份换一份氧，热就是抓住那份氧放的
    pub(super) fn kindle(&mut self) {
        for id in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(id).clone();
            let n = m.nature;
            let Some(to) = n.burns_to.filter(|_| !self.solo.contains_key(&id)) else { continue };
            let gas = m.phase == Phase::Gas;
            let title = format!("{}{}", m.title, if gas { "爆燃" } else { "燃烧" });
            let air = 8.0 / n.share;
            self.react(Reaction {
                input: vec![(id, 1.0)],
                out: vec![(to, 1.0 + air)],
                air,
                at: if m.ignite > 0.0 { m.ignite } else { 400.0 },
                heat: n.pull() / n.share * 1000.0,
                rate: if m.burn > 0.0 { m.burn } else { 0.01 },
                flame: n.flame,
                blast: gas,
                ..plain(&format!("burn_{}", m.name), title)
            });
        }
    }
    /// 自己又带氧又可燃的粉（火药）：不靠空气，一点就炸
    pub(super) fn explode(&mut self) {
        let (Some(ash), Some(smoke)) = (self.find("ash"), self.find("smoke")) else { return };
        for g in (0..self.mats.len() as u16).map(MatId) {
            let m = self.get(g).clone();
            let (o, fuel, need) = (m.nature.gives, m.made.fuel(), m.made.air());
            if m.phase != Phase::Powder || fuel <= 0.05 || o < ENOUGH * need || o <= 0.0 || self.solo.contains_key(&g) {
                continue;
            }
            let puff = ((fuel + o) * PUFF).min(1.0);
            let r = plain(&format!("explode_{}", m.name), format!("{}爆炸", m.title));
            let heat = m.made.heat() * (o / need).min(1.0);
            self.react(Reaction { input: vec![(g, 1.0)], out: norm(vec![(smoke, puff), (ash, 1.0 - puff)]), at: 300.0, heat, blast: true, ..r });
        }
    }
    /// 供氧：带氧的挨着可燃的，不靠空气也烧得猛；两样都是粉，混匀了点着就炸。要等怎么烧都推出来以后再推
    pub(super) fn oxidize(&mut self) {
        let Some(salt) = self.find("salt") else { return };
        let ids = || (0..self.mats.len() as u16).map(MatId).filter(|m| self.get(*m).phase != Phase::Gas);
        let givers: Vec<MatId> = ids().filter(|m| self.get(*m).nature.gives > 0.0 && self.solo.get(m).is_none_or(|r| !self.reactions[*r].blast)).collect();
        let fuels: Vec<(MatId, Reaction)> = ids().filter_map(|m| Some((m, self.burns(m)?.clone()))).collect();
        for g in givers {
            let (o, giver) = (self.get(g).nature.gives, self.get(g).clone());
            for (f, rx) in &fuels {
                if self.pair.contains_key(&(*f, g)) {
                    continue;
                }
                let fuel = self.get(*f);
                let k = rx.air / o;
                // 放完氧剩下的是盐渣
                let mut out = rx.out.clone();
                match out.iter_mut().find(|x| x.0 == salt) {
                    Some(x) => x.1 += k * (1.0 - o),
                    None => out.push((salt, k * (1.0 - o))),
                }
                out.iter_mut().for_each(|x| x.1 /= 1.0 + k);
                let r = Reaction {
                    input: vec![(*f, 1.0 / (1.0 + k)), (g, k / (1.0 + k))],
                    out: norm(out),
                    at: rx.at,
                    heat: rx.heat / (1.0 + k),
                    rate: 0.3,
                    flame: (rx.flame * 1.5).max(1400.0),
                    blast: giver.phase == Phase::Powder && fuel.phase == Phase::Powder,
                    ..plain(&format!("{}~flare", fuel.name), format!("{}靠{}猛烧", fuel.title, giver.title))
                };
                self.react(r);
            }
        }
    }
    /// 这几样混在一起可能有哪些反应，按登记的先后
    pub fn mixed(&self, items: impl Iterator<Item = MatId> + Clone) -> Vec<usize> {
        let mut v: Vec<usize> = items.clone().filter_map(|m| self.solo.get(&m).copied()).collect();
        for (n, a) in items.clone().enumerate() {
            v.extend(items.clone().skip(n + 1).filter_map(|b| self.pair.get(&(a, b)).copied()));
        }
        v.extend(self.many.iter().copied());
        v.sort_unstable();
        v
    }
    /// 碱碰上别的：铝和锌冒氢，油脂成皂，蛋白泡烂
    fn caustic(&mut self, base: MatId, id: MatId, c: Common) {
        let (b, m) = (self.get(base).clone(), self.get(id).clone());
        let (n, made): (Nature, _) = (m.nature, m.made);
        if base == id || n.sour > 0.0 || n.alkali > 0.0 || b.nature.strong < 0.7 {
            return;
        }
        let one = 1000.0 / b.nature.alkali;
        // 干的碱粉要沾了水才动，这里只管碱水
        let wet = b.phase == Phase::Liquid;
        if let (Some(v), Some(h)) = (n.active, c.hydrogen) {
            if wet && (BOTH..WILD).contains(&v) {
                let r = Reaction { heat: (v - BASIC).max(0.05) * VOLT, rate: 0.18, flame: 90.0, ..plain(&format!("lye_{}", m.name), format!("{}蚀{}", b.title, m.title)) };
                self.meet([(id, n.share), (base, one)], vec![(h, 1.0)], c.salt, r);
            }
        } else if let (true, Some(soap)) = (wet && made.fat >= 0.5 && made.water < 0.3, c.soap) {
            // 热着才化得开，搅得匀
            let r = Reaction { at: 35.0, heat: 20.0, rate: 0.05, ..plain("saponify", format!("{}熬成肥皂", m.title)) };
            self.meet([(id, 1000.0 / (SOAP * made.fat)), (base, one)], vec![], soap, r);
        } else if wet && made.protein >= 0.1 && made.fat < 0.7 && m.phase != Phase::Liquid {
            self.rot(id, base, c, format!("{}泡烂了{}", b.title, m.title));
        }
    }
}
pub(super) fn plain(name: &str, title: String) -> Reaction {
    Reaction { name: name.into(), title, input: vec![], out: vec![], air: 0.0, at: -273.0, heat: 0.0, rate: 0.1, flame: 900.0, blast: false }
}
pub(super) fn norm(v: Vec<(MatId, f32)>) -> Vec<(MatId, f32)> {
    v.into_iter().filter(|x| x.1 > 1e-4).collect()
}
