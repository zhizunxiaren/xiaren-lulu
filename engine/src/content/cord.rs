//! 同一种料子的几个样子：草是散的、割成段的、搓成绳的，树是木头的。
//! 这里只看特性，不看名字：成分最像、样子对得上的，就是它。
//! 表里没有现成的绳子可用的新料子（棉花、羊毛、尼龙丝），自己长出一种 `名字~cord`，结实和怕火都随原料。
use super::made::Made;
use super::matter::*;

/// 由原料搓成的绳子，名字怎么接
const CORD: &str = "~cord";
/// 搓紧以后至少这么密；越松的料子搓紧以后越显得结实，最多这么多倍
const TIGHT: f32 = 500.0;
const GAIN: (f32, f32) = (1.0, 15.0);
/// 成分差这么多以内算同一种料子
const SAME: f32 = 0.06;
/// 一捆草有多松
const LOOSE: f32 = 150.0;
/// 草地长的草是什么做的，晒干了一方多重
pub const GRASS: (Made, f32) = (Made { fiber: 0.95, rock: 0.05, water: 0.0, fat: 0.0, protein: 0.0, sugar: 0.0, salt: 0.0, lime: 0.0, metal: 0.0, carbon: 0.0, resin: 0.0, spirit: 0.0 }, 70.0);

fn apart(a: &Made, b: &Made) -> f32 {
    a.list().iter().zip(b.list()).map(|(x, y)| (x - y).abs()).sum()
}
impl Material {
    /// 抽得出丝的：又软又韧、一扯顺着丝开，草、叶、布、毛、丝都是。石头、面团、泡沫塑料不是
    pub fn strands(&self) -> bool {
        let m = &self.made;
        self.phase == Phase::Solid && self.brk == Break::Splinter && self.hard <= 0.05 && m.fiber + m.protein + m.resin > 0.5 && m.water < 0.2
    }
    /// 散着的一把丝，不用管形状就能搓
    pub fn loose(&self) -> bool {
        self.strands() && self.density < LOOSE && !self.soft
    }
    /// 搓紧了有多韧
    fn spun(&self) -> f32 {
        self.tough * (1000.0 / self.density).clamp(GAIN.0, GAIN.1)
    }
    /// 是不是 raw 搓成的那种样子：同样的成分，紧得多，也韧得多，又不比该有的韧度差
    fn twined(&self, raw: &Material) -> bool {
        self.strands() && !self.soft && !self.name.contains('~') && apart(&self.made, &raw.made) <= SAME
            && self.density >= TIGHT.min(raw.density) && self.tough >= raw.tough * 5.0 && self.tough * 1.5 >= raw.spun()
    }
}
impl Matter {
    fn ids(&self) -> impl Iterator<Item = MatId> + '_ {
        (0..self.mats.len() as u16).map(MatId)
    }
    /// 样子合适的里头成分最像的，一样像就挑松紧最近的。差得太多就当没有
    pub fn kin(&self, made: &Made, density: f32, ok: impl Fn(&Material) -> bool) -> Option<MatId> {
        let far = |m: &Material| (apart(&m.made, made) * 100.0).round() + (m.density / density).ln().abs();
        let v = self.ids().filter(|i| !self.get(*i).name.contains('~') && ok(self.get(*i)) && apart(&self.get(*i).made, made) < 0.3);
        v.min_by(|a, b| far(self.get(*a)).total_cmp(&far(self.get(*b))))
    }
    /// 草地割下来是哪种干草
    pub fn hay(&self) -> Option<MatId> {
        self.kin(&GRASS.0, GRASS.1, |m| m.loose())
    }
    /// 这种料子搓成的绳是哪种。抽不出丝的、本来就是绳子的，没有
    pub fn cord(&self, raw: MatId) -> Option<MatId> {
        let m = self.get(raw);
        if !m.strands() || m.name.ends_with(CORD) {
            return None;
        }
        self.find(&format!("{}{CORD}", m.name)).or_else(|| self.ready(m))
    }
    /// 表里现成写着的绳子
    fn ready(&self, raw: &Material) -> Option<MatId> {
        let v = self.ids().filter(|i| self.get(*i).twined(raw));
        v.min_by(|a, b| (self.get(*a).tough - raw.spun()).abs().total_cmp(&(self.get(*b).tough - raw.spun()).abs()))
    }
    /// 是不是绳子：有哪种料子搓得出它来
    pub fn is_cord(&self, m: MatId) -> bool {
        self.get(m).strands() && self.ids().any(|r| r != m && self.cord(r) == Some(m))
    }
    /// 平常说的绳子：干草搓的那种
    pub fn plain_cord(&self) -> Option<MatId> {
        self.cord(self.hay()?)
    }
    /// 粘东西用哪种胶
    pub fn paste(&self) -> Option<MatId> {
        self.ids().find(|m| self.get(*m).binds && self.get(*m).phase == Phase::Solid)
    }
    /// 一种料子切成段、堆成一堆是哪种
    pub fn chopped(&self, raw: MatId) -> Option<MatId> {
        let m = self.get(raw);
        self.kin(&m.made, m.density, |k| k.phase == Phase::Powder && k.made.fiber + k.made.protein + k.made.resin > 0.5)
    }
    /// 要不要给它另备一种绳子：抽得出丝，自己不是绳子，表里也没有现成的
    pub(super) fn wants_cord(&self, id: MatId) -> bool {
        let m = self.get(id);
        m.strands() && self.ready(m).is_none() && !self.ids().any(|r| r != id && m.twined(self.get(r)))
    }
    pub(super) fn add_cord(&mut self, id: MatId) {
        let m = self.get(id);
        let (name, title) = (format!("{}{CORD}", m.name), format!("{}绳", m.title));
        self.add(&name, &title);
    }
    /// 把 `~cord` 填好：成分、化不化、几度着都和原料一样，只是紧了、韧了
    pub(super) fn braid(&mut self) {
        for id in self.ids().collect::<Vec<_>>() {
            let Some(k) = self.find(&format!("{}{CORD}", self.get(id).name)) else { continue };
            let (raw, is) = (self.get(id).clone(), self.get(k).clone());
            self.mats[k.0 as usize] = Material { name: is.name, title: is.title, density: raw.density.max(TIGHT), tough: raw.spun(), hard: raw.hard.max(0.03), soft: false, look: 6, ..raw };
        }
    }
}
