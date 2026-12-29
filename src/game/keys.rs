//! 按键：每个动作用哪个键，能在设置里换；画面上的字里写着的键名跟着变。
//! 内容和代码里的提示一律按原来的键写（“按 E 说话”），画出来之前由 `Keys::tell` 换成玩家自己的。
use std::collections::HashSet;

use engine::base::math::*;
use engine::view::render::Ui;

use super::skin::{self, CELL, DIM, GOLD, SMALL};
use super::{Game, Input};

/// 能换键的动作：存档里的名字、画面上的名字、原来的键
const ACTS: [(&str, &str, &str); 30] = [
    ("fwd", "往前走", "KeyW"),
    ("back", "往后走", "KeyS"),
    ("left", "往左走", "KeyA"),
    ("right", "往右走", "KeyD"),
    ("jump", "跳、蹿、滑翔", "Space"),
    ("run", "冲刺、填土", "ShiftLeft"),
    ("use", "拿起、放下、使用", "MouseLeft"),
    ("alt", "扔出、挖地", "MouseRight"),
    ("take", "说话、取用", "KeyE"),
    ("stow", "收进背包", "KeyF"),
    ("tie", "绑、系绳子", "KeyG"),
    ("bag", "背包", "KeyB"),
    ("notes", "见闻本", "KeyN"),
    ("map", "地图", "KeyM"),
    ("next", "换一个任务看", "KeyJ"),
    ("camera", "换视角", "KeyV"),
    ("center", "镜头转回身后", "KeyC"),
    ("reach", "隔空手", "KeyX"),
    ("slow", "慢动作", "KeyQ"),
    ("hide", "收起界面", "KeyH"),
    ("tab", "物体清单", "Tab"),
    ("later", "过三小时（实验场）", "KeyT"),
    ("reset", "复原（实验场）", "KeyR"),
    ("tool1", "手", "Digit1"),
    ("tool2", "旧锤", "Digit2"),
    ("tool3", "火", "Digit3"),
    ("tool4", "水", "Digit4"),
    ("tool5", "寒气", "Digit5"),
    ("tool6", "电", "Digit6"),
    ("tool7", "放置", "Digit7"),
];
/// 第一件工具排在第几个
const TOOL: usize = 23;
/// 分成几列，一列几行
const ROWS: usize = 15;

