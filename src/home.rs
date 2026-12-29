//! 存档、设置、日志放在哪。
//!
//! 绿色版什么都放在程序旁边，整个文件夹拷走就带走了。安装版（程序旁边有 `MARK`）放到用户自己的
//! 文件夹，更新和卸载都碰不到；第一次运行时把以前绿色版的存档抄过来，原来那份不动。
//! 绿色版放在不让写东西的地方时，也改用用户自己的文件夹。
//!
//! 绿色版放在源码仓库的 `game` 文件夹里时，内容读仓库里的那份：边玩边改的都落在仓库里，更新时和新版并到一起。
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::content;

/// 安装程序在程序旁边放这个文件
pub const MARK: &str = "installed.txt";
/// 用户文件夹里我们这一格的名字。安装程序里也写着，要一起改
const NAME: &str = "灰湾岛";
/// 源码仓库里放程序的文件夹，不进仓库
const GAME: &str = "game";
const SAVE: &str = "save";
const MAIN: &str = "island.sav";
/// 找旧存档最多花这么久、看这么多个文件夹
const PATIENCE: Duration = Duration::from_millis(1500);
const MANY: usize = 6000;

/// 定好放哪，把工作目录换过去；以后的相对路径都从那里算起。要告诉玩家的话在返回值里
pub fn settle() -> Option<String> {
    // 双击启动时工作目录不一定是程序所在目录
    let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if let Some(up) = repo(&here) {
        content::at(up.join(content::DIR));
        content::paints_at(up.join(content::PAINTS));
    } else if here.join(content::DIR).is_dir() {
        content::at(here.join(content::DIR));
    } else {
        // 开发时程序在 target 里，旁边没有内容，就用当时的目录
        return None;
    }
    if !here.join(MARK).is_file() && writable(&here) {
        let _ = std::env::set_current_dir(&here);
        return None;
    }
    let Some(home) = user() else {
        let _ = std::env::set_current_dir(&here);
        return None;
    };
    let said = move_in(&home, &here, search);
    let _ = std::env::set_current_dir(&home);
    said
}
/// 程序是不是放在源码仓库的 `game` 里。是就返回仓库在哪
fn repo(here: &Path) -> Option<PathBuf> {
    let up = here.parent()?;
    let is = here.file_name()? == GAME && up.join("Cargo.toml").is_file() && up.join(content::DIR).is_dir() && up.join(content::PAINTS).is_dir();
    is.then(|| up.to_path_buf())
}
/// 在压缩包里直接双击时，解压软件把程序临时放到系统的临时文件夹，关掉就删，存档也跟着没了
pub fn fleeting() -> bool {
    let real = |p: PathBuf| p.canonicalize().ok();
    let here = std::env::current_exe().ok().and_then(real);
    cfg!(windows) && here.zip(real(std::env::temp_dir())).is_some_and(|(e, t)| e.starts_with(t))
}
/// 相对路径写全，好告诉玩家
pub fn full(file: &str) -> String {
    std::env::current_dir().map_or(file.into(), |d| d.join(file).to_string_lossy().into())
}
/// 准备好用户文件夹。里面还没有存档时，把找到的最新一份抄进来
fn move_in(home: &Path, here: &Path, search: impl Fn() -> Vec<PathBuf>) -> Option<String> {
    let to = home.join(SAVE);
    if to.is_dir() {
        return None;
    }
    let _ = std::fs::create_dir_all(home);
    let when = |d: &PathBuf| std::fs::metadata(d.join(SAVE).join(MAIN)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut all = search();
    all.push(here.to_path_buf());
    let from = all.into_iter().filter(|d| d.join(SAVE).join(MAIN).is_file()).max_by_key(when)?;
    // 先抄到旁边再改名，抄到一半断了电，下次会重新抄
    let half = home.join("save.tmp");
    let _ = std::fs::remove_dir_all(&half);
    let done = copy(&from.join(SAVE), &half).and_then(|_| std::fs::rename(&half, &to));
    Some(match done {
        Ok(_) => format!("找到以前的进度，已经带过来了。原来那份还在 {}", from.display()),
        Err(e) => format!("以前的进度没带过来：{}。它还在 {}", crate::save::plain(&e), from.display()),
    })
}
/// 只抄文件，存档文件夹里没有下一层
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for f in std::fs::read_dir(from)? {
        let f = f?;
        if f.file_type()?.is_file() {
            std::fs::copy(f.path(), to.join(f.file_name()))?;
        }
    }
    Ok(())
}
fn writable(d: &Path) -> bool {
    let p = d.join(format!("lulu-{}.tmp", std::process::id()));
    let ok = std::fs::write(&p, b"").is_ok();
    let _ = std::fs::remove_file(p);
    ok
}
/// 以前的绿色版放在哪些文件夹里：桌面、下载、文档往下三层，各个硬盘往下两层
fn search() -> Vec<PathBuf> {
    let until = Instant::now() + PATIENCE;
    let mut out = vec![];
    let mut seen = 0;
    let mut list: std::collections::VecDeque<(PathBuf, u32)> = usual().into_iter().map(|p| (p, 3)).chain(disks().into_iter().map(|p| (p, 2))).collect();
    while let Some((d, deep)) = list.pop_front() {
        seen += 1;
        if seen > MANY || Instant::now() > until {
            break;
        }
        if d.join(SAVE).join(MAIN).is_file() && d.join("lulu.exe").is_file() {
            out.push(d.clone());
        }
        if deep > 0 {
            // 快捷方式一样的链接不跟进去，免得绕圈
            let next = std::fs::read_dir(&d).into_iter().flatten().flatten().filter(|f| f.file_type().is_ok_and(|t| t.is_dir()));
            list.extend(next.map(|f| (f.path(), deep - 1)));
        }
    }
    out
}

