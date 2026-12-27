//! 盐、酸、碱在水里拆成的两半：带正电的和带负电的。两样溶液倒在一起，换出来的要是化不开、跑得掉，或者是水，就反应。
//! 化不化得开照课本的溶解性表。这里只认离子，不认任何一种材料的名字。
use super::laws::plain;
use super::matter::*;

/// 一种离子：怎么写，一份多少克，是金属的话多活泼（伏）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ion {
    pub sign: &'static str,
    pub share: f32,
    pub active: Option<f32>,
}
const fn ion(sign: &'static str, share: f32) -> Ion {
    Ion { sign, share, active: None }
}
const fn metal(sign: &'static str, share: f32, v: f32) -> Ion {
    Ion { sign, share, active: Some(v) }
}
pub const PLUS: [Ion; 15] = [
    ion("H", 1.0), ion("NH4", 18.0), metal("K", 39.1, 2.93), metal("Na", 23.0, 2.71), metal("Li", 6.9, 3.04), metal("Ca", 20.0, 2.87), metal("Mg", 12.2, 2.37), metal("Ba", 68.7, 2.91),
    metal("Al", 9.0, 1.66), metal("Zn", 32.7, 0.76), metal("Fe2", 28.0, 0.44), metal("Fe3", 18.6, -0.77), metal("Pb", 103.6, 0.13), metal("Cu", 31.8, -0.34), metal("Ag", 107.9, -0.80),
];
pub const MINUS: [Ion; 12] = [
    ion("OH", 17.0), ion("Cl", 35.5), ion("I", 126.9), ion("NO3", 62.0), ion("SO4", 48.0), ion("CO3", 30.0), ion("HCO3", 61.0), ion("SO3", 40.0), ion("S", 16.0), ion("PO4", 31.7), ion("SiO3", 38.0), ion("Ac", 59.0),
];
/// 金属的电势和离子的差这么一点以内，就是同一种
const SAME: f32 = 0.05;
/// 三价铁这一样特别：夺电子，自己变回二价，不析出来
const FERRIC: &str = "Fe3";

