//! 设置：音量、鼠标灵敏度、画质和难度。写在自己的小文件里，和存档分开，换一局游戏也还在。
use engine::view::audio::Volume;
use engine::view::render::Ui;

use super::keys::Keys;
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
        self.page.path = Some(path.into());
        self.apply_settings();
    }
    /// 设置改过以后：立即生效，并写进文件
    pub fn keep_settings(&mut self) {
        self.apply_settings();
        let Some(p) = &self.page.path else { return };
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
        if self.keypage.open {
            return self.keys_page(u, input);
        }
        let m = input.mouse / u.scale;
        let over = |x: f32, y: f32, w: f32, h: f32| m.x >= x && m.x < x + w && m.y >= y && m.y < y + h;
        let (bw, bh) = (640.0, 756.0);
        let (x, y) = (u.w() / 2.0 - bw / 2.0, u.h() / 2.0 - bh / 2.0);
        skin::shade(u);
        skin::page(u, x, y, bw, bh, "设置");
        let (cx, cw) = (x + 170.0, 340.0);
        let mut new = self.settings.clone();

        // ── 滑杆 ──
        let bars = [("音乐音量", new.music, (0.0, 1.0)), ("音效音量", new.sound, (0.0, 1.0)), ("鼠标灵敏度", new.sense, SENSE)];
        if !input.lmb {
            self.page.drag = None;
        }
        for (k, (name, v, (lo, hi))) in bars.into_iter().enumerate() {
            let ry = y + 82.0 + k as f32 * 50.0;
            if input.lmb_down && over(cx - 10.0, ry - 6.0, cw + 20.0, 36.0) {
                self.page.drag = Some(k);
            }
            let held = self.page.drag == Some(k);
            let v = if held { lo + ((m.x - cx) / cw).clamp(0.0, 1.0) * (hi - lo) } else { v };
            // 音量一格 5%，灵敏度一格 0.1
            let v = if k < 2 { (v * 20.0).round() / 20.0 } else { (v * 10.0).round() / 10.0 };
            if held {
                *[&mut new.music, &mut new.sound, &mut new.sense][k] = v;
            }
            let on = (v - lo) / (hi - lo) * cw;
            let shown = if k < 2 { format!("{:.0}%", v * 100.0) } else { format!("{v:.1}") };
            u.label(x + 32.0, ry, 18.0, INK, name);
            u.rect(cx, ry + 8.0, cw, 8.0, 4.0, CELL);
            u.rect(cx, ry + 8.0, on, 8.0, 4.0, HOT);
            u.rect(cx + on - 9.0, ry + 3.0, 18.0, 18.0, 9.0, if held { INK } else { HOT });
            u.label(cx + cw + 24.0, ry, 18.0, INK, &shown);
        }

        // ── 几选一 ──
        let eases = Ease::ALL.map(Ease::title);
        let rows: [(&str, &[&str], usize); 2] = [("画质", &QUALITY, new.quality), ("难度", &eases, new.ease as usize)];
        for (r, (name, list, now)) in rows.into_iter().enumerate() {
            let ry = y + 236.0 + r as f32 * 52.0;
            u.label(x + 32.0, ry + 9.0, 18.0, INK, name);
            let w = 420.0 / list.len() as f32;
            for (k, t) in list.iter().enumerate() {
                let bx = cx + k as f32 * w;
                let hot = over(bx, ry, w - 8.0, 38.0);
                let c = if k == now { HOT } else if hot { [1.0, 1.0, 1.0, 0.28] } else { CELL };
                u.rect(bx, ry, w - 8.0, 38.0, 8.0, c);
                let tw = u.width(t, 18.0);
                u.label(bx + (w - 8.0 - tw) / 2.0, ry + 9.0, 18.0, if k == now { DARK } else { INK }, t);
                if hot && input.lmb_down {
                    if r == 0 { new.quality = k } else { new.ease = Ease::ALL[k] }
                }
            }
        }
        // ── 开和关 ──
        let rows = [
            ("镜头跟随", ["自动", "关闭"], !new.follow, "横着走时镜头慢慢转到身后"),
            ("上下转头", ["正常", "反转"], new.invert, "反转后鼠标往上推是往下看"),
            ("奔跑", ["按住", "切换"], new.toggle_run, "切换：按一下 Shift 一直跑，停步为止"),
            ("显示", ["全屏", "窗口"], !new.full, "也可以按 F11 切换"),
            ("抗锯齿", ["多帧", "单帧"], !new.steady, "多帧：走动时树叶和远处不闪"),
            ("界面字号", ["标准", "大"], new.large, "大：字、按钮和图标一起放大"),
        ];
        for (r, (name, list, second, about)) in rows.into_iter().enumerate() {
            let ry = y + 394.0 + r as f32 * 46.0;
            u.label(x + 32.0, ry + 8.0, 18.0, INK, name);
            for (k, t) in list.into_iter().enumerate() {
                let bx = cx + k as f32 * 78.0;
                let (now, hot) = ((k == 1) == second, over(bx, ry, 72.0, 36.0));
                u.rect(bx, ry, 72.0, 36.0, 8.0, if now { HOT } else if hot { [1.0, 1.0, 1.0, 0.28] } else { CELL });
                let tw = u.width(t, 17.0);
                u.label(bx + (72.0 - tw) / 2.0, ry + 8.0, 17.0, if now { DARK } else { INK }, t);
                if hot && input.lmb_down {
                    match r {
                        0 => new.follow = k == 0,
                        1 => new.invert = k == 1,
                        2 => new.toggle_run = k == 1,
                        3 => new.full = k == 0,
                        4 => new.steady = k == 0,
                        _ => new.large = k == 1,
                    }
                }
            }
            u.label(cx + 168.0, ry + 10.0, SMALL, DIM, about);
        }
        for (k, l) in super::hud::wrap(u, new.ease.about(), 15.0, 412.0).iter().enumerate() {
            u.label(cx, y + 340.0 + k as f32 * 22.0, 15.0, DIM, l);
        }

        if new != self.settings {
            self.settings = new;
            self.keep_settings();
        }
        for (bx, t, keys) in [(x + 14.0, "按键", true), (x + bw - 314.0, "返回", false)] {
            u.rect(bx - 1.5, y + bh - 69.5, 303.0, 51.0, 10.0, CELL);
            if self.buttons(u, input, bx, y + bh - 68.0, &[t.into()]).is_some() {
                (self.keypage.open, self.page.open) = (keys, keys);
            }
        }
    }
}
