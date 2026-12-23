//! 耗时面板和日志：每 10 秒往文件里写一段，玩一次就有真实的数字。
//! 名字前有点的段落，时间已经算在它外面那一段里。
use std::io::Write;

use super::*;
use crate::base::meter;

const EVERY: f32 = 10.0;

pub struct Panel {
    /// 显不显示在画面上。日志一直写
    pub on: bool,
    cpu: Meter,
    /// 这一段日志里每帧的毫秒数
    frames: Vec<f32>,
    since: f32,
    age: f32,
    /// 最近一段的帧耗时：中位数、最慢的百分之一
    last: (f32, f32),
    file: Option<std::fs::File>,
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
        Panel { on: false, cpu: Meter::default(), frames: vec![], since: 0.0, age: 0.0, last: (0.0, 0.0), file }
    }
    /// 往日志里写一行
    pub fn say(&mut self, s: &str) {
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{s}");
        }
    }
    /// 每帧调用一次。dt 是这一帧的秒数，note 说明现在的画质、地点
    pub fn frame(&mut self, r: &mut Renderer, dt: f32, note: &dyn Fn() -> String) {
        self.cpu.frame(&meter::take());
        self.frames.push(dt * 1000.0);
        self.since += dt;
        self.age += dt;
        if self.since < EVERY {
            return;
        }
        self.frames.sort_by(f32::total_cmp);
        let f = &self.frames;
        self.last = (rank(f, 0.5), rank(f, 0.99));
        let gpu = match (r.timed(), r.gpu.count()) {
            (false, _) => "不支持计时".to_string(),
            (_, 0) => "还没有数字".to_string(),
            _ => format!("合计 {:.2}  {}", r.gpu.total(), r.gpu.report()),
        };
        if let Some(out) = &mut self.file {
            let s = self.age as u32;
            let _ = writeln!(
                out,
                "\n[{}:{:02}] {:.0} 帧/秒，每帧中位 {:.1}，最慢的百分之一 {:.1}，最长 {:.1}　{}\n  显卡 {gpu}\n  处理器 {}",
                s / 60,
                s % 60,
                f.len() as f32 / self.since,
                self.last.0,
                self.last.1,
                rank(f, 1.0),
                note(),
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
        col(18.0, if timed { format!("显卡 {:.1} 毫秒", gpu.now()) } else { "显卡不支持计时".into() }, gpu);
        col(198.0, format!("处理器　慢帧 {:.0}", self.last.1), &self.cpu);
    }
}
#[cfg(test)]
mod tests {
    use super::rank;
    #[test]
    fn ranks() {
        let v: Vec<f32> = (1..=100).map(|x| x as f32).collect();
        assert_eq!((rank(&v, 0.5), rank(&v, 0.99), rank(&v, 1.0), rank(&[], 0.5)), (51.0, 100.0, 100.0, 0.0));
    }
}
