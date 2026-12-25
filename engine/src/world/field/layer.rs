//! 一种液体铺在整个窗口上的深度。材料可以有几十种能化开的，窗口里真有的没几种：
//! 没出现过的不占地方，读出来全是零，第一次往里写才铺开；流干了又收起来。
use super::N;
use std::ops::{Deref, DerefMut};

static DRY: [f32; N * N] = [0.0; N * N];

#[derive(Default, Clone)]
pub struct Layer(Option<Sheet<f32>>);

impl Layer {
    pub fn is_dry(&self) -> bool {
        self.0.is_none()
    }
    pub fn at(&self, i: usize) -> f32 {
        self.0.as_ref().map_or(0.0, |s| s[i])
    }
    /// 一滴都没有了就收起来
    pub(super) fn tidy(&mut self) {
        // 一小段一小段地看，比一格一格看快好几倍
        let empty = |s: &Sheet<f32>| s.chunks(64).all(|c| !c.iter().fold(false, |a, d| a | (*d != 0.0)));
        if self.0.as_ref().is_some_and(empty) {
            self.0 = None;
        }
    }
    pub(super) fn slide(&mut self, dx: i32, dz: i32) {
        self.0.iter_mut().for_each(|s| s.slide(dx, dz));
    }
}
impl Deref for Layer {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        self.0.as_deref().unwrap_or(&DRY)
    }
}
impl DerefMut for Layer {
    fn deref_mut(&mut self) -> &mut [f32] {
        self.0.get_or_insert_with(|| Sheet::new(0.0, 10))
    }
}

/// 一层地表，每格一个数。存得比窗口大一圈，窗口在里面挪：平移只改从哪里读起，不用搬。
/// 挪到头了才整片搬回来一次；各层起点错开，不会凑到同一步搬。
///
/// all 一直是 SIZE + SLACK 长，from 一直不过 SLACK，只有 `new` 和 `slide` 写它们，所以取窗口时不再查越界。
/// 每一格都要这么取，查一遍的话水漫得多时每步慢一成
#[derive(Clone)]
pub struct Sheet<V> {
    all: Vec<V>,
    from: usize,
    home: usize,
}
const SIZE: usize = N * N;
/// 两头一共空出多少
const SLACK: usize = N * N;

impl<V: Copy> Sheet<V> {
    /// k 是第几层，用来错开起点
    pub(super) fn new(v: V, k: usize) -> Sheet<V> {
        let home = SLACK / 4 + k % 12 * (SLACK / 24);
        Sheet { all: vec![v; SIZE + SLACK], from: home, home }
    }
    /// 窗口往右挪 dx 格、往下挪 dz 格。露出来的部分里头是乱的，由调用者重新填
    pub(super) fn slide(&mut self, dx: i32, dz: i32) {
        let n = N as i32;
        if dx.abs() >= n || dz.abs() >= n {
            return;
        }
        let to = self.from as i32 + dz * n + dx;
        debug_assert!(self.from <= SLACK && self.all.len() == SIZE + SLACK);
        if (0..=SLACK as i32).contains(&to) {
            self.from = to as usize;
            return;
        }
        // 两块重叠的那一段才有用
        let (a, b) = (to.max(0) as usize, (to + SIZE as i32).min(self.all.len() as i32) as usize);
        self.all.copy_within(a..b, (self.home as i32 + a as i32 - to) as usize);
        self.from = self.home;
    }
}
impl<V> Deref for Sheet<V> {
    type Target = [V];
    #[inline(always)]
    fn deref(&self) -> &[V] {
        // 不会越界，见上
        unsafe { std::slice::from_raw_parts(self.all.as_ptr().add(self.from), SIZE) }
    }
}
impl<V> DerefMut for Sheet<V> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [V] {
        // 不会越界，见上
        unsafe { std::slice::from_raw_parts_mut(self.all.as_mut_ptr().add(self.from), SIZE) }
    }
}
impl<'a, V> IntoIterator for &'a Sheet<V> {
    type Item = &'a V;
    type IntoIter = std::slice::Iter<'a, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<V: PartialEq> PartialEq for Sheet<V> {
    fn eq(&self, o: &Self) -> bool {
        self[..] == o[..]
    }
}
impl<V: std::fmt::Debug> std::fmt::Debug for Sheet<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self[..].fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 怎么挪，留在窗口里的格子都还是原来那个数
    #[test]
    fn sliding_keeps_what_stays() {
        let mut s = Sheet::new(0i32, 3);
        let at = |i: usize, o: (i32, i32)| (i % N) as i32 + o.0 + ((i / N) as i32 + o.1) * 10007;
        let mut o = (0, 0);
        (0..SIZE).for_each(|i| s[i] = at(i, o));
        let go = [(32, 0), (0, 32), (-32, 32), (0, -32), (64, -96), (-200, 300)];
        for k in 0..60 {
            let (dx, dz) = go[(k / 9 + k % 2) % go.len()];
            s.slide(dx, dz);
            o = (o.0 + dx, o.1 + dz);
            for i in 0..SIZE {
                let (x, z) = ((i % N) as i32 + dx, (i / N) as i32 + dz);
                if (0..N as i32).contains(&x) && (0..N as i32).contains(&z) {
                    assert_eq!(s[i], at(i, o), "第 {k} 次挪以后第 {i} 格");
                }
                s[i] = at(i, o);
            }
        }
    }
}
