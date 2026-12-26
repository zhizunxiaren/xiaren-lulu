//! 地形里本来就有的液体：湖、河、海装的是什么，另外还有哪些池子。装什么由内容说，引擎只看这种液体的性质。
use super::matter::*;

/// 自带热源的液体，停在比结壳高这么多度的地方
const STIR: f32 = 200.0;
/// 结壳的温度低于这么多，就只是凉得慢，不算自带热源
const HEARTH: f32 = 400.0;

/// 地形里的一种液体
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    /// 哪种材料。空着就是清水
    pub name: String,
    /// 自带热源的一直停在多少度
    pub feed: Option<f32>,
    /// 面上冷到多少度结冰。不结冰的没有
    pub ice: Option<f32>,
}
impl Default for Pool {
    fn default() -> Pool {
        Pool { name: String::new(), feed: None, ice: Some(0.0) }
    }
}
impl Matter {
    /// 自带热源的液体（熔岩）在多少度结壳：写了很高的凝固温度，却没有说凝成什么。
    /// 它凝不成一块块的东西，地底下一直有热供上来，凉了只在面上结壳
    pub fn skin(&self, m: MatId) -> Option<f32> {
        let l = self.get(m);
        (l.phase == Phase::Liquid && l.freezes.is_none() && l.freeze >= HEARTH).then_some(l.freeze)
    }
    /// 地形里这种液体平常是什么样。不是液体就没有
    pub fn pool(&self, name: &str) -> Option<Pool> {
        let m = self.find(name).filter(|m| self.get(*m).phase == Phase::Liquid)?;
        if self.find("water") == Some(m) {
            return Some(Pool::default());
        }
        let ice = self.crusts(m).then(|| self.get(m).freeze);
        Some(Pool { name: name.into(), feed: self.skin(m).map(warm), ice })
    }
}
/// 在 skin 度结壳的，平常停在多少度
pub fn warm(skin: f32) -> f32 {
    skin + STIR
}
