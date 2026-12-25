//! 自动画质：显卡吃紧时少画几个点，闲下来再一级一级升回去。
//! 只看耗时，不碰画面和世界，所以能单独检查。

/// 画一张最多用掉一拍里的这么多，超过就该降了
const FULL: f32 = 0.75;
/// 降到大约用这么多
const AIM: f32 = 0.65;
/// 升一级以后估计还用不到这么多，才升
const ROOM: f32 = 0.62;
/// 为了跟上快的屏幕，最多降到几成；再往下就只求每秒 60 张，不为多出来的帧牺牲清楚
const FAST: f32 = 0.6;
const SMOOTH: f32 = 1000.0 / 60.0;
/// 再慢的显卡也不低于这么多，再低就看不清了
const LEAST: f32 = 0.4;
/// 升一级是多少倍
const UP: f32 = 1.12;
/// 刚换过，等耗时的平均数跟上来（秒）
const HOLD: f32 = 0.6;
/// 闲多久升一级；升完很快又得降下来的话，下次等的时间加倍，免得来回跳
const WAIT: (f32, f32) = (4.0, 64.0);

/// 这一阵子有多忙，毫秒
pub struct Load {
    /// 显卡画一张；不支持计时就没有
    pub gpu: Option<f32>,
    /// 一帧一共、其中算世界
    pub frame: f32,
    pub sim: f32,
    /// 屏幕换一次画面
    pub beat: f32,
}
pub struct Detail {
    /// 内部分辨率是屏幕的几成
    pub scale: f32,
    tight: f32,
    slow: f32,
    idle: f32,
    wait: f32,
    hold: f32,
    /// 离上次升、上次降多久了
    up: f32,
    down: f32,
}
impl Default for Detail {
    fn default() -> Detail {
        Detail { scale: 1.0, tight: 0.0, slow: 0.0, idle: 0.0, wait: WAIT.0, hold: 0.0, up: f32::MAX, down: f32::MAX }
    }
}
impl Detail {
    /// 从几成开始。弱的显卡先从低处起步，有余力自己会升，不让人一进来先卡几秒
    pub fn from(scale: f32) -> Detail {
        Detail { scale, ..Detail::default() }
    }
    /// 在这一级上，一拍算多长
    fn beat(scale: f32, l: &Load) -> f32 {
        if scale > FAST { l.beat } else { l.beat.max(SMOOTH) }
    }
    /// 每帧一次
    pub fn step(&mut self, dt: f32, l: &Load) {
        let dt = dt.min(0.1);
        self.up += dt;
        self.down += dt;
        self.hold -= dt;
        if self.hold > 0.0 {
            return;
        }
        let gpu = l.gpu.filter(|g| *g > 0.0);
        // 超得越多，等得越短
        if let Some(g) = gpu {
            let beat = Detail::beat(self.scale, l);
            self.tight = if g > beat * FULL { self.tight + dt * if g > beat * 0.9 { 4.0 } else { 1.0 } } else { 0.0 };
            if self.tight > 1.0 {
                return self.lower((self.scale * (beat * AIM / g).sqrt()).max(if self.scale > FAST { FAST } else { LEAST }));
            }
        }
        // 帧数实在低，又不是算世界拖的，也降
        let crawl = l.frame > (l.beat * 1.4).max(21.0) && l.sim < l.frame * 0.5;
        self.slow = if crawl { self.slow + dt } else { 0.0 };
        if self.slow > 1.2 {
            return self.lower((self.scale - 0.12).max(LEAST));
        }
        if self.scale >= 1.0 {
            return;
        }
        let next = self.scale * UP;
        let next = if next > 0.94 { 1.0 } else { next };
        let easy = match gpu {
            Some(g) => g * (next / self.scale).powi(2) < Detail::beat(next, l) * ROOM && !crawl,
            None => l.frame < l.beat * 1.1,
        };
        // 偶尔忙一下只是往回扣一点，不从头等
        self.idle = if easy { self.idle + dt } else { (self.idle - dt * 3.0).max(0.0) };
        if self.idle > self.wait {
            if self.down > 90.0 {
                self.wait = WAIT.0;
            }
            (self.scale, self.up) = (next, 0.0);
            self.settle();
        }
    }
    fn lower(&mut self, to: f32) {
        if to < self.scale {
            if self.up < 15.0 {
                self.wait = (self.wait * 2.0).min(WAIT.1);
            }
            (self.scale, self.down) = (to, 0.0);
        }
        self.settle();
    }
    fn settle(&mut self) {
        (self.tight, self.slow, self.idle, self.hold) = (0.0, 0.0, 0.0, HOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 144.0;
    /// 跑 secs 秒，满分辨率时显卡要 cost 毫秒，其中 fixed 不随分辨率变。返回换了几次
    fn run(d: &mut Detail, secs: f32, cost: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
        let (mut out, mut avg) = (vec![], None);
        for k in 0..(secs / DT) as usize {
            let t = k as f32 * DT;
            let g = 0.8 + (cost(t) - 0.8) * d.scale * d.scale;
            let a = avg.unwrap_or(g);
            let a = a + (g - a) * 0.1;
            avg = Some(a);
            let was = d.scale;
            d.step(DT, &Load { gpu: Some(a), frame: 6.94f32.max(g), sim: 0.5, beat: 6.94 });
            if d.scale != was {
                out.push((t, d.scale));
            }
        }
        out
    }
    #[test]
    fn drops_fast_and_climbs_back() {
        let mut d = Detail::default();
        // 一片大火烧 40 秒，之后回到平时
        let v = run(&mut d, 80.0, |t| if t < 40.0 { 9.0 } else { 2.4 });
        assert!(v[0].0 < 0.5 && v[0].1 < 0.8, "{v:?}");
        assert!(v.iter().filter(|x| x.0 < 40.0).count() <= 2, "烧着的时候来回跳：{v:?}");
        assert!(d.scale == 1.0 && v.last().unwrap().0 < 65.0, "没有升回去：{v:?}");
        // 一级一级升，没有一下跳很多的
        assert!(v.windows(2).filter(|w| w[1].0 > 40.0).all(|w| w[1].1 < w[0].1 * 1.13), "{v:?}");
    }
    #[test]
    fn does_not_flap() {
        // 每 12 秒旺一阵、弱一阵
        let mut d = Detail::default();
        let v = run(&mut d, 600.0, |t| if t % 12.0 < 4.0 { 8.0 } else { 3.0 });
        assert!(v.iter().filter(|x| x.0 > 120.0).count() < 40, "{} 次：{v:?}", v.len());
        // 稳稳地在边上：找到合适的就不再动
        for cost in [4.0, 5.0, 5.5, 6.5, 8.0, 12.0] {
            let mut d = Detail::default();
            let v = run(&mut d, 300.0, |_| cost);
            assert!(v.len() <= 6, "{cost}：{v:?}");
        }
    }
    /// 核显：满分辨率要 60 毫秒，降到最低两级找个能玩的地方停住；屏幕多快都一样
    #[test]
    fn slow_cards_settle_low() {
        for (cost, scale) in [(60.0, (0.4, 0.5)), (40.0, (0.4, 0.6))] {
            let mut d = Detail::from(0.6);
            let v = run(&mut d, 300.0, |_| cost);
            assert!((scale.0..=scale.1).contains(&d.scale) && v.len() <= 6, "{cost}：{v:?}");
        }
        // 低处起步的好显卡，半分钟内升满
        let mut d = Detail::from(0.6);
        run(&mut d, 30.0, |_| 2.4);
        assert_eq!(d.scale, 1.0);
    }
    #[test]
    fn works_without_a_gpu_clock() {
        let mut d = Detail::default();
        let mut run = |secs: f32, frame: f32, beat: f32| {
            for _ in 0..(secs * 60.0) as usize {
                d.step(1.0 / 60.0, &Load { gpu: None, frame, sim: 1.0, beat });
            }
            d.scale
        };
        // 30 赫兹的屏幕本来就这么慢，不是显卡的事
        assert_eq!(run(20.0, 33.3, 33.3), 1.0);
        assert!(run(3.0, 40.0, 16.7) < 0.9);
        assert_eq!(run(60.0, 16.7, 16.7), 1.0);
    }
}
