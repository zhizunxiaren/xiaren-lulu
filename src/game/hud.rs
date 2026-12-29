//! 界面：准星、工具栏、任务、对话、菜单。只读取游戏状态，点击菜单时才改动它。
use super::skin::{self, Mark, DARK, DIM, GOLD, HOT, INK, PLATE, SKY, SMALL};
use super::film::PAGE;
use super::{craft, film, keys, Game, Goal, Input, Mode, TOOLS};
use engine::base::math::*;
use engine::view::render::Ui;
use crate::story::Stage;

/// 后台建世界时按钮上的字
const LOADING: &str = "正在载入…";
const WRONG: &str = "content 里的文件有错，先不用它，世界照旧。改好保存就会更新";

impl Game {
    pub fn ui(&mut self, u: &mut Ui, input: &Input) {
        u.q.clear();
        self.wording(u);
        // 字号调大一档就是整个界面一起放大，排版还是原来的
        let base = u.scale;
        u.scale = base * self.settings.grow(u.h());
        self.screen(u, input);
        self.gm_mark(u);
        // GM 控制台本来就占满一屏，不跟着放大
        u.scale = base;
        if self.mode != Mode::Title {
            self.gm_page(u, input);
        }
        u.words = None;
    }
    fn screen(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        if self.mode == Mode::Title {
            return self.title(u, input);
        }
        if !self.front.hud {
            return;
        }
        let story = self.mode == Mode::Island;
        if self.cine().is_some() {
            self.frame_bars(u);
            return self.over(u, input);
        }
        // 开着一页时，准星、工具栏、提示这些先收起来，不和页面叠在一起
        let busy = self.busy();
        if story && !busy {
            self.signs(u);
        }
        if self.story.talk.is_some() {
            self.dialogue(u);
            return self.over(u, input);
        }
        if self.cam.shot.is_some() {
            self.chapter(u);
            return self.over(u, input);
        }
        if busy {
            // 开 GM 面板时任务框留着，跳任务时看得见跳到了哪
            if self.gm.open && story {
                self.journal(u);
            }
            self.news(u);
            self.over(u, input);
            return self.wrong(u);
        }
        // 准星
        if !self.front.busy() {
            u.rect(w / 2.0 - 3.0, h / 2.0 - 3.0, 6.0, 6.0, 3.0, [0.0, 0.0, 0.0, 0.45]);
            u.rect(w / 2.0 - 2.0, h / 2.0 - 2.0, 4.0, 4.0, 2.0, [1.0, 1.0, 1.0, 0.9]);
        }
        // 工具栏
        let bw = 74.0;
        let own: Vec<usize> = (0..TOOLS.len()).filter(|i| self.story.tools[*i]).collect();
        let x0 = w / 2.0 - bw * own.len() as f32 / 2.0;
        let y0 = h - 66.0;
        for (k, i) in own.iter().copied().enumerate() {
            let t = TOOLS[i];
            let x = x0 + k as f32 * bw;
            let on = i == self.me.tool;
            u.rect(x + 3.0, y0, bw - 6.0, 46.0, 8.0, if on { HOT } else { PLATE });
            let c = if on { DARK } else { INK };
            let tw = u.width(t.0, 19.0);
            u.label(x + bw / 2.0 - tw / 2.0 + 5.0, y0 + 13.0, 19.0, c, t.0);
            let key = self.settings.keys.tool(i);
            keys::plain(u, |u| u.label(x + 9.0, y0 + 4.0, 13.0, if on { c } else { DIM }, &key));
        }
        let mut tip = TOOLS[self.me.tool].1.to_string();
        if self.me.tool == 1 && self.me.soil > 0.05 {
            tip = format!("{tip}　背着 {:.1} 方土", self.me.soil);
        }
        if self.me.held.is_some() {
            let full = self.me.held.as_ref().and_then(|h| self.pan(h.part)).is_some_and(|j| self.sim.parts[j].mix.as_ref().is_some_and(|x| x.mass() > 0.05));
            let dust = self.me.held.as_ref().is_some_and(|h| self.sim.powdery(h.part));
            tip = format!("左键放下　{}　F 收进背包　滚轮推远收近", if full { "右键倒出来" } else if dust { "右键撒一把" } else { "右键扔出" });
        }
        if let Some(h) = self.me.held.as_ref().and_then(|h| h.wield) {
            tip = format!("左键挥动，按住连着挥　右键扔出　E 放下　F 收进背包　{}", craft::feel(&h));
        }
        if let Some(s) = self.sail_keys().or(self.line_keys()) {
            tip = s.into();
        }
        if self.me.climb {
            tip = "W A S D 上下左右爬　空格 往上蹿　S 加空格 蹬开往后跳　E 松手".into();
        }
        if self.me.tool == 6 {
            tip = format!("{}　{}", self.front.placeable[self.front.place].1, tip);
        }
        if let (Some(s), true) = (self.rope_tip(), self.rope.holding()) {
            tip = s;
        }
        if let Some(s) = self.reach_keys() {
            tip = s;
        }
        self.shadow_text(u, y0 - 28.0, 16.0, INK, &tip);
        // 体力：用掉一些才显示
        if self.me.breath < 0.995 {
            let left = self.me.breath.max(0.0);
            // 快满时淡掉，快用完时变红
            let on = ((0.995 - left) / 0.03).clamp(0.0, 1.0);
            let c = if left < 0.25 { [0.90, 0.34, 0.22, on] } else { [0.62, 0.82, 0.42, on] };
            let plate = [PLATE[0], PLATE[1], PLATE[2], PLATE[3] * on];
            match self.beside(u).filter(|_| self.cam.third) {
                // 立在人右边的一小条，跟着人走
                Some(p) => {
                    let (bw, bh) = (7.0, 64.0);
                    u.rect(p.x - 2.0, p.y - bh / 2.0 - 2.0, bw + 4.0, bh + 4.0, 5.5, plate);
                    u.rect(p.x, p.y + bh / 2.0 - bh * left, bw, bh * left, 3.5, c);
                }
                None => {
                    let (bw, y) = (180.0, y0 - 42.0);
                    u.rect(w / 2.0 - bw / 2.0 - 2.0, y - 2.0, bw + 4.0, 10.0, 5.0, plate);
                    u.rect(w / 2.0 - bw / 2.0, y, bw * left, 6.0, 3.0, c);
                }
            }
        }
        if !story && self.time < 25.0 && self.me.line.is_none() && self.me.wing().is_none() && !self.front.help && !self.front.menu {
            self.shadow_text(u, y0 - 66.0, 18.0, GOLD, "W A S D 走动　鼠标转头　左键拿东西　数字键换工具　F1 看全部操作");
        }
        // 现在该做什么：放在画面上方，不挡人物
        if story && !self.front.help && !self.front.menu && !self.guide().is_empty() {
            // 太长就折行，两行差不多长；左上角留给任务栏
            let (px, room) = (21.0, (w - 680.0).max(420.0));
            let rows = (u.width(self.guide(), px) / room).ceil().max(1.0);
            let max = (u.width(self.guide(), px) / rows + px).min(room);
            for (k, l) in wrap(u, self.guide(), px, max).iter().enumerate() {
                self.shadow_text(u, 26.0 + k as f32 * (px + 11.0), px, GOLD, l);
            }
        }
        if story {
            self.journal(u);
        } else {
            self.trials(u);
        }
        // 能说话的人
        if let Some(k) = self.facing().filter(|_| !self.front.menu && !self.front.paused) {
            let s = format!("E　和{}说话", self.people.npcs[k].title);
            self.shadow_text(u, h * 0.62, 18.0, GOLD, &s);
        }
        // 身上怎么样了
        self.plight(u, y0 - 74.0);
        let rope = if self.front.busy() || self.front.paused { None } else { self.line_tip().or(self.rope_tip().filter(|_| self.me.line.is_none())) };
        if let (Some(s), false) = (&rope, self.rope.holding()) {
            self.shadow_text(u, h * 0.62, 17.0, GOLD, s);
        }
        if let (Some((s, warn)), false) = (self.sail_note().or(self.line_note()), self.front.busy() || self.front.paused) {
            self.shadow_text(u, y0 - 56.0, 18.0, GOLD, &s);
            if let Some(l) = warn {
                self.shadow_text(u, h * 0.62, 21.0, HOT, l);
            }
        }
        // 眼前物体
        if !self.front.busy() && self.me.held.is_none() && self.reached().is_none() {
            if let Some(a) = self.pointed(if self.reach.on { self.feel.hand.reach } else { 6.0 }) {
                let v = match a.part {
                    Some(p) => self.sim.describe(p),
                    None => self.ground_info(a.at),
                };
                // 够得着又搬得动的东西，说明怎么拿
                let hand = |p: usize| self.me.tool == 0 && !self.reach.on && !self.sim.is_fixed(p) && self.sim.body_mass(p) <= 900.0 && a.at.distance(self.me.eye()) < 4.4;
                if let (Some(_), Some(n), None, None) = (a.part.filter(|p| hand(*p)), v.first(), self.facing(), &rope) {
                    self.shadow_text(u, h * 0.62, 17.0, INK, &format!("左键　拿起{}　F 收进背包　X 隔空抓", n.split('　').next().unwrap_or(n)));
                }
                let mut lines = vec![];
                for l in &v {
                    lines.extend(wrap(u, l, 15.0, 300.0));
                }
                let bw = lines.iter().map(|l| u.width(l, 15.0)).fold(0.0, f32::max) + 28.0;
                let (x, y) = (w - bw - 18.0, h / 2.0 - lines.len() as f32 * 11.5 - 10.0);
                u.rect(x, y, bw, lines.len() as f32 * 23.0 + 18.0, 10.0, PLATE);
                for (k, l) in lines.iter().enumerate() {
                    u.label(x + 14.0, y + 9.0 + k as f32 * 23.0, 15.0, if k == 0 { GOLD } else { INK }, l);
                }
            }
        }
        self.news(u);
        let r = format!("{}　F1 帮助", self.front.stats);
        let tw = u.width(&r, SMALL);
        u.rect(w - tw - 40.0, 18.0, tw + 22.0, 27.0, 7.0, PLATE);
        u.label(w - tw - 29.0, 23.0, SMALL, DIM, &r);
        if let Some((t, age)) = self.front.cheer.clone() {
            let a = (age * 4.0).min(1.0) * (4.0 - age).min(1.0);
            let tw = u.width(&t, 28.0);
            u.rect(w / 2.0 - tw / 2.0 - 30.0, h * 0.18, tw + 60.0, 58.0, 12.0, [0.05, 0.055, 0.065, 0.78 * a]);
            u.label(w / 2.0 - tw / 2.0, h * 0.18 + 14.0, 28.0, [GOLD[0], GOLD[1], GOLD[2], a], &t);
        }
        self.over(u, input);
        if !self.front.notice.is_empty() {
            let n = self.front.notice.clone();
            self.shadow_text(u, h * 0.11, 18.0, GOLD, &n);
        }
        self.wrong(u);
    }
    /// 有一页开着
    fn busy(&self) -> bool {
        self.front.open() || self.front.help || self.front.page.open || self.gm.open
    }
    /// 左下角：刚发生了什么
    fn news(&self, u: &mut Ui) {
        // 飞着、吊着的时候，中间那几行又宽又高：往上让一截。长句折行，不伸到画面正中去
        let busy = self.sail_note().is_some() || self.line_note().is_some();
        let mut y = u.h() - if busy { 176.0 } else { 128.0 };
        let room = (u.w() / 2.0 - 210.0).max(260.0);
        for (k, t) in self.front.toasts.iter().rev().enumerate() {
            let a = ((6.0 - t.age) / 1.0).min(1.0) * (1.0 - k as f32 * 0.13);
            let s = if t.n > 1 { format!("{} ×{}", t.text, t.n) } else { t.text.clone() };
            let rows = wrap(u, &s, 16.0, room);
            let tw = rows.iter().map(|l| u.width(l, 16.0)).fold(0.0, f32::max);
            let tall = (rows.len() as f32 - 1.0) * 22.0;
            y -= tall;
            u.rect(18.0, y - 5.0, tw + 24.0, 27.0 + tall, 7.0, [0.05, 0.055, 0.065, 0.55 * a]);
            for (n, l) in rows.iter().enumerate() {
                u.label(30.0, y - 1.0 + n as f32 * 22.0, 16.0, [INK[0], INK[1], INK[2], a], l);
            }
            y -= 30.0;
        }
    }
    /// content 写错了，盖在最上面说
    fn wrong(&self, u: &mut Ui) {
        let w = u.w();
        let wrongs = self.wrongs();
        if !wrongs.is_empty() {
            let n = wrongs.len().min(8);
            u.rect(w / 2.0 - 380.0, 90.0, 760.0, 70.0 + n as f32 * 23.0, 12.0, [0.20, 0.05, 0.04, 0.92]);
            u.label(w / 2.0 - 356.0, 104.0, 18.0, GOLD, WRONG);
            for (k, e) in wrongs.iter().take(n).enumerate() {
                u.label(w / 2.0 - 356.0, 138.0 + k as f32 * 23.0, 15.0, INK, e);
            }
        }
    }
    /// 实验清单
    fn trials(&self, u: &mut Ui) {
        let pg = self.sim.pg.clone();
        let n = pg.defs("experiment").count();
        let (px, py) = (18.0, 18.0);
        u.rect(px, py, 226.0, 42.0 + n as f32 * 25.0, 10.0, PLATE);
        u.label(px + 14.0, py + 10.0, 16.0, GOLD, &format!("实验　{} / {}", self.done.len(), n));
        for (k, e) in pg.defs("experiment").enumerate() {
            let y = py + 38.0 + k as f32 * 25.0;
            let ok = self.done.contains(&e.name);
            if !ok {
                u.rect(px + 14.0, y + 4.0, 12.0, 12.0, 6.0, [1.0, 1.0, 1.0, 0.22]);
            }
            if ok {
                // 做完的打个勾
                u.label(px + 13.0, y, 15.0, [0.62, 0.92, 0.56, 1.0], "✓");
            }
            u.label(px + 34.0, y, 15.0, if ok { DIM } else { INK }, &e.title);
        }
        // 没做完的第一个实验给出做法
        let next = pg.defs("experiment").find(|e| !self.done.contains(&e.name));
        if let Some(e) = next {
            let lines = wrap(u, e.str("hint"), 15.0, 198.0);
            let y = py + 52.0 + n as f32 * 25.0;
            u.rect(px, y, 226.0, 38.0 + lines.len() as f32 * 21.0, 10.0, PLATE);
            u.label(px + 14.0, y + 9.0, 15.0, GOLD, &e.title);
            for (k, l) in lines.iter().enumerate() {
                u.label(px + 14.0, y + 31.0 + k as f32 * 21.0, 15.0, INK, l);
            }
        }
    }
    /// 身上的状况，有事才显示。湿着不碍事，只有又湿又冷时才提
    fn plight(&self, u: &mut Ui, y: f32) {
        let b = &self.me.state;
        let all = [
            (b.hurt + 0.1, "受伤", if b.hurt > 0.7 { [0.95, 0.30, 0.24, 1.0] } else { [0.92, 0.62, 0.52, 1.0] }),
            (b.burn, "着火", [0.95, 0.42, 0.16, 1.0]),
            (if b.shock > 0.0 { 1.0 } else { 0.0 }, "触电", [0.98, 0.88, 0.36, 1.0]),
            (b.cold, "发冷", [0.62, 0.84, 0.98, 1.0]),
            (b.choke, "呛烟", [0.80, 0.78, 0.72, 1.0]),
            (if b.cold > 0.15 { b.wet } else { 0.0 }, "湿透", [0.45, 0.68, 0.95, 1.0]),
        ];
        let on: Vec<_> = all.into_iter().filter(|a| a.0 > 0.2).collect();
        let mut x = u.w() / 2.0 - on.len() as f32 * 39.0 + 3.0;
        for (v, name, c) in on {
            u.rect(x, y, 72.0, 24.0, 7.0, PLATE);
            u.rect(x + 7.0, y + 19.0, 58.0 * v.min(1.0), 2.5, 1.2, c);
            u.label(x + 21.0, y + 2.0, 14.5, c, name);
            x += 78.0;
        }
    }
    /// 盖在最上面的菜单
    fn over(&mut self, u: &mut Ui, input: &Input) {
        let dark = self.front.veil.max(self.dim()).max(self.blink());
        if dark > 0.0 {
            u.rect(0.0, 0.0, u.w(), u.h(), 0.0, [0.0, 0.0, 0.0, dark.min(1.0)]);
        }
        if self.front.page.open {
            self.settings_page(u, input);
        } else if self.front.paused {
            self.pause_menu(u, input);
        } else if self.front.map {
            self.map_page(u, input);
        } else if self.front.menu {
            self.palette(u, input);
        } else if self.front.packing {
            if self.front.reading { self.journal_page(u, input.wheel, input.lmb_down) } else { self.bag_page(u, input) }
        } else if self.front.help {
            self.help_box(u);
        } else if self.story.ending.is_some_and(|t| t > film::CARD && t < 900.0) {
            self.finale(u);
        }
    }
    /// 一列按钮，返回点中的是第几个
    pub(super) fn buttons(&self, u: &mut Ui, input: &Input, x: f32, y: f32, names: &[String]) -> Option<usize> {
        let m = input.mouse / u.scale;
        let mut pick = None;
        for (i, n) in names.iter().enumerate() {
            let y = y + i as f32 * 58.0;
            let hot = m.x >= x && m.x < x + 300.0 && m.y >= y && m.y < y + 48.0;
            u.rect(x, y, 300.0, 48.0, 9.0, if hot { HOT } else { [0.070, 0.070, 0.095, 0.80] });
            u.rect(x, y + 11.0, 3.0, 26.0, 1.5, if hot { DARK } else { [0.98, 0.76, 0.36, 0.75] });
            u.label(x + 22.0, y + 13.0, 20.0, if hot { DARK } else { INK }, n);
            if hot && input.lmb_down {
                pick = Some(i);
            }
        }
        pick
    }
    fn title(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        if self.front.page.open {
            return self.settings_page(u, input);
        }
        if self.front.picking {
            return self.chapters(u, input);
        }
        skin::fade(u, w * 0.62, 0.62, false);
        let x = w * 0.09;
        let name = u.width("灰湾岛", 92.0);
        skin::crest(u, x + name / 2.0, h * 0.17 - 42.0, 92.0, 1.0, "灰湾岛");
        u.label(x + 2.0, h * 0.17 + 100.0, 19.0, [0.97, 0.93, 0.86, 1.0], "火会蔓延，水会结冰，酸能蚀铁。办法由你来想。");
        let mut list: Vec<(&str, String)> = vec![];
        if self.has_save() {
            list.push(("go", "继续自己的进度".into()));
        }
        list.push(("new", if self.front.new_ask > 0.0 { "会覆盖旧存档，再点确认".into() } else { "新游戏".into() }));
        list.push(("pick", "选章节".into()));
        list.push(("test", "功能测试".into()));
        list.push(("lab", "物性实验场".into()));
        list.push(("set", "设置".into()));
        list.push(("quit", "退出".into()));
        // 正在载入的那一项换个字，别的照样能点
        let going = match self.going() {
            Some(Goal::New) => "new",
            Some(Goal::Lab) => "lab",
            Some(Goal::Test) => "test",
            Some(Goal::Resume) => "go",
            _ => "",
        };
        let names: Vec<String> = list.iter().map(|l| if l.0 == going { LOADING.into() } else { l.1.clone() }).collect();
        if let Some(i) = self.buttons(u, input, x, h * 0.17 + 156.0, &names) {
            match list[i].0 {
                "go" => self.begin(Goal::Resume),
                "new" if going != "new" && self.has_save() && self.front.new_ask <= 0.0 => {
                    self.stay();
                    self.front.new_ask = 4.0;
                }
                "new" => self.begin(Goal::New),
                "pick" => {
                    self.stay();
                    self.front.new_ask = 0.0;
                    self.front.picking = true;
                }
                "lab" => self.begin(Goal::Lab),
                "test" => self.begin(Goal::Test),
                "set" => {
                    self.stay();
                    self.front.page.open = true;
                }
                _ => self.quit = true,
            }
        }
        for (k, t) in self.front.toasts.iter().rev().enumerate() {
            u.label(x, h - 60.0 - k as f32 * 26.0, 16.0, [1.0, 0.86, 0.6, 1.0], &t.text);
        }
        let wrongs = self.wrongs();
        if !wrongs.is_empty() {
            u.label(x + 360.0, h * 0.17 + 132.0, 16.0, [1.0, 0.86, 0.6, 1.0], WRONG);
        }
        for (k, e) in wrongs.iter().take(6).enumerate() {
            u.label(x + 360.0, h * 0.17 + 160.0 + k as f32 * 24.0, 15.0, [1.0, 0.7, 0.6, 1.0], e);
        }
        u.label(w - 330.0, h - 34.0, 13.0, [0.9, 0.9, 0.88, 0.8], &self.front.stats);
        u.label(x, h - 34.0, 14.0, [0.93, 0.90, 0.86, 0.75], concat!("版本 ", env!("CARGO_PKG_VERSION")));
    }
    /// 选章节：从哪一章开头玩都行，另存一份
    fn chapters(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        u.rect(0.0, 0.0, w, h, 0.0, [0.02, 0.03, 0.05, 0.30]);
        let (x, y) = (w * 0.09, h * 0.08);
        u.label(x, y, 40.0, [0.99, 0.95, 0.86, 1.0], "选章节");
        u.label(x + 2.0, y + 56.0, 16.0, [0.94, 0.92, 0.86, 1.0], "前面几章算做完，本事和路碑都给上。这里玩的另存一份，不动你自己的进度；再选一章，上次选的就不留了。");
        let again = self.has_apart();
        let mut list: Vec<(Option<Goal>, String)> = vec![];
        if again {
            list.push((Some(Goal::Again), "接着玩上次选的".into()));
        }
        let n = self.sim.pg.defs("chapter").count();
        list.extend((0..n).map(|k| (Some(Goal::Chapter(k)), self.chapter_name(k))));
        list.push((None, "返回".into()));
        let going = self.going();
        let names: Vec<String> = list.iter().map(|l| if l.0.is_some() && l.0 == going { LOADING.into() } else { l.1.clone() }).collect();
        if let Some(i) = self.buttons(u, input, x, y + 92.0, &names) {
            match list[i].0 {
                Some(g) => self.begin(g),
                None => {
                    self.stay();
                    self.front.picking = false;
                }
            }
        }
        for (k, t) in self.front.toasts.iter().rev().enumerate() {
            u.label(x + 360.0, h - 60.0 - k as f32 * 26.0, 16.0, [1.0, 0.86, 0.6, 1.0], &t.text);
        }
    }
    fn pause_menu(&mut self, u: &mut Ui, input: &Input) {
        let (w, h) = (u.w(), u.h());
        skin::shade(u);
        let x = w / 2.0 - 150.0;
        skin::page(u, x - 30.0, h * 0.24, 360.0, 410.0, "暂停");
        let back = if self.going() == Some(Goal::Title) { LOADING } else { "回主菜单" };
        let names = ["继续", "设置", "操作说明", back, "退出游戏"].map(String::from);
        let island = self.mode == Mode::Island;
        match self.buttons(u, input, x, h * 0.24 + 72.0, &names) {
            Some(0) => {
                self.stay();
                self.front.paused = false;
            }
            Some(1) => {
                self.stay();
                self.front.page.open = true;
            }
            Some(2) => {
                self.stay();
                (self.front.paused, self.front.help) = (false, true);
            }
            // 从实验场回去要重新建岛，放到后台
            Some(3) if self.sim.land != "island" => self.begin(Goal::Title),
            Some(3) => self.to_title(),
            Some(4) => self.quit = true,
            _ => {}
        }
        if island {
            let (c, s) = match self.unsaved() {
                _ if self.gm.used => (DIM, "用过 GM 指令，这一局不存档".into()),
                Some(s) => ([1.0, 0.72, 0.5, 1.0], s),
                None => (DIM, "进度已自动保存".into()),
            };
            u.label(x, h * 0.24 + 370.0, 16.0, c, &s);
        }
    }
    /// 人右边一点的地方在画面上哪里；人不在画面里时是 None
    fn beside(&self, u: &Ui) -> Option<Vec2> {
        let v = self.view();
        let r = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let p = self.project(u, self.me.pos + Vec3::Y * 0.35 + r * 0.42)? + vec2(14.0, 0.0);
        (p.x > 40.0 && p.x < u.w() - 60.0 && p.y > 60.0 && p.y < u.h() - 60.0).then_some(p)
    }
    /// 世界坐标在屏幕上的位置；背后的点给出 None
    fn project(&self, u: &Ui, p: Vec3) -> Option<Vec2> {
        let v = self.view();
        let r = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = r.cross(v.dir);
        let d = p - v.eye;
        let z = d.dot(v.dir);
        let k = u.h() / 2.0 / (v.fov.to_radians() / 2.0).tan();
        (z > 0.2).then(|| vec2(u.w() / 2.0 + d.dot(r) / z * k, u.h() / 2.0 - d.dot(up) / z * k))
    }
    /// 头顶的气泡、感叹号，和任务地点的指引
    fn signs(&self, u: &mut Ui) {
        let marks = self.marks(u);
        for n in &self.people.npcs {
            let far = n.pos.distance(self.me.pos);
            if far > 45.0 {
                continue;
            }
            let Some(p) = self.project(u, n.pos + Vec3::Y * (1.05 * n.size)) else { continue };
            let p = clear(p, &marks);
            if let (Some((s, _)), true) = (&n.say, far < 25.0) {
                let tw = u.width(s, 16.0);
                u.rect(p.x - tw / 2.0 - 12.0, p.y - 34.0, tw + 24.0, 28.0, 8.0, [0.97, 0.95, 0.90, 0.94]);
                u.label(p.x - tw / 2.0, p.y - 29.0, 16.0, [0.12, 0.10, 0.08, 1.0], s);
            } else if self.story.wants(&self.sim, &n.name) {
                u.rect(p.x - 13.0, p.y - 34.0, 26.0, 26.0, 13.0, [0.93, 0.62, 0.16, 0.95]);
                u.label(p.x - 3.0, p.y - 31.0, 19.0, [0.10, 0.07, 0.03, 1.0], "!");
            } else if far < 7.0 && !n.beast {
                let tw = u.width(&n.title, 15.0);
                u.label(p.x - tw / 2.0 + 1.0, p.y - 23.0, 15.0, [0.0, 0.0, 0.0, 0.6], &n.title);
                u.label(p.x - tw / 2.0, p.y - 24.0, 15.0, [0.98, 0.96, 0.90, 0.95], &n.title);
            }
        }
        for m in &marks {
            m.draw(u);
        }
        if self.cam.shot.is_some() {
            return;
        }
        for l in &self.me.left {
            if l.at.distance(self.me.pos) <= 1.8 {
                self.shadow_text(u, u.h() * 0.62, 17.0, GOLD, "E　捡回背包");
            }
        }
    }
    /// 屏幕上该有的记号：掉在外面的背包、眼前的事和手上别的事
    fn marks(&self, u: &Ui) -> Vec<Sign> {
        let mut v = vec![];
        if self.cam.shot.is_some() {
            return v;
        }
        for l in &self.me.left {
            let d = l.at.distance(self.me.pos);
            if d > 1.8 {
                v.push(self.point(u, l.at, Mark::Pack, [0.86, 0.72, 0.62, 1.0], format!("背包 {d:.0} 米")));
            }
        }
        // 眼前的事指着“下一步”说的那个地方，别的事指着任务地点
        let now = self.story.focus(&self.sim).map(|q| (q.0, Mark::Now, GOLD, self.guide_at()));
        let rest = self.story.others(&self.sim).into_iter().enumerate().map(|(k, q)| (q.0, Mark::Side(k + 1), SKY, None));
        for (q, m, c, at) in now.into_iter().chain(rest) {
            let at_guide = at.is_some();
            let Some(at) = at.or_else(|| self.story.target(&self.sim, &self.people, q)) else { continue };
            let d = vec2(at.x - self.me.pos.x, at.z - self.me.pos.z).length();
            // 人头顶已经有感叹号，看得见就不再重复；转到身后时还要指
            let seen = self.project(u, at).is_some_and(|p| p.x > 0.0 && p.x < u.w() && p.y > 0.0 && p.y < u.h());
            let open = self.story.stage(q) == Stage::Open;
            // 眼前这件事的圆点离得近也留着，背对着它时才知道往哪转
            let close = if at_guide { 1.6 } else { 5.0 };
            if d < close && (seen || !open) || d < 45.0 && open && seen {
                continue;
            }
            // 走到跟前就只留圆点，不挡着要对准的东西
            let s = if d < 5.0 && seen { String::new() } else { format!("{d:.0} 米") };
            v.push(self.point(u, at, m, c, s));
        }
        v
    }
    /// 屏幕上指着世界里一处的记号，下面写着 text。在身后时贴着屏幕边缘
    fn point(&self, u: &Ui, at: Vec3, mark: Mark, c: [f32; 4], text: String) -> Sign {
        let (w, h) = (u.w(), u.h());
        let f = self.me.dir();
        let behind = (at - self.me.pos).dot(vec3(f.x, 0.0, f.z)) < 0.0;
        let mut p = self.project(u, at).unwrap_or(vec2(w / 2.0, h));
        if behind {
            // 在身后：贴着屏幕左右边缘指过去
            let s = (at - self.me.pos).dot(self.me.right());
            p = vec2(if s > 0.0 { w } else { 0.0 }, h * 0.64);
        }
        Sign { p: p.clamp(vec2(40.0, 70.0), vec2(w - 60.0, h - 170.0)), mark, c, text }
    }
    /// 左上角的任务
    fn journal(&self, u: &mut Ui) {
        let pg = self.sim.pg.clone();
        let mut y = 18.0;
        let name = |n: &str| pg.def("npc", n).map_or(String::new(), |d| d.title.clone());
        let main = self.story.focus(&self.sim);
        let text = match &main {
            Some((q, Stage::Active)) => q.str("hint").to_string(),
            Some((q, _)) => format!("去找{}聊聊。", name(q.str("who"))),
            None if self.story.done.iter().any(|d| d == "a3") => "大灯亮了，北岸各处又看得见彼此。岛还是你的岛，想去哪儿就去哪儿。".into(),
            None => "灯塔亮了。东北角的沙堤通往北岸，那边还有桦林、雪山、沙漠和沼泽。".into(),
        };
        let title = main.as_ref().map_or("尾声".to_string(), |m| m.0.title.clone());
        let lines = wrap(u, &text, 16.0, 262.0);
        let hh = 48.0 + lines.len() as f32 * 23.0;
        u.rect(18.0, y, 290.0, hh, 10.0, PLATE);
        // 标题前的记号和画面上、地图上的是同一个形状
        if main.is_some() {
            skin::mark(u, vec2(39.0, y + 23.0), 6.5, Mark::Now, GOLD);
        }
        u.label(if main.is_some() { 55.0 } else { 32.0 }, y + 11.0, 18.0, GOLD, &title);
        for (k, l) in lines.iter().enumerate() {
            u.label(32.0, y + 39.0 + k as f32 * 23.0, 16.0, INK, l);
        }
        y += hh + 8.0;
        let rest = self.story.others(&self.sim);
        for (k, (q, s)) in rest.iter().take(4).enumerate() {
            // 只有一两件时写明做什么，多了只列名字，不占满屏幕
            let text = match s {
                _ if rest.len() > 2 => String::new(),
                Stage::Active => q.str("hint").to_string(),
                _ => format!("去找{}聊聊。", name(q.str("who"))),
            };
            let mut lines = if text.is_empty() { vec![] } else { wrap(u, &text, SMALL, 262.0) };
            if k + 1 == rest.len().min(4) {
                lines.push("按 J 换一个任务看".into());
            }
            let hh = 40.0 + lines.len() as f32 * 21.0;
            u.rect(18.0, y, 290.0, hh, 10.0, PLATE);
            skin::mark(u, vec2(39.5, y + 19.5), 8.0, Mark::Side(k + 1), SKY);
            u.label(55.0, y + 9.0, 16.0, SKY, &q.title);
            for (k, l) in lines.iter().enumerate() {
                u.label(32.0, y + 33.0 + k as f32 * 21.0, SMALL, DIM, l);
            }
            y += hh + 8.0;
        }
        let t = self.sim.hour;
        let s = format!("{:02}:{:02}　{}", t as u32, (t.fract() * 60.0) as u32, self.sim.sky.sky.title());
        let tw = u.width(&s, 16.0);
        u.rect(18.0, y, tw + 28.0, 29.0, 8.0, PLATE);
        u.label(32.0, y + 5.0, 16.0, INK, &s);
    }
    fn dialogue(&self, u: &mut Ui) {
        let Some(t) = &self.story.talk else { return };
        let (w, h) = (u.w(), u.h());
        let bw = 760.0f32.min(w - 60.0);
        let (x, y) = (w / 2.0 - bw / 2.0, h - 190.0);
        u.rect(x, y, bw, 142.0, 12.0, [0.045, 0.050, 0.060, 0.90]);
        u.label(x + 28.0, y + 18.0, 20.0, GOLD, &self.people.npcs[t.npc].title);
        let n = (t.age * 28.0) as usize;
        let mut left = n;
        for (k, l) in wrap(u, &t.lines[t.at], 20.0, bw - 56.0).iter().enumerate() {
            let part: String = l.chars().take(left).collect();
            left = left.saturating_sub(l.chars().count());
            u.label(x + 28.0, y + 52.0 + k as f32 * 29.0, 20.0, INK, &part);
        }
        if n >= t.lines[t.at].chars().count() {
            u.label(x + bw - 90.0, y + 112.0, 15.0, DIM, "E 继续");
        }
    }
    fn finale(&self, u: &mut Ui) {
        let h = u.h();
        let t = self.story.ending.unwrap_or(0.0) - film::CARD;
        let a = (t * 0.8).min(1.0);
        skin::fade(u, h * 0.72, 0.80 * a, true);
        let rows = [
            (60.0, "灯塔又亮了".to_string()),
            (19.0, "那条船绕过礁石，慢慢驶进了灰湾。".to_string()),
            (19.0, "船头站着的人，正朝着光挥手。".to_string()),
            (16.0, self.tally()),
            (16.0, "按 E 留在岛上。“放置”已经解锁，按 7 使用，Tab 选物体。".to_string()),
        ];
        self.roll_text(u, h * 0.08, t, 1.0, &rows);
    }
    /// 玩了多久，支线做了几件
    fn tally(&self) -> String {
        let sides = self.sim.pg.defs("quest").filter(|q| q.num("side", 0.0) > 0.0);
        let (all, got) = sides.fold((0, 0), |n, q| (n.0 + 1, n.1 + (self.story.stage(q) == Stage::Done) as u32));
        format!("用时 {:.0} 分钟　支线 {got} / {all}", self.story.played / 60.0)
    }
    /// 大灯点亮以后的片尾：先收尾，再名单和统计。t 是片尾放到第几秒，a 是显出几成
    pub(super) fn coda(&self, u: &mut Ui, t: f32, a: f32) {
        let h = u.h();
        skin::fade(u, h * 0.70, 0.78 * a, true);
        if t > PAGE {
            return self.roll_text(u, h * 0.115, t - PAGE, 1.0, &self.credits());
        }
        // 没去点的地方是黑的，就不说都亮了
        let all = self.hearths(999.0).len() == super::vigil::HEARTHS.len();
        let lamps = if all { "六处的灯火都亮了，隔着海看得见彼此。" } else { "烬山的大灯亮了，隔着海也看得见。" };
        let rows = [
            (76.0, "灰湾岛".to_string()),
            (20.0, lamps.to_string()),
            (20.0, "故事到这里讲完了。岛还是你的岛，想去哪都行。".to_string()),
            (18.0, "谢谢你来玩".to_string()),
        ];
        self.roll_text(u, h * 0.115, t, ((PAGE - t) * 1.6).clamp(0.0, 1.0), &rows);
    }
    /// 片尾第二页：出场的人、这一局的统计、用到的开源作品
    pub fn credits(&self) -> Vec<(f32, String)> {
        let people: Vec<&str> = self.sim.pg.defs("npc").filter(|d| d.num("beast", 0.0) == 0.0).map(|d| d.title.as_str()).collect();
        let (got, all) = self.tale_of_notes();
        let ways: Vec<bool> = self.people.spots.iter().filter(|s| s.way).map(|s| self.known(&s.name)).collect();
        let half = people.len().div_ceil(2);
        vec![
            (40.0, "出场".to_string()),
            (18.0, people[..half].join("　")),
            (18.0, people[half..].join("　")),
            (18.0, self.tally()),
            (18.0, format!("见过的反应 {got} / {all}　走到过的地方 {} / {}", ways.iter().filter(|k| **k).count(), ways.len())),
            (15.0, "用 Lulu 引擎做成。用到的开源作品：wgpu、Rapier、boolmesh、winit、taffy、fontdue、cpal，字体 Noto Sans CJK".to_string()),
        ]
    }
    /// 正中间一行行显出来，第一行是大字
    fn roll_text(&self, u: &mut Ui, mut y: f32, t: f32, show: f32, rows: &[(f32, String)]) {
        let w = u.w();
        for (k, (px, s)) in rows.iter().enumerate() {
            let a = ((t - k as f32 * 0.7) * 1.2).clamp(0.0, 1.0) * show;
            if k == 0 {
                skin::crest(u, w / 2.0, y, *px, a, s);
            } else {
                let tw = u.width(s, *px);
                u.label(w / 2.0 - tw / 2.0 + 1.5, y + 1.5, *px, [0.0, 0.0, 0.0, 0.5 * a], s);
                u.label(w / 2.0 - tw / 2.0, y, *px, [0.97, 0.95, 0.91, a], s);
            }
            y += px * 1.9 + if k == 0 || k == 2 { 22.0 } else { 0.0 };
        }
    }
    fn shadow_text(&self, u: &mut Ui, y: f32, px: f32, c: [f32; 4], s: &str) {
        let tw = u.width(s, px);
        let x = u.w() / 2.0 - tw / 2.0;
        u.rect(x - 12.0, y - 4.0, tw + 24.0, px + 11.0, 7.0, PLATE);
        u.label(x, y, px, c, s);
    }
    fn ground_info(&self, at: Vec3) -> Vec<String> {
        let f = &self.sim.field;
        let lib = self.sim.lib();
        let Some(c) = self.sim.field.cell(at.x, at.z) else { return vec![] };
        if f.depth(c) > 0.004 {
            let t = f.main_liquid(c).map_or("液体", |m| lib.get(m).title.as_str());
            let mut v = vec![t.to_string(), format!("{:.0} ℃　深 {:.0} cm", f.t[c], f.depth(c) * 100.0)];
            if f.ice[c] > 0.003 {
                v.push(format!("冰层 {:.0} cm", (f.ice[c] * 100.0).max(1.0)));
            }
            return v;
        }
        let kind = if f.soot[c] > 0.5 { "焦土" } else if f.air[c] < -2.0 { "雪地" } else if f.grass[c] > 0.4 { "草地" } else { "泥土" };
        let mut v = vec![kind.to_string(), format!("{:.0} ℃", f.t[c])];
        if f.fire[c] > 0.0 {
            v.push("燃烧中".into());
        } else if f.damp[c] > 0.2 {
            v.push("潮湿".into());
        }
        v
    }
    fn palette(&mut self, u: &mut Ui, input: &Input) {
        // 列数跟着东西的多少走，整页都放得下
        let (cw, ch) = (146.0, 42.0);
        let most = ((u.h() - 150.0) / ch) as usize;
        let cols = self.front.placeable.len().div_ceil(most).max(6);
        let n = self.front.placeable.len();
        let rows = n.div_ceil(cols);
        let (bw, bh) = (cols as f32 * cw + 32.0, rows as f32 * ch + 78.0);
        let (x0, y0) = (u.w() / 2.0 - bw / 2.0, u.h() / 2.0 - bh / 2.0);
        skin::shade(u);
        skin::page(u, x0, y0, bw, bh, "选一个物体放进世界");
        let m = input.mouse / u.scale;
        let mut pick = None;
        for (i, (_, t)) in self.front.placeable.iter().enumerate() {
            let (x, y) = (x0 + 16.0 + (i % cols) as f32 * cw, y0 + 62.0 + (i / cols) as f32 * ch);
            let hot = m.x >= x && m.x < x + cw && m.y >= y && m.y < y + ch;
            let c = skin::cell(u, (x + 3.0, y + 3.0, cw - 6.0, ch - 6.0), hot, i == self.front.place);
            let tw = u.width(t, 16.0);
            u.label(x + cw / 2.0 - tw / 2.0, y + 11.0, 16.0, c, t);
            if hot && input.lmb_down {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.front.place = i;
            self.me.tool = 6;
            self.front.menu = false;
        }
    }
    fn help_box(&self, u: &mut Ui) {
        let (tools, which) = self.settings.keys.tools();
        let rows = [
            ("W A S D", "走动，Shift 冲刺，空格跳。朝着陡壁走就会爬上去，E 松手"),
            ("鼠标", "转镜头，左键使用工具"),
            ("方向键", "不用鼠标也能转镜头"),
            ("-  =", "调鼠标灵敏度，设置里也能调"),
            (tools, &which),
            ("E", "和人说话，拿起东西，从锅里取一份，对着水喝几口"),
            ("F", "把手里的，或对准的东西收进背包。对着密草拔一把干草"),
            ("B", "打开背包，里面用鼠标点"),
            ("N", "打开见闻本，看见过的反应都记在里面"),
            ("G", "拿着一件、对准另一件，绑成一件。拿着干草或对着芦苇，搓成绳"),
            ("X", "隔空手：左键抓起远处的东西，滚轮推远拉近，按住右键用方向键转。变绿时按左键粘上"),
            ("粘着时", "抓着它按 E，或者左右快晃鼠标，就拆开。火能把胶烤化"),
            ("空手按 G", "系绳子，再到另一处按一下系上。按住左键拽着走，对着绳子按 G 解开"),
            ("飞", "跳起来或往下掉时按一下空格张开，再按一下或按 E 收起。往哪边按就往哪边飞"),
            ("右键", "把手里的东西扔出去，粉末是撒一把。拿锤子时挖地，按住 Shift 填土"),
            ("J", "手上有好几件事时，换一个看"),
            ("M", "看地图，回到走到过的路碑"),
            ("Tab", "打开物体清单"),
            ("滚轮", "调镜头远近；拿着东西时推远收近"),
            ("V", "切换背后视角和第一人称"),
            ("Q", "慢动作"),
            ("T", "时间往后三小时（实验场）"),
            ("R 按两次", "复原实验场"),
            ("F5", "重新载入 content 文件夹（实验场）"),
            ("F2", "把周围的情况写成一份文字，发给 AI 看"),
            ("F3  F4  F11", "换画质，看每段耗时，全屏"),
            ("~", "GM 控制台：跳过任务、传送、拿东西、改时间天气，用过就不写存档"),
            ("Esc", "暂停，也能回主菜单"),
        ];
        // 界面放大以后屏幕装不下这么多行，行距收紧一点
        let step = ((u.h() - 134.0) / rows.len() as f32).min(27.0);
        let (bw, bh) = (740.0, rows.len() as f32 * step + 112.0);
        let (x, y) = (u.w() / 2.0 - bw / 2.0, (u.h() / 2.0 - bh / 2.0 - 10.0).max(8.0));
        skin::shade(u);
        skin::page(u, x, y, bw, bh, "操作");
        for (k, (a, b)) in rows.iter().enumerate() {
            let yy = y + 62.0 + k as f32 * step;
            u.label(x + 24.0, yy, 16.0, [0.98, 0.85, 0.6, 1.0], a);
            // 工具那一行写的就是玩家自己的键
            if std::ptr::eq(*b, which.as_str()) {
                keys::plain(u, |u| u.label(x + 150.0, yy, 16.0, INK, b));
            } else {
                u.label(x + 150.0, yy, 16.0, INK, b);
            }
        }
        u.label(x + 24.0, y + bh - 36.0, 16.0, DIM, "按 F1 关闭。不顺手的键，在 Esc 菜单的设置里换");
    }
}
pub(crate) fn wrap(u: &mut Ui, s: &str, px: f32, max: f32) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut w = 0.0;
    for c in super::keys::chunks(s) {
        let cw = u.width(c, px);
        // 行首不留标点，键名不拆成两行
        if w + cw > max && w > 0.0 && !"，。、：；）".contains(c) {
            out.push(String::new());
            w = 0.0;
            if c == "　" {
                continue;
            }
        }
        out.last_mut().unwrap().push_str(c);
        w += cw;
    }
    out
}

