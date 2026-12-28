//! 和操作系统商量：哪个线程先跑，这个线程到底跑了多久。
//! 线程的先后只在 Windows 上管得到，别处什么也不做。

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
    fn GetSystemTimes(idle: *mut [u32; 2], kernel: *mut [u32; 2], user: *mut [u32; 2]) -> i32;
    fn GetProcessTimes(p: isize, born: *mut [u32; 2], died: *mut [u32; 2], kernel: *mut [u32; 2], user: *mut [u32; 2]) -> i32;
    fn K32GetProcessMemoryInfo(p: isize, info: *mut usize, size: u32) -> i32;
    fn GetProcessHandleCount(p: isize, n: *mut u32) -> i32;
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

/// 开机到现在，所有核加起来一共过了多久、其中忙着多久、其中这个程序占了多久。单位不管，只用来相减再相比
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Busy {
    pub all: u64,
    pub used: u64,
    pub own: u64,
}
#[cfg(windows)]
pub fn busy() -> Option<Busy> {
    let mut t = [[0u32; 2]; 7];
    let [idle, kernel, user, born, died, k, u] = &mut t;
    let ok = unsafe { GetSystemTimes(idle, kernel, user) != 0 && GetProcessTimes(GetCurrentProcess(), born, died, k, u) != 0 };
    let n = t.map(|t| (t[1] as u64) << 32 | t[0] as u64);
    // 系统把闲着的时间也算在 kernel 里
    let all = n[1] + n[2];
    ok.then(|| Busy { all, used: all.saturating_sub(n[0]), own: n[5] + n[6] })
}
#[cfg(not(windows))]
pub fn busy() -> Option<Busy> {
    let read = |p: &str| std::fs::read_to_string(p).ok();
    let l: Vec<u64> = read("/proc/stat")?.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
    let me = read("/proc/self/stat")?;
    let own = me.rsplit(')').next()?.split_whitespace().skip(11).take(2).filter_map(|x| x.parse::<u64>().ok()).sum();
    let all = l.iter().sum::<u64>();
    Some(Busy { all, used: all.saturating_sub(l.get(3)? + l.get(4)?), own })
}
/// 这个程序占了多少兆内存，手上开着多少个系统的东西（文件、线程、锁……）
#[cfg(windows)]
pub fn held() -> Option<(f32, u32)> {
    // PROCESS_MEMORY_COUNTERS_EX：开头两个 32 位数挤在一格里，后面九格，最后一格是独占的内存
    let mut m = [0usize; 10];
    m[0] = 80;
    let mut n = 0;
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), m.as_mut_ptr(), 80) != 0 && GetProcessHandleCount(GetCurrentProcess(), &mut n) != 0 };
    ok.then(|| (m[9] as f32 / 1048576.0, n))
}
#[cfg(not(windows))]
pub fn held() -> Option<(f32, u32)> {
    let s = std::fs::read_to_string("/proc/self/statm").ok()?;
    let mb = s.split(' ').nth(1)?.parse::<f32>().ok()? * 4096.0 / 1048576.0;
    Some((mb, std::fs::read_dir("/proc/self/fd").ok()?.count() as u32))
}

/// 显卡自己报的数，问驱动要。驱动装着这个的只有 NVIDIA；机器上不止一张时分不清是哪张，也不报。
/// 第一次要几十毫秒，只在后台的线程上问
pub struct Gauge {
    #[cfg(windows)]
    dev: isize,
    #[cfg(windows)]
    ask: [usize; 5],
}
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: isize, flags: u32) -> isize;
    fn GetProcAddress(lib: isize, name: *const u8) -> usize;
}
#[cfg(windows)]
impl Gauge {
    pub fn open() -> Option<Gauge> {
        use std::mem::transmute as cast;
        let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
        unsafe {
            // 只从系统自己的文件夹里找
            let lib = LoadLibraryExW(name.as_ptr(), 0, 0x800);
            if lib == 0 {
                return None;
            }
            let find = |s: &[u8]| Some(GetProcAddress(lib, s.as_ptr())).filter(|p| *p != 0);
            let init: extern "C" fn() -> i32 = cast(find(b"nvmlInit_v2\0")?);
            let count: extern "C" fn(*mut u32) -> i32 = cast(find(b"nvmlDeviceGetCount_v2\0")?);
            let get: extern "C" fn(u32, *mut isize) -> i32 = cast(find(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let ask = [
                find(b"nvmlDeviceGetClockInfo\0")?,
                find(b"nvmlDeviceGetPerformanceState\0")?,
                find(b"nvmlDeviceGetUtilizationRates\0")?,
                find(b"nvmlDeviceGetMemoryInfo\0")?,
                find(b"nvmlDeviceGetCurrentClocksThrottleReasons\0")?,
            ];
            let (mut n, mut dev) = (0, 0);
            (init() == 0 && count(&mut n) == 0 && n == 1 && get(0, &mut dev) == 0).then_some(Gauge { dev, ask })
        }
    }
    /// 一行字：频率、档位、整张卡有多忙、显存
    pub fn read(&self) -> String {
        use std::mem::transmute as cast;
        let mut out = String::from("  显卡自己报的：");
        let (mut a, mut b, mut c, mut use_, mut mem, mut why) = (0u32, 0u32, 0u32, [0u32; 2], [0u64; 3], 0u64);
        unsafe {
            let clock: extern "C" fn(isize, u32, *mut u32) -> i32 = cast(self.ask[0]);
            let num: extern "C" fn(isize, *mut u32) -> i32 = cast(self.ask[1]);
            let pair: extern "C" fn(isize, *mut u32) -> i32 = cast(self.ask[2]);
            let trio: extern "C" fn(isize, *mut u64) -> i32 = cast(self.ask[3]);
            let long: extern "C" fn(isize, *mut u64) -> i32 = cast(self.ask[4]);
            if clock(self.dev, 0, &mut a) == 0 && clock(self.dev, 2, &mut b) == 0 && num(self.dev, &mut c) == 0 {
                out += &format!("核心 {a} 兆赫、显存 {b} 兆赫，档位 P{c}");
            }
            if pair(self.dev, use_.as_mut_ptr()) == 0 {
                out += &format!("，所有程序加起来占 {}%", use_[0]);
            }
            if trio(self.dev, mem.as_mut_ptr()) == 0 {
                out += &format!("，显存用了 {}/{} 兆", mem[2] >> 20, mem[0] >> 20);
            }
            if long(self.dev, &mut why) == 0 {
                out += &format!("，限速原因 {why:#x}");
            }
        }
        out
    }
}
#[cfg(not(windows))]
impl Gauge {
    pub fn open() -> Option<Gauge> {
        None
    }
    pub fn read(&self) -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    /// 这个程序算在整台机器里，整台机器不会比过去的时间还忙
    #[test]
    fn own_work_is_part_of_the_whole() {
        let a = super::busy().expect("问不到");
        let t = std::time::Instant::now();
        while t.elapsed().as_millis() < 200 {
            super::sprint();
        }
        let b = super::busy().unwrap();
        assert!(b.all > a.all && b.used - a.used <= b.all - a.all, "{a:?} {b:?}");
        assert!(b.own > a.own, "{a:?} {b:?}");
        let (mb, n) = super::held().expect("问不到");
        assert!(mb > 1.0 && n > 0, "{mb} {n}");
    }
}
