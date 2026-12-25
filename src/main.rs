//! 窗口、输入和主循环。
#![windows_subsystem = "windows"]
use std::sync::Arc;
use std::time::Instant;

use lulu::game::{settings, Game, Input, Mode, QUIET, TOOLS};
use engine::base::math::*;
use engine::base::meter::time;
use engine::base::detail::{Detail, Load};
use engine::base::pace::Pace;
use engine::view::render::{instance, Boot, Panel, Renderer, Ui};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

/// 各档画质的内部分辨率，名字在 settings.rs
const QUALITY: [f32; 4] = [1.0, 1.0, 0.75, 0.5];

/// 编好的显卡程序放在这里，删掉也没关系。别放进存档的文件夹
const STORE: &str = "cache";

struct App {
    /// 开机时各步花的毫秒数；出了画面就收走
    boot: Option<Vec<(&'static str, f32)>>,
    /// 上一步什么时候做完的
    mark: Instant,
    win: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    cfg: Option<wgpu::SurfaceConfiguration>,
    r: Option<Renderer>,
    /// 显卡还在准备：窗口里先画个进度
    load: Option<Boot>,
    /// 下一帧要画的画布。画完一帧就先等好，等的时候不占着按键
    next: Option<wgpu::SurfaceTexture>,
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
/// 等一张能画的画布。窗口刚变过就重新设置，这一帧先不画
fn canvas(s: &wgpu::Surface, dev: &wgpu::Device, cfg: &wgpu::SurfaceConfiguration) -> Option<wgpu::SurfaceTexture> {
    use wgpu::CurrentSurfaceTexture as C;
    match time("等画布", || s.get_current_texture()) {
        C::Success(t) | C::Suboptimal(t) => Some(t),
        C::Outdated | C::Lost => {
            s.configure(dev, cfg);
            None
        }
        _ => None,
    }
}
/// 窗口角上和任务栏里的图标
fn icon(n: usize) -> Option<Icon> {
    Icon::from_rgba(lulu::game::badge::badge(n), n as u32, n as u32).ok()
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
        if let Some(m) = w.current_monitor() {
            self.screen = vec2(m.size().width as f32, m.size().height as f32);
            self.hz = m.refresh_rate_millihertz().map_or(60.0, |h| h as f32 / 1000.0).clamp(30.0, 360.0);
        }
        self.mouse.reset();
        self.keys.clear();
        (self.lmb, self.rmb) = (false, false);
    }
    /// 显卡还没准备好：窗口里画上进度，好了就接着开机。返回还要不要等
    fn loading(&mut self) -> bool {
        let Some(b) = &mut self.load else { return false };
        if let Some(r) = b.ready() {
            self.panel.say(&format!("{}，送显走{}，{}", r.adapter, engine::view::render::route(), if r.timed() { "支持计时" } else { "不支持计时" }));
            self.r = Some(r);
            self.load = None;
            // 等的时候乱按的键不算数
            self.input = Input { mouse: self.input.mouse, ..Default::default() };
            self.lmb = false;
            self.step("后台准备");
            return false;
        }
        let shown = match (&self.surface, &self.cfg, &self.win) {
            (Some(s), Some(cfg), Some(win)) if win.inner_size().width > 0 => canvas(s, b.dev(), cfg).map(|t| {
                b.draw(&t.texture.create_view(&Default::default()), cfg.width, cfg.height);
                win.pre_present_notify();
                b.queue().present(t);
            }),
            _ => None,
        };
        if shown.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        true
    }
    fn frame(&mut self, el: &ActiveEventLoop) {
        if self.loading() {
            return;
        }
        // 第一帧之前的等待算启动，不算一帧
        let raw = if self.boot.is_some() { 1.0 / 60.0 } else { self.last.elapsed().as_secs_f32() };
        self.step("窗口准备好");
        self.panel.between(self.left.elapsed().as_secs_f32() * 1000.0);
        let dt = self.pace.step(raw);
        self.last = Instant::now();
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
        time("更新", || self.game.update(&i, dt));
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
        let (Some(s), Some(cfg), Some(win)) = (&self.surface, &self.cfg, &self.win) else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            // 最小化了：没有东西可画，歇着，别占着处理器空转
            std::thread::sleep(std::time::Duration::from_millis(30));
            self.panel.skip();
            self.left = Instant::now();
            self.last = self.left;
            return;
        }
        let Some(tex) = self.next.take().or_else(|| canvas(s, &r.dev, cfg)) else { return };
        let v = tex.texture.create_view(&Default::default());
        r.ui.size = vec2(cfg.width as f32, cfg.height as f32);
        r.ui.scale = (cfg.height as f32 / 900.0).max(0.6);
        let (view, l, fx) = time("布景", || self.game.render(r));
        let mut u = std::mem::replace(&mut r.ui, Ui::empty());
        time("界面", || self.game.ui(&mut u, &i));
        self.panel.draw(&mut u, &r.gpu, r.timed());
        r.ui = u;
        time("画", || r.draw(&self.game.sim, &view, &l, &fx, &v, cfg.width, cfg.height));
        win.pre_present_notify();
        time("送显", || r.queue.present(tex));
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
            self.next = canvas(s, &r.dev, cfg);
            self.last = Instant::now();
            self.left = self.last;
            return;
        }
        // 出画面几秒以后再存显卡程序，不和开头抢
        if self.age > 4.0 {
            r.keep();
        }
        // 等屏幕放在一帧的最后：等完马上读按键、算、画，屏幕上看到的就是刚按下的
        self.next = canvas(s, &r.dev, cfg);
        self.left = Instant::now();
        let shape = if win.fullscreen().is_some() { "全屏" } else { "窗口" };
        self.panel.frame(r, raw, &|| {
            format!("{shape} {}×{} 内部 {:.0}%　抗锯齿{}　时刻 {:.1}　位置 {:.0} {:.0}　粒子 {}", cfg.width, cfg.height, scale * 100.0, if self.game.settings.steady { "多帧" } else { "单帧" }, view.hour, at.x, -at.z, fx.len())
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
            el.exit();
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
            .with_window_icon(icon(32))
            .with_fullscreen(self.game.settings.full.then_some(Fullscreen::Borderless(None)));
        #[cfg(windows)]
        let a = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(a, icon(64));
        let win = Arc::new(el.create_window(a).expect("无法创建窗口"));
        self.step("建窗口");
        // 优先 Vulkan，不行再用 DirectX 12
        let mut why = String::new();
        let found = [wgpu::Backends::VULKAN, wgpu::Backends::DX12, wgpu::Backends::GL].into_iter().find_map(|b| {
            let inst = instance(Some(Box::new(el.owned_display_handle())), b);
            let r = inst
                .create_surface(win.clone())
                .map_err(|e| e.to_string())
                .and_then(|s| Boot::open(Some(&s), &inst, None, Some(STORE.as_ref())).map(|r| (s, r)));
            r.map_err(|e| why += &format!("{b:?}：{e}\n")).ok()
        });
        let Some((s, r)) = found else { panic!("显卡无法运行这个程序，请先更新显卡驱动。\n{why}") };
        let size = win.inner_size();
        let caps = s.get_capabilities(r.adapter());
        let mut cfg = s.get_default_config(r.adapter(), size.width.max(1), size.height.max(1)).expect("显示器不支持");
        cfg.format = r.format();
        cfg.view_formats = vec![];
        cfg.desired_maximum_frame_latency = 2;
        cfg.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::AutoVsync
        };
        s.configure(r.dev(), &cfg);
        self.step("开显卡");
        self.surface = Some(s);
        self.cfg = Some(cfg);
        self.load = Some(r);
        self.win = Some(win);
        self.last = Instant::now();
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => {
                self.game.save_now();
                el.exit()
            }
            WindowEvent::Resized(s) => {
                let dev = self.r.as_ref().map(|r| r.dev.clone()).or_else(|| self.load.as_ref().map(|b| b.dev().clone()));
                if let (Some(cfg), Some(sf), Some(dev)) = (&mut self.cfg, &self.surface, dev) {
                    if s.width > 0 && s.height > 0 {
                        // 换大小之前要先放开旧的画布
                        self.next = None;
                        cfg.width = s.width.min(8192);
                        cfg.height = s.height.min(8192);
                        sf.configure(&dev, cfg);
                    }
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
                        self.auto = Detail::default();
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

/// 出错时把原因写到程序旁边，并弹窗告诉玩家
fn report(msg: &str) {
    let _ = std::fs::write("lulu-error.log", msg);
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
        report(&i.to_string());
        std::process::exit(1);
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
        surface: None,
        cfg: None,
        r: None,
        load: None,
        next: None,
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
    el.run_app(&mut app).expect("窗口异常退出");
}
