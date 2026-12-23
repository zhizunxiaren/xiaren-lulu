//! 每一段花了多少时间。哪里要量，就在哪里包一层 `time("名字", || …)`；
//! 主循环每帧用 `Meter::frame` 收走，算出平均、最长，写成日志。
//! 只记录，不影响任何计算结果。
use std::cell::RefCell;
use std::time::Instant;

/// 一帧里各段的毫秒数。同名的加在一起
pub type Spans = Vec<(&'static str, f32)>;

pub fn add(l: &mut Spans, name: &'static str, ms: f32) {
    match l.iter_mut().find(|q| q.0 == name) {
        Some(q) => q.1 += ms,
        None => l.push((name, ms)),
    }
}
thread_local! {
    static NOW: RefCell<Spans> = const { RefCell::new(vec![]) };
}
/// 量一段代码。嵌套时里外各算各的
pub fn time<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    let ms = t.elapsed().as_secs_f32() * 1000.0;
    NOW.with(|n| add(&mut n.borrow_mut(), name, ms));
    r
}
/// 收走这个线程从上次到现在量到的
pub fn take() -> Spans {
    NOW.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

#[derive(Clone)]
pub struct Row {
    pub name: &'static str,
    /// 最近的平均，显示用
    pub now: f32,
    sum: f32,
    max: f32,
}
/// 一组段落的统计。显卡和处理器各用一个
#[derive(Default)]
pub struct Meter {
    pub rows: Vec<Row>,
    count: u32,
}
impl Meter {
    /// 记下一帧。这一帧没出现的段落算 0
    pub fn frame(&mut self, spans: &Spans) {
        self.count += 1;
        for (name, _) in spans {
            if !self.rows.iter().any(|r| r.name == *name) {
                self.rows.push(Row { name, now: 0.0, sum: 0.0, max: 0.0 });
            }
        }
        for r in &mut self.rows {
            let ms = spans.iter().find(|s| s.0 == r.name).map_or(0.0, |s| s.1);
            r.now += (ms - r.now) * if self.count == 1 { 1.0 } else { 0.1 };
            r.sum += ms;
            r.max = r.max.max(ms);
        }
    }
    /// 从上次清零到现在每一段的平均和最长：`水 0.4/1.2`
    pub fn report(&self) -> String {
        let n = self.count.max(1) as f32;
        let f = |r: &Row| format!("{} {:.2}/{:.1}", r.name, r.sum / n, r.max);
        self.rows.iter().filter(|r| r.max > 0.0).map(f).collect::<Vec<_>>().join("  ")
    }
    pub fn mean(&self, name: &str) -> f32 {
        self.rows.iter().find(|r| r.name == name).map_or(0.0, |r| r.sum / self.count.max(1) as f32)
    }
    /// 各段平均的总和
    pub fn total(&self) -> f32 {
        self.rows.iter().map(|r| r.sum).sum::<f32>() / self.count.max(1) as f32
    }
    /// 最近的总和，显示用
    pub fn now(&self) -> f32 {
        self.rows.iter().map(|r| r.now).sum()
    }
    pub fn count(&self) -> u32 {
        self.count
    }
    pub fn clear(&mut self) {
        self.count = 0;
        self.rows.iter_mut().for_each(|r| (r.sum, r.max) = (0.0, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_and_missing_spans() {
        assert_eq!(time("甲", || 7), 7);
        time("甲", || ());
        assert_eq!(take().len(), 1);
        assert!(take().is_empty());
        let mut m = Meter::default();
        m.frame(&vec![("水", 4.0)]);
        m.frame(&vec![("草", 1.0)]);
        assert_eq!((m.mean("水"), m.mean("草")), (2.0, 0.5));
        assert_eq!(m.report(), "水 2.00/4.0  草 0.50/1.0");
        m.clear();
        assert_eq!(m.report(), "");
    }
}
