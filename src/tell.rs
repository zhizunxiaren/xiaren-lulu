//! 开不了、玩不下去的时候，用人话告诉玩家缺什么、怎么办。
//! 程序自己的错由 main 接住；驱动里崩掉的谁也接不住，系统会直接关掉程序，走之前在这里说一声。
use std::sync::atomic::{AtomicBool, Ordering};

pub const LOG: &str = "lulu-error.log";
/// 上回开显卡时驱动崩了，记在这里，以后先试别的显示方式。换了版本再重新试
const AVOID: &str = "cache/avoid.txt";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 已经出过画面了
static SEEN: AtomicBool = AtomicBool::new(false);

/// 弹窗告诉玩家怎么了、怎么办；why 是给我们看的原因，多半是英文，只写进文件
pub fn report(msg: &str, why: &str) {
    let _ = std::fs::write(LOG, format!("{msg}\n\n原因：{why}"));
    show(&format!("{msg}\n\n详情已写入 {}", lulu::home::full(LOG)));
}
/// 弹一个窗口，等玩家点掉
pub fn show(msg: &str) {
    #[cfg(windows)]
    win::show(msg);
    #[cfg(not(windows))]
    eprintln!("{msg}");
}
/// 出画面了，之后再崩就不怪显示方式
pub fn seen() {
    SEEN.store(true, Ordering::Relaxed);
}
/// 平常先试的那种显示方式，上回是不是把驱动弄崩了
pub fn avoid() -> bool {
    std::fs::read_to_string(AVOID).is_ok_and(|s| s.trim() == VERSION)
}
/// 驱动里崩了的时候也要说一声
pub fn guard() {
    #[cfg(windows)]
    win::guard();
}
/// 显卡用不了该怎么办
pub fn advice() -> String {
    #[cfg(windows)]
    let names = win::cards();
    #[cfg(not(windows))]
    let names = vec![];
    cure(&names)
}
/// 看系统报的显卡名字，说清楚去哪装驱动
fn cure(names: &[String]) -> String {
    let site = |n: &str| {
        let n = n.to_lowercase();
        let has = |l: &[&str]| l.iter().any(|w| n.contains(w));
        match () {
            _ if has(&["nvidia", "geforce", "quadro"]) => Some("nvidia.cn"),
            _ if has(&["amd", "radeon"]) => Some("amd.com"),
            _ if has(&["intel"]) => Some("intel.cn"),
            _ => None,
        }
    };
    let known: Vec<_> = names.iter().filter_map(|n| Some((n, site(n)?))).collect();
    if !known.is_empty() {
        let list: Vec<_> = known.iter().map(|(n, s)| format!("{n}，驱动在 {s} 下载")).collect();
        return format!("这台电脑的显卡是 {}。装好最新的驱动，重启电脑再试。", list.join("；"));
    }
    if names.iter().any(|n| n.contains("Microsoft") || n.contains("Remote")) {
        return "这台电脑还没有装显卡驱动，或者正在用远程桌面。打开“设置 → Windows 更新”，把更新装完再重启，一般就有了；远程桌面里请回到电脑跟前再玩。".into();
    }
    "请更新显卡驱动，重启电脑再试。".into()
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: *mut c_void, t: *const u16, c: *const u16, u: u32) -> i32;
        fn EnumDisplayDevicesW(dev: *const u16, n: u32, out: *mut Display, flags: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn SetUnhandledExceptionFilter(f: extern "system" fn(*const Pointers) -> i32) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, at: *const c_void, out: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(m: *mut c_void, out: *mut u16, n: u32) -> u32;
    }
    #[repr(C)]
    struct Display {
        size: u32,
        name: [u16; 32],
        title: [u16; 128],
        state: u32,
        id: [u16; 128],
        key: [u16; 128],
    }
    #[repr(C)]
    struct Pointers {
        what: *const Record,
        context: *const c_void,
    }
    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: *const Record,
        at: *const c_void,
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn text(s: &[u16]) -> String {
        String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or(&[]))
    }
    pub fn show(msg: &str) {
        const ERROR: u32 = 0x10;
        const FRONT: u32 = 0x10000;
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(msg).as_ptr(), wide("灰湾岛").as_ptr(), ERROR | FRONT) };
    }
    /// 系统认得的显卡，不重复
    pub fn cards() -> Vec<String> {
        let mut out = vec![];
        for n in 0..32 {
            let mut d: Display = unsafe { std::mem::zeroed() };
            d.size = std::mem::size_of::<Display>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), n, &mut d, 0) } == 0 {
                break;
            }
            let t = text(&d.title);
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
        }
        out
    }
    pub fn guard() {
        unsafe { SetUnhandledExceptionFilter(last) };
    }
    /// 是哪个文件里崩的
    fn module(at: *const c_void) -> String {
        const FROM_ADDRESS: u32 = 4;
        const LEAVE_COUNT: u32 = 2;
        let mut m = std::ptr::null_mut();
        let mut b = [0u16; 520];
        unsafe {
            if GetModuleHandleExW(FROM_ADDRESS | LEAVE_COUNT, at, &mut m) == 0 {
                return String::new();
            }
            GetModuleFileNameW(m, b.as_mut_ptr(), b.len() as u32 - 1);
        }
        text(&b).rsplit('\\').next().unwrap_or("").to_string()
    }
    extern "system" fn last(p: *const Pointers) -> i32 {
        const STACK_OVERFLOW: u32 = 0xC000_00FD;
        const LET_IT_DIE: i32 = 1;
        let r = unsafe { &*(*p).what };
        // 栈用光了，连话都说不了
        if r.code != STACK_OVERFLOW {
            super::crashed(&module(r.at), r.code);
        }
        LET_IT_DIE
    }
}
/// 崩在 file 里
#[cfg_attr(not(windows), allow(dead_code))]
fn crashed(file: &str, code: u32) {
    let ours = file.is_empty() || file.eq_ignore_ascii_case("lulu.exe");
    let early = !SEEN.load(Ordering::Relaxed);
    if early && !ours {
        let _ = std::fs::create_dir_all("cache");
        let _ = std::fs::write(AVOID, VERSION);
    }
    report(&parting(file, ours, early), &format!("{file} 错误号 {code:08X}"));
}
fn parting(file: &str, ours: bool, early: bool) -> String {
    let what = match (ours, early) {
        (true, _) => "程序突然出错，只能关掉。".to_string(),
        (false, true) => format!("游戏还没打开，{file} 就崩了，多半是显卡驱动的问题。再打开一次游戏，会自动换一种显示方式。\n\n还不行的话：{}", advice()),
        (false, false) => format!("{file} 崩了，游戏只能关掉，多半是显卡驱动的问题。\n\n{}", advice()),
    };
    let saved = if early { "" } else { "\n\n进度停在上一次自动存档。" };
    format!("{what}{saved}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn says_where_to_get_the_driver() {
        let c = |l: &[&str]| cure(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(c(&["NVIDIA GeForce RTX 4070"]).contains("nvidia.cn"));
        let two = c(&["Intel(R) UHD Graphics 770", "AMD Radeon RX 6600"]);
        assert!(two.contains("intel.cn") && two.contains("amd.com"), "{two}");
        assert!(c(&["Microsoft 基本显示适配器"]).contains("还没有装显卡驱动"));
        assert!(!c(&[]).is_empty());
    }
    /// 驱动崩了要说是谁崩的；自己崩了不赖驱动
    #[test]
    fn blames_the_right_file() {
        let d = parting("nvoglv64.dll", false, true);
        assert!(d.contains("nvoglv64.dll") && d.contains("换一种显示方式"), "{d}");
        let o = parting("lulu.exe", true, false);
        assert!(!o.contains("驱动") && o.contains("自动存档"), "{o}");
    }
}