/// 每个动作现在用的键。键名和 winit 的一样，鼠标键叫 MouseLeft 这类
#[derive(Debug, Clone, PartialEq)]
pub struct Keys([String; ACTS.len()]);
impl Default for Keys {
    fn default() -> Keys {
        Keys(ACTS.map(|a| a.2.into()))
    }
}
/// 键帽上写的字。认不出的键不能用
pub fn cap(key: &str) -> Option<String> {
    for (head, title) in [("Key", ""), ("Digit", ""), ("Numpad", "小键盘 ")] {
        if let Some(t) = key.strip_prefix(head).filter(|t| t.len() == 1) {
            return Some(format!("{title}{t}"));
        }
    }
    let s = match key {
        "Space" => "空格",
        "Tab" => "Tab",
        "Enter" => "回车",
        "Backspace" => "退格",
        "CapsLock" => "大写锁",
        "ShiftLeft" => "Shift",
        "ShiftRight" => "右 Shift",
        "ControlLeft" => "Ctrl",
        "ControlRight" => "右 Ctrl",
        "AltLeft" => "Alt",
        "AltRight" => "右 Alt",
        "ArrowUp" => "上方向键",
        "ArrowDown" => "下方向键",
        "ArrowLeft" => "左方向键",
        "ArrowRight" => "右方向键",
        "Insert" => "插入键",
        "Delete" => "删除键",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "上翻页",
        "PageDown" => "下翻页",
        "Comma" => "逗号",
        "Period" => "句号",
        "Slash" => "斜杠",
        "Backslash" => "反斜杠",
        "Semicolon" => "分号",
        "Quote" => "引号",
        "BracketLeft" => "左方括号",
        "BracketRight" => "右方括号",
        "NumpadAdd" => "小键盘加号",
        "NumpadSubtract" => "小键盘减号",
        "NumpadMultiply" => "小键盘乘号",
        "NumpadDivide" => "小键盘除号",
        "NumpadDecimal" => "小键盘点",
        "NumpadEnter" => "小键盘回车",
        "MouseLeft" => "左键",
        "MouseRight" => "右键",
        "MouseMiddle" => "中键",
        "MouseBack" => "侧后键",
        "MouseForward" => "侧前键",
        _ => return None,
    };
    Some(s.into())
}
/// 一段字切成不能拆开的小块：连着的字母数字、鼠标键名、空格键，“按 3”也算一块
pub(super) fn chunks(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let word = |t: &str| t.chars().take_while(char::is_ascii_alphanumeric).count();
        let n = if let Some(w) = ["左键", "右键", "空格", "数字键"].iter().find(|w| rest.starts_with(**w)) {
            w.len()
        } else if let Some(h) = ["按住 ", "按 "].iter().find(|h| rest.starts_with(**h) && word(&rest[h.len()..]) > 0) {
            h.len() + word(&rest[h.len()..])
        } else {
            word(rest).max(c.len_utf8())
        };
        out.push(&rest[..n]);
        rest = &rest[n..];
    }
    out
}
/// 把一段话里原来的键名一个个换掉。to 收到这是哪个动作的键和原来的字，给出新的写法；None 就不换
pub(super) fn swap(s: &str, to: &dyn Fn(Option<&'static str>, &str) -> Option<String>) -> String {
    let mut out = String::new();
    for c in chunks(s) {
        let (head, word) = c.rsplit_once(' ').map_or(("", c), |(h, _)| c.split_at(h.len() + 1));
        // 单个数字只有跟在“按”后面才是键
        let digit = word.len() == 1 && word.as_bytes()[0].is_ascii_digit();
        let act = (0..ACTS.len()).find(|k| cap(ACTS[*k].2).is_some_and(|t| t == word) && (!digit || !head.is_empty()));
        let Some(new) = to(act.map(|k| ACTS[k].0), word) else {
            out += c;
            continue;
        };
        out += head;
        // 换上的是字母，和旁边的汉字隔开一点
        let thin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let han = |c: Option<char>| c.is_some_and(|c| ('\u{4e00}'..'\u{a000}').contains(&c));
        if thin(new.chars().next()) && han(out.chars().last()) {
            out.push(' ');
        }
        out += &new;
        let next = c.as_ptr() as usize - s.as_ptr() as usize + c.len();
        if thin(new.chars().last()) && han(s[next..].chars().next()) {
            out.push(' ');
        }
    }
    out
}
impl Keys {
    fn find(act: &str) -> usize {
        ACTS.iter().position(|a| a.0 == act).unwrap_or_else(|| panic!("没有 {act} 这个动作"))
    }
    /// 这个动作用哪个键
    pub fn of(&self, act: &str) -> &str {
        &self.0[Keys::find(act)]
    }
    /// 给动作换一个键。那个键已经有别的动作在用，两个就对调，返回被换走的那个动作的名字。
    /// 所以不会有两个动作抢一个键，也不会有动作没有键
    pub fn bind(&mut self, act: &str, key: &str) -> Option<&'static str> {
        let k = Keys::find(act);
        cap(key)?;
        let other = self.0.iter().position(|b| b == key).filter(|o| *o != k);
        let old = std::mem::replace(&mut self.0[k], key.into());
        other.map(|o| {
            self.0[o] = old;
            ACTS[o].1
        })
    }
    /// 设置文件里的一行。不认得的跳过
    pub(super) fn read(&mut self, act: &str, key: &str) {
        if ACTS.iter().any(|a| a.0 == act) {
            self.bind(act, key);
        }
    }
    /// 改过的写进设置文件
    pub(super) fn write(&self) -> String {
        self.0.iter().zip(ACTS).filter(|(k, a)| *k != a.2).map(|(k, a)| format!("key.{} = {k}\n", a.0)).collect()
    }
    /// 刚按下一个键
    pub fn press(&self, i: &mut Input, key: &str) {
        let Some(k) = self.0.iter().position(|b| b == key) else { return };
        match ACTS[k].0 {
            "use" => i.lmb_down = true,
            "alt" => i.rmb_down = true,
            "take" => i.take = true,
            "stow" => i.stow = true,
            "tie" => i.tie = true,
            "bag" => i.bag = true,
            "notes" => i.notes = true,
            "map" => i.map = true,
            "next" => i.next = true,
            "camera" => i.camera = true,
            "center" => i.center = true,
            "reach" => i.reach = true,
            "slow" => i.slow = true,
            "hide" => i.hide = true,
            "tab" => i.tab = true,
            "later" => i.later = true,
            "reset" => i.reset = true,
            _ if k >= TOOL => i.tool = Some(k - TOOL),
            _ => {}
        }
    }
    /// 正按着的键：走动、跳、跑、用工具
    pub fn hold(&self, i: &mut Input, down: &HashSet<String>) {
        let on = |act: &str| down.contains(self.of(act));
        let ax = |a, b| (on(a) as i32 - on(b) as i32) as f32;
        (i.fwd, i.side) = (ax("fwd", "back"), ax("right", "left"));
        (i.jump, i.run, i.lmb, i.rmb) = (on("jump"), on("run"), on("use"), on("alt"));
    }
    /// 没派上别的用场的方向键转镜头，不靠鼠标
    pub fn turn(&self, down: &HashSet<String>) -> Vec2 {
        let on = |k: &str| (down.contains(k) && !self.0.iter().any(|b| b == k)) as i32 as f32;
        vec2(on("ArrowRight") - on("ArrowLeft"), on("ArrowDown") - on("ArrowUp"))
    }
    /// 现在这个键帽写什么
    fn name(&self, k: usize) -> String {
        cap(&self.0[k]).unwrap_or_default()
    }
    /// 把一段话里原来的键名换成玩家自己的。mouse 为假时鼠标键照原样：打开着页面，点的就是鼠标
    pub fn tell(&self, s: &str, mouse: bool) -> String {
        swap(s, &|act, word| match act.map(Keys::find).filter(|k| self.0[*k] != ACTS[*k].2 && (mouse || !ACTS[*k].2.starts_with("Mouse"))) {
            Some(k) => Some(self.name(k)),
            None if word == "数字键" && self.0[TOOL..] != Keys::default().0[TOOL..] => Some("工具键".into()),
            None => None,
        })
    }
    /// 帮助里换工具的那一行：没换过写“1 到 7”，换过就一个个列出来
    pub(super) fn tools(&self) -> (&'static str, String) {
        if self.0[TOOL..] == Keys::default().0[TOOL..] {
            return ("1 到 7", "换工具，法杖的能力会随剧情苏醒".into());
        }
        ("工具键", (TOOL..ACTS.len()).map(|k| format!("{} {}", self.name(k), ACTS[k].1)).collect::<Vec<_>>().join("　"))
    }
    /// 工具栏格子角上写的键，地方小，写短一点
    pub(super) fn tool(&self, n: usize) -> String {
        self.name(TOOL + n).replace("小键盘 ", "")
    }
}

