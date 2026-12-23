//! 耗时面板和日志：每 10 秒往文件里写一段，玩一次就有真实的数字。
//! 名字前有点的段落，时间已经算在它外面那一段里。
use std::io::Write;

use super::*;
use crate::base::meter::{self, add, Spans};
use crate::base::os;

const EVERY: f32 = 10.0;

pub struct Panel {
    /// 显不显示在画面上。日志一直写
    pub on: bool,
    cpu: Meter,
    /// 这一段日志里的每一帧
    frames: Vec<Took>,
    /// 刚画完的一帧各段花的时间；它一共多长，要到下一帧开头才知道
    done: Spans,
    cycles: Option<u64>,
    since: f32,
    age: f32,
    /// 刚画完的一帧跑了多少周期
    spent: Option<u64>,
    /// 最近一段的帧耗时：中位数、最慢的百分之一
    last: (f32, f32),
    file: Option<std::fs::File>,
}
/// 一帧用了多少毫秒，处理器跑了多少周期，时间花在哪
struct Took {
    ms: f32,
    cycles: Option<u64>,
    spans: Spans,
}
/// 比平常多等了半拍以上，屏幕上就会顿一下
fn late(ms: f32, usual: f32) -> bool {
    ms > usual * 1.5
}
/// 最花时间的 n 段。包在别人外面的大段不算，免得说了等于没说
fn worst(spans: &Spans, n: usize) -> String {
    let mut v: Vec<_> = spans.iter().filter(|s| !["更新", "画"].contains(&s.0) && s.1 >= 0.1).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.iter().take(n).map(|s| format!("{} {:.1}", s.0, s.1)).collect::<Vec<_>>().join("  ")
}
/// 晚了的帧占多少，那时主要在忙什么，最慢的一帧是怎么回事
fn tardy(f: &[Took], usual: f32) -> String {
    let slow: Vec<&Took> = f.iter().filter(|t| late(t.ms, usual)).collect();
    let Some(top) = slow.iter().max_by(|a, b| a.ms.total_cmp(&b.ms)) else { return "没有晚的帧".into() };
    let mut sum = Spans::new();
    slow.iter().flat_map(|t| &t.spans).for_each(|(n, ms)| add(&mut sum, n, ms / slow.len() as f32));
    // 等屏幕的时候处理器本来就闲着，只和真正在算的那段时间比
    let busy = |t: &Took| t.ms - t.spans.iter().filter(|s| s.0 == "等画布").map(|s| s.1).sum::<f32>();
    let mut pace: Vec<f32> = f.iter().filter_map(|t| Some(t.cycles? as f32 / busy(t).max(0.1))).collect();
    pace.sort_by(f32::total_cmp);
    let own = top.cycles.map_or(String::new(), |c| format!("，其中处理器真在跑的占 {:.0}%", (c as f32 / busy(top).max(0.1) / rank(&pace, 0.5).max(1.0) * 100.0).min(100.0)));
    format!("晚一拍的帧占 {:.1}%，平均忙在 {}；最慢 {:.1}{own}：{}", 100.0 * slow.len() as f32 / f.len() as f32, worst(&sum, 4), top.ms, worst(&top.spans, 6))
}
/// 从小到大排好以后，第 k（0 到 1）处的值
fn rank(v: &[f32], k: f32) -> f32 {
    v.get(((v.len() as f32 * k) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0)
}
impl Panel {
    /// 上一次运行的日志改名留一份。写不了文件也照常运行
    pub fn new(path: &str, title: &str) -> Panel {
        let _ = std::fs::rename(path, format!("{path}.old"));
        let mut file = std::fs::File::create(path).ok();
        if let Some(f) = &mut file {
            let _ = writeln!(f, "{title}\n每 {EVERY:.0} 秒一段。每项是“平均/最长”，单位毫秒；名字前有点的，时间已算在外面那一段里");
        }
        Panel { on: false, cpu: Meter::default(), frames: vec![], done: vec![], cycles: os::cycles(), since: 0.0, age: 0.0, spent: None, last: (0.0, 0.0), file }
    }
    /// 往日志里写一行
    pub fn say(&mut self, s: &str) {
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{s}");
        }
    }
    /// 每帧最后调用一次。dt 是从上一帧开头到这一帧开头的秒数，note 说明现在的画质、地点
    pub fn frame(&mut self, r: &mut Renderer, dt: f32, note: &dyn Fn() -> String) {
        let spans = std::mem::replace(&mut self.done, meter::take());
        self.cpu.frame(&self.done);
        let was = std::mem::replace(&mut self.cycles, os::cycles());
        self.frames.push(Took { ms: dt * 1000.0, cycles: self.spent.take(), spans });
        self.spent = was.zip(self.cycles).map(|(a, b)| b.saturating_sub(a));
        self.since += dt;
        self.age += dt;
        if self.since < EVERY {
            return;
        }
        let mut f: Vec<f32> = self.frames.iter().map(|t| t.ms).collect();
        f.sort_by(f32::total_cmp);
        self.last = (rank(&f, 0.5), rank(&f, 0.99));
        let gpu = match (r.timed(), r.gpu.count()) {
            (false, _) => "不支持计时".to_string(),
            (_, 0) => "还没有数字".to_string(),
            _ => format!("合计 {:.2}  {}", r.gpu.total(), r.gpu.report()),
        };
        if let Some(out) = &mut self.file {
            let s = self.age as u32;
            let _ = writeln!(
                out,
                "\n[{}:{:02}] {:.0} 帧/秒，每帧中位 {:.1}，最慢的百分之一 {:.1}，最长 {:.1}　{}\n  {}\n  显卡 {gpu}\n  处理器 {}",
                s / 60,
                s % 60,
                f.len() as f32 / self.since,
                self.last.0,
                self.last.1,
                rank(&f, 1.0),
                note(),
                tardy(&self.frames, self.last.0),
                self.cpu.report()
            );
        }
        self.frames.clear();
        self.since = 0.0;
        self.cpu.clear();
        r.gpu.clear();
    }
    pub fn draw(&self, u: &mut Ui, gpu: &Meter, timed: bool) {
        if !self.on {
            return;
        }
        // 靠右放：左上角是任务，下面是工具
        let right = u.w() - 190.0;
        let mut col = |x: f32, title: String, m: &Meter| {
            let rows: Vec<_> = m.rows.iter().filter(|r| r.now >= 0.005).collect();
            u.rect(x, 48.0, 172.0, 34.0 + rows.len() as f32 * 19.0, 8.0, [0.04, 0.045, 0.055, 0.78]);
            u.label(x + 11.0, 55.0, 14.0, [1.0, 0.82, 0.45, 1.0], &title);
            for (k, r) in rows.iter().enumerate() {
                let y = 77.0 + k as f32 * 19.0;
                u.rect(x + 78.0, y + 5.0, (r.now * 6.0).min(46.0), 8.0, 2.0, [0.35, 0.62, 0.85, 0.8]);
                u.label(x + 11.0, y, 13.0, [0.93, 0.93, 0.9, 1.0], r.name);
                let s = format!("{:.2}", r.now);
                let w = u.width(&s, 13.0);
                u.label(x + 161.0 - w, y, 13.0, [0.93, 0.93, 0.9, 1.0], &s);
            }
        };
        col(right - 180.0, if timed { format!("显卡 {:.1} 毫秒", gpu.now()) } else { "显卡不支持计时".into() }, gpu);
        col(right, format!("处理器　慢帧 {:.0}", self.last.1), &self.cpu);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranks() {
        let v: Vec<f32> = (1..=100).map(|x| x as f32).collect();
        assert_eq!((rank(&v, 0.5), rank(&v, 0.99), rank(&v, 1.0), rank(&[], 0.5)), (51.0, 100.0, 100.0, 0.0));
    }
    #[test]
    fn late_frames_name_the_culprit() {
        let mut f: Vec<Took> = (0..99).map(|_| Took { ms: 7.0, cycles: Some(2000), spans: vec![("更新", 1.0), ("等画布", 5.0)] }).collect();
        assert_eq!(tardy(&f, 7.0), "没有晚的帧");
        f.push(Took { ms: 25.0, cycles: Some(3000), spans: vec![("更新", 20.0), ("·化学", 18.0), ("等画布", 5.0)] });
        assert_eq!(tardy(&f, 7.0), "晚一拍的帧占 1.0%，平均忙在 ·化学 18.0  等画布 5.0；最慢 25.0，其中处理器真在跑的占 15%：·化学 18.0  等画布 5.0");
    }
}
