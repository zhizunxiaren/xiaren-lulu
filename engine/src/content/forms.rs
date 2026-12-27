//! 从化学性格（nature.rs）多出来的几种样子，和它们怎么来：粉和水调了凝成的块、气化进水里、细金属烧起来、金属和硫化合、单质化开。
//! 和 made.rs、laws.rs 一样，不认任何一种材料的名字。先在 sprout_forms 里占好名字，别的都读完了再由 forms 填。
use super::laws::{norm, plain};
use super::made::SOLVED;
use super::matter::*;

const SET: &str = "~set";
const SOL: &str = "~sol";
const MELT: &str = "~melt";
const SULFIDE: &str = "~sulfide";
/// 里头空着的占到这么多，算一团细丝：火和硫都钻得进去
const FINE: f32 = 0.6;
/// 烧一公斤放不出这么多千焦的金属，烧起来的热还不够自己散的，离了火就灭：铜、锡、铅
const EAGER: f32 = 4000.0;
/// 细铁丝几度烧得起来；抓氧太紧的面上有一层结实的氧化物裹着，要热得多
const TINDER: f32 = 500.0;
const SHELLED: f32 = 1050.0;
const SEALED: f32 = 170.0;
/// 比这还活泼的（镁、钙）氧化物是松的，裹不住
const BARE: f32 = 2.0;
/// 裹着氧化物的一层层慢慢烧，一公斤每平方米每秒
const CRUSTED: f32 = 0.003;
/// 硫化开了才钻得进金属粉；化合放的热是抓一份氧的几成
const BRIM: f32 = 200.0;
const WEAKER: f32 = 0.4;
/// 一份硫几克
const SULFUR: f32 = 16.0;
/// 二氧化碳里的氧，被抓得有多紧；比它紧这么多的金属，热到这么多度就夺得走
const COAL: f32 = 98.4;
const TIGHT: f32 = 150.0;
const ROB: f32 = 600.0;
/// 凝住一公斤粉放多少热
const CURE: f32 = 250.0;

