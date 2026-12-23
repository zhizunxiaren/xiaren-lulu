//! 和操作系统商量：哪个线程先跑，这个线程到底跑了多久。
//! 只在 Windows 上起作用，别处什么也不做。

/// 画面和物理用的线程：别的程序在后台忙的时候，也先轮到它们
pub fn first() {
    rank(1);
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
