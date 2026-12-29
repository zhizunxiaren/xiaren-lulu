//! 换新版不用退出。程序文件一换，旧的这边在后台打开新的，照常接着玩；新的把显卡和内容都准备好了，
//! 才来要此刻的世界，画出第一张以后旧的窗口再关。新的打不开，旧的就当没这回事。
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use engine::host::link::Call;
use lulu::ai::{Bundle, Mind, Reply, DOOR};
use lulu::game::{Game, Mode};
use serde_json::{json, Value};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::Window;

/// 新的带着这个参数打开
pub const FLAG: &str = "--take";
/// 交接的东西放在这里，接完就删
const FILE: &str = "save/handover.bin";
/// 隔多久看一眼程序文件，换过以后这么久没再动才算写完
const EVERY: Duration = Duration::from_millis(500);
const SETTLED: Duration = Duration::from_millis(1200);
/// 新的这么久还没来接，就不等了
const PATIENCE: Duration = Duration::from_secs(90);
/// 东西拿走了却迟迟不说接好了，这边就接着玩
const SILENT: Duration = Duration::from_secs(12);

type Stamp = Option<(SystemTime, u64)>;

/// 旧的这一边
pub struct Relay {
    exe: Option<PathBuf>,
    /// 现在跑的是哪一份；试过了打不开的也算，不再试
    was: Stamp,
    seen: (Stamp, Instant),
    next: Instant,
    child: Option<(Child, Instant)>,
    /// 东西交出去了，世界停着等
    gave: Option<(Instant, bool)>,
}
impl Relay {
    pub fn new() -> Relay {
        let exe = std::env::current_exe().ok();
        let mut r = Relay { exe, was: None, seen: (None, Instant::now()), next: Instant::now(), child: None, gave: None };
        r.was = r.stamp();
        r
    }
    fn stamp(&self) -> Stamp {
        let m = std::fs::metadata(self.exe.as_ref()?).ok()?;
        Some((m.modified().ok()?, m.len()))
    }
    /// 每帧叫一次
    pub fn step(&mut self, g: &mut Game) {
        let now = Instant::now();
        if let Some((_, still)) = self.gave.filter(|g| now - g.0 > SILENT) {
            (g.still, self.gave) = (still, None);
            self.drop_child();
            g.say("新版没接过去，接着玩现在这一版");
        }
        if now < self.next {
            return;
        }
        self.next = now + EVERY;
        if let Some((c, t)) = &mut self.child {
            let gone = !matches!(c.try_wait(), Ok(None));
            if gone || now - *t > PATIENCE && self.gave.is_none() {
                self.drop_child();
                g.say("新版没能打开，接着玩现在这一版");
            }
            return;
        }
        let s = self.stamp();
        if s != self.seen.0 {
            self.seen = (s, now);
        }
        if s.is_none() || s == self.was || now - self.seen.1 < SETTLED {
            return;
        }
        self.was = s;
        let Some(exe) = &self.exe else { return };
        match Command::new(exe).arg(FLAG).spawn() {
            Ok(c) => {
                self.child = Some((c, now));
                g.say("有新版，正在后台打开，换好之前照常玩");
            }
            Err(_) => g.say("新版打不开，接着玩现在这一版"),
        }
    }
    /// 新的那边正在后台打开，或者正在接手
    pub fn busy(&self) -> bool {
        self.child.is_some()
    }
    /// 东西交出去了，世界是为换版停的
    pub fn passing(&self) -> bool {
        self.gave.is_some()
    }
    /// 现在最前面的是自己，或者是正在打开的新的那边
    pub fn ours(&self) -> Option<bool> {
        let pid = front()?;
        Some(pid == std::process::id() || self.child.as_ref().is_some_and(|c| c.0.id() == pid))
    }
    fn drop_child(&mut self) {
        if let Some((mut c, _)) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_file(FILE);
    }
    /// 新的来要东西了：世界停住，整个写下来
    pub fn give(&mut self, g: &mut Game, m: &Mind, win: &Window, focused: bool) -> Result<String, String> {
        g.save_now();
        let world = if g.mode == Mode::Title { vec![] } else { g.freeze()? };
        let (undo, moments) = m.pack();
        let at = win.outer_position().map(|p| [p.x, p.y]).ok();
        let size = win.inner_size();
        let head = json!({
            "paused": g.front.paused, "still": g.still, "focused": focused, "at": at, "size": [size.width, size.height], "maximized": win.is_maximized(),
            "world": world.len(), "undo": undo, "moments": moments.iter().map(|m| json!([m.0, m.1.len()])).collect::<Vec<_>>()
        });
        let mut d = format!("{head}\n").into_bytes();
        d.extend(world);
        moments.iter().for_each(|m| d.extend(m.1.iter()));
        std::fs::create_dir_all("save").and_then(|_| std::fs::write(FILE, d)).map_err(|e| e.to_string())?;
        if focused {
            allow(self.child.as_ref().map_or(0, |c| c.0.id()));
        }
        self.gave = Some((Instant::now(), g.still));
        g.still = true;
        Ok(FILE.into())
    }
}
/// 最前面那个窗口是哪个程序的。问不出来、只剩桌面时是 None
#[cfg(windows)]
pub fn front() -> Option<u32> {
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetDesktopWindow() -> isize;
        fn GetShellWindow() -> isize;
        fn GetWindowThreadProcessId(win: isize, pid: *mut u32) -> u32;
    }
    let mut pid = 0;
    let (win, bare) = unsafe { (GetForegroundWindow(), [0, GetDesktopWindow(), GetShellWindow()]) };
    (!bare.contains(&win) && unsafe { GetWindowThreadProcessId(win, &mut pid) } != 0).then_some(pid)
}
#[cfg(not(windows))]
pub fn front() -> Option<u32> {
    None
}
/// 系统不让后台的程序自己跳到最前面，要现在最前面的这个点头
#[cfg(windows)]
fn allow(pid: u32) {
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    unsafe { AllowSetForegroundWindow(pid) };
}
#[cfg(not(windows))]
fn allow(_: u32) {}