/// 化不化得开：硝酸盐、醋酸盐和钾钠铵的都化得开；别的看另一半
fn soluble(c: &str, a: &str) -> bool {
    match a {
        _ if matches!(c, "H" | "NH4" | "K" | "Na" | "Li") => true,
        "NO3" | "Ac" | "HCO3" => true,
        "Cl" | "I" => !matches!(c, "Ag" | "Pb"),
        "SO4" => !matches!(c, "Ba" | "Pb"),
        "OH" => matches!(c, "Ba" | "Ca"),
        _ => false,
    }
}
/// 沉下来的是什么颜色：蓝、红褐、黑、白
#[derive(Clone, Copy)]
pub(super) struct Lees([MatId; 4]);
impl Lees {
    pub(super) fn find(l: &Matter) -> Option<Lees> {
        Some(Lees([l.find("blue_lees")?, l.find("brown_lees")?, l.find("black_lees")?, l.find("white_lees")?]))
    }
    fn of(&self, c: &str, a: &str) -> MatId {
        self.0[match (c, a) {
            ("Cu", "OH" | "CO3") => 0,
            ("Fe3", _) => 1,
            ("Zn", "S") => 3,
            (_, "S") => 2,
            _ => 3,
        }]
    }
}
impl Material {
    /// 写了是哪两半的，把酸、碱、遇酸冒气、是哪种金属的盐都推出来。已经写明了的不动
    pub(super) fn ionize(&mut self) {
        // 化不开的盐当石头写
        let (salt, known) = (if self.made.salt > 0.0 { self.made.salt } else { self.made.rock }, self.made.known());
        let n = &mut self.nature;
        if n.sour > 0.0 && n.plus.is_none() {
            n.plus = Some(PLUS[0]);
        }
        if n.alkali > 0.0 && n.fizz <= 0.0 && n.minus.is_none() {
            n.minus = Some(MINUS[0]);
        }
        let (Some(c), a) = (n.plus, n.minus) else {
            n.eq = n.sour.max(n.alkali);
            return;
        };
        let one = c.share + a.map_or(0.0, |a| a.share);
        let pure = if known { salt } else { 1.0 };
        n.eq = if n.sour > 0.0 { n.sour } else if n.alkali > 0.0 { n.alkali } else { pure * 1000.0 / one };
        let eq = n.eq;
        if c.sign == "H" {
            n.sour = eq.min(60.0);
            return;
        }
        let Some(a) = a else { return };
        if n.alkali <= 0.0 {
            let (strong, gas) = match a.sign {
                "OH" => (if soluble(c.sign, a.sign) && c.sign != "NH4" { 1.0 } else { 0.3 }, 0.0),
                "CO3" => (0.2, 0.022),
                "HCO3" => (0.2, 0.044),
                "SO3" => (0.2, 0.032),
                "S" => (0.2, 0.017),
                _ => (0.0, 0.0),
            };
            if strong > 0.0 {
                (n.alkali, n.fizz) = (eq.min(60.0), (eq * gas).min(0.6));
                if n.strong == 1.0 {
                    n.strong = strong;
                }
            }
        }
        if c.active.is_some() {
            n.held = (c.share * eq / 1000.0).clamp(0.01, 0.9);
        }
    }
}
impl Matter {
    /// 冒的不是二氧化碳的，认一认是哪种气；是哪种金属的盐，按活泼度找
    pub(super) fn ionize(&mut self) {
        let (so2, rotten) = (self.find("so2"), self.find("sulfide_gas"));
        self.mats.iter_mut().for_each(|m| m.ionize());
        for k in 0..self.mats.len() {
            let n = self.mats[k].nature;
            let gas = match n.minus.map(|a| a.sign) {
                Some("SO3") => so2,
                Some("S") => rotten,
                _ => None,
            };
            let own = n.plus.filter(|c| c.sign != FERRIC).and_then(|c| c.active);
            let metal = own.and_then(|v| {
                let of = |m: &Material| m.phase != Phase::Liquid && !m.name.contains('~') && m.nature.active.is_some_and(|w| (w - v).abs() < SAME);
                self.mats.iter().position(of).map(|k| MatId(k as u16))
            });
            let n = &mut self.mats[k].nature;
            n.fizzes = n.fizzes.or(gas);
            n.salt_of = n.salt_of.or(metal);
        }
    }
    /// 酸碱中和、盐碰上酸以后剩下的：化不开的沉下来
    pub(super) fn left_salt(&self, acid: MatId, base: MatId, salt: MatId) -> MatId {
        let (Some(c), Some(a), Some(l)) = (self.get(base).nature.plus, self.get(acid).nature.minus, Lees::find(self)) else { return salt };
        if soluble(c.sign, a.sign) { salt } else { l.of(c.sign, a.sign) }
    }
    /// 登记所有换得动的
    pub(super) fn swap_ions(&mut self) {
        let (Some(water), Some(salt), Some(lees)) = (self.find("water"), self.find("salt"), Lees::find(self)) else { return };
        let ammonia = self.find("ammonia");
        let salts: Vec<MatId> = (0..self.mats.len() as u16).map(MatId).filter(|m| self.get(*m).phase != Phase::Gas && self.get(*m).nature.eq > 0.0).collect();
        for (k, x) in salts.iter().enumerate() {
            for y in &salts[k + 1..] {
                self.swap(*x, *y, [water, salt], ammonia, lees);
            }
        }
        for s in salts {
            self.ferric(s, [water, salt]);
            self.set_curd(s, [water, salt]);
        }
    }
    fn swap(&mut self, x: MatId, y: MatId, [water, salt]: [MatId; 2], ammonia: Option<MatId>, lees: Lees) {
        let (p, q) = (self.get(x), self.get(y));
        // 没写明是哪种的碱当是钠的，酸当是盐酸
        let half = |m: &Material| (m.nature.plus.unwrap_or(PLUS[3]), m.nature.minus.unwrap_or(MINUS[1]));
        let ((c, a), (d, b)) = (half(p), half(q));
        let wet = p.phase == Phase::Liquid || q.phase == Phase::Liquid;
        if c == d || a == b || !soluble(c.sign, a.sign) || !soluble(d.sign, b.sign) || self.pair.contains_key(&(x, y)) {
            return;
        }
        let gas = ammonia.filter(|_| (c.sign, b.sign) == ("NH4", "OH") || (d.sign, a.sign) == ("NH4", "OH"));
        let falls: Vec<(MatId, f32)> = [(c, b), (d, a)].into_iter().filter(|(c, a)| !soluble(c.sign, a.sign)).map(|(c, a)| (lees.of(c.sign, a.sign), c.share + a.share)).collect();
        // 都是干粉的，只有跑得掉氨气的才慢慢反应，要烤
        if falls.is_empty() && gas.is_none() || !wet && gas.is_none() {
            return;
        }
        let (gx, gy) = (1000.0 / p.nature.eq, 1000.0 / q.nature.eq);
        let own = |m: &Material, g: f32| if m.phase == Phase::Liquid { g * m.made.water } else { 0.0 };
        let mut out = falls;
        out.push((water, own(p, gx) + own(q, gy) + if gas.is_some() { 18.0 } else { 0.0 }));
        out.extend(gas.map(|g| (g, 17.0)));
        let title = if gas.is_some() { format!("{}和{}冒出氨气", p.title, q.title) } else { format!("{}和{}出沉淀", p.title, q.title) };
        let r = Reaction { at: if wet { 0.0 } else { 60.0 }, heat: 5.0, rate: 0.5, flame: 100.0, ..plain(&format!("{}~lees", p.name), title) };
        self.meet([(x, gx), (y, gy)], out, salt, r);
    }
    /// 三价铁的水蚀得动铁、铜：金属化进去，什么也不析出来
    fn ferric(&mut self, s: MatId, [water, salt]: [MatId; 2]) {
        let l = self.get(s).clone();
        if l.phase != Phase::Liquid || l.nature.plus.is_none_or(|c| c.sign != FERRIC) {
            return;
        }
        for m in (0..self.mats.len() as u16).map(MatId) {
            let (n, title) = (self.get(m).nature, format!("{}蚀{}", l.title, self.get(m).title));
            let Some(v) = n.active.filter(|v| *v > -0.6) else { continue };
            // 三份铁只有一份电子要还
            let need = 3.0 * 1000.0 / l.nature.eq;
            self.meet([(m, n.share), (s, need)], vec![(water, need * l.made.water)], salt, Reaction { heat: 96.5 * (v + 0.77), rate: 0.05, flame: 90.0, ..plain(&format!("{}~ferric", self.get(m).name), title) });
        }
    }
    /// 盐卤点豆腐：钙、镁的盐让含蛋白的汤水结块
    fn set_curd(&mut self, s: MatId, [water, salt]: [MatId; 2]) {
        let l = self.get(s).clone();
        if !l.nature.plus.is_some_and(|c| matches!(c.sign, "Ca" | "Mg" | "Al" | "Fe3")) || l.nature.minus.is_some_and(|a| !soluble(l.nature.plus.unwrap().sign, a.sign)) {
            return;
        }
        for m in (0..self.mats.len() as u16).map(MatId) {
            let Some((curd, k)) = self.curd(m).or_else(|| self.clot(m)) else { continue };
            let p = self.get(m);
            // 一公斤汤水点二十克上下
            let salt_g = 50.0 / l.nature.eq;
            let whey = (1000.0 * (p.made.water - k * self.get(curd).made.water)).max(0.0);
            let r = Reaction { heat: 1.0, rate: 0.3, ..plain(&format!("{}~curdle", p.name), format!("{}遇{}结块", p.title, l.title)) };
            self.meet([(m, 1000.0), (s, salt_g)], vec![(curd, 1000.0 * k), (water, whey)], salt, r);
        }
    }
}
