//! 从化学性格（nature.rs）多出来的几种样子，和它们怎么来：粉和水调了凝成的块、气化进水里、细金属烧起来、金属和硫化合、单质化开。
//! 和 made.rs、laws.rs 一样，不认任何一种材料的名字。先在 sprout_forms 里占好名字，别的都读完了再由 forms 填。
use super::laws::{norm, plain};
use super::made::{GAS, SOLVED};
use super::matter::*;

const SET: &str = "~set";
const SOL: &str = "~sol";
const MELT: &str = "~melt";
const SULFIDE: &str = "~sulfide";
const SPENT: &str = "~spent";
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
/// 几度起，氢气、一氧化碳拿得走氧化物里的氧；抓氧差这么一点的，烧得够热也拿得动
const GASSED: f32 = 500.0;
const LENIENT: f32 = 25.0;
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
        self.phase == Phase::Gas && (self.nature.sour + self.nature.alkali > 0.0 && self.nature.strong >= 0.05 || self.dissolves)
    }
    /// 面上有一层结实的氧化物裹着：铝、锌
    fn shelled(&self) -> bool {
        self.nature.pull() > SEALED && self.nature.active.is_some_and(|v| v < BARE)
    }
    /// 一公斤里跑得掉的几样气：二氧化碳（或自己写的那种）、水汽、氧、氨
    fn sheds_gas(&self) -> [f32; 4] {
        let n = &self.nature;
        let is = |x: Option<super::ions::Ion>, s: &str| x.is_some_and(|x| x.sign == s);
        // 酸式的碳酸盐先跑一半；铵的全跑光
        let (half, airy) = (is(n.minus, "HCO3") || n.minus.is_none() && n.alkali > 0.0, is(n.plus, "NH4"));
        let water = if is(n.minus, "HCO3") { (if airy { 0.018 } else { 0.009 }) * n.eq } else if is(n.minus, "OH") { 0.009 * n.eq } else { 0.0 };
        [n.fizz * if half && !airy { 0.5 } else { 1.0 }, water, n.gives, if airy { 0.017 * n.eq } else { 0.0 }]
    }
    /// 没写成分、写了几度化开也点得着的单质：白磷
    fn plain_melt(&self) -> bool {
        self.phase == Phase::Solid && !self.made.known() && self.melt.is_finite() && self.ignite.is_finite()
    }
}
impl Matter {
    /// 刚登记了草稿 rough 里编号是 r 的那样：它的化学性格会让它多出哪几种样子，占个名字。返回添了几种
    pub(super) fn sprout_forms(&mut self, r: MatId, rough: &Matter) -> usize {
        let mut m = rough.get(r).clone();
        m.ionize();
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
        if m.nature.splits > 0.0 && m.phase != Phase::Liquid && m.sheds_gas().iter().sum::<f32>() < 0.95 {
            self.add(&(m.name.clone() + SPENT), &format!("分解过的{}", m.title));
        }
        if m.nature.sublimes {
            self.add(&(m.name.clone() + GAS), &format!("{}的气", m.title));
        }
        if m.nature.dehydrates && m.phase == Phase::Liquid {
            self.add(&(m.name.clone() + SOL), &format!("兑水的{}", m.title));
        }
        if m.fine_metal() && m.freeze < 100.0 {
            self.add(&(m.name.clone() + SULFIDE), &format!("硫化的{}", m.title));
        }
        self.mats.len() - was
    }
    /// 规律都登记完了，记下哪些气碰着水、碰着别的气会反应
    pub(super) fn note_gases(&mut self) {
        let gases: Vec<MatId> = (0..self.mats.len() as u16).map(MatId).filter(|m| self.get(*m).phase == Phase::Gas).collect();
        for id in gases {
            let with = |p: Phase| self.pair.keys().any(|k| k.0 == id && self.get(k.1).phase == p);
            let (wet, gas) = (with(Phase::Liquid), with(Phase::Gas));
            if wet {
                self.soluble.push(id);
            }
            if gas {
                self.mingle.push(id);
            }
        }
        // 固体、粉末里，碰着哪种气会反应的，才去看四周有没有
        for id in (0..self.mats.len() as u16).map(MatId) {
            let phase = self.get(id).phase;
            let gassy = self.pair.keys().any(|k| k.0 == id && self.get(k.1).phase == Phase::Gas);
            let cold = |k: &MatId, r: &usize| self.get(*k).phase == Phase::Powder && self.reactions[*r].at < 20.0;
            let eager = phase == Phase::Powder && self.pair.iter().any(|(k, r)| k.0 == id && cold(&k.1, r));
            if gassy && matches!(phase, Phase::Solid | Phase::Powder) {
                self.airs.push(id);
            }
            if eager {
                self.eager.push(id);
            }
        }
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
        let takers: Vec<MatId> = all().filter(|m| self.get(*m).nature.takes > 0.0).collect();
        // 还得出氧的气：氢气、一氧化碳
        let givers: Vec<MatId> = all().filter(|m| self.get(*m).phase == Phase::Gas && self.get(*m).nature.grip.is_some()).collect();
        let (salt, oxygen, ammonia) = (find("salt"), find("oxygen"), find("ammonia"));
        // 二氧化碳，和一热就成了它的：干冰
        let frosts: Vec<MatId> = all().filter(|m| *m == co2 || self.get(*m).melts == Some(co2)).collect();
        let ids: Vec<MatId> = all().filter(|m| !self.get(*m).name.contains('~')).collect();
        self.steam = Some(steam);
        self.oxygen = oxygen;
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
            if m.nature.splits > 0.0 && m.phase != Phase::Liquid {
                self.split(id, of(self, SPENT), [co2, steam], oxygen, ammonia);
            }
            // 带氧的水，热到分解：跑掉氧，剩下水
            if let (Some(o), true) = (oxygen, m.phase == Phase::Liquid && m.nature.splits > 0.0 && m.nature.gives > 0.0) {
                let l = &mut self.mats[id.0 as usize];
                (l.boil, l.boils, l.leaves, l.leave) = (m.nature.splits, Some(o), Some(water), 1.0 - m.nature.gives);
            }
            if let Some(k) = of(self, GAS).filter(|_| m.nature.sublimes) {
                self.fume(id, k);
            }
            if let Some(k) = of(self, SOL).filter(|_| m.nature.dehydrates && m.phase == Phase::Liquid) {
                self.solution(id, Some(k));
                self.mats[k.0 as usize].conducts = true;
                let title = format!("{}兑水，烫得直响", m.title);
                self.react(Reaction { input: vec![(id, SOLVED), (water, 1.0 - SOLVED)], out: vec![(k, 1.0)], at: 0.0, heat: 800.0 * SOLVED, rate: 0.5, ..plain(&format!("{}~sol", m.name), title) });
            }
            if let Some(p) = m.nature.catalyzes {
                self.catalyze(id, p, [water, oxygen.unwrap_or(steam)]);
            }
            for g in givers.iter().filter(|_| m.nature.ore_of.is_some()) {
                self.reduce(id, *g, co2);
            }
            for t in takers.iter().filter(|_| m.nature.active.is_some() && m.phase != Phase::Liquid) {
                self.halogen(id, *t, salt.unwrap_or(ash));
            }
            for t in takers.iter().filter(|_| m.phase == Phase::Gas && m.nature.grip.is_some()) {
                self.hydride(id, *t);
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
    /// 热到分解：带着的气都跑出来，剩下的不再分解
    fn split(&mut self, id: MatId, spent: Option<MatId>, [co2, steam]: [MatId; 2], oxygen: Option<MatId>, ammonia: Option<MatId>) {
        let m = self.get(id).clone();
        let gas = [m.nature.fizzes.unwrap_or(co2), steam, oxygen.unwrap_or(steam), ammonia.unwrap_or(steam)];
        let off = m.sheds_gas();
        let left = 1.0 - off.iter().sum::<f32>();
        if left > 0.99 || self.solo.contains_key(&id) {
            return;
        }
        if let Some(k) = spent {
            let own = self.get(k).clone();
            let n = m.nature;
            let half = off[0] < n.fizz;
            let rest = super::nature::Nature { alkali: n.alkali / left.max(0.05), strong: n.strong, fizz: if half { n.fizz / 2.0 / left } else { 0.0 }, fizzes: n.fizzes, plus: n.plus, minus: n.minus, eq: n.eq / left.max(0.05), catalyzes: n.catalyzes, ..Default::default() };
            self.mats[k.0 as usize] = Material { name: own.name, title: own.title, density: m.density * left.max(0.3), melts: None, melt: f32::INFINITY, dissolves: false, nature: rest, ..m.clone() };
        }
        let mut out: Vec<(MatId, f32)> = vec![];
        let solid = spent.map(|k| (k, left)).or((left > 1e-3).then_some((steam, left)));
        for (g, x) in gas.into_iter().zip(off).chain(solid) {
            match out.iter_mut().find(|o| o.0 == g) {
                Some(o) => o.1 += x,
                None => out.push((g, x)),
            }
        }
        self.react(Reaction { input: vec![(id, 1.0)], out: norm(out), at: m.nature.splits, heat: -1200.0 * (1.0 - left), rate: 0.1, ..plain(&format!("{}~split", m.name), format!("{}受热分解", m.title)) });
    }
    /// 不化，直接跑成气；写了几度烧开的，到了那么热一下子跑光
    fn fume(&mut self, id: MatId, k: MatId) {
        let (m, own) = (self.get(id).clone(), self.get(k).clone());
        self.mats[k.0 as usize] = Material { name: own.name, title: own.title, phase: Phase::Gas, density: 3.0, cp: 1.0, melts: None, melt: f32::INFINITY, soften: f32::INFINITY, nature: Default::default(), ..m.clone() };
        let m = &mut self.mats[id.0 as usize];
        if m.boil.is_finite() && m.boil <= m.melt {
            (m.melts, m.melt, m.latent) = (Some(k), m.boil, 400.0);
        }
    }
    /// 让双氧水常温就冒氧，自己不少
    fn catalyze(&mut self, id: MatId, p: MatId, [water, oxygen]: [MatId; 2]) {
        let (m, l) = (self.get(id), self.get(p));
        if l.nature.gives <= 0.0 || id == p || self.pair.contains_key(&(id, p)) {
            return;
        }
        let (few, o) = (0.002, l.nature.gives);
        let title = format!("{}让{}冒出氧气", m.title, l.title);
        self.react(Reaction { input: vec![(id, few), (p, 1.0 - few)], out: vec![(id, few), (oxygen, (1.0 - few) * o), (water, (1.0 - few) * (1.0 - o))], at: 0.0, heat: 2800.0 * o, rate: 0.3, flame: 100.0, ..plain(&format!("{}~catalyze", l.name), title) });
    }
    /// 氢气、一氧化碳从烫着的氧化物里把氧拿走，剩下金属
    fn reduce(&mut self, ore: MatId, gas: MatId, co2: MatId) {
        let (o, g) = (self.get(ore).nature, self.get(gas).nature);
        let metal = o.ore_of.unwrap();
        let held = self.get(metal).nature.pull();
        if g.pull() + LENIENT < held || self.pair.contains_key(&(ore, gas)) {
            return;
        }
        let need = 8.0 / o.bound;
        let sum = need + g.share;
        let title = format!("{}还原{}", self.get(gas).title, self.get(ore).title);
        let to = g.burns_to.unwrap_or(co2);
        self.react(Reaction { input: vec![(ore, need / sum), (gas, g.share / sum)], out: vec![(metal, (need - 8.0) / sum), (to, (g.share + 8.0) / sum)], at: GASSED, heat: (g.pull() - held) / sum * 1000.0, rate: 0.05, ..plain(&format!("{}~reduce", self.get(ore).name), title) });
    }
    /// 氢气和氯气：点着了化合成那种酸的气。哪种气，看一份酸多重对得上
    fn hydride(&mut self, gas: MatId, t: MatId) {
        let (g, x) = (self.get(gas).nature, self.get(t).clone());
        let sum = g.share + x.nature.takes;
        let fits = |m: &Material| m.phase == Phase::Gas && m.nature.sour > 0.0 && m.nature.takes <= 0.0 && (m.nature.sour * sum / 1000.0 - 1.0).abs() < 0.03;
        let Some(to) = self.mats.iter().position(fits).filter(|_| x.phase == Phase::Gas && g.share < 2.0) else { return };
        let title = format!("{}在{}里烧", self.get(gas).title, x.title);
        self.react(Reaction { input: vec![(gas, g.share / sum), (t, x.nature.takes / sum)], out: vec![(MatId(to as u16), 1.0)], at: 300.0, heat: 92.0 / sum * 1000.0, rate: 5.0, flame: 1500.0, ..plain(&format!("{}~hydride", x.name), title) });
    }
    /// 氯气、碘夺金属的电子：气要金属烫着才烧得起来，碘和细金属碰上就行
    fn halogen(&mut self, id: MatId, t: MatId, salt: MatId) {
        let (m, x) = (self.get(id).clone(), self.get(t).clone());
        let gas = x.phase == Phase::Gas;
        if self.pair.contains_key(&(id, t)) || m.nature.pull() < 20.0 || !gas && !m.fine_metal() {
            return;
        }
        let sum = m.nature.share + x.nature.takes;
        let title = format!("{}和{}化合", m.title, x.title);
        self.react(Reaction { input: vec![(id, m.nature.share / sum), (t, x.nature.takes / sum)], out: vec![(salt, 1.0)], at: if gas { 300.0 } else { 0.0 }, heat: if gas { 1.0 } else { WEAKER } * m.nature.pull() / sum * 1000.0, rate: 0.1, flame: 1400.0, ..plain(&format!("{}~halogen", m.name), title) });
    }
    /// 这种金属的氧化物
    fn oxide(&self, id: MatId) -> Option<MatId> {
        self.mats.iter().position(|k| k.nature.ore_of == Some(id)).map(|k| MatId(k as u16))
    }
}
