//! 热胀冷缩只改尺寸，不添分量。差得很少时沿用原来的碰撞体。
use super::*;

impl Sim {
    /// 现在的长度是二十度时的几倍，不分档
    pub fn long(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        1.0 + self.lib().get(p.mat).swollen(p.t)
    }
    pub(super) fn swell(&mut self, i: usize) {
        let p = &self.parts[i];
        if p.col.is_none() || p.lump.is_some() {
            return;
        }
        let k = self.long(i);
        // 缩回去用更小的门槛，免得在边界上反复重建
        if k > 0.995 && k < 1.005 {
            if self.grown.is_empty() || self.grown.remove(&i).is_none() {
                return;
            }
        } else {
            let was = self.grown.get(&i).copied().unwrap_or(1.0);
            if k > was - 0.01 && k < was + 0.01 {
                return;
            }
            self.grown.insert(i, k);
        }
        self.collider(i);
    }
}
