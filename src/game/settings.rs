//! 设置：音量、鼠标灵敏度、画质和难度。写在自己的小文件里，和存档分开，换一局游戏也还在。
use engine::view::audio::Volume;
use engine::view::render::Ui;
use engine::base::math::vec2;

use super::keys::Keys;
use super::lay::{col, item, rest, row, Area};
use super::camera::{ZOOM, ZOOMS};
use super::skin::{self, CELL, DARK, DIM, HOT, INK, SMALL};
use super::{Game, Input};

/// 画质各档的名字，顺序和 main.rs 里的倍率一致
pub const QUALITY: [&str; 4] = ["自动", "高", "中", "低"];

/// 难度只改人和动物，火、水、材料的规则在哪一档都一样
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Ease {
    Easy,
    #[default]
    Normal,
    Hard,
}
impl Ease {
    pub const ALL: [Ease; 3] = [Ease::Easy, Ease::Normal, Ease::Hard];
    pub fn title(self) -> &'static str {
        ["轻松", "普通", "挑战"][self as usize]
    }
    fn about(self) -> &'static str {
        [
            "受伤和爬山费的力气都减半，狼不会来找你，提示更快说到细处",
            "爬山要留意体力，夜里的狼会扑人，举着火它就不敢过来",
            "受伤更重，爬山更累，狼在夜里从更远处找来，火要离得很近才吓得住，提示来得慢",
        ][self as usize]
    }
    /// 攀爬时体力掉得多快
    pub(super) fn tire(self) -> f32 {
        [0.5, 1.0, 1.4][self as usize]
    }
    /// 受伤有多重
    pub(super) fn harm(self) -> f32 {
        [0.5, 1.0, 1.4][self as usize]
    }
    /// 狼夜里从多远找上人，举着火时离多远就逃（米）
    pub(super) fn wolves(self) -> (f32, f32) {
        [(0.0, 13.0), (17.0, 13.0), (26.0, 7.0)][self as usize]
    }
    /// 提示隔多久说得更具体，是平时的几倍
    pub(super) fn patience(self) -> f32 {
        [0.5, 1.0, 2.5][self as usize]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// 音量，0 到 1
    pub music: f32,
    pub sound: f32,
    /// 鼠标灵敏度倍数
    pub sense: f32,
    /// QUALITY 里的第几档
    pub quality: usize,
    pub ease: Ease,
    /// 镜头离人多远（米），游戏里用滚轮调
    pub zoom: f32,
    /// 横着走时镜头自己转到身后
    pub follow: bool,
    /// 鼠标往上推是往下看
    pub invert: bool,
    /// 按一下 Shift 就一直跑，不用按住
    pub toggle_run: bool,
    /// 占满整个屏幕。窗口要和桌面上别的东西一起合成，会时不时少换一次画面
    pub full: bool,
    /// 抗锯齿把前后十来帧叠在一起，走动时树叶和远处的线条不闪；关掉就每帧单独抹平
    pub steady: bool,
    /// 每个动作用哪个键
    pub keys: Keys,
    /// 界面和字放大一档
    pub large: bool,
}
impl Default for Settings {
    fn default() -> Settings {
        Settings { music: 0.7, sound: 1.0, sense: 1.0, quality: 0, ease: Ease::Normal, zoom: ZOOM, follow: true, invert: false, toggle_run: false, full: true, steady: true, keys: Keys::default(), large: false }
    }
}
/// 字号调大一档是几倍；再大设置页就放不下了
const LARGE: f32 = 1.15;
/// 最高的一页有多高
const TALL: f32 = 770.0;