/// 程序自己的数据该放哪：C:\Users\某某\AppData\Local\灰湾岛
#[cfg(windows)]
fn user() -> Option<PathBuf> {
    // FOLDERID_LocalAppData
    known((0xF1B32785, 0x6FBA, 0x4FCF, [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91])).map(|d| d.join(NAME))
}
#[cfg(not(windows))]
fn user() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share"))).map(|d| d.join(NAME))
}
#[cfg(windows)]
fn usual() -> Vec<PathBuf> {
    // 桌面、下载、文档。用户可能把它们挪到了别的盘，要问系统
    [
        (0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]),
        (0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B]),
        (0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]),
    ]
    .into_iter()
    .filter_map(known)
    .collect()
}
#[cfg(not(windows))]
fn usual() -> Vec<PathBuf> {
    vec![]
}
/// 装在电脑里的硬盘。光驱、U 盘和网上的盘不看，可能要等很久
#[cfg(windows)]
fn disks() -> Vec<PathBuf> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const FIXED: u32 = 3;
    let root = |c: char| format!("{c}:\\");
    let fixed = |r: &String| unsafe { GetDriveTypeW(r.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr()) } == FIXED;
    ('C'..='Z').map(root).filter(fixed).map(PathBuf::from).collect()
}
#[cfg(not(windows))]
fn disks() -> Vec<PathBuf> {
    vec![]
}
#[cfg(windows)]
fn known(id: (u32, u16, u16, [u8; 8])) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, who: *mut std::ffi::c_void, out: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut std::ffi::c_void);
    }
    let mut p = std::ptr::null_mut();
    unsafe {
        let r = SHGetKnownFolderPath(&Guid(id.0, id.1, id.2, id.3), 0, std::ptr::null_mut(), &mut p);
        let got = (r == 0 && !p.is_null()).then(|| {
            let n = (0..).take_while(|k| *p.add(*k) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, n)))
        });
        CoTaskMemFree(p.cast());
        got
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lulu-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn old(d: &Path, what: &str, age: u64) -> PathBuf {
        std::fs::create_dir_all(d.join(SAVE)).unwrap();
        std::fs::write(d.join(SAVE).join(MAIN), what).unwrap();
        std::fs::write(d.join("save/settings.txt"), what).unwrap();
        let f = std::fs::File::options().write(true).open(d.join(SAVE).join(MAIN)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        d.to_path_buf()
    }
    /// 几份旧进度里挑最新的，连设置一起抄；原来的不动；已经有了就再也不碰
    #[test]
    fn newest_progress_moves_in_once() {
        let d = place("newest");
        let (a, b) = (old(&d.join("a"), "新", 60), old(&d.join("b"), "旧", 9000));
        let (home, here) = (d.join("home"), d.join("app"));
        let said = move_in(&home, &here, || vec![b.clone(), a.clone()]).unwrap();
        assert!(said.contains(&*a.to_string_lossy()), "{said}");
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(home.join("save/island.sav")), "新");
        assert_eq!(read(home.join("save/settings.txt")), "新");
        assert_eq!(read(a.join("save/island.sav")), "新");
        std::fs::write(home.join("save/island.sav"), "玩过").unwrap();
        old(&a, "更新", 0);
        assert_eq!(move_in(&home, &here, || vec![a.clone()]), None);
        assert_eq!(read(home.join("save/island.sav")), "玩过");
        std::fs::remove_dir_all(d).unwrap();
    }
    /// 放在源码仓库的 game 里才算；别处叫 game 的文件夹、仓库里别的文件夹都不算
    #[test]
    fn knows_it_sits_in_the_source() {
        let d = place("repo");
        let here = d.join(GAME);
        for p in [here.join(content::DIR), d.join(content::DIR), d.join(content::PAINTS), d.join("dist")] {
            std::fs::create_dir_all(p).unwrap();
        }
        assert_eq!(repo(&here), None);
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        assert_eq!(repo(&here), Some(d.clone()));
        assert_eq!(repo(&d.join("dist")), None);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// 直接装在旧文件夹上面，旁边那份也算；哪里都没有就当新玩家
    #[test]
    fn beside_the_program_counts_too() {
        let d = place("beside");
        let here = old(&d.join("app"), "旁边", 5);
        assert!(move_in(&d.join("home"), &here, Vec::new).is_some());
        assert!(d.join("home/save/island.sav").is_file());
        assert_eq!(move_in(&d.join("other"), &d, Vec::new), None);
        assert!(d.join("other").is_dir() && !d.join("other/save").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
