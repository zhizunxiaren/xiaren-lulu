//! 没人看、没人动的时候少画几张：切到别的程序去了，或者停在暂停页半天没碰，
//! 一秒只画五张，显卡和处理器都闲下来。碰一下键鼠、切回来，马上照常画。
use std::time::{Duration, Instant};

/// 歇着的时候隔多久画一张
const GAP: Duration = Duration::from_millis(200);
/// 停在暂停页，或者鼠标只是从窗口上路过，这么久没碰键鼠才歇
const STILL: Duration = Duration::from_secs(3);
/// 刚醒过来，显卡的快慢还没恢复，这么久以内不据此调画质
const WAKING: Duration = Duration::from_millis(1500);

pub struct Rest {
    /// 上次碰键鼠、切回来。切走以后是 None，直到鼠标又在窗口上动
    touched: Option<Instant>,
    /// 从什么时候开始歇的
    since: Option<Instant>,
    woke: Option<Instant>,
}
#[derive(Debug, PartialEq)]
pub enum Turn {
    /// 刚开始歇
    Down,
    /// 歇完了，一共歇了这么久
    Up(Duration),
}
impl Rest {
    pub fn new(now: Instant) -> Rest {
        Rest { touched: Some(now), since: None, woke: None }
    }
    pub fn touch(&mut self, now: Instant) {
        self.touched = Some(now);
    }
    /// 切到别的程序去了，马上就可以歇
    pub fn leave(&mut self) {
        self.touched = None;
    }
    /// 现在该不该歇。watched 是窗口在最前面，paused 是停在暂停页；刚变的时候说一声
    pub fn check(&mut self, now: Instant, watched: bool, paused: bool) -> Option<Turn> {
        let lie = (!watched || paused) && self.touched.is_none_or(|t| now - t > STILL);
        match (lie, self.since) {
            (true, None) => {
                self.since = Some(now);
                Some(Turn::Down)
            }
            (false, Some(t)) => {
                (self.since, self.woke) = (None, Some(now));
                Some(Turn::Up(now - t))
            }
            _ => None,
        }
    }
    pub fn on(&self) -> bool {
        self.since.is_some()
    }
    /// 正歇着的话，上一张是 last 画的，下一张等到什么时候。已经到时候了就是 None
    pub fn until(&self, now: Instant, last: Instant) -> Option<Instant> {
        self.since.map(|_| last + GAP).filter(|t| *t > now)
    }
    /// 这时候量到的快慢算不算数
    pub fn steady(&self, now: Instant) -> bool {
        !self.on() && self.woke.is_none_or(|t| now - t > WAKING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rests_when_nobody_is_there() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut r = Rest::new(t);
        // 玩着的时候不碰键鼠也不歇
        assert_eq!(r.check(at(60_000), true, false), None);
        assert_eq!(r.until(at(60_000), at(60_000)), None);
        // 在暂停页上动着鼠标，照常画
        r.touch(at(61_000));
        assert_eq!(r.check(at(62_000), true, true), None);
        assert_eq!(r.check(at(64_001), true, true), Some(Turn::Down));
        assert_eq!(r.check(at(64_002), true, true), None);
        assert_eq!(r.until(at(64_100), at(64_000)), Some(at(64_200)));
        assert_eq!(r.until(at(64_200), at(64_000)), None);
        assert!(!r.steady(at(64_100)));
        // 碰一下马上醒，画质过一会儿才接着调
        r.touch(at(70_001));
        assert_eq!(r.check(at(70_001), true, true), Some(Turn::Up(Duration::from_secs(6))));
        assert_eq!(r.until(at(70_002), at(70_001)), None);
        assert!(!r.steady(at(71_000)) && r.steady(at(72_000)));
    }
    /// 切出去马上歇，不等那几秒
    #[test]
    fn rests_at_once_when_out_of_focus() {
        let t = Instant::now();
        let mut r = Rest::new(t);
        r.leave();
        assert_eq!(r.check(t, false, true), Some(Turn::Down));
        r.touch(t);
        assert_eq!(r.check(t, true, true), Some(Turn::Up(Duration::ZERO)));
    }
}
