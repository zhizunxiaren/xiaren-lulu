//! 手柄的原始输入：两根摇杆、哪些键按着、是哪一家的手柄。哪个键做什么由游戏定。
//! 键按位置认，不按上面印的字认：同一个位置，各家印的字不一样。
use crate::base::math::*;

/// 听手柄的线叫什么，后一条是 gilrs 自己开的。它们出错只是没有手柄用
pub const THREAD: &str = "pad";
pub const THREADS: [&str; 2] = [THREAD, "gilrs"];
/// 右手边四个键，按上下左右说
pub const SOUTH: u32 = 1;
pub const EAST: u32 = 1 << 1;
pub const WEST: u32 = 1 << 2;
pub const NORTH: u32 = 1 << 3;
/// 肩键、扳机
pub const L1: u32 = 1 << 4;
pub const R1: u32 = 1 << 5;
pub const L2: u32 = 1 << 6;
pub const R2: u32 = 1 << 7;
/// 按下摇杆
pub const L3: u32 = 1 << 8;
pub const R3: u32 = 1 << 9;
/// 十字键
pub const UP: u32 = 1 << 10;
pub const DOWN: u32 = 1 << 11;
pub const LEFT: u32 = 1 << 12;
pub const RIGHT: u32 = 1 << 13;
/// 中间靠右、靠左的小键
pub const START: u32 = 1 << 14;
pub const SELECT: u32 = 1 << 15;

/// 哪一家的手柄，只管键上印的是什么字
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Make {
    #[default]
    Xbox,
    Nintendo,
    Sony,
}
/// 这一刻手柄是什么样。摇杆往右、往上是正，推到底是 1
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub make: Make,
    pub left: Vec2,
    pub right: Vec2,
    pub held: u32,
}

impl State {
    /// 有人正拿着它玩
    pub fn busy(&self) -> bool {
        self.held != 0 || self.left.length() > 0.3 || self.right.length() > 0.3
    }
}
/// 接在电脑上的手柄。有几个就听最近动过的那个。
/// 整件事放在旁边一条线上做：问系统要手柄有时要等，有的电脑上还会出错，都不能连累画面
#[cfg(windows)]
pub struct Pads {
    now: std::sync::Arc<std::sync::Mutex<Option<State>>>,
    pull: std::sync::Arc<std::sync::atomic::AtomicU32>,
    job: Option<std::thread::JoinHandle<()>>,
}
#[cfg(windows)]
impl Default for Pads {
    fn default() -> Pads {
        use std::sync::atomic::Ordering::Relaxed;
        let mut p = Pads { now: Default::default(), pull: Default::default(), job: None };
        let (now, pull) = (std::sync::Arc::downgrade(&p.now), p.pull.clone());
        let job = move || {
            let Ok(mut all) = gilrs::Gilrs::new() else { return };
            let mut live = None;
            while let Some(now) = now.upgrade() {
                let s = read(&mut all, &mut live, f32::from_bits(pull.load(Relaxed)));
                if let Ok(mut n) = now.lock() {
                    *n = s;
                }
                drop(now);
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
        };
        p.job = std::thread::Builder::new().name(THREAD.into()).spawn(job).ok();
        p
    }
}
#[cfg(windows)]
impl Pads {
    /// 现在手柄怎么样；没接就是 None。pull 是扳机按多深算按下
    pub fn poll(&mut self, pull: f32) -> Option<State> {
        self.pull.store(pull.to_bits(), std::sync::atomic::Ordering::Relaxed);
        // 那条线停了就当没有手柄，不能让最后按着的键一直按着
        self.job.as_ref().filter(|j| !j.is_finished())?;
        self.now.lock().ok().and_then(|n| *n)
    }
}
#[cfg(windows)]
fn read(all: &mut gilrs::Gilrs, live: &mut Option<gilrs::GamepadId>, pull: f32) -> Option<State> {
    use gilrs::{Axis, Button, EventType};
    while let Some(e) = all.next_event() {
        match e.event {
            EventType::Disconnected if *live == Some(e.id) => *live = None,
            // 摇杆松着也会微微晃，那不算有人动它
            EventType::AxisChanged(_, v, _) if v.abs() < 0.3 => {}
            EventType::Disconnected | EventType::Dropped => {}
            _ => *live = Some(e.id),
        }
    }
    let p = all.connected_gamepad((*live)?)?;
    let make = match p.vendor_id() {
        Some(0x057e) => Make::Nintendo,
        Some(0x054c) => Make::Sony,
        _ => Make::Xbox,
    };
    let on = [
        (Button::South, SOUTH),
        (Button::East, EAST),
        (Button::West, WEST),
        (Button::North, NORTH),
        (Button::LeftTrigger, L1),
        (Button::RightTrigger, R1),
        (Button::LeftThumb, L3),
        (Button::RightThumb, R3),
        (Button::DPadUp, UP),
        (Button::DPadDown, DOWN),
        (Button::DPadLeft, LEFT),
        (Button::DPadRight, RIGHT),
        (Button::Start, START),
        (Button::Select, SELECT),
    ];
    let mut held = on.iter().filter(|b| p.is_pressed(b.0)).fold(0, |a, b| a | b.1);
    for (b, bit) in [(Button::LeftTrigger2, L2), (Button::RightTrigger2, R2)] {
        if p.is_pressed(b) || p.button_data(b).is_some_and(|d| d.value() > pull) {
            held |= bit;
        }
    }
    let stick = |x, y| vec2(p.value(x), p.value(y));
    Some(State { make, left: stick(Axis::LeftStickX, Axis::LeftStickY), right: stick(Axis::RightStickX, Axis::RightStickY), held })
}
/// 别的系统上暂时不接手柄
#[cfg(not(windows))]
#[derive(Default)]
pub struct Pads;
#[cfg(not(windows))]
impl Pads {
    pub fn poll(&mut self, _pull: f32) -> Option<State> {
        None
    }
}
/// 摇杆去掉中间松垮的一小圈，推到底正好是 1；轻推转得细，curve 越大越细
pub fn stick(v: Vec2, dead: f32, curve: f32) -> Vec2 {
    let l = v.length();
    let k = ((l - dead) / (0.95 - dead)).clamp(0.0, 1.0);
    if k <= 0.0 { Vec2::ZERO } else { v / l * k.powf(curve) }
}
