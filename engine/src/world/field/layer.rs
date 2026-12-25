//! 一种液体铺在整个窗口上的深度。材料可以有几十种能化开的，窗口里真有的没几种：
//! 没出现过的不占地方，读出来全是零，第一次往里写才铺开；流干了又收起来。
use super::N;
use std::ops::{Deref, DerefMut};

static DRY: [f32; N * N] = [0.0; N * N];

#[derive(Default, Clone)]
pub struct Layer(Vec<f32>);

impl Layer {
    pub fn is_dry(&self) -> bool {
        self.0.is_empty()
    }
    pub fn at(&self, i: usize) -> f32 {
        self.0.get(i).copied().unwrap_or(0.0)
    }
    /// 一滴都没有了就收起来
    pub(super) fn tidy(&mut self) {
        if self.0.iter().all(|d| *d == 0.0) {
            self.0 = vec![];
        }
    }
}
impl Deref for Layer {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        if self.0.is_empty() { &DRY } else { &self.0 }
    }
}
impl DerefMut for Layer {
    fn deref_mut(&mut self) -> &mut [f32] {
        if self.0.is_empty() {
            self.0 = vec![0.0; N * N];
        }
        &mut self.0
    }
}
