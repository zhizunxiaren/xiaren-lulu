//! 窗口、输入和主循环。显卡掉线时先存档，再重新打开显卡接着玩。
#![windows_subsystem = "windows"]
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lulu::game::{settings, Game, Input, Mode, QUIET, TOOLS};
use engine::base::math::*;
use engine::base::meter::time;
use engine::base::detail::{Detail, Load};
use engine::base::pace::Pace;
use engine::view::render::{Boot, Fault, Panel, Power, Renderer, Ui};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

mod glass;
use glass::Glass;

/// 各档画质的内部分辨率，名字在 settings.rs
const QUALITY: [f32; 4] = [1.0, 1.0, 0.75, 0.5];

/// 显卡掉线以后，隔多久试一次重新打开；试这么久还不行就存好档退出。驱动重启、睡眠唤醒要等好几秒
const AGAIN: Duration = Duration::from_secs(1);
const GIVE_UP: Duration = Duration::from_secs(40);
/// 十分钟里掉线这么多次，就是这台电脑现在画不了
const FALLS: usize = 5;

/// 显卡掉线了，正在等它回来
struct Hurt {
    why: String,
    since: Instant,
    next: Instant,
}

struct App {
    /// 开机时各步花的毫秒数；出了画面就收走
    boot: Option<Vec<(&'static str, f32)>>,
    /// 上一步什么时候做完的
    mark: Instant,
    win: Option<Arc<Window>>,
    r: Option<Renderer>,
    /// 显卡还在准备：窗口里先画个进度
    load: Option<Boot>,
    glass: Option<Glass>,
    /// 这几种走法开得了显卡，却没准备成，下次先试别的
    skip: wgpu::Backends,
    hurt: Option<Hurt>,
    /// 最近几次是什么时候掉线的
    falls: Vec<Instant>,
    /// 实在玩不下去了，退出以后要告诉玩家的话
    over: Option<String>,
    /// 正在推进世界。这时出错，世界停在半步上，不能拿去存档
    stepping: bool,
    /// 上次看显示器是什么时候，全屏对不上它有几次了
    looked: Instant,
    askew: u32,
    game: Game,
    input: Input,
    keys: std::collections::HashSet<KeyCode>,
    lmb: bool,
    rmb: bool,
    grabbed: bool,
    focused: bool,
    mouse: engine::host::look::Mouse,
    last: Instant,
    /// 上一帧什么时候画完的
    left: Instant,
    /// 显示器多大，鼠标每动一下都要用，不必每次去问系统
    screen: Vec2,
    /// 屏幕每秒换几次画面
    hz: f32,
    pace: Pace,
    /// 平均帧时间与模拟时间（毫秒）
    frame: f32,
    sim: f32,
    auto: Detail,
    age: f32,
    panel: Panel,
}
impl App {
    /// 记下从上一步到现在花了多久
    fn step(&mut self, name: &'static str) {
        if let Some(b) = &mut self.boot {
            b.push((name, self.mark.elapsed().as_secs_f32() * 1000.0));
            self.mark = Instant::now();
        }
    }
    fn grab(&mut self, on: bool) {
        let Some(w) = &self.win else { return };
        if on {
            let _ = w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
        } else {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
        }
        w.set_cursor_visible(!on);
        self.grabbed = on;
        self.look_around();
        self.mouse.reset();
        self.keys.clear();
        (self.lmb, self.rmb) = (false, false);
    }
    /// 窗口在哪个显示器上、它多大、多快。拔插显示器、改分辨率以后，全屏的窗口跟着变
    fn look_around(&mut self) {
        self.looked = Instant::now();
        let Some(w) = &self.win else { return };
        let Some(m) = w.current_monitor() else { return };
        self.screen = vec2(m.size().width as f32, m.size().height as f32);
        self.hz = m.refresh_rate_millihertz().map_or(60.0, |h| h as f32 / 1000.0).clamp(30.0, 360.0);
        let size = w.inner_size();
        let fits = w.fullscreen().is_none() || size.width == 0 || size == m.size();
        self.askew = if fits { 0 } else { self.askew + 1 };
        // 刚换的时候系统自己也在挪窗口，等它停下来；有的系统就是占不满，试两次不再试
        if self.askew == 2 || self.askew == 6 {
            w.set_fullscreen(None);
            w.set_fullscreen(Some(Fullscreen::Borderless(Some(m))));
        }
    }
    /// 显卡出事了：先存档，扔掉旧的，等它回来
    fn fell(&mut self, f: Fault) {
        self.panel.say(&format!("\n显卡停了：{}", f.why));
        self.game.save_now();
        self.game.paused |= self.game.mode != Mode::Title;
        self.grab(false);
        if let (Some(g), Some(_)) = (&self.glass, &self.load) {
            self.skip |= g.kind;
        }
        // 画布要在显卡之前放掉
        (self.glass, self.load, self.r) = (None, None, None);
        if f.full {
            // 显存不够，回来以后少占一点。只管这一次，不写进设置
            self.game.settings.quality = QUALITY.len() - 1;
            self.game.settings.steady = false;
        }
        let now = Instant::now();
        self.falls.retain(|t| now - *t < Duration::from_secs(600));
        self.falls.push(now);
        self.hurt = Some(Hurt { why: f.why, since: now, next: now });
    }
    /// 显卡出事以后重新打开它。返回这一帧还能不能画
    fn mend(&mut self, el: &ActiveEventLoop) -> bool {
        if self.over.is_some() {
            return false;
        }
        let bad = self.r.as_ref().and_then(|r| r.fault()).or_else(|| self.load.as_ref().and_then(|b| b.fault())).cloned();
        let bad = bad.or_else(|| self.glass.as_ref().and_then(|g| g.broken.clone()).map(|why| Fault { why, full: false }));
        if let Some(f) = bad {
            self.fell(f);
        }
        let (Some(h), Some(win)) = (&mut self.hurt, &self.win) else { return true };
        let now = Instant::now();
        if now < h.next {
            std::thread::sleep(Duration::from_millis(20));
            return false;
        }
        let why = if self.falls.len() >= FALLS {
            h.why.clone()
        } else {
            match Glass::open(win, el, self.skip) {
                Ok((g, b)) => {
                    self.panel.say(&format!("显卡重新打开了，等了 {:.1} 秒", h.since.elapsed().as_secs_f32()));
                    (self.glass, self.load, self.hurt) = (Some(g), Some(b), None);
                    self.look_around();
                    return true;
                }
                Err(e) if h.since.elapsed() > GIVE_UP => format!("{}\n{e}", h.why),
                Err(_) => {
                    h.next = Instant::now() + AGAIN;
                    return false;
                }
            }
        };
        self.give_up(el, "显卡停止了工作，重新打开几次都不行。请重启电脑，或者更新显卡驱动再试。", &why);
        false
    }
    /// 玩不下去了：说清楚存档怎么样、为什么
    fn give_up(&mut self, el: &ActiveEventLoop, what: &str, why: &str) {
        self.over = Some(format!("{what}\n{}\n\n原因：{why}", self.game.fate()));
        el.exit();
    }
    /// 显卡还没准备好：窗口里画上进度，好了就接着开机。返回还要不要等
    fn loading(&mut self) -> bool {
        let Some(b) = &mut self.load else { return false };
        if let Some(r) = b.ready() {
            self.panel.say(&format!("{}，送显走{}，{}", r.adapter, engine::view::render::route(), if r.timed() { "支持计时" } else { "不支持计时" }));
            let power = r.power();
            self.auto = Detail::from(if power == Power::Strong { 1.0 } else { 0.6 });
            self.r = Some(r);
            self.load = None;
            // 等的时候乱按的键不算数
            self.input = Input { mouse: self.input.mouse, ..Default::default() };
            self.lmb = false;
            if !self.falls.is_empty() {
                self.game.say("显卡刚才停了一下，已经重新打开，可以接着玩");
            }
            if power == Power::None {
                self.game.say("没找到能用的显卡，正在用处理器画，会很慢。装好显卡驱动再打开就好了");
            }
            self.last = Instant::now();
            self.step("后台准备");
            return false;
        }
        if let Some(g) = &mut self.glass {
            if let Some(t) = g.take(b.dev()) {
                b.draw(&t.texture.create_view(&Default::default()), g.cfg.width, g.cfg.height);
                g.show(b.queue(), t);
            }
        }
        true
    }
    fn frame(&mut self, el: &ActiveEventLoop) {
        if !self.mend(el) || self.loading() {
            return;
        }
        if self.looked.elapsed() > Duration::from_secs(1) {
            self.look_around();
        }
        // 第一帧之前的等待算启动，不算一帧
        let raw = if self.boot.is_some() { 1.0 / 60.0 } else { self.last.elapsed().as_secs_f32() };
        self.step("窗口准备好");
        self.panel.between(self.left.elapsed().as_secs_f32() * 1000.0);
        let dt = self.pace.step(raw);
        self.last = Instant::now();
        // 睡眠醒来隔了几小时，那段时间不算
        let dt = dt.min(0.5);
        self.age += dt;
        let k = |c: KeyCode| self.keys.contains(&c);
        let ax = |a, b| (k(a) as i32 - k(b) as i32) as f32;
        let mut i = std::mem::take(&mut self.input);
        i.fwd = ax(KeyCode::KeyW, KeyCode::KeyS);
        i.side = ax(KeyCode::KeyD, KeyCode::KeyA);
        i.jump = k(KeyCode::Space);
        i.run = k(KeyCode::ShiftLeft);
        (i.lmb, i.rmb) = (self.lmb, self.rmb);
        // 方向键也能转镜头，不靠鼠标
        i.look += vec2(ax(KeyCode::ArrowRight, KeyCode::ArrowLeft) * 2.2, ax(KeyCode::ArrowDown, KeyCode::ArrowUp) * 1.3) * dt.min(0.1);
        if self.grabbed {
            i.look += self.mouse.edge() * dt.min(0.1) * 0.0021 * self.game.settings.sense;
        }
        self.input.mouse = i.mouse;
        let t = Instant::now();
        self.stepping = true;
        time("更新", || self.game.update(&i, dt));
        self.stepping = false;
        self.sim += (t.elapsed().as_secs_f32() * 1000.0 - self.sim) * 0.05;
        if raw < 0.5 {
            self.frame += (raw * 1000.0 - self.frame) * 0.05;
        }
        let Some(r) = &mut self.r else { return };
        let quality = self.game.settings.quality;
        if quality == 0 && self.age > 4.0 {
            let was = self.auto.scale;
            let gpu = r.timed().then(|| r.gpu.now());
            self.auto.step(dt, &Load { gpu, frame: self.frame, sim: self.sim, beat: 1000.0 / self.hz });
            if self.auto.scale != was {
                self.panel.say(&format!("  自动画质 {:.0}% 换到 {:.0}%：显卡 {:.1} 毫秒", was * 100.0, self.auto.scale * 100.0, gpu.unwrap_or(0.0)));
            }
        }
        r.scale = if quality == 0 { self.auto.scale } else { QUALITY[quality] };
        r.steady = self.game.settings.steady;
        self.game.stats = format!(
            "{:.0} 帧　模拟 {:.1} 毫秒　画质 {}{}　{}",
            1000.0 / self.frame.max(0.1),
            self.sim,
            settings::QUALITY[quality],
            if quality == 0 && self.auto.scale < 1.0 { format!(" {:.0}%", self.auto.scale * 100.0) } else { String::new() },
            r.adapter
        );
        let (Some(g), Some(win)) = (&mut self.glass, &self.win) else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            // 最小化了：没有东西可画，歇着，别占着处理器空转
            std::thread::sleep(Duration::from_millis(30));
            self.panel.skip();
            self.left = Instant::now();
            self.last = self.left;
            return;
        }
        let Some(tex) = g.take(&r.dev) else { return };
        let cfg = (g.cfg.width, g.cfg.height);
        let v = tex.texture.create_view(&Default::default());
        r.ui.size = vec2(cfg.0 as f32, cfg.1 as f32);
        r.ui.scale = (cfg.1 as f32 / 900.0).max(0.6);
        let (view, l, fx) = time("布景", || self.game.render(r));
        let mut u = std::mem::replace(&mut r.ui, Ui::empty());
        time("界面", || self.game.ui(&mut u, &i));
        self.panel.draw(&mut u, &r.gpu, r.timed());
        r.ui = u;
        let sim = &self.game.sim;
        let drawn = catch_unwind(AssertUnwindSafe(|| time("画", || r.draw(sim, &view, &l, &fx, &v, cfg.0, cfg.1))));
        if let Err(e) = drawn {
            // 显卡掉在半路上，下一帧去重新打开它；别的错照样往外报
            if r.fault().is_none() {
                resume_unwind(e);
            }
            return;
        }
        time("送显", || g.show(&r.queue, tex));
        let (at, scale) = (view.eye, r.scale);
        self.panel.sprint();
        if self.boot.is_some() {
            let mut b = self.boot.take().unwrap_or_default();
            b.push(("第一帧", self.mark.elapsed().as_secs_f32() * 1000.0));
            let all: f32 = b.iter().map(|x| x.1).sum();
            let list = b.iter().map(|x| format!("{} {:.0}", x.0, x.1)).collect::<Vec<_>>().join("  ");
            self.panel.started(&format!("启动到出画面 {all:.0} 毫秒：{list}　显卡程序{}", if r.kept { "用上次存的" } else { "重新生成" }));
            // 第一帧传的地形和树林特别多，趁还没开始动，等它传完、收拾干净
            r.settle();
            g.ahead(&r.dev);
            self.last = Instant::now();
            self.left = self.last;
            return;
        }
        // 出画面几秒以后再存显卡程序，不和开头抢
        if self.age > 4.0 {
            r.keep();
        }
        // 等屏幕放在一帧的最后：等完马上读按键、算、画，屏幕上看到的就是刚按下的
        g.ahead(&r.dev);
        self.left = Instant::now();
        let shape = if win.fullscreen().is_some() { "全屏" } else { "窗口" };
        self.panel.frame(r, raw, &|| {
            format!("{shape} {}×{} 内部 {:.0}%　抗锯齿{}　时刻 {:.1}　位置 {:.0} {:.0}　粒子 {}", cfg.0, cfg.1, scale * 100.0, if self.game.settings.steady { "多帧" } else { "单帧" }, view.hour, at.x, -at.z, fx.len())
        });
        // 设置页和 F11 都只改设置，这里照着换
        if win.fullscreen().is_some() != self.game.settings.full {
            win.set_fullscreen(self.game.settings.full.then_some(Fullscreen::Borderless(None)));
        }
        // 菜单出现时放开鼠标，关掉后收回
        if self.grabbed == self.game.free() && self.focused {
            self.grab(!self.game.free());
        }
        if self.game.quit {
            self.game.quit = false;
            if self.game.leave() {
                el.exit();
            }
        }
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let a = Window::default_attributes()
            .with_title("灰湾岛")
            .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 810.0))
            .with_fullscreen(self.game.settings.full.then_some(Fullscreen::Borderless(None)));
        let win = Arc::new(el.create_window(a).expect("无法创建窗口"));
        self.step("建窗口");
        let (g, b) = match Glass::open(&win, el, self.skip) {
            Ok(x) => x,
            Err(why) => {
                self.over = Some(format!("显卡无法运行这个程序，请先更新显卡驱动。\n\n原因：{why}"));
                return el.exit();
            }
        };
        self.step("开显卡");
        (self.glass, self.load) = (Some(g), Some(b));
        self.win = Some(win);
        self.last = Instant::now();
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => {
                if self.game.leave() {
                    el.exit()
                }
            }
            WindowEvent::Resized(_) => {
                let dev = self.r.as_ref().map(|r| &r.dev).or_else(|| self.load.as_ref().map(|b| b.dev()));
                if let (Some(g), Some(dev)) = (&mut self.glass, dev) {
                    g.fit(dev);
                }
            }
            WindowEvent::Focused(on) => {
                self.focused = on;
                if !on {
                    self.game.paused |= self.game.mode != Mode::Title;
                    self.grab(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.input.mouse = vec2(position.x as f32, position.y as f32),
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        self.lmb = down;
                        self.input.lmb_down |= down;
                    }
                    MouseButton::Right => {
                        self.rmb = down;
                        self.input.rmb_down |= down;
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.input.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(c) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    self.keys.remove(&c);
                    return;
                }
                // 按住退格能连着删
                if event.repeat && !(self.game.gm.open && c == KeyCode::Backspace) {
                    return;
                }
                // 控制台开着：字都敲进输入框，不去走路、换工具
                if c == KeyCode::Backquote {
                    self.input.gm = true;
                    return;
                }
                if self.game.gm.open {
                    if let Some(t) = letter(c) {
                        self.input.typed.push(t);
                        return;
                    }
                }
                self.keys.insert(c);
                if c == KeyCode::Minus || c == KeyCode::Equal {
                    return self.game.tune_mouse(if c == KeyCode::Equal { 0.1 } else { -0.1 });
                }
                let i = &mut self.input;
                let digits = [
                    KeyCode::Digit1,
                    KeyCode::Digit2,
                    KeyCode::Digit3,
                    KeyCode::Digit4,
                    KeyCode::Digit5,
                    KeyCode::Digit6,
                    KeyCode::Digit7,
                ];
                if let Some(n) = digits.iter().take(TOOLS.len()).position(|d| *d == c) {
                    i.tool = Some(n);
                }
                match c {
                    KeyCode::KeyE => i.take = true,
                    KeyCode::KeyF => i.stow = true,
                    KeyCode::KeyB => i.bag = true,
                    KeyCode::KeyN => i.notes = true,
                    KeyCode::KeyG => i.tie = true,
                    KeyCode::KeyR => i.reset = true,
                    KeyCode::KeyT => i.later = true,
                    KeyCode::KeyQ => i.slow = true,
                    KeyCode::KeyV => i.camera = true,
                    KeyCode::KeyM => i.map = true,
                    KeyCode::KeyJ => i.next = true,
                    KeyCode::KeyH => i.hide = true,
                    KeyCode::Tab => i.tab = true,
                    KeyCode::F1 => i.help = true,
                    KeyCode::F2 => i.brief = true,
                    KeyCode::F5 => i.reload = true,
                    KeyCode::F3 => {
                        self.game.next_quality();
                        let strong = self.r.as_ref().is_none_or(|r| r.power() == Power::Strong);
                        self.auto = Detail::from(if strong { 1.0 } else { 0.6 });
                    }
                    KeyCode::F4 => self.panel.on = !self.panel.on,
                    KeyCode::F11 => {
                        self.game.settings.full ^= true;
                        self.game.keep_settings();
                    }
                    KeyCode::Escape => i.esc = true,
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => self.frame(el),
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = e {
            if self.grabbed {
                self.input.look += self.mouse.moved(vec2(delta.0 as f32, delta.1 as f32), self.screen) * 0.0021 * self.game.settings.sense;
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // 走到这里说明排队的输入都处理完了，这时再算再画，按键不会积压
        self.frame(el);
    }
}

impl App {
    /// 程序出错要停了：世界还是完整的就存一次，再说清楚进度怎么样
    fn last_words(&mut self) -> String {
        let whole = !self.stepping && catch_unwind(AssertUnwindSafe(|| self.game.save_now())).is_ok();
        if whole { self.game.fate() } else { self.game.fate_unsaved() }
    }
}

/// 这个键在控制台里是什么字。按键位认，不受输入法影响
fn letter(c: KeyCode) -> Option<char> {
    Some(match c {
        KeyCode::Space => ' ',
        KeyCode::Enter | KeyCode::NumpadEnter => '\n',
        KeyCode::Backspace => '\u{8}',
        KeyCode::Tab => '\t',
        KeyCode::Minus | KeyCode::NumpadSubtract => '-',
        KeyCode::Period | KeyCode::NumpadDecimal => '.',
        _ => {
            let n = format!("{c:?}");
            let t = n.strip_prefix("Key").or_else(|| n.strip_prefix("Digit")).or_else(|| n.strip_prefix("Numpad"))?;
            t.chars().next().filter(|_| t.len() == 1)?.to_ascii_lowercase()
        }
    })
}

const LOG: &str = "lulu-error.log";
/// 这一次运行里出过的错
static NOTES: Mutex<String> = Mutex::new(String::new());

/// 出错时把原因写到程序旁边，并弹窗告诉玩家
fn report(msg: &str) {
    let _ = std::fs::write(LOG, msg);
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(h: *mut std::ffi::c_void, t: *const u16, c: *const u16, u: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (t, c) = (w(&format!("{msg}\n\n详情已写入 lulu-error.log")), w("Lulu 遇到问题"));
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10) };
    }
    #[cfg(not(windows))]
    eprintln!("{msg}");
}

fn main() {
    let mark = Instant::now();
    // 双击启动时工作目录不一定是程序所在目录
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        if d.join("content").is_dir() {
            let _ = std::env::set_current_dir(d);
        }
    }
    std::panic::set_hook(Box::new(|i| {
        // 试着读新内容时出的错不影响正在玩的世界
        if std::thread::current().name().is_some_and(|n| QUIET.contains(&n)) {
            return;
        }
        // 先记下来。主线程出的错会一路退到 main，在那里存档、告诉玩家；后台的活出错，由等它的人处理
        let s = format!("{i}\n");
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(LOG).and_then(|mut f| f.write_all(s.as_bytes()));
        if let Ok(mut n) = NOTES.lock() {
            n.push_str(&s);
        }
    }));
    engine::base::os::full_speed();
    engine::base::os::first();
    let el = EventLoop::new().expect("无法启动窗口系统");
    el.set_control_flow(ControlFlow::Poll);
    let mut game = Game::new(true);
    game.watch(lulu::content::DIR.as_ref());
    let mut app = App {
        boot: Some(vec![]),
        mark,
        win: None,
        r: None,
        load: None,
        glass: None,
        skip: wgpu::Backends::empty(),
        hurt: None,
        falls: vec![],
        over: None,
        stepping: false,
        looked: Instant::now(),
        askew: 0,
        game,
        input: Input::default(),
        keys: Default::default(),
        lmb: false,
        rmb: false,
        grabbed: false,
        focused: true,
        mouse: Default::default(),
        last: Instant::now(),
        left: Instant::now(),
        screen: vec2(1920.0, 1080.0),
        hz: 60.0,
        pace: Pace::default(),
        frame: 16.0,
        sim: 1.0,
        auto: Detail::default(),
        age: 0.0,
        panel: Panel::new("lulu-speed.log", concat!("灰湾岛 ", env!("CARGO_PKG_VERSION"), " 耗时记录")),
    };
    app.step("读内容和建岛");
    app.game.load_settings("save/settings.txt");
    let ran = catch_unwind(AssertUnwindSafe(|| el.run_app(&mut app)));
    let notes = NOTES.lock().map(|n| n.clone()).unwrap_or_default();
    let why = match (ran, app.over.take()) {
        (Ok(_), Some(m)) => m,
        (Ok(Ok(())), None) => return,
        (Ok(Err(e)), None) => format!("窗口异常退出。\n{}\n\n原因：{e}", app.last_words()),
        (Err(_), _) => format!("程序出错，只能停在这里。\n{}\n\n原因：{notes}", app.last_words()),
    };
    // 全屏的窗口会盖住说明
    (app.glass, app.load, app.r, app.win) = (None, None, None, None);
    report(&why);
    std::process::exit(1);
}