/// 屏幕上的一个记号，和它底下的一行小字
struct Sign {
    p: Vec2,
    mark: Mark,
    c: [f32; 4],
    text: String,
}
impl Sign {
    fn draw(&self, u: &mut Ui) {
        let p = self.p;
        skin::mark(u, p, if self.mark == Mark::Pack { 6.5 } else { 8.0 }, self.mark, self.c);
        if !self.text.is_empty() {
            let tw = u.width(&self.text, SMALL);
            u.rect(p.x - tw / 2.0 - 7.0, p.y + 13.0, tw + 14.0, 23.0, 6.0, PLATE);
            u.label(p.x - tw / 2.0, p.y + 15.0, SMALL, self.c, &self.text);
        }
    }
}
/// 头顶的字（占 p 上面三十来个点）碰上记号，就挪到记号上头去
fn clear(mut p: Vec2, marks: &[Sign]) -> Vec2 {
    let mut order: Vec<&Sign> = marks.iter().filter(|m| (m.p.x - p.x).abs() < 62.0).collect();
    order.sort_by(|a, b| b.p.y.total_cmp(&a.p.y));
    for m in order {
        let foot = m.p.y + if m.text.is_empty() { 12.0 } else { 38.0 };
        if p.y > m.p.y - 12.0 && p.y - 36.0 < foot {
            p.y = m.p.y - 14.0;
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 名字、气泡和任务记号不叠在一起；离得远的不动
    #[test]
    fn names_step_over_marks() {
        let sign = |x, y| Sign { p: vec2(x, y), mark: Mark::Now, c: GOLD, text: "6 米".into() };
        let one = [sign(400.0, 300.0)];
        for y in [295.0, 310.0, 330.0, 370.0] {
            let p = clear(vec2(405.0, y), &one);
            assert!(p.y <= 288.0 || p.y - 36.0 >= 338.0, "{y} 还叠着：{p}");
        }
        assert_eq!(clear(vec2(405.0, 380.0), &one), vec2(405.0, 380.0));
        assert_eq!(clear(vec2(500.0, 310.0), &one), vec2(500.0, 310.0));
        // 两个记号摞着，要越过上面那个
        let two = [sign(400.0, 250.0), sign(400.0, 300.0)];
        assert!(clear(vec2(400.0, 320.0), &two).y <= 238.0);
    }
}
