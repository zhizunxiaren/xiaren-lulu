//! 窗口、输入和主循环。显卡掉线时先存档，再重新打开显卡接着玩。
#![windows_subsystem = "windows"]
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lulu::ai::{self, Mind};
use lulu::shade::Shades;
use lulu::game::{settings, Game, Input, Mode, QUIET};
use engine::base::math::*;
use engine::base::meter::time;
use engine::base::detail::{Detail, Load};
use engine::base::pace::Pace;
use engine::view::render::{Boot, Fault, Panel, Power, Renderer, Ui};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::monitor::MonitorHandle;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

mod glass;
mod relay;
mod rest;
mod tell;
use glass::{Early, Glass};
use relay::{Heir, Relay};
use rest::{Rest, Turn};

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
    /// 不等窗口先在后台开的显卡，和它花了多少毫秒
    early: Option<Early>,
    ahead: Option<f32>,
    /// 这几种走法开得了显卡，却没准备成，下次先试别的
    skip: wgpu::Backends,
    hurt: Option<Hurt>,
    /// 最近几次是什么时候掉线的
    falls: Vec<Instant>,
    /// 实在玩不下去了，退出以后要告诉玩家的话
    over: Option<(String, String)>,
    /// 正在推进世界。这时出错，世界停在半步上，不能拿去存档
    stepping: bool,
    /// 在旁边看着显示器的人；全屏对不上它有几次了
    eyes: Option<Receiver<Seen>>,
    askew: u32,
    /// 窗口说自己大小变了，下一帧看一眼
    moved: bool,
    /// 上一帧以后，处理窗口消息时我们自己花的毫秒数
    own: f32,
    rest: Rest,
    /// 刚醒，还没画过
    slept: bool,
    game: Game,
    /// 给 AI 开着的门；开不了也照样玩
    mind: Option<Mind>,
    shades: Shades,
    /// 有新版就换过去；heir 是正要从旧版接手
    relay: Relay,
    heir: Option<Heir>,
    /// 换新版时两个窗口一开一关，焦点会晃一下。先不当成切走，到这个时候再看最前面的到底是谁
    grace: Option<(Instant, u8)>,
    input: Input,
    /// 正按着的键，鼠标的键也在里面，名字见 game/keys.rs
    keys: std::collections::HashSet<String>,
    grabbed: bool,
    focused: bool,
    mouse: engine::host::look::Mouse,
    pads: engine::host::pad::Pads,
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
        self.mouse.reset();
        self.keys.clear();
    }
    /// 窗口在哪个显示器上、它多大、多快。拔插显示器、改分辨率以后，全屏的窗口跟着变
    fn look_around(&mut self) {
        let Some(s) = self.eyes.as_ref().and_then(|e| e.try_iter().last()) else { return };
        let Some(w) = &self.win else { return };
        self.screen = vec2(s.size.width as f32, s.size.height as f32);
        self.hz = s.hz;
        let (m, size) = (s.which, w.inner_size());
        let fits = w.fullscreen().is_none() || size.width == 0 || size == s.size;
        self.askew = if fits { 0 } else { self.askew + 1 };
        // 刚换的时候系统自己也在挪窗口，等它停下来；有的系统就是占不满，试两次不再试
        if self.askew == 2 || self.askew == 6 {
            self.panel.note("全屏没占满，重新占一次".into());
            w.set_fullscreen(None);
            w.set_fullscreen(Some(Fullscreen::Borderless(Some(m))));
        }
    }
    /// 显卡出事了：先存档，扔掉旧的，等它回来
    fn fell(&mut self, f: Fault) {
        self.panel.say(&format!("\n显卡停了：{}", f.why));
        self.game.save_now();
        self.game.front.paused |= self.game.mode != Mode::Title;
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
                    return true;
                }
                Err(e) if h.since.elapsed() > GIVE_UP => format!("{}\n{e}", h.why),
                Err(_) => {
                    h.next = Instant::now() + AGAIN;
                    return false;
                }
            }
        };
        self.give_up(el, &format!("显卡停止了工作，重新打开几次都不行。{}", tell::advice()), &why);
        false
    }
    /// 玩不下去了：说清楚存档怎么样、为什么
    fn give_up(&mut self, el: &ActiveEventLoop, what: &str, why: &str) {
        self.over = Some((format!("{what}\n{}", self.game.fate()), why.into()));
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
            self.keys.clear();
            if !self.falls.is_empty() {
                self.game.say("显卡刚才停了一下，已经重新打开，可以接着玩");
            }
            if power == Power::None {
                self.game.say(format!("没找到能用的显卡，正在用处理器画，会很慢。{}", tell::advice()));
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
        self.refit();
        if !self.mend(el) || self.loading() {
            return;
        }
        self.inherit();
        self.refit();
        self.settle_focus();
        self.look_around();
        // 第一帧之前的等待算启动，不算一帧
        let raw = if self.boot.is_some() { 1.0 / 60.0 } else { self.last.elapsed().as_secs_f32() };
        self.step("窗口准备好");
        self.panel.between(self.left.elapsed().as_secs_f32() * 1000.0, std::mem::take(&mut self.own));
        let steady = self.rest.steady(Instant::now());
        let dt = self.pace.step(raw);
        self.last = Instant::now();
        // 睡眠醒来隔了几小时，那段时间不算
        let dt = dt.min(0.5);
        self.age += dt;
        let mut i = std::mem::take(&mut self.input);
        let keys = &self.game.settings.keys;
        keys.hold(&mut i, &self.keys);
        if self.game.free() {
            // 点页面用的总是鼠标左键，换了键也一样
            i.lmb = self.keys.contains("MouseLeft");
        }
        i.look += keys.turn(&self.keys) * vec2(2.2, 1.3) * dt.min(0.1);
        if self.grabbed {
            i.look += self.mouse.edge() * dt.min(0.1) * 0.0021 * self.game.settings.sense;
        }
        if let Some(s) = self.pads.poll(self.game.feel.pad.pull).filter(|_| self.focused) {
            let go = self.game.pad(&s, &mut i, self.screen.y, dt.min(0.1));
            if s.busy() {
                self.rest.touch(Instant::now());
            }
            if let Some(w) = self.win.as_ref().filter(|_| go != Vec2::ZERO) {
                let size = w.inner_size();
                i.mouse = (i.mouse + go).clamp(Vec2::ZERO, vec2(size.width as f32 - 1.0, size.height as f32 - 1.0));
                let _ = w.set_cursor_position(winit::dpi::PhysicalPosition::new(i.mouse.x, i.mouse.y));
            }
        }
        self.input.mouse = i.mouse;
        let human = !self.keys.is_empty() || i.look.length() > 0.01 || i.wheel != 0.0;
        if let Some(m) = &mut self.mind {
            m.before(&mut self.game, &mut i, dt.min(0.1), human);
            if let (true, Some(w)) = (m.parting(), &self.win) {
                let r = self.relay.give(&mut self.game, m, w, self.focused || self.relay.ours().unwrap_or(self.grace.is_some()));
                m.part(r);
                let _ = w.set_cursor_grab(CursorGrabMode::None);
                self.grabbed = false;
            }
            if m.left {
                return el.exit();
            }
        }
        self.relay.step(&mut self.game);
        let t = Instant::now();
        self.stepping = true;
        time("更新", || self.game.update(&i, dt));
        self.stepping = false;
        self.sim += (t.elapsed().as_secs_f32() * 1000.0 - self.sim) * 0.05;
        if raw < 0.5 && steady {
            self.frame += (raw * 1000.0 - self.frame) * 0.05;
        }
        let Some(r) = &mut self.r else { return };
        let quality = self.game.settings.quality;
        if quality == 0 && self.age > 4.0 && steady {
            let was = self.auto.scale;
            let gpu = r.timed().then(|| r.gpu.now());
            self.auto.step(dt, &Load { gpu, frame: self.frame, sim: self.sim, beat: 1000.0 / self.hz });
            if self.auto.scale != was {
                self.panel.say(&format!("  自动画质 {:.0}% 换到 {:.0}%：显卡 {:.1} 毫秒", was * 100.0, self.auto.scale * 100.0, gpu.unwrap_or(0.0)));
            }
        }
        r.scale = if quality == 0 { self.auto.scale } else { QUALITY[quality] };
        r.steady = self.game.settings.steady;
        r.smooth = true;
        self.shades.step(&mut self.game, r);
        self.game.front.stats = format!(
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
            if let Some(m) = &mut self.mind {
                m.after(&mut self.game, Some(r));
            }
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
        if let Some(m) = &mut self.mind {
            m.screen = u.size;
            m.sign(&self.game, &mut u, self.relay.busy(), self.relay.passing());
        }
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
        if let Some(m) = &mut self.mind {
            m.after(&mut self.game, Some(r));
        }
        let (at, scale) = (view.eye, r.scale);
        self.panel.sprint();
        if self.boot.is_some() {
            let mut b = self.boot.take().unwrap_or_default();
            b.push(("第一帧", self.mark.elapsed().as_secs_f32() * 1000.0));
            let all: f32 = b.iter().map(|x| x.1).sum();
            let list = b.iter().map(|x| format!("{} {:.0}", x.0, x.1)).collect::<Vec<_>>().join("  ");
            self.panel.started(&format!("启动到出画面 {all:.0} 毫秒：{list}　显卡程序{}　{}", if r.kept { "用上次存的" } else { "重新生成" }, match self.ahead {
                Some(ms) => format!("后台先开显卡 {ms:.0}"),
                None => "显卡没有先开".into(),
            }));
            tell::seen();
            if let Some(h) = self.heir.take() {
                h.done();
            }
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
        let note = || {
            format!("{shape} {}×{} 内部 {:.0}%　抗锯齿{}　时刻 {:.1}　位置 {:.0} {:.0}　粒子 {}", cfg.0, cfg.1, scale * 100.0, if self.game.settings.steady { "多帧" } else { "单帧" }, view.hour, at.x, -at.z, fx.len())
        };
        // 歇着的时候和刚醒的那一帧隔得很久，不是卡
        if self.rest.on() || std::mem::take(&mut self.slept) {
            self.panel.skip();
        } else {
            self.panel.frame(r, raw, &note);
        }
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
        self.own += self.left.elapsed().as_secs_f32() * 1000.0;
    }
    /// 换新版前后丢了焦点：过一会儿看最前面的到底是谁，真去了别的程序才算切走
    fn settle_focus(&mut self) {
        let Some((_, again)) = self.grace.take_if(|g| g.0 < Instant::now()) else { return };
        if self.focused {
            return;
        }
        match (self.relay.ours(), &self.win) {
            // 问不出来时，新版还没打开就当是它碰的
            (None, _) if self.relay.busy() => {}
            // 旧窗口关了，系统没把焦点给谁，或者给了还没露面的那个：要回来，再等一会儿看要到没有
            (Some(true) | None, Some(w)) if again > 0 => {
                w.focus_window();
                self.grace = Some((Instant::now() + Duration::from_millis(500), again - 1));
            }
            _ => self.game.front.paused |= self.game.mode != Mode::Title,
        }
    }
    /// 从旧版接手：都准备好了，把那边此刻的世界拿过来。拿不到就和平常打开一样
    fn inherit(&mut self) {
        let (Some(h), Some(win)) = (self.heir.as_mut().filter(|h| !h.taken()), &self.win) else { return };
        let got = h.take(&mut self.game, win);
        self.mind = Mind::open(ai::DOOR, false).ok();
        if self.game.settings.full {
            win.set_fullscreen(Some(Fullscreen::Borderless(None)));
            self.moved = true;
        }
        win.set_visible(true);
        match got {
            Ok(w) => {
                if let Some(m) = &mut self.mind {
                    m.unpack(w.bundle);
                }
                self.focused = w.focused;
                if w.focused {
                    win.focus_window();
                    self.grace = Some((Instant::now() + Duration::from_millis(1500), 2));
                } else {
                    self.rest.leave();
                }
                self.game.say(concat!("换上新版 ", env!("CARGO_PKG_VERSION"), " 了，接着刚才的玩"));
            }
            Err(e) => {
                self.heir = None;
                self.game.say(format!("没能从旧版接过来：{e}"));
            }
        }
    }
    /// 窗口大小变过就重新配画布。等到这时才配，连着变几次也只配一次
    fn refit(&mut self) {
        if !std::mem::take(&mut self.moved) {
            return;
        }
        let dev = self.r.as_ref().map(|r| &r.dev).or_else(|| self.load.as_ref().map(|b| b.dev()));
        if let (Some(g), Some(dev)) = (&mut self.glass, dev) {
            time("换大小", || g.refit(dev));
        }
    }
    /// 记下窗口出的事；碰了键鼠、切回来，就别歇了
    fn heard(&mut self, e: &WindowEvent) {
        match e {
            WindowEvent::Focused(true) => self.panel.note("切回来".into()),
            WindowEvent::Focused(false) => {
                self.panel.note("切走".into());
                return self.rest.leave();
            }
            WindowEvent::Resized(s) => self.panel.note(format!("大小 {}×{}", s.width, s.height)),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.panel.note(format!("放大 {scale_factor}")),
            WindowEvent::Occluded(on) => self.panel.note(if *on { "被挡住" } else { "露出来" }.into()),
            // 别的窗口开开关关时，系统也会说鼠标动了，其实还在原处
            WindowEvent::CursorMoved { position, .. } if self.input.mouse == vec2(position.x as f32, position.y as f32) => return,
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. } => {}
            _ => return,
        }
        self.rest.touch(Instant::now());
    }
    fn event(&mut self, el: &ActiveEventLoop, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => {
                if self.game.leave() {
                    el.exit()
                }
            }
            WindowEvent::Resized(_) => self.moved = true,
            WindowEvent::Focused(on) => {
                self.focused = on;
                if !on {
                    self.grab(false);
                    if self.relay.busy() {
                        self.grace.get_or_insert((Instant::now() + Duration::from_millis(300), 2));
                    } else if self.grace.is_none() {
                        self.game.front.paused |= self.game.mode != Mode::Title;
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.input.mouse = vec2(position.x as f32, position.y as f32),
            WindowEvent::MouseInput { state, button, .. } => {
                let name = format!("Mouse{button:?}");
                if state == ElementState::Released {
                    self.keys.remove(&name);
                } else if self.game.asking_key() {
                    self.input.key = Some(name);
                } else {
                    if self.game.free() {
                        self.input.lmb_down |= button == MouseButton::Left;
                        self.input.rmb_down |= button == MouseButton::Right;
                    } else {
                        self.game.settings.keys.press(&mut self.input, &name);
                    }
                    self.keys.insert(name);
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
                let name = format!("{c:?}");
                if event.state == ElementState::Released {
                    self.keys.remove(&name);
                    return;
                }
                if self.game.asking_key() {
                    self.input.key = Some(name).filter(|_| !event.repeat);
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
                self.keys.insert(name.clone());
                self.game.hands_off();
                if c == KeyCode::Minus || c == KeyCode::Equal {
                    return self.game.tune_mouse(if c == KeyCode::Equal { 0.1 } else { -0.1 });
                }
                let i = &mut self.input;
                self.game.settings.keys.press(i, &name);
                match c {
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
            _ => {}
        }
    }
    /// 没人看、没人动就歇着。返回下一张等到什么时候
    fn nap(&mut self) -> Option<Instant> {
        let now = Instant::now();
        // 还在开机、显卡刚掉的时候都有活要干
        let busy = self.boot.is_some() || self.hurt.is_some() || self.mind.as_ref().is_some_and(|m| m.busy());
        let r = self.r.as_mut().filter(|_| !busy)?;
        match self.rest.check(now, self.focused, self.game.front.paused) {
            Some(Turn::Down) => self.panel.rest(r),
            Some(Turn::Up(t)) => {
                self.slept = true;
                self.panel.say(&format!("歇了 {:.0} 秒，接着画", t.as_secs_f32()));
            }
            None => {}
        }
        self.rest.until(now, self.last)
    }
}
/// 窗口所在的显示器
struct Seen {
    which: MonitorHandle,
    size: winit::dpi::PhysicalSize<u32>,
    hz: f32,
}
/// 每秒看一眼显示器。问系统有时要等上几十毫秒，放在旁边做，不耽误画面
fn eyes(win: &Arc<Window>) -> Option<Receiver<Seen>> {
    let (tx, rx) = channel();
    let win = Arc::downgrade(win);
    let job = move || {
        while let Some(w) = win.upgrade() {
            let m = w.current_monitor();
            drop(w);
            if let Some(m) = m {
                let hz = m.refresh_rate_millihertz().map_or(60.0, |h| h as f32 / 1000.0).clamp(30.0, 360.0);
                if tx.send(Seen { size: m.size(), which: m, hz }).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    };
    std::thread::Builder::new().name("eyes".into()).spawn(job).ok().map(|_| rx)
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let a = Window::default_attributes()
            .with_title("灰湾岛")
            .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 810.0))
            // 从旧版接手的，准备好了才露面，也才铺满屏幕：一建好就全屏的话，系统会把它推到最前面，抢走旧窗口的键鼠
            .with_visible(self.heir.is_none())
            .with_active(self.heir.is_none())
            .with_window_icon(icon(32))
            .with_fullscreen((self.game.settings.full && self.heir.is_none()).then_some(Fullscreen::Borderless(None)));
        #[cfg(windows)]
        let a = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(a, icon(64));
        let win = Arc::new(el.create_window(a).expect("无法创建窗口"));
        self.step("建窗口");
        // 接着几块屏幕、各多快：别的屏幕上有东西在动，也会牵连这一块
        let list = win.available_monitors().map(|m| format!("{}×{} 每秒 {:.0} 次", m.size().width, m.size().height, m.refresh_rate_millihertz().unwrap_or(0) as f32 / 1000.0));
        self.panel.say(&format!("屏幕 {}", list.collect::<Vec<_>>().join("；")));
        let (g, b, ms) = match Glass::first(self.early.take(), &win, el, self.skip) {
            Ok(x) => x,
            Err(why) => {
                self.over = Some((format!("这台电脑的显卡现在打不开这个游戏。\n\n{}", tell::advice()), why));
                return el.exit();
            }
        };
        self.ahead = ms;
        self.step("等显卡");
        (self.glass, self.load) = (Some(g), Some(b));
        self.eyes = eyes(&win);
        self.win = Some(win);
        self.last = Instant::now();
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        if let WindowEvent::RedrawRequested = e {
            return self.frame(el);
        }
        let t = Instant::now();
        self.heard(&e);
        self.event(el, e);
        self.own += t.elapsed().as_secs_f32() * 1000.0;
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = e {
            if self.grabbed {
                self.game.hands_off();
                self.input.look += self.mouse.moved(vec2(delta.0 as f32, delta.1 as f32), self.screen) * 0.0021 * self.game.settings.sense;
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(t) = self.nap() {
            return el.set_control_flow(ControlFlow::WaitUntil(t));
        }
        el.set_control_flow(ControlFlow::Poll);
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

/// 这一次运行里出过的错
static NOTES: Mutex<String> = Mutex::new(String::new());

fn main() {
    let mark = Instant::now();
    if lulu::home::fleeting() {
        return tell::show("你是在压缩包里直接打开的，这样进度存不下来。\n\n请先关掉这个窗口，在压缩包上点右键，选“全部解压缩”，再打开解压出来的文件夹里的 lulu.exe。");
    }
    let moved = lulu::home::settle();
    std::panic::set_hook(Box::new(|i| {
        // 试着读新内容时出的错不影响正在玩的世界
        if std::thread::current().name().is_some_and(|n| QUIET.contains(&n) || engine::host::pad::THREADS.contains(&n)) {
            return;
        }
        // 先记下来。主线程出的错会一路退到 main，在那里存档、告诉玩家；后台的活出错，由等它的人处理
        let s = format!("{i}\n");
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(tell::LOG).and_then(|mut f| f.write_all(s.as_bytes()));
        if let Ok(mut n) = NOTES.lock() {
            n.push_str(&s);
        }
    }));
    if std::env::args().nth(1).as_deref() == Some("--room") {
        if let Err(e) = ai::room::run() {
            let _ = std::fs::write(tell::LOG, e);
            std::process::exit(1);
        }
        return;
    }
    tell::guard();
    engine::base::os::full_speed();
    let skip = if tell::avoid() { glass::FIRST } else { wgpu::Backends::empty() };
    let early = Early::start(skip);
    if catch_unwind(AssertUnwindSafe(|| play(mark, moved, skip, early))).is_err() {
        tell::report("程序没能打开。", &notes());
        std::process::exit(1);
    }
}
fn notes() -> String {
    NOTES.lock().map(|n| n.clone()).unwrap_or_default()
}
fn play(mark: Instant, moved: Option<String>, skip: wgpu::Backends, early: Option<Early>) {
    engine::base::os::first();
    let el = EventLoop::new().expect("无法启动窗口系统");
    el.set_control_flow(ControlFlow::Poll);
    let heir = Heir::new();
    let mut game = Game::new(true);
    game.watch(lulu::content::dir());
    let mut app = App {
        boot: Some(vec![]),
        mark,
        win: None,
        r: None,
        load: None,
        glass: None,
        early,
        ahead: None,
        skip,
        hurt: None,
        falls: vec![],
        over: None,
        stepping: false,
        eyes: None,
        askew: 0,
        moved: false,
        own: 0.0,
        rest: Rest::new(Instant::now()),
        slept: false,
        game,
        // 还没接手时门牌是旧版的，接过来再换
        mind: if heir.is_none() { Mind::open(ai::DOOR, false).ok() } else { None },
        shades: Shades::new(lulu::content::paints()),
        relay: Relay::new(),
        grace: None,
        heir,
        input: Input::default(),
        keys: Default::default(),
        grabbed: false,
        focused: true,
        mouse: Default::default(),
        pads: Default::default(),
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
    if let Some(s) = moved {
        app.game.say(s);
    }
    let ran = catch_unwind(AssertUnwindSafe(|| el.run_app(&mut app)));
    let notes = notes();
    let (what, why) = match (ran, app.over.take()) {
        (Ok(_), Some(m)) => m,
        (Ok(Ok(())), None) => return,
        (Ok(Err(e)), None) => (format!("窗口异常退出。\n{}", app.last_words()), e.to_string()),
        (Err(_), _) => (format!("程序出错，只能停在这里。\n{}", app.last_words()), notes),
    };
    // 全屏的窗口会盖住说明
    (app.glass, app.load, app.r, app.win) = (None, None, None, None);
    tell::report(&what, &why);
    std::process::exit(1);
}