impl Settings {
    /// 界面放大几倍。h 是没放大时屏幕有多高，窗口太矮就少放大一些，免得页面出界
    pub(super) fn grow(&self, h: f32) -> f32 {
        if self.large { (h / TALL).clamp(1.0, LARGE) } else { 1.0 }
    }
    /// 每行一项。看不懂的行跳过，那一项保持默认
    fn read(text: &str) -> Settings {
        let mut s = Settings::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            if let Some(act) = k.trim().strip_prefix("key.") {
                s.keys.read(act, v.trim());
                continue;
            }
            let Some(v) = v.trim().parse::<f32>().ok().filter(|v| v.is_finite()) else { continue };
            match k.trim() {
                "music" => s.music = v.clamp(0.0, 1.0),
                "sound" => s.sound = v.clamp(0.0, 1.0),
                "mouse" => s.sense = v.clamp(SENSE.0, SENSE.1),
                "quality" => s.quality = (v.max(0.0) as usize).min(QUALITY.len() - 1),
                "ease" => s.ease = Ease::ALL[(v.max(0.0) as usize).min(2)],
                "zoom" => s.zoom = v.clamp(ZOOMS.0, ZOOMS.1),
                "follow" => s.follow = v > 0.5,
                "invert" => s.invert = v > 0.5,
                "toggle_run" => s.toggle_run = v > 0.5,
                "full" => s.full = v > 0.5,
                "steady" => s.steady = v > 0.5,
                "large" => s.large = v > 0.5,
                _ => {}
            }
        }
        s
    }
    fn write(&self) -> String {
        let rows = [
            ("music", self.music),
            ("sound", self.sound),
            ("mouse", self.sense),
            ("quality", self.quality as f32),
            ("ease", self.ease as usize as f32),
            ("zoom", self.zoom),
            ("follow", self.follow as u8 as f32),
            ("invert", self.invert as u8 as f32),
            ("toggle_run", self.toggle_run as u8 as f32),
            ("full", self.full as u8 as f32),
            ("steady", self.steady as u8 as f32),
            ("large", self.large as u8 as f32),
        ];
        rows.map(|(k, v)| format!("{k} = {v}\n")).concat() + &self.keys.write()
    }
}
/// 灵敏度的范围
const SENSE: (f32, f32) = (0.2, 4.0);

/// 设置页的状态
#[derive(Default)]
pub(super) struct Page {
    pub open: bool,
    /// 正在拖第几条滑杆
    drag: Option<usize>,
    /// 设置写在哪个文件；没有就不写（测试和截图）
    path: Option<String>,
}

