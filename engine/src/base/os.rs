//! 和操作系统商量：哪个线程先跑，这个线程到底跑了多久。
//! 线程的先后在 Windows 上都管得到；Linux 上只能让不急的往后排；别处什么也不做。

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
    fn GetCurrentProcess() -> isize;
    fn QueryPerformanceFrequency(n: *mut i64) -> i32;
    fn SetProcessInformation(p: isize, class: i32, info: *const u32, size: u32) -> i32;
}
#[cfg(windows)]
fn rank(p: i32) {
    // 不成功也没关系，照原来的次序跑
    unsafe { SetThreadPriority(GetCurrentThread(), p) };
}
#[cfg(target_os = "linux")]
extern "C" {
    fn setpriority(which: i32, who: u32, nice: i32) -> i32;
}
#[cfg(target_os = "linux")]
fn rank(p: i32) {
    // Linux 上“进程 0”其实是当前线程。往前排要特权，只往后排
    if p < 0 {
        unsafe { setpriority(0, 0, 10) };
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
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

/// 屏幕到现在换过几次画面、系统把各个窗口拼成一张拼过几次，屏幕每秒换几次
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub shown: u64,
    pub made: u64,
    pub hz: f32,
    /// 最近一次换画面的时刻，按“拍”算。次数会骗人：程序独占屏幕时，系统只数程序交了几张
    pub at: f64,
}
/// 问系统的合成器。只在 Windows 上有，问不到时是 None
#[cfg(windows)]
pub fn screen() -> Option<Screen> {
    // DWM_TIMING_INFO：各项紧挨着，共 292 字节，这里只用开头几项
    const SIZE: usize = 292;
    let mut b = [0u8; SIZE];
    b[..4].copy_from_slice(&(SIZE as u32).to_le_bytes());
    if unsafe { DwmGetCompositionTimingInfo(0, b.as_mut_ptr()) } != 0 {
        return None;
    }
    let long = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    let mut ticks = 0i64;
    unsafe { QueryPerformanceFrequency(&mut ticks) };
    let period = long(12);
    (period > 0).then(|| Screen { shown: long(36), made: long(56), hz: ticks as f32 / period as f32, at: long(28) as f64 / period as f64 })
}
#[cfg(windows)]
#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetCompositionTimingInfo(w: isize, info: *mut u8) -> i32;
}
#[cfg(not(windows))]
pub fn screen() -> Option<Screen> {
    None
}
