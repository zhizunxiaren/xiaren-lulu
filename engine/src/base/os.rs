//! 和操作系统商量：哪个线程先跑，这个线程到底跑了多久。
//! 线程的先后和位置只在 Windows 上管得到，别处什么也不做。

/// 画面和物理用的线程：别的程序在后台忙的时候，也先轮到它们
pub fn first() {
    rank(1);
}
/// 请系统别为了省电把这个程序放慢；只管这个程序自己，不改电脑的设置
pub fn full_speed() {
    #[cfg(windows)]
    unsafe {
        // PROCESS_POWER_THROTTLING_STATE：版本 1，要管的是“限速”这一项，值为不限
        let state = [1u32, 1, 0];
        SetProcessInformation(GetCurrentProcess(), 4, state.as_ptr(), 12);
    }
}
/// 不急的活（算远处的地形、写文件）：让着画面
pub fn later() {
    rank(-1);
}
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> isize;
    fn SetThreadPriority(t: isize, p: i32) -> i32;
    fn QueryThreadCycleTime(t: isize, n: *mut u64) -> i32;
    fn GetCurrentProcessorNumber() -> u32;
    fn SetThreadAffinityMask(t: isize, m: usize) -> usize;
    fn GetCurrentProcess() -> isize;
    fn SetProcessInformation(p: isize, class: i32, info: *const u32, size: u32) -> i32;
}
#[cfg(windows)]
fn rank(p: i32) {
    // 不成功也没关系，照原来的次序跑
    unsafe { SetThreadPriority(GetCurrentThread(), p) };
}
#[cfg(not(windows))]
fn rank(_: i32) {}

/// 这个线程真正在处理器上跑掉的周期数。拿不到时是 None
#[cfg(windows)]
pub fn cycles() -> Option<u64> {
    let mut n = 0;
    (unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n) } != 0).then_some(n)
}
#[cfg(not(windows))]
pub fn cycles() -> Option<u64> {
    None
}

/// 这个线程现在在几号核上
#[cfg(windows)]
pub fn core() -> Option<u32> {
    Some(unsafe { GetCurrentProcessorNumber() })
}
#[cfg(not(windows))]
pub fn core() -> Option<u32> {
    None
}
/// 算一小段固定的题要多少微秒。平时约两三微秒；忽然变长，说明这个核跑慢了，不是活变多了
pub fn sprint() -> f32 {
    let t = std::time::Instant::now();
    let x = (0..3000u64).fold(std::hint::black_box(7u64), |x, k| x.wrapping_mul(6364136223846793005).wrapping_add(k));
    std::hint::black_box(x);
    t.elapsed().as_secs_f32() * 1e6
}
/// 固定在两个相邻的核上，不再搬来搬去；动不了就什么也不做
#[derive(Default)]
pub struct Pin(#[allow(dead_code)] Option<usize>);
impl Pin {
    #[cfg(windows)]
    pub fn set(&mut self, on: bool) {
        if on == self.0.is_some() {
            return;
        }
        match self.0.take() {
            Some(old) => unsafe { SetThreadAffinityMask(GetCurrentThread(), old) },
            None => {
                let n = std::thread::available_parallelism().map_or(1, |n| n.get());
                let here = unsafe { GetCurrentProcessorNumber() } as usize;
                if n < 6 || here >= usize::BITS as usize {
                    return;
                }
                // 0 号核常要替系统处理杂事，换一个
                let pair = if here < 2 { 2 } else { here & !1 };
                let old = unsafe { SetThreadAffinityMask(GetCurrentThread(), 3 << pair) };
                self.0 = (old != 0).then_some(old);
                old
            }
        };
    }
    #[cfg(not(windows))]
    pub fn set(&mut self, _: bool) {}
    pub fn on(&self) -> bool {
        self.0.is_some()
    }
}

/// 固定在一处好，还是随系统安排好，各家电脑不一样：轮着试，试够了用卡得少的那种
#[derive(Default)]
pub struct Trial {
    /// 自由、固定，各卡了几帧
    slow: [u32; 2],
    turns: u32,
}
impl Trial {
    /// 每种试几段
    const EACH: u32 = 6;
    /// 接下来这一段固不固定
    pub fn pin(&self) -> bool {
        if self.done() {
            // 差别不明显时不插手
            return self.slow[1] * 5 < self.slow[0] * 4;
        }
        self.turns % 4 >= 2
    }
    pub fn done(&self) -> bool {
        self.turns >= Self::EACH * 2
    }
    /// 一段过完了，卡了几帧
    pub fn end(&mut self, slow: u32) {
        if !self.done() {
            self.slow[self.pin() as usize] += slow;
            self.turns += 1;
        }
    }
    pub fn score(&self) -> [u32; 2] {
        self.slow
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_is_fair_and_careful() {
        let run = |free: u32, pinned: u32| {
            let (mut t, mut n) = (Trial::default(), [0; 2]);
            while !t.done() {
                n[t.pin() as usize] += 1;
                t.end(if t.pin() { pinned } else { free });
            }
            assert_eq!(n, [Trial::EACH; 2]);
            t.end(1000);
            t.pin()
        };
        assert!(run(10, 2) && !run(2, 10) && !run(10, 9) && !run(0, 0));
    }
}
