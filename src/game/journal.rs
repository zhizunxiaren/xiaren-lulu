//! 见闻本：世界里发生过什么、玩家见到了，就记一条。没有别的配方书。
//! 不另外存档：记没记过，就看 `happened` 里有没有那件事。
use engine::content::lang::Def;
use engine::view::render::Ui;

use super::cues::Cue;
use super::hud::wrap;
use super::{Game, Mode};

/// 一页放几条
const ROWS: usize = 7;

impl Game {
    fn seen(&self, d: &Def) -> bool {
        d.str("on").split(',').any(|w| self.sim.happened.contains(w.trim()))
    }
    /// 记下了几条
    pub fn noted(&self) -> Vec<String> {
        self.sim.pg.defs("note").filter(|d| self.seen(d)).map(|d| d.name.clone()).collect()
    }
    /// 刚见到新的就说一声。读档进来的旧见闻不再说
    pub(super) fn note_down(&mut self) {
        if self.mode != Mode::Island {
            return;
        }
        let n = self.sim.happened.len();
        if self.told.as_ref().is_some_and(|t| t.0 == n) {
            return;
        }
        let now = self.noted();
        let old = self.told.replace((n, now.clone()));
        let Some((_, old)) = old else { return };
        let pg = self.sim.pg.clone();
        for name in now.iter().filter(|x| !old.contains(x)) {
            let Some(d) = pg.def("note", name) else { continue };
            self.say(format!("见闻本记下一条：{}（按 N 看）", d.title));
            self.cue(Cue::Done);
        }
    }
    pub(super) fn journal_page(&mut self, u: &mut Ui, wheel: f32, lmb: bool) {
        let pg = self.sim.pg.clone();
        let all: Vec<&Def> = pg.defs("note").collect();
        let known: Vec<&Def> = all.iter().copied().filter(|d| self.seen(d)).collect();
        let pages = known.len().div_ceil(ROWS).max(1);
        if lmb || wheel < 0.0 {
            self.leaf += 1;
        } else if wheel > 0.0 {
            self.leaf += pages - 1;
        }
        self.leaf %= pages;
        let (bw, bh) = (720.0, ROWS as f32 * 74.0 + 108.0);
        let (x, y) = (u.w() / 2.0 - bw / 2.0, u.h() / 2.0 - bh / 2.0 - 10.0);
        let (gold, ink, dim) = ([0.98, 0.76, 0.36, 1.0], [0.96, 0.95, 0.92, 1.0], [0.78, 0.78, 0.75, 1.0]);
        u.rect(x, y, bw, bh, 14.0, [0.05, 0.055, 0.065, 0.92]);
        u.label(x + 26.0, y + 18.0, 22.0, gold, "见闻本");
        let s = format!("{} / {}", known.len(), all.len());
        let tw = u.width(&s, 16.0);
        u.label(x + bw - tw - 26.0, y + 23.0, 16.0, ink, &s);
        if known.is_empty() {
            u.label(x + 26.0, y + 72.0, 16.0, dim, "还是空的。烧一烧、浇一浇、绑一绑，见到什么就记下什么");
        }
        for (k, d) in known.iter().skip(self.leaf * ROWS).take(ROWS).enumerate() {
            let y = y + 62.0 + k as f32 * 74.0;
            u.rect(x + 18.0, y, bw - 36.0, 68.0, 8.0, [1.0, 1.0, 1.0, 0.07]);
            u.label(x + 32.0, y + 9.0, 17.0, gold, &d.title);
            for (j, l) in wrap(u, d.str("text"), 15.0, bw - 230.0).iter().take(3).enumerate() {
                u.label(x + 190.0, y + 8.0 + j as f32 * 19.0, 15.0, ink, l);
            }
        }
        let foot = if pages > 1 { format!("第 {} 页，共 {pages} 页，滚轮翻页　N 或 Esc 合上", self.leaf + 1) } else { "N 或 Esc 合上".into() };
        u.label(x + 26.0, y + bh - 32.0, 14.0, dim, &foot);
    }
}