/// 换键的那一页
#[derive(Default)]
pub(super) struct Page {
    pub open: bool,
    /// 正等着按下新键的是第几个动作
    wait: Option<usize>,
    /// 刚才换键的结果
    note: String,
}
/// 写的已经是玩家自己的键名：照原样画，不再换一次
pub(super) fn plain<T>(u: &mut Ui, f: impl FnOnce(&mut Ui) -> T) -> T {
    let words = u.words.take();
    let r = f(u);
    u.words = words;
    r
}
impl Game {
    /// 换键页正等着：下一个键不当操作用，原样放进 `Input::key`
    pub fn asking_key(&self) -> bool {
        self.front.keypage.open && self.front.keypage.wait.is_some()
    }
    /// 字画出来之前换成玩家自己的键名
    pub(super) fn wording(&self, u: &mut Ui) {
        let (keys, mouse) = (self.settings.keys.clone(), !self.free());
        if self.pads.on {
            let (make, full) = (self.pads.make, self.me.held.is_some() || self.rope.holding());
            let far = self.reach.on;
            u.words = Some(std::sync::Arc::new(move |s: &str| super::pad::tell(make, s, !mouse, full, far)));
            return;
        }
        u.words = (keys != Keys::default()).then(|| -> engine::view::render::Words { std::sync::Arc::new(move |s| keys.tell(s, mouse)) });
    }
    /// 检查用：这段话画出来是什么字
    pub fn worded(&self, s: &str) -> String {
        let mut u = Ui::empty();
        self.wording(&mut u);
        u.words.map_or(s.into(), |w| w(s))
    }
    fn rebind(&mut self, k: usize, key: &str) {
        self.front.keypage.wait = None;
        self.front.keypage.note = match cap(key) {
            _ if key == "Escape" => "没有换".into(),
            None => "这个键不能用，换一个试试".into(),
            Some(c) => match self.settings.keys.bind(ACTS[k].0, key) {
                Some(o) => format!("{c} 原来是“{o}”用的，两个对调了"),
                None => format!("“{}”换成了 {c}", ACTS[k].1),
            },
        };
        self.keep_settings();
    }
    pub(super) fn keys_page(&mut self, u: &mut Ui, input: &Input) {
        // 这一页写的就是键名本身，不再换
        u.words = None;
        if let (Some(k), Some(key)) = (self.front.keypage.wait, &input.key) {
            self.rebind(k, key);
        }
        let m = input.mouse / u.scale;
        let over = |x: f32, y: f32, w: f32, h: f32| m.x >= x && m.x < x + w && m.y >= y && m.y < y + h;
        let (bw, bh) = (740.0, 760.0);
        let (x, y) = (u.w() / 2.0 - bw / 2.0, u.h() / 2.0 - bh / 2.0);
        skin::shade(u);
        skin::page(u, x, y, bw, bh, "按键");
        u.label(x + 24.0, y + 60.0, SMALL, DIM, "点一格，再按想用的键。鼠标的键也行，Esc 不换。滚轮、方向键转镜头、F1 到 F11 是固定的");
        for (k, a) in ACTS.iter().enumerate() {
            let (cx, cy) = (x + 24.0 + (k / ROWS) as f32 * 352.0, y + 90.0 + (k % ROWS) as f32 * 37.0);
            let (hot, wait) = (over(cx, cy, 340.0, 34.0), self.front.keypage.wait == Some(k));
            let ink = skin::cell(u, (cx, cy, 340.0, 34.0), hot && self.front.keypage.wait.is_none(), wait);
            u.label(cx + 14.0, cy + 7.0, 17.0, ink, a.1);
            let own = self.settings.keys.0[k] != a.2;
            let t = if wait { "按下新的键".into() } else { self.settings.keys.name(k) };
            let tw = u.width(&t, 17.0);
            u.label(cx + 326.0 - tw, cy + 7.0, 17.0, if wait || own && !hot { GOLD } else { ink }, &t);
            if hot && input.lmb_down && self.front.keypage.wait.is_none() {
                self.front.keypage.wait = Some(k);
                self.front.keypage.note.clear();
            }
        }
        u.label(x + 24.0, y + bh - 108.0, 17.0, GOLD, &self.front.keypage.note);
        let mut chosen = None;
        for (k, (bx, t)) in [(x + 40.0, "全部还原"), (x + bw - 340.0, "返回")].into_iter().enumerate() {
            u.rect(bx - 1.5, y + bh - 69.5, 303.0, 51.0, 10.0, CELL);
            if self.buttons(u, input, bx, y + bh - 68.0, &[t.into()]).is_some() {
                chosen = Some(k);
            }
        }
        match chosen {
            Some(0) => {
                self.settings.keys = Keys::default();
                self.keep_settings();
                (self.front.keypage.wait, self.front.keypage.note) = (None, "都换回原来的键了".into());
            }
            Some(_) => self.front.keypage = Page::default(),
            None => {}
        }
    }
}
