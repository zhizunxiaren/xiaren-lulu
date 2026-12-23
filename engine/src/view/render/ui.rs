//! 界面的绘制列表和文字图集。
use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

use super::ATLAS;
use crate::base::math::*;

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
    pub(super) fn new() -> Text {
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
/// 界面绘制列表
pub struct Ui {
    pub q: Vec<UiInst>,
    pub text: Text,
    pub size: Vec2,
    pub scale: f32,
}
impl Ui {
    /// 绘制期间临时占位，避免重复载入字体
    pub fn empty() -> Ui {
        Ui {
            q: vec![],
            text: Text { fonts: vec![], glyphs: HashMap::new(), cur: (1, 1, 0), uploads: vec![] },
            size: Vec2::ONE,
            scale: 1.0,
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
        let s = self.scale;
        self.q.push(UiInst { r: [x * s, y * s, w * s, h * s], uv: [0.0; 4], c, k: [r * s, 0.0, 0.0, 0.0] });
    }
    pub fn label(&mut self, x: f32, y: f32, px: f32, c: [f32; 4], s: &str) -> f32 {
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
