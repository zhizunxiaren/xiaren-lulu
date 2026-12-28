//! 熔在一起：化开的两样混不混得开，混匀了凝成什么。只看成分，不认任何一种材料的名字，也没有配对表。
//! 混合物是一样照配方现做的新材料，写法和手写的一样只有成分、软硬、化点几个数，颜色、怎么化怎么烧怎么吃都由原有的规则推。
//! 配方写在名字里（`blend:cheese*4+chocolate*4`，八分之几），存档只存名字，读的时候照名字再做一遍。
use super::made::PARTS;
use super::matter::*;
use std::sync::Arc;

/// 配方按几分之一来分档
const STEPS: usize = 8;
/// 一样混合物最多记几种原料，一局里最多现做几种混合物。满了就用现有的里头最像的
const KINDS: usize = 4;
pub const MOST: usize = 48;
const EVEN: &str = "blend:";
const VEINED: &str = "marble:";
/// 油和水两头，少的那头不到这么多就算一家；乳化一份要多少蛋白或皂
const TRACE: f32 = 0.05;
const BINDS: f32 = 0.08;

/// 一份东西：凝住以后是哪种材料，多少公斤
pub type Share = (MatId, f32);

impl Material {
    pub fn blended(&self) -> bool {
        !self.blend.is_empty()
    }
    /// 会和别的起反应的，不当成单纯混在一起
    fn meek(&self) -> bool {
        let n = &self.nature;
        self.made.known() && n.sour * n.strong < 0.5 && n.alkali <= 0.0 && n.gives <= 0.0 && n.burns_to.is_none() && n.plus.is_none() && self.base.is_none()
    }
}
impl Matter {
    /// 这种液体凝住以后，是哪几样原料、各占几成。凝不住的没有
    pub fn recipe(&self, liquid: MatId) -> Vec<Share> {
        let solid = match self.get(liquid) {
            l if l.phase == Phase::Liquid => l.freezes,
            _ => Some(liquid),
        };
        solid.map_or(vec![], |s| if self.get(s).blended() { self.get(s).blend.clone() } else { vec![(s, 1.0)] })
    }
    /// 几种液体照这个份量倒在一起，是不是混成一样。金属和金属、玻璃和石头各是一家；
    /// 别的看油和水：只有一头的混得开，两头都有的要靠蛋白或皂乳化
    pub fn one_phase(&self, mix: &[Share]) -> bool {
        let all = mix.iter().map(|x| x.1).sum::<f32>().max(1e-9);
        let of = |f: &dyn Fn(&Material) -> f32| mix.iter().map(|x| x.1 * f(self.get(x.0))).sum::<f32>() / all;
        let every = |f: &dyn Fn(&Made) -> f32| {
            let n = mix.iter().filter(|x| f(&self.get(x.0).made) >= 0.5).count();
            (n > 0).then_some(n == mix.len())
        };
        let clash = mix.iter().enumerate().any(|(n, a)| mix[n + 1..].iter().any(|b| self.pair.contains_key(&(a.0, b.0))));
        if clash || mix.iter().any(|x| !self.get(x.0).meek()) {
            return false;
        }
        if let Some(yes) = every(&|m| m.metal).or(every(&|m| m.rock + m.lime)) {
            return yes;
        }
        let oil = of(&|m| m.made.fat + m.made.resin + m.made.spirit);
        let wet = of(&|m| m.made.water + m.made.sugar);
        let binds = of(&|m| m.made.protein + if m.dissolves { m.made.fat } else { 0.0 });
        let least = oil.min(wet);
        least < TRACE || binds >= BINDS * least
    }
    /// 这几种液体里，和 lead 混得成一样的有哪些（含它自己），从多到少地收
    pub fn melds(&self, lead: MatId, mix: &[Share]) -> Vec<MatId> {
        let mut rest: Vec<Share> = mix.iter().copied().filter(|x| x.0 != lead && x.1 > 0.0).collect();
        rest.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut own: Vec<Share> = mix.iter().copied().filter(|x| x.0 == lead).collect();
        for x in rest {
            own.push(x);
            if !self.one_phase(&own) {
                own.pop();
            }
        }
        own.into_iter().map(|x| x.0).collect()
    }
    /// 几种液体混成一家以后：几度凝，每公斤放多少热
    pub fn joint(&self, mix: &[Share]) -> (f32, f32) {
        let all = mix.iter().map(|x| x.1).sum::<f32>().max(1e-9);
        let of = |f: &dyn Fn(&Material) -> f32| mix.iter().map(|x| x.1 * f(self.get(x.0))).sum::<f32>() / all;
        (of(&|m| m.freeze), of(&|m| m.latent))
    }
    /// 这些原料该凝成的材料叫什么：分量归到八分之几。只剩一样的就是它自己
    pub fn blend_name(&self, mix: &[Share], veined: bool) -> Option<String> {
        let mut v: Vec<Share> = vec![];
        for (m, kg) in mix.iter().filter(|x| x.1 > 0.0) {
            match v.iter_mut().find(|x| x.0 == *m) {
                Some(x) => x.1 += kg,
                None => v.push((*m, *kg)),
            }
        }
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(self.get(a.0).name.cmp(&self.get(b.0).name)));
        v.truncate(KINDS);
        let all: f32 = v.iter().map(|x| x.1).sum();
        // 先各取整数份，剩下几份给零头大的
        let exact: Vec<f32> = v.iter().map(|x| x.1 / all * STEPS as f32).collect();
        let mut n: Vec<usize> = exact.iter().map(|x| *x as usize).collect();
        let mut order: Vec<usize> = (0..v.len()).collect();
        order.sort_by(|a, b| exact[*b].fract().total_cmp(&exact[*a].fract()).then(a.cmp(b)));
        let short = STEPS.saturating_sub(n.iter().sum());
        order.into_iter().take(short).for_each(|k| n[k] += 1);
        let mut parts: Vec<(&str, usize)> = v.iter().zip(&n).filter(|x| *x.1 > 0).map(|(x, n)| (self.get(x.0).name.as_str(), *n)).collect();
        if parts.len() < 2 {
            return parts.first().map(|p| p.0.into());
        }
        parts.sort();
        let list: Vec<String> = parts.iter().map(|(name, n)| format!("{}*{n}", name.replace('~', "^"))).collect();
        Some(format!("{}{}", if veined { VEINED } else { EVEN }, list.join("+")))
    }
    /// 照名字里的配方，原料各是什么、几份
    fn parse(&self, name: &str) -> Option<(Vec<Share>, bool)> {
        let veined = name.starts_with(VEINED);
        let list = name.strip_prefix(if veined { VEINED } else { EVEN })?;
        let one = |s: &str| {
            let (n, k) = s.split_once('*')?;
            Some((self.find(&n.replace('^', "~"))?, k.parse::<f32>().ok()? / STEPS as f32))
        };
        Some((list.split('+').map(one).collect::<Option<Vec<_>>>()?, veined))
    }
    /// 已经现做了几种混合物
    pub fn blends(&self) -> impl Iterator<Item = &Material> {
        self.mats.iter().filter(|m| m.name.starts_with(EVEN) && !m.name.contains('~') || m.name.starts_with(VEINED) && !m.name.contains('~'))
    }
    /// 现做的满了：挑一个原料、份量最接近的
    pub fn nearest(&self, mix: &[Share]) -> Option<MatId> {
        let all: f32 = mix.iter().map(|x| x.1).sum();
        let part = |v: &[Share], m: MatId| v.iter().filter(|x| x.0 == m).map(|x| x.1).sum::<f32>();
        let off = |b: &Material| {
            let ids = mix.iter().chain(&b.blend).map(|x| x.0).collect::<std::collections::BTreeSet<_>>();
            ids.into_iter().map(|m| (part(mix, m) / all - part(&b.blend, m)).abs()).sum::<f32>()
        };
        let best = self.blends().map(|b| (off(b), &b.name)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        self.find(best.1).filter(|_| best.0 < 0.5)
    }
    /// 添上这几种混合物的材料表；原来的编号都不变。名字读不懂的、已经有的跳过；没有要添的返回空
    pub fn with_blends<'a>(&self, names: impl Iterator<Item = &'a str>) -> Option<Matter> {
        let raw = self.raw.as_ref()?;
        let mut new: Option<Matter> = None;
        for name in names.filter(|n| !n.contains('~') && self.find(n).is_none()) {
            let Some((mix, veined)) = self.parse(name) else { continue };
            let one = self.mixed_material(name, &mix, veined);
            let raw = new.get_or_insert_with(|| (**raw).clone());
            if raw.find(name).is_some() {
                continue;
            }
            let id = raw.add(name, &one.title);
            let given = ["hard", "tough", "density", "melt", "ohm", "swell"].into_iter().chain((one.soften.is_finite()).then_some("soften")).chain((!one.pliant).then_some("break"));
            raw.given.insert(id, given.map(String::from).collect());
            let (list, melt) = (one.made.list(), one.melt);
            raw.mats[id.0 as usize] = one;
            raw.sprout(id, |k| PARTS.iter().position(|p| *p == k).map(|p| list[p]).or((k == "melt" && melt.is_finite()).then_some(melt)));
        }
        let new = new?;
        let mut out = new.clone();
        out.braid();
        out.derive();
        out.braid();
        out.raw = Some(Arc::new(new));
        Some(out)
    }
    fn mixed_material(&self, name: &str, mix: &[Share], veined: bool) -> Material {
        let ms: Vec<(&Material, f32)> = mix.iter().map(|x| (self.get(x.0), x.1)).collect();
        let of = |f: &dyn Fn(&Material) -> f32| ms.iter().map(|(m, k)| f(m) * k).sum::<f32>();
        // 照体积平均的：颜色
        let vol = |f: &dyn Fn(&Material) -> f32| ms.iter().map(|(m, k)| f(m) * k / m.density).sum::<f32>() * of(&|m| 1.0 / m.density).recip();
        let main = ms.iter().fold(ms[0], |a, b| if b.1 > a.1 { *b } else { a }).0;
        let metal = ms.iter().all(|m| m.0.made.metal >= 0.5);
        // 两种大小不一的原子挤在一起，层与层滑不动：合金比哪一样都硬些
        let locked = if metal { 1.0 - ms.iter().map(|m| m.1 * m.1).sum::<f32>() } else { 0.0 };
        // 没写几度变软的，算到化点才软
        let soft = |m: &Material| if m.soften.is_finite() { m.soften } else { m.melt };
        let mut order: Vec<&(&Material, f32)> = ms.iter().collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        let names: String = order.iter().take(3).map(|m| m.0.title.trim_end_matches(['块', '锭'])).collect();
        let title = if metal { format!("{names}合金") } else { names };
        let mut n = super::nature::Nature::default();
        if metal {
            n.active = ms.iter().any(|m| m.0.nature.active.is_some()).then(|| of(&|m| m.nature.active.unwrap_or(0.0)));
            n.share = of(&|m| m.nature.share);
            n.grip = Some(of(&|m| m.nature.pull()));
        }
        let list = ms.iter().map(|m| m.0.made.list()).zip(&ms).fold([0.0f32; 12], |mut a, (l, m)| {
            a.iter_mut().zip(l).for_each(|(a, x)| *a += x * m.1);
            a
        });
        Material {
            name: name.into(),
            title: if veined { format!("带花纹的{title}") } else { title },
            color: std::array::from_fn(|i| vol(&|m| m.color[i])),
            phase: Phase::Solid,
            density: of(&|m| 1.0 / m.density).recip(),
            hard: (of(&|m| m.hard) + 0.5 * locked).min(1.0),
            tough: of(&|m| m.tough),
            friction: of(&|m| m.friction),
            brk: main.brk,
            pliant: main.pliant,
            melt: of(&|m| m.melt),
            soften: if ms.iter().any(|m| m.0.soften.is_finite()) { of(&soft) } else { f32::INFINITY },
            magnetic: of(&|m| m.magnetic),
            curie: main.curie,
            ohm: of(&|m| m.ohm),
            swell: of(&|m| m.swell),
            look: main.look,
            made: Made::of(list),
            nature: n,
            blend: mix.to_vec(),
            veined,
            // 掺了一样不能吃的，整块都不能吃
            barred: ms.iter().any(|m| m.0.food() <= 0.0),
            ..self.blank()
        }
    }
}
