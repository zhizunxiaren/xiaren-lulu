//! 界面的绘制列表和文字图集。
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};

use bytemuck::{Pod, Zeroable};

use super::ATLAS;
use crate::base::math::*;
use crate::view::icon;
use crate::world::stream::Ghost;

/// 图标图集每边放几张
pub(super) const TRAY: u32 = 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct UiInst {
    pub r: [f32; 4],
    pub uv: [f32; 4],
    pub c: [f32; 4],
    pub k: [f32; 4],
}
struct Glyph {
    uv: [f32; 4],
    size: Vec2,
    off: Vec2,
    adv: f32,
}
pub struct Text {
    fonts: Vec<fontdue::Font>,
    glyphs: HashMap<(char, u32), Glyph>,
    cur: (u32, u32, u32),
    /// 新画好的字，等着传进图集：x、y、宽、高、像素
    pub(super) uploads: Vec<(u32, u32, u32, u32, Vec<u8>)>,
}
impl Text {
    pub fn new() -> Text {
        let mut fonts = vec![];
        let mut add = |b: &[u8]| {
            if let Ok(f) = fontdue::Font::from_bytes(b, fontdue::FontSettings { scale: 40.0, ..Default::default() }) {
                fonts.push(f);
            }
        };
        add(include_bytes!("../../../assets/font.otf"));
        // 自己改内容用到了内置字体没有的字时，借用系统字体
        for p in ["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"] {
            if let Ok(b) = std::fs::read(p) {
                add(&b);
                break;
            }
        }
        Text { fonts, glyphs: HashMap::new(), cur: (1, 1, 0), uploads: vec![] }
    }
    fn glyph(&mut self, c: char, px: u32) -> &Glyph {
        if !self.glyphs.contains_key(&(c, px)) {
            let f = self.fonts.iter().find(|f| f.lookup_glyph_index(c) != 0).unwrap_or(&self.fonts[0]);
            let (m, b) = f.rasterize(c, px as f32);
            let (w, h) = (m.width as u32, m.height as u32);
            if self.cur.0 + w + 1 >= ATLAS {
                self.cur = (1, self.cur.1 + self.cur.2 + 1, 0);
            }
            let (x, y) = (self.cur.0, self.cur.1.min(ATLAS - h - 1));
            self.cur.0 += w + 1;
            self.cur.2 = self.cur.2.max(h);
            if w > 0 {
                self.uploads.push((x, y, w, h, b));
            }
            let k = ATLAS as f32;
            let g = Glyph {
                uv: [x as f32 / k, y as f32 / k, (x + w) as f32 / k, (y + h) as f32 / k],
                size: vec2(w as f32, h as f32),
                off: vec2(m.xmin as f32, -(m.ymin as f32) - h as f32),
                adv: m.advance_width,
            };
            self.glyphs.insert((c, px), g);
        }
        &self.glyphs[&(c, px)]
    }
    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        s.chars().map(|c| self.glyph(c, px.round() as u32).adv).sum()
    }
}
/// 画好的图标。放不下时换掉最久没用的
#[derive(Default)]
pub struct Icons {
    /// 外形的指纹、上次用到是第几次
    have: Vec<(u64, u64)>,
    clock: u64,
    /// 正在另一个线程里画的一张。画一张要几毫秒，不占画面的时间
    busy: Option<(u64, Receiver<Vec<u8>>)>,
    /// 等着传进图集：第几格、像素
    pub(super) uploads: Vec<(u32, Vec<u8>)>,
}
/// 外形一样，图标就一样
fn key(all: &[Ghost]) -> u64 {
    let mut key = 0xcbf29ce484222325u64;
    let mut add = |v: u32| key = (key ^ v as u64).wrapping_mul(0x100000001b3).rotate_left(23);
    for g in all {
        for v in [g.pos, g.size, Vec3::from_array(g.color), vec3(g.taper, g.char, 0.0)] {
            v.to_array().iter().for_each(|x| add(x.to_bits()));
        }
        g.rot.to_array().iter().for_each(|x| add(x.to_bits()));
        add(g.kind as u32 | g.look << 8);
    }
    key
}
impl Icons {
    /// 还有图标没画好（截图时等一等再拍）
    pub fn waiting(&self) -> bool {
        self.busy.is_some()
    }
    /// 在第几格。还没画好就先没有，过几帧再来
    fn find(&mut self, all: &[Ghost]) -> Option<usize> {
        if let Some((k, d)) = self.busy.as_ref().and_then(|b| Some((b.0, b.1.try_recv().ok()?))) {
            self.busy = None;
            let i = if self.have.len() < (TRAY * TRAY) as usize {
                self.have.push((0, 0));
                self.have.len() - 1
            } else {
                (0..self.have.len()).min_by_key(|i| self.have[*i].1)?
            };
            self.have[i] = (k, self.clock);
            self.uploads.push((i as u32, d));
        }
        self.clock += 1;
        let key = key(all);
        if let Some(i) = self.have.iter().position(|h| h.0 == key) {
            self.have[i].1 = self.clock;
            return Some(i);
        }
        if self.busy.is_none() {
            let (to, from) = channel();
            let all = all.to_vec();
            let job = move || to.send(icon::paint(&all)).unwrap_or(());
            // 开不了线程就当场画
            if std::thread::Builder::new().name("icon".into()).spawn(job.clone()).is_err() {
                job();
            }
            self.busy = Some((key, from));
        }
        None
    }
}
/// 界面绘制列表
/// 画字之前改写它，例如把键名换成玩家自己的
pub type Words = std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>;
pub struct Ui {
    pub q: Vec<UiInst>,
    pub text: Text,
    pub icons: Icons,
    pub size: Vec2,
    pub scale: f32,
    pub words: Option<Words>,
}
impl Ui {
    /// 绘制期间临时占位，避免重复载入字体
    pub fn empty() -> Ui {
        Ui {
            q: vec![],
            text: Text { fonts: vec![], glyphs: HashMap::new(), cur: (1, 1, 0), uploads: vec![] },
            icons: Icons::default(),
            size: Vec2::ONE,
            scale: 1.0,
            words: None,
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
        let s = self.scale;
        self.q.push(UiInst { r: [x * s, y * s, w * s, h * s], uv: [0.0; 4], c, k: [r * s, 0.0, 0.0, 0.0] });
    }
    /// 一件东西的小图标，边长 w。外形取自 `Pocketed::ghosts`，画过的会记住
    pub fn icon(&mut self, x: f32, y: f32, w: f32, all: &[Ghost]) {
        let Some(i) = self.icons.find(all) else { return };
        let (s, k) = (self.scale, 1.0 / TRAY as f32);
        let (u, v) = ((i as u32 % TRAY) as f32 * k, (i as u32 / TRAY) as f32 * k);
        self.q.push(UiInst { r: [x * s, y * s, w * s, w * s], uv: [u, v, u + k, v + k], c: [1.0; 4], k: [0.0, 2.0, 0.0, 0.0] });
    }
    pub fn label(&mut self, x: f32, y: f32, px: f32, c: [f32; 4], s: &str) -> f32 {
        let new = self.words.as_ref().map(|w| w(s));
        let s = new.as_deref().unwrap_or(s);
        let k = self.scale;
        let size = (px * k).round();
        let mut cx = (x * k).round();
        let by = (y * k + size * 0.88).round();
        for ch in s.chars() {
            let g = self.text.glyph(ch, size as u32);
            if g.size.x > 0.0 {
                let p = vec2(cx, by) + g.off;
                let r = [p.x.round(), p.y.round(), g.size.x, g.size.y];
                self.q.push(UiInst { r, uv: g.uv, c, k: [0.0, 1.0, 0.0, 0.0] });
            }
            cx += g.adv;
        }
        cx / k - x
    }
    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        let new = self.words.as_ref().map(|w| w(s));
        let s = new.as_deref().unwrap_or(s);
        let k = self.scale;
        self.text.width(s, px * k) / k
    }
    pub fn w(&self) -> f32 {
        self.size.x / self.scale
    }
    pub fn h(&self) -> f32 {
        self.size.y / self.scale
    }
}