impl Game {
    /// 启动时读一次，以后每次改动都写回这个文件
    pub fn load_settings(&mut self, path: &str) {
        let text = std::fs::read_to_string(path).ok();
        self.settings = Settings::read(text.as_deref().unwrap_or(""));
        if text.is_none() {
            // 以前的版本只记了鼠标灵敏度
            let old = std::path::Path::new(path).with_file_name("mouse.txt");
            if let Ok(s) = std::fs::read_to_string(old) {
                self.settings.sense = Settings::read(&format!("mouse={s}")).sense;
            }
        }
        self.front.page.path = Some(path.into());
        self.apply_settings();
    }
    /// 设置改过以后：立即生效，并写进文件
    pub fn keep_settings(&mut self) {
        self.apply_settings();
        let Some(p) = &self.front.page.path else { return };
        let dir = std::path::Path::new(p).parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = dir.and_then(|_| std::fs::write(p, self.settings.write())) {
            self.say(format!("设置没存成：{}", crate::save::plain(&e)));
        }
    }
    pub(super) fn apply_settings(&mut self) {
        self.audio.volume(Volume { all: 1.0, music: self.settings.music, sound: self.settings.sound });
        let e = self.settings.ease;
        self.me.tire = e.tire();
        self.me.harm = if self.gm.god { 0.0 } else { e.harm() };
        (self.cam.zoom, self.cam.auto) = (self.settings.zoom, self.settings.follow);
        (self.wild.reach, self.wild.dread) = e.wolves();
    }
    /// 加减键调灵敏度
    pub fn tune_mouse(&mut self, by: f32) {
        self.settings.sense = ((self.settings.sense + by) * 10.0).round().clamp(SENSE.0 * 10.0, SENSE.1 * 10.0) / 10.0;
        self.keep_settings();
        self.say(format!("鼠标灵敏度 {:.1}", self.settings.sense));
    }
    /// 换下一档画质
    pub fn next_quality(&mut self) {
        self.settings.quality = (self.settings.quality + 1) % QUALITY.len();
        self.keep_settings();
    }
    pub(super) fn settings_page(&mut self, u: &mut Ui, input: &Input) {
        if self.front.keypage.open {
            return self.keys_page(u, input);
        }
        let m = input.mouse / u.scale;
        let mut new = self.settings.clone();
        let bars = [("音乐音量", new.music, (0.0, 1.0)), ("音效音量", new.sound, (0.0, 1.0)), ("鼠标灵敏度", new.sense, SENSE)];
        let eases = Ease::ALL.map(Ease::title);
        // 几选一。没有说明的，几个选项平分一行
        let picks: [(&str, &[&str], usize, &str); 8] = [
            ("画质", &QUALITY, new.quality, ""),
            ("难度", &eases, new.ease as usize, ""),
            ("镜头跟随", &["自动", "关闭"], !new.follow as usize, "横着走时镜头慢慢转到身后"),
            ("上下转头", &["正常", "反转"], new.invert as usize, "反转后鼠标往上推是往下看"),
            ("奔跑", &["按住", "切换"], new.toggle_run as usize, "切换：按一下 Shift 一直跑，停步为止"),
            ("显示", &["全屏", "窗口"], !new.full as usize, "也可以按 F11 切换"),
            ("抗锯齿", &["多帧", "单帧"], !new.steady as usize, "多帧：走动时树叶和远处不闪"),
            ("界面字号", &["标准", "大"], new.large as usize, "大：字、按钮和图标一起放大"),
        ];
        // 难度的说明按最长的那档留地方，换档时页面不跳
        const TEXT: f32 = 430.0;
        let lines = Ease::ALL.map(|e| super::hud::wrap(u, e.about(), SMALL, TEXT));
        let tall = lines.iter().map(Vec::len).max().unwrap_or(0) as f32 * LINE;

        let bar = |k: usize| row(0.0, vec![item(Part::Name(bars[k].0), 138.0, 36.0), rest(Part::Bar(k), 36.0), item(Part::Value(k), 98.0, 36.0)]);
        let pick = |r: usize| {
            let (name, list, _, about) = picks[r];
            let few = !about.is_empty();
            let mut v = vec![item(Part::Name(name), 130.0, 36.0)];
            v.extend((0..list.len()).map(|k| if few { item(Part::Pick(r, k), 72.0, 36.0) } else { rest(Part::Pick(r, k), 38.0) }));
            if few {
                v.push(rest(Part::About(about), 36.0));
            }
            row(8.0, v)
        };
        let body = vec![
            col(14.0, (0..bars.len()).map(bar).collect()).pad(0.0, 0.0, 4.0),
            pick(0),
            pick(1),
            col(10.0, [row(0.0, vec![rest(Part::Name(""), 0.0), item(Part::Ease, TEXT + 8.0, tall)])].into_iter().chain((2..picks.len()).map(pick)).collect()).pad(0.0, 0.0, 14.0),
        ];
        let foot = vec![item(Part::Go("按键", true), 300.0, 48.0), rest(Part::Name(""), 0.0), item(Part::Go("返回", false), 300.0, 48.0)];
        let (all, parts) = col(14.0, vec![col(14.0, body).pad(0.0, 32.0, 0.0), row(0.0, foot).pad(0.0, 14.0, 0.0)]).pad(82.0, 0.0, 20.0).wide(640.0).place(vec2(u.w(), u.h()));

        skin::shade(u);
        skin::page(u, all.x, all.y, all.w, all.h, "设置");
        if !input.lmb {
            self.front.page.drag = None;
        }
        for (part, a) in parts {
            let hot = a.has(m);
            let hit = hot && input.lmb_down;
            // 一行字上下居中
            let mid = |px: f32| a.y + (a.h - px * 1.2) / 2.0;
            match part {
                Part::Name(s) => {
                    u.label(a.x, mid(18.0), 18.0, INK, s);
                }
                Part::About(s) => {
                    u.label(a.x + 6.0, mid(SMALL), SMALL, DIM, s);
                }
                Part::Ease => {
                    for (k, l) in lines[new.ease as usize].iter().enumerate() {
                        u.label(a.x, a.y + k as f32 * LINE, SMALL, DIM, l);
                    }
                }
                Part::Bar(k) => {
                    let (_, v, (lo, hi)) = bars[k];
                    // 边上宽出一点，拖到头不费劲
                    if input.lmb_down && (Area { x: a.x - 10.0, w: a.w + 20.0, ..a }).has(m) {
                        self.front.page.drag = Some(k);
                    }
                    let held = self.front.page.drag == Some(k);
                    if held {
                        let v = lo + ((m.x - a.x) / a.w).clamp(0.0, 1.0) * (hi - lo);
                        // 音量一格 5%，灵敏度一格 0.1
                        let n = if k < 2 { 20.0 } else { 10.0 };
                        *[&mut new.music, &mut new.sound, &mut new.sense][k] = (v * n).round() / n;
                    }
                    let (on, y) = ((v - lo) / (hi - lo) * a.w, a.y + a.h / 2.0);
                    u.rect(a.x, y - 4.0, a.w, 8.0, 4.0, CELL);
                    u.rect(a.x, y - 4.0, on, 8.0, 4.0, HOT);
                    u.rect(a.x + on - 9.0, y - 9.0, 18.0, 18.0, 9.0, if held { INK } else { HOT });
                }
                Part::Value(k) => {
                    let v = bars[k].1;
                    let s = if k < 2 { format!("{:.0}%", v * 100.0) } else { format!("{v:.1}") };
                    u.label(a.x + 24.0, mid(18.0), 18.0, INK, &s);
                }
                Part::Pick(r, k) => {
                    let (_, list, now, _) = picks[r];
                    let now = k == now;
                    u.rect(a.x, a.y, a.w, a.h, 8.0, if now { HOT } else if hot { [1.0, 1.0, 1.0, 0.28] } else { CELL });
                    let w = u.width(list[k], 18.0);
                    u.label(a.x + (a.w - w) / 2.0, mid(18.0), 18.0, if now { DARK } else { INK }, list[k]);
                    if hit {
                        match r {
                            0 => new.quality = k,
                            1 => new.ease = Ease::ALL[k],
                            2 => new.follow = k == 0,
                            3 => new.invert = k == 1,
                            4 => new.toggle_run = k == 1,
                            5 => new.full = k == 0,
                            6 => new.steady = k == 0,
                            _ => new.large = k == 1,
                        }
                    }
                }
                Part::Go(name, keys) => {
                    u.rect(a.x - 1.5, a.y - 1.5, a.w + 3.0, a.h + 3.0, 10.0, CELL);
                    if self.buttons(u, input, a.x, a.y, &[name.into()]).is_some() {
                        (self.front.keypage.open, self.front.page.open) = (keys, keys);
                    }
                }
            }
        }
        if new != self.settings {
            self.settings = new;
            self.keep_settings();
        }
    }
}
/// 设置页上的一样东西
enum Part {
    Name(&'static str),
    About(&'static str),
    /// 选中的难度改了什么
    Ease,
    /// 第几条滑杆，和它的数
    Bar(usize),
    Value(usize),
    /// 第几行的第几个选项
    Pick(usize, usize),
    /// 底下的按钮；真是去按键页，假是返回
    Go(&'static str, bool),
}
/// 小字一行多高
const LINE: f32 = 22.0;