impl Material {
    /// 细碎的金属：粉、细丝团、液态的
    fn fine_metal(&self) -> bool {
        let loose = match self.phase {
            Phase::Solid => self.absorb * self.density / 1000.0 >= FINE,
            Phase::Powder | Phase::Liquid => true,
            Phase::Gas => false,
        };
        self.nature.active.is_some() && loose
    }
    /// 化得进水的气：酸性的、碱性的，和写明了的
    fn soluble_gas(&self) -> bool {
        self.phase == Phase::Gas && (self.nature.sour + self.nature.alkali > 0.0 || self.dissolves)
    }
    /// 面上有一层结实的氧化物裹着：铝、锌
    fn shelled(&self) -> bool {
        self.nature.pull() > SEALED && self.nature.active.is_some_and(|v| v < BARE)
    }
    /// 没写成分、写了几度化开也点得着的单质：白磷
    fn plain_melt(&self) -> bool {
        self.phase == Phase::Solid && !self.made.known() && self.melt.is_finite() && self.ignite.is_finite()
    }
}
impl Matter {
    /// 刚登记了草稿 rough 里编号是 r 的那样：它的化学性格会让它多出哪几种样子，占个名字。返回添了几种
    pub(super) fn sprout_forms(&mut self, r: MatId, rough: &Matter) -> usize {
        let m = rough.get(r);
        let was = self.mats.len();
        if m.name.contains('~') {
            return 0;
        }
        if m.nature.sets > 0.0 && m.phase == Phase::Powder {
            self.add(&(m.name.clone() + SET), &format!("凝住的{}", m.title));
        }
        if m.soluble_gas() {
            self.add(&(m.name.clone() + SOL), &format!("{}水", m.title));
        }
        if m.plain_melt() && !rough.given.get(&r).is_some_and(|g| g.iter().any(|k| k == "melts")) {
            self.add(&(m.name.clone() + MELT), &format!("化开的{}", m.title));
        }
        if m.fine_metal() && m.freeze < 100.0 {
            self.add(&(m.name.clone() + SULFIDE), &format!("硫化的{}", m.title));
        }
        self.mats.len() - was
    }
    /// 填好上面占了名字的，登记它们怎么来
    pub(super) fn forms(&mut self) {
        let find = |n: &str| self.find(n);
        let (Some(water), Some(ash), Some(steam), Some(co2)) = (find("water"), find("ash"), find("steam"), find("co2")) else { return };
        let coal = find("charcoal");
        let all = || (0..self.mats.len() as u16).map(MatId);
        // 烧成二氧化硫的单质就是硫
        let so2 = find("so2");
        let brims: Vec<MatId> = all().filter(|m| so2.is_some() && self.get(*m).nature.burns_to == so2).collect();
        // 二氧化碳，和一热就成了它的：干冰
        let frosts: Vec<MatId> = all().filter(|m| *m == co2 || self.get(*m).melts == Some(co2)).collect();
        let ids: Vec<MatId> = all().filter(|m| !self.get(*m).name.contains('~')).collect();
        self.steam = Some(steam);
        for id in ids {
            let of = |s: &Matter, tail: &str| s.find(&(s.get(id).name.clone() + tail));
            let m = self.get(id).clone();
            if let Some(k) = of(self, SET).filter(|_| m.nature.sets > 0.0) {
                self.stone(id, k, water);
            }
            if let Some(k) = of(self, SOL).filter(|_| m.soluble_gas()) {
                self.gas_water(id, k, water, steam);
            }
            if let Some(k) = of(self, MELT).filter(|_| m.plain_melt()) {
                self.runny(id, k);
            }
            if let Some(k) = of(self, SULFIDE).filter(|_| m.fine_metal()) {
                self.mats[k.0 as usize] = Material {
                    phase: Phase::Powder,
                    color: m.color.map(|c| c * 0.35),
                    density: m.density.min(8000.0) * 0.6,
                    ..self.inert(k)
                };
                for s in &brims {
                    self.sulfurize(id, *s, k);
                }
            }
            if m.phase != Phase::Liquid && m.fine_metal() {
                self.tinder(id, ash);
            }
            if m.nature.active.is_some() && m.nature.pull() > COAL + TIGHT && m.phase != Phase::Liquid {
                self.robbers.push(id);
                for x in &frosts {
                    self.rob(id, *x, coal.unwrap_or(ash), ash);
                }
            }
        }
    }
    /// 一样只剩矿物脾气的东西，名字照 k 的
    fn inert(&self, k: MatId) -> Material {
        let own = self.get(k);
        Material { made: Made { rock: 1.0, ..Made::default() }, ..own.clone() }
    }
    /// 水泥、石膏：粉和水调了凝成一块，体积不变，水留在里头。写在粉上的 hard、tough 就是凝住以后的
    fn stone(&mut self, id: MatId, k: MatId, water: MatId) {
        let m = self.get(id).clone();
        let given = |key: &str| self.given.get(&id).is_some_and(|g| g.iter().any(|x| x == key));
        let need = m.nature.sets;
        let whole = 1.0 + need;
        self.mats[k.0 as usize] = Material {
            phase: Phase::Solid,
            color: m.color.map(|c| c * 0.85),
            density: m.density * whole,
            hard: if given("hard") { m.hard } else { 0.4 },
            tough: if given("tough") { m.tough } else { 20.0 },
            brk: Break::Crumble,
            absorb: 0.05,
            made: Made { rock: 1.0, ..Made::default() },
            ..self.inert(k)
        };
        let title = format!("{}凝住了", m.title);
        self.react(Reaction { input: vec![(id, 1.0 / whole), (water, need / whole)], out: vec![(k, 1.0)], at: 0.0, heat: CURE / whole, rate: 0.05, flame: 100.0, ..plain(&format!("{}~set", m.name), title) });
    }
    /// 氨气、氯化氢：碰着水就化进去，烧开了又跑出来
    fn gas_water(&mut self, id: MatId, k: MatId, water: MatId, steam: MatId) {
        let (m, w, own) = (self.get(id).clone(), self.get(water).clone(), self.get(k).clone());
        self.mats[k.0 as usize] = Material {
            name: own.name,
            title: own.title,
            density: 950.0,
            freeze: f32::NEG_INFINITY,
            freezes: None,
            boil: 60.0,
            boils: Some(steam),
            latent_boil: 2257.0 * (1.0 - SOLVED),
            base: Some(water),
            leaves: Some(id),
            leave: SOLVED,
            conducts: true,
            made: Made { water: 1.0 - SOLVED, ..Made::default() },
            nature: m.nature.thinned(SOLVED),
            ..w
        };
        let title = format!("{}化进水里", m.title);
        self.soluble.push(id);
        self.react(Reaction { input: vec![(id, SOLVED), (water, 1.0 - SOLVED)], out: vec![(k, 1.0)], at: 0.0, heat: m.nature.solve * SOLVED, rate: 2.0, ..plain(&format!("{}~sol", m.name), title) });
    }
    /// 化开的单质：点得着的面上照样烧
    fn runny(&mut self, id: MatId, k: MatId) {
        let (m, own) = (self.get(id).clone(), self.get(k).clone());
        let latent = if m.latent > 0.0 { m.latent } else { 60.0 };
        self.mats[k.0 as usize] = Material { name: own.name, title: own.title, phase: Phase::Liquid, absorb: 0.0, friction: 0.2, look: 0, melt: f32::INFINITY, soften: f32::INFINITY, freeze: m.melt - 4.0, freezes: Some(id), ..m };
        let m = &mut self.mats[id.0 as usize];
        (m.melts, m.latent) = (Some(k), latent);
    }
    /// 细金属在空气里烧：一份换一份氧，热就是抓住那份氧放的。放热越多火越白：铁一千七百度，铝、镁三千度
    fn tinder(&mut self, id: MatId, ash: MatId) {
        let m = self.get(id).clone();
        let n = m.nature;
        let heat = n.pull() / n.share * 1000.0;
        if self.solo.contains_key(&id) || heat < EAGER {
            return;
        }
        let to = self.oxide(id).unwrap_or(ash);
        let air = 8.0 / n.share;
        let at = if m.ignite.is_finite() { m.ignite } else if m.shelled() { SHELLED } else { TINDER };
        self.react(Reaction { input: vec![(id, 1.0)], out: vec![(to, 1.0 + air)], air, at, heat, rate: if m.shelled() { CRUSTED } else { 0.03 }, flame: (1500.0 + 0.05 * heat).min(3000.0), ..plain(&format!("burn_{}", m.name), format!("{}燃烧", m.title)) });
    }
    /// 金属粉、水银碰上硫：水银在屋里就慢慢化合，别的要热到硫化开
    fn sulfurize(&mut self, id: MatId, sulfur: MatId, to: MatId) {
        let m = self.get(id).clone();
        if self.pair.contains_key(&(id, sulfur)) {
            return;
        }
        let sum = m.nature.share + SULFUR;
        let at = if m.phase == Phase::Liquid { 0.0 } else { BRIM };
        let heat = WEAKER * m.nature.pull() / sum * 1000.0;
        let title = format!("{}和{}化合", m.title, self.get(sulfur).title);
        self.react(Reaction { input: vec![(id, m.nature.share / sum), (sulfur, SULFUR / sum)], out: vec![(to, 1.0)], at, heat, rate: 0.05, flame: 1000.0, ..plain(&format!("{}~sulfur", m.name), title) });
    }
    /// 镁在二氧化碳里也烧：把碳手里的氧夺过来，剩下黑的炭
    fn rob(&mut self, id: MatId, frost: MatId, coal: MatId, ash: MatId) {
        let m = self.get(id).clone();
        if self.pair.contains_key(&(id, frost)) {
            return;
        }
        // 一份氧八克，拉着三克碳
        let (n, sum) = (m.nature, m.nature.share + 11.0);
        let to = self.oxide(id).unwrap_or(ash);
        let title = format!("{}夺走{}里的氧", m.title, self.get(frost).title);
        self.react(Reaction { input: vec![(id, n.share / sum), (frost, 11.0 / sum)], out: norm(vec![(coal, 3.0 / sum), (to, (n.share + 8.0) / sum)]), at: if m.shelled() { SHELLED } else { ROB }, heat: (n.pull() - COAL) / sum * 1000.0, rate: 0.3, flame: 1900.0, ..plain(&format!("{}~rob", m.name), title) });
    }
    /// 这种金属的氧化物
    fn oxide(&self, id: MatId) -> Option<MatId> {
        self.mats.iter().position(|k| k.nature.ore_of == Some(id)).map(|k| MatId(k as u16))
    }
}