/// 新的这一边：连着旧的，准备好了再去要
pub struct Heir(Call, bool);
/// 接过来以后还要照着做的
pub struct Will {
    pub focused: bool,
    pub bundle: Bundle,
}
impl Heir {
    /// 带着参数打开的才是；旧的已经不在了就当平常打开
    pub fn new() -> Option<Heir> {
        (std::env::args().nth(1).as_deref() == Some(FLAG)).then(|| Call::dial(DOOR.as_ref()).map(|c| Heir(c, false))).flatten()
    }
    fn ask(&mut self, tool: &str) -> Result<String, String> {
        let r = Reply::read(&self.0.ask(&json!({ "tool": tool, "args": {} }).to_string()).map_err(|e| e.to_string())?);
        if r.bad { Err(r.text) } else { Ok(r.text) }
    }
    /// 已经要过了，只差第一张画面
    pub fn taken(&self) -> bool {
        self.1
    }
    /// 把世界接过来
    pub fn take(&mut self, g: &mut Game, win: &Window) -> Result<Will, String> {
        self.1 = true;
        let file = self.ask("handover")?;
        let d = std::fs::read(&file).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&file);
        let cut = d.iter().position(|b| *b == b'\n').ok_or("交接的东西读不懂")?;
        let v: Value = serde_json::from_slice(&d[..cut]).map_err(|e| e.to_string())?;
        let mut rest = &d[cut + 1..];
        let mut next = |n: &Value| {
            let (a, b) = rest.split_at_checked(n.as_u64()? as usize)?;
            rest = b;
            Some(a)
        };
        let world = next(&v["world"]).ok_or("交接的东西不全")?;
        if !world.is_empty() {
            g.thaw(world)?;
        }
        let moments = v["moments"].as_array().into_iter().flatten().filter_map(|m| Some((m[0].as_str()?.to_string(), Arc::new(next(&m[1])?.to_vec())))).collect();
        let on = |k: &str| v[k].as_bool().unwrap_or(false);
        (g.front.paused, g.still) = (on("paused"), on("still"));
        let n = |k: &str, i: usize| v[k][i].as_i64().map(|n| n as i32);
        if win.fullscreen().is_none() {
            if let (Some(w), Some(h)) = (n("size", 0), n("size", 1)) {
                let _ = win.request_inner_size(PhysicalSize::new(w.max(320) as u32, h.max(180) as u32));
            }
            if let (Some(x), Some(y)) = (n("at", 0), n("at", 1)) {
                win.set_outer_position(PhysicalPosition::new(x, y));
            }
            win.set_maximized(on("maximized"));
        }
        Ok(Will { focused: on("focused"), bundle: (v["undo"].clone(), moments) })
    }
    /// 第一张画出来了，旧的可以关了
    pub fn done(mut self) {
        let _ = self.ask("leave");
        // 换文件时改名放在旁边的旧程序，关了才删得掉
        std::thread::spawn(|| {
            let Some(old) = std::env::current_exe().ok().map(|e| e.with_file_name(format!("lulu-old{}", std::env::consts::EXE_SUFFIX))) else { return };
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(500));
                if !old.exists() || std::fs::remove_file(&old).is_ok() {
                    return;
                }
            }
        });
    }
}
