//! GM 控制台：测试某项功能时跳过任务、传送、拿东西、改时间天气。
//! 面板上的每个按钮就是一条指令，点它和自己敲进去一样。用过以后这一局不再写存档。
use engine::base::math::*;
use engine::view::render::Ui;
use engine::world::sim::Sim;
use engine::world::weather::Sky;

use super::skin::{self, CELL, DARK, DIM, GOLD, HOT, INK, PLATE, SMALL};
use super::{load, map, Game, Input, Mode, TOOLS};
use crate::hero::Hero;
use crate::people::Spot;
use crate::story::Stage;

/// 面板分几页
const TABS: [&str; 5] = ["常用", "任务", "传送", "物品", "指令"];
/// 一页按钮排几列几行
/// 面板多宽
const GM_WIDE: f32 = 660.0;
/// 面板的左上角：靠右边，左上角的任务框不挡
pub fn gm_at(w: f32) -> (f32, f32) {
    (w - GM_WIDE - 24.0, 40.0)
}
const GRID: (usize, usize) = (3, 13);
/// 飞行每秒多少米，按住 Shift 更快
const FLY: (f32, f32) = (14.0, 60.0);
/// 一次最多放几件
const MANY: usize = 20;
const HELP: [(&str, &str); 18] = [
    ("done", "眼前的任务算做完，没接的也算"),
    ("quest d1", "跳到这个任务：前面都算做完，人站到地方"),
    ("tp snow", "传送。也可以写坐标：tp 60 384"),
    ("all", "法杖全部能力、滑翔布、所有路碑"),
    ("glide", "给滑翔布，再输一次收走"),
    ("item crate 3", "面前放三只箱子，不写数字就是一只"),
    ("god", "不受伤，再输一次关掉"),
    ("fly", "飞行，朝哪看就往哪飞，空格往上，Shift 加速"),
    ("heal", "伤、火、湿、冷全部恢复"),
    ("time 20", "改成晚上八点"),
    ("sky rain", "改天气：clear cloudy rain storm"),
    ("wind 12", "迎面刮起每秒 12 米的风，0 是没风，不写数字就还给天气"),
    ("temp 800", "对准的东西变成 800 ℃，负数就是冻它"),
    ("wet 100", "对准的东西湿透，0 是干透"),
    ("fire", "点着对准的东西"),
    ("boom 2000", "在对准的地方爆炸，数字是放热多少千焦"),
    ("del", "拿掉对准的东西"),
    ("sweep", "拿掉周围十米没固定的东西"),
];

#[derive(Default)]
pub struct Gm {
    pub open: bool,
    /// 这一局用过指令，不再写存档
    pub used: bool,
    pub god: bool,
    pub fly: bool,
    tab: usize,
    leaf: usize,
    line: String,
    /// 上一条指令，按 Tab 再填进来
    last: String,
    /// 最近几条的结果，新的在后
    said: Vec<String>,
}

fn number(s: Option<&&str>, or: f32) -> Result<f32, String> {
    s.map_or(Ok(or), |s| s.parse().ok().filter(|v: &f32| v.is_finite()).ok_or(format!("“{s}”不是数字")))
}

impl Game {
    /// 打开、关上面板；开着的时候按键都进输入框
    pub(super) fn gm_keys(&mut self, i: &Input) {
        if i.gm && self.mode != Mode::Title {
            self.gm.open = !self.gm.open;
            self.gm.line.clear();
            (self.menu, self.packing, self.map, self.help, self.paused) = (false, false, false, false, false);
            return;
        }
        if !self.gm.open {
            return;
        }
        for c in i.typed.chars() {
            match c {
                '\n' => {
                    let l = std::mem::take(&mut self.gm.line);
                    self.gm_run(&l);
                }
                '\t' => self.gm.line = self.gm.last.clone(),
                '\u{8}' => drop(self.gm.line.pop()),
                c if self.gm.line.len() < 48 => self.gm.line.push(c),
                _ => {}
            }
        }
    }
    /// 从主菜单的“功能测试”进来：面板开着，什么都给了
    pub(super) fn gm_begin(&mut self) {
        (self.gm.open, self.gm.used) = (true, true);
        self.gm_all();
    }
    /// 要动这个世界了：先把以前的进度存好，从这里起这一局不再存档
    pub fn gm_mind(&mut self) {
        if !self.gm.used {
            self.save_now();
            self.gm.used = true;
        }
    }
    /// 执行一条指令，结果写在面板底下
    pub fn gm_run(&mut self, line: &str) -> bool {
        let line = line.trim().to_lowercase();
        if line.is_empty() {
            return false;
        }
        self.gm_mind();
        let r = self.gm_do(&line);
        let ok = r.is_ok();
        self.gm.said.push(r.unwrap_or_else(|e| format!("没成：{e}")));
        let n = self.gm.said.len().saturating_sub(3);
        self.gm.said.drain(..n);
        self.gm.last = line;
        ok
    }
    /// 有哪些指令：写法，做什么
    pub fn gm_help() -> &'static [(&'static str, &'static str)] {
        &HELP
    }
    /// 上一条指令的结果
    pub fn gm_said(&self) -> &str {
        self.gm.said.last().map_or("", |s| s)
    }
    fn gm_do(&mut self, line: &str) -> Result<String, String> {
        let v: Vec<&str> = line.split_whitespace().collect();
        let a = v.get(1).copied().unwrap_or("");
        let on = |b: bool| if b { "开" } else { "关" };
        Ok(match v[0] {
            "done" => self.gm_done()?,
            "quest" => self.gm_quest(a)?,
            "tp" => self.gm_go(&v)?,
            "all" => {
                self.gm_all();
                "能力、滑翔布、路碑都给了".into()
            }
            "glide" => {
                let has = !self.sim.happened.remove(crate::story::GLIDE);
                if has {
                    self.sim.happened.insert(crate::story::GLIDE.into());
                }
                if has { "滑翔布捆在背上了：跳起来或往下掉时按空格张开".into() } else { "滑翔布收走了".into() }
            }
            "item" => {
                let n = number(v.get(2), 1.0)?.clamp(1.0, MANY as f32) as usize;
                self.gm_item(a, n)?
            }
            "god" => {
                self.gm.god ^= true;
                self.apply_settings();
                format!("不受伤：{}", on(self.gm.god))
            }
            "fly" => {
                self.gm.fly ^= true;
                if !self.gm.fly {
                    self.gm_land();
                }
                format!("飞行：{}", on(self.gm.fly))
            }
            "heal" => {
                self.gm_heal();
                "都恢复了".into()
            }
            "time" => {
                let h = number(v.get(1), 12.0)?.rem_euclid(24.0);
                self.sim.hour = h;
                format!("现在 {:02}:{:02}", h as u32, (h.fract() * 60.0) as u32)
            }
            "sky" => {
                let s = Sky::parse(a).ok_or("天气只有 clear、cloudy、rain、storm")?;
                self.sim.set_sky(s, true);
                format!("天气改成{}，一直保持", s.title())
            }
            "wind" => {
                if a.is_empty() {
                    self.sim.sky.gale = None;
                    return Ok("风还给天气管".into());
                }
                let n = number(v.get(1), 0.0)?.clamp(0.0, 40.0);
                let d = self.me.dir();
                self.sim.sky.gale = Some(vec2(-d.x, -d.z).normalize_or_zero() * n);
                format!("迎面的风每秒 {n:.0} 米，一直刮着")
            }
            "temp" => {
                let t = number(v.get(1), 20.0)?.clamp(-200.0, 3000.0);
                let i = self.gm_aim()?;
                self.each(i, |s, j| s.parts[j].t = t);
                format!("{}变成 {t:.0} ℃", self.gm_name(i))
            }
            "wet" => {
                let k = number(v.get(1), 100.0)?.clamp(0.0, 100.0) / 100.0;
                let i = self.gm_aim()?;
                self.each(i, |s, j| {
                    let p = &s.parts[j];
                    s.parts[j].wet = k * (s.lib().get(p.mat).absorb * p.mass).min(p.area * 1.2);
                });
                format!("{}湿到 {:.0}%", self.gm_name(i), k * 100.0)
            }
            "fire" => {
                let i = self.gm_aim()?;
                self.each(i, |s, j| {
                    // 晾干，烧到刚过燃点
                    let at = s.lib().solo.get(&s.parts[j].mat).map_or(400.0, |r| s.lib().reactions[*r].at);
                    s.parts[j].wet = 0.0;
                    s.parts[j].t = s.parts[j].t.max(at + 30.0);
                    s.ignite_part(j);
                });
                let lit = self.sim.siblings(i).iter().any(|j| self.sim.parts[*j].burning);
                if !lit {
                    return Err(format!("{}点不着", self.gm_name(i)));
                }
                format!("点着了{}", self.gm_name(i))
            }
            "boom" => {
                let e = number(v.get(1), 2000.0)?.clamp(1.0, 50000.0);
                let at = self.aim(60.0).ok_or("没有对准什么地方")?.at;
                self.sim.explode_next(at + Vec3::Y * 0.3, e);
                format!("炸了，{e:.0} 千焦")
            }
            "del" => {
                let i = self.gm_aim()?;
                let n = self.gm_name(i);
                self.each(i, |s, j| s.remove(j));
                self.sim.rebuild();
                format!("拿掉了{n}")
            }
            "sweep" => {
                self.me.held = None;
                let near = |i: &usize| self.sim.parts[*i].alive && !self.sim.is_fixed(*i) && self.sim.pos(*i).distance(self.me.pos) < 10.0;
                let all: Vec<usize> = (0..self.sim.parts.len()).filter(near).collect();
                let n = all.len();
                all.into_iter().for_each(|i| self.sim.remove(i));
                self.sim.rebuild();
                format!("拿掉了 {n} 块")
            }
            x => return Err(format!("没有“{x}”这条指令，看“指令”那一页")),
        })
    }
    fn gm_aim(&self) -> Result<usize, String> {
        self.aim(60.0).and_then(|a| a.part).ok_or("先用准星对准一件东西".into())
    }
    fn gm_name(&self, i: usize) -> String {
        let n = &self.sim.ents[self.sim.parts[i].ent].name;
        self.sim.pg.assets.get(n).map_or(n.clone(), |a| a.title.clone())
    }
    /// 对连在一起的每一块都做一遍
    fn each(&mut self, i: usize, f: impl Fn(&mut Sim, usize)) {
        for j in self.sim.siblings(i).to_vec() {
            f(&mut self.sim, j);
        }
    }
    fn gm_story(&self) -> Result<(), String> {
        if self.mode == Mode::Island { Ok(()) } else { Err("实验场里没有任务，先回主菜单进岛".into()) }
    }
    fn gm_done(&mut self) -> Result<String, String> {
        self.gm_story()?;
        let q = self.story.focus(&self.sim).map(|f| f.0.name.clone()).ok_or("任务都做完了")?;
        let title = self.sim.pg.def("quest", &q).map_or(String::new(), |d| d.title.clone());
        self.story.finish(&mut self.sim, &mut self.people, &q);
        self.guide.hurry();
        Ok(match self.story.focus(&self.sim) {
            Some((n, _)) => format!("“{title}”算做完，接下来是“{}”（{}）", n.title, n.name),
            None => format!("“{title}”算做完，任务都做完了"),
        })
    }
    fn gm_quest(&mut self, name: &str) -> Result<String, String> {
        self.gm_story()?;
        let pg = self.sim.pg.clone();
        let q = pg.def("quest", name).ok_or(format!("没有任务“{name}”，看“任务”那一页"))?;
        self.me.held = None;
        self.story.jump(&mut self.sim, &mut self.people, name);
        // 到了哪一章，就有哪一章开头该有的路碑和穿戴
        let order = |n: &str| pg.defs("quest").position(|q| q.name == n);
        if let Some(c) = pg.defs("chapter").filter(|c| order(c.str("start")) <= order(name)).last() {
            self.sim.happened.extend(c.lines("way").iter().map(|w| map::key(w)));
            let at = self.me.pos;
            load::dress(&mut self.sim, &mut self.me.bag, &c.lines("gear"), at);
        }
        // 约在哪儿见面就去哪儿，没约就去做事的地方
        let to = if q.str("meet").is_empty() { q.str("at") } else { q.str("meet") };
        let to = self.story.sail.take().unwrap_or(to.into());
        if let Some(s) = self.people.spot(&to).cloned() {
            // 从派任务的人那一边过来，别一下落到栅栏、熔岩的另一头
            let from = self.people.npc(q.str("who")).map_or(self.me.pos, |n| n.pos);
            self.gm_put(&s, from);
        }
        self.guide.hurry();
        Ok(format!("正在做“{}”，前面的都算做完", q.title))
    }
    /// 站到这地方的边上，朝着它。from 是从哪边来的
    fn gm_put(&mut self, s: &Spot, from: Vec3) {
        self.me.held = None;
        self.sim.held = None;
        // 开场的镜头、演到一半的那段都不放了
        self.cam.open(false);
        self.film.stop();
        if self.me.hero.ail.down() {
            self.me.hero = Hero::new();
            self.me.life.down = 0.0;
            self.gm_heal();
        }
        // 站在边上看着它，别落进窑里、水里：先试来的那一边
        let from = (vec2(from.x, from.z) - s.at).normalize_or(Vec2::Y);
        let dry = |p: &Vec2| self.sim.ground(p.x, p.y) > 0.3;
        let ring = (0..8).map(|k| s.at + Vec2::from_angle([0.0, 0.8, -0.8, 1.6, -1.6, 2.4, -2.4, 3.1][k]).rotate(from) * (s.r + 2.0));
        let at = if s.way { s.at } else { ring.into_iter().find(dry).unwrap_or(s.at) };
        self.put_down(at, 0.0);
        let d = s.at - vec2(self.me.pos.x, self.me.pos.z);
        self.me.yaw = (-d.x).atan2(-d.y);
        self.me.hero.yaw = self.me.yaw;
        self.aim_camera();
    }
    fn gm_go(&mut self, v: &[&str]) -> Result<String, String> {
        if v.len() == 3 {
            let (x, y) = (number(v.get(1), 0.0)?, number(v.get(2), 0.0)?);
            let edge = self.sim.terrain().bound();
            if x.abs() > edge || y.abs() > edge {
                return Err(format!("出了地图，每个数最多 {edge:.0}"));
            }
            self.me.held = None;
            self.sim.held = None;
            self.put_down(vec2(x, -y), 0.0);
            return Ok(format!("到了 {x:.0} {y:.0}"));
        }
        let n = v.get(1).copied().unwrap_or("");
        let s = self.people.spot(n).cloned().ok_or(format!("没有地点“{n}”，看“传送”那一页"))?;
        self.gm_put(&s, self.me.pos);
        Ok(format!("到了{}", s.title))
    }
    fn gm_all(&mut self) {
        self.story.tools = [true; TOOLS.len()];
        self.sim.happened.insert(crate::story::GLIDE.into());
        let ways: Vec<String> = self.people.spots.iter().filter(|s| s.way).map(|s| map::key(&s.name)).collect();
        self.sim.happened.extend(ways);
    }
    fn gm_item(&mut self, name: &str, n: usize) -> Result<String, String> {
        if !self.sim.pg.assets.contains_key(name) {
            return Err(format!("没有物品“{name}”，看“物品”那一页"));
        }
        let (d, r) = (self.me.dir(), self.me.right());
        let ahead = vec3(d.x, 0.0, d.z).normalize_or(Vec3::NEG_Z);
        for k in 0..n {
            // 一排五件，往远处排
            let (row, col) = (k / 5, k % 5);
            let side = if n > 1 { col as f32 - (n.min(5) - 1) as f32 / 2.0 } else { 0.0 };
            let p = self.me.pos + ahead * (2.6 + row as f32 * 1.3) + r * side * 1.3;
            let y = self.sim.ground(p.x, p.z).max(self.me.pos.y - 0.9);
            self.sim.spawn_asset(name, vec3(p.x, y + 0.05, p.z), self.me.yaw)?;
        }
        Ok(format!("放了 {n} 件{}", self.sim.pg.assets[name].title))
    }
    fn gm_heal(&mut self) {
        self.me.state = Default::default();
        self.me.breath = 1.0;
    }
    /// 不飞了：落到脚下最近的地方
    fn gm_land(&mut self) {
        if let Some((_, at, _)) = self.sim.ray(self.me.pos, Vec3::NEG_Y, 600.0) {
            self.me.pos.y = at.y + 0.95;
        }
        self.me.pos.y = self.me.pos.y.max(self.sim.ground(self.me.pos.x, self.me.pos.z) + 0.95);
        self.me.vel = Vec3::ZERO;
        self.me.fall = 0.0;
        self.cam.pivot = self.me.pos.y;
    }
    /// 飞着走一帧；没在飞就返回 false
    pub(super) fn gm_fly(&mut self, i: &Input, dt: f32) -> bool {
        if !self.gm.fly {
            return false;
        }
        let v = self.me.dir() * i.fwd + self.me.right() * i.side + Vec3::Y * i.jump as u8 as f32;
        let p = self.me.pos + v.normalize_or_zero() * if i.run { FLY.1 } else { FLY.0 } * dt;
        let edge = self.sim.terrain().bound();
        let (x, z) = (p.x.clamp(-edge, edge), p.z.clamp(-edge, edge));
        self.me.pos = vec3(x, p.y.clamp(self.sim.ground(x, z) + 0.95, 400.0), z);
        self.me.vel = Vec3::ZERO;
        self.me.fall = 0.0;
        (self.me.grounded, self.me.swim, self.me.climb, self.me.glide) = (true, false, false, false);
        true
    }
    /// 不受伤的时候，每一步都恢复
    pub(super) fn gm_guard(&mut self) {
        if self.gm.god {
            self.gm_heal();
        }
    }
    /// 这一页有哪些按钮：指令和显示的字，最后一项说是不是正开着
    fn gm_list(&self) -> Vec<(String, String, bool)> {
        let b = |c: &str, t: &str| (c.to_string(), t.to_string(), false);
        let pg = &self.sim.pg;
        match self.gm.tab {
            0 => {
                let mut l = vec![b("done", "当前任务算做完"), b("all", "给全部能力"), ("glide".into(), "滑翔布".into(), self.sim.happened.contains(crate::story::GLIDE)), b("heal", "恢复身体")];
                l.push(("god".into(), "不受伤".into(), self.gm.god));
                l.push(("fly".into(), "飞行".into(), self.gm.fly));
                l.push(b("sweep", "清掉周围散件"));
                l.extend([b("time 8", "早上八点"), b("time 13", "下午一点"), b("time 22", "晚上十点")]);
                l.extend(Sky::ALL.iter().map(|s| (format!("sky {}", s.1), format!("天气：{}", s.2), self.sim.sky.sky == s.0)));
                l.extend([b("fire", "点着对准的"), b("temp 800", "对准的烧到 800 ℃"), b("temp -40", "对准的冻到 -40 ℃")]);
                l.extend([b("wet 100", "对准的湿透"), b("wet 0", "对准的干透"), b("del", "拿掉对准的")]);
                l.extend([b("boom 500", "对准处小爆炸"), b("boom 5000", "对准处大爆炸")]);
                l
            }
            1 => pg.defs("quest").map(|q| {
                let s = match self.story.stage(q) {
                    Stage::Done => "✓ ",
                    _ => "",
                };
                (format!("quest {}", q.name), format!("{s}{}　{}", q.name, q.title), self.story.stage(q) == Stage::Active)
            }).collect(),
            2 => {
                let mut l: Vec<&Spot> = self.people.spots.iter().collect();
                l.sort_by_key(|s| !s.way);
                l.into_iter().map(|s| (format!("tp {}", s.name), s.title.clone(), s.way)).collect()
            }
            3 => self.placeable.iter().map(|a| (format!("item {}", a.0), a.1.clone(), false)).collect(),
            _ => vec![],
        }
    }
    /// 用过指令以后右上角一直写着；面板开着就画面板。放在左边，不挡准星
    pub(super) fn gm_page(&mut self, u: &mut Ui, input: &Input) {
        if !self.gm.open {
            return;
        }
        let m = input.mouse / u.scale;
        let hit = |x: f32, y: f32, w: f32, h: f32| m.x >= x && m.x < x + w && m.y >= y && m.y < y + h;
        let (x, y) = gm_at(u.w());
        let (bw, bh) = (GM_WIDE, 800.0);
        skin::page(u, x, y, bw, bh, "GM 控制台");
        u.label(x + 170.0, y + 21.0, SMALL, DIM, "按 ~ 或 Esc 关闭。用过指令，这一局就不再写存档");
        let mut order = None;
        for (k, t) in TABS.iter().enumerate() {
            let bx = x + 24.0 + k as f32 * 122.0;
            let (on, hot) = (k == self.gm.tab, hit(bx, y + 62.0, 116.0, 36.0));
            u.rect(bx, y + 62.0, 116.0, 36.0, 8.0, if on { HOT } else if hot { [1.0, 1.0, 1.0, 0.28] } else { CELL });
            let tw = u.width(t, 17.0);
            u.label(bx + (116.0 - tw) / 2.0, y + 70.0, 17.0, if on { DARK } else { INK }, t);
            if hot && input.lmb_down {
                (self.gm.tab, self.gm.leaf) = (k, 0);
            }
        }
        let top = y + 114.0;
        if self.gm.tab == TABS.len() - 1 {
            for (k, (c, t)) in HELP.iter().enumerate() {
                let ry = top + k as f32 * 32.0;
                u.label(x + 28.0, ry, 17.0, [0.98, 0.85, 0.6, 1.0], c);
                u.label(x + 190.0, ry, 16.0, INK, t);
            }
        }
        let list = self.gm_list();
        let page = GRID.0 * GRID.1;
        let leaves = list.len().div_ceil(page).max(1);
        if input.wheel != 0.0 {
            self.gm.leaf = if input.wheel < 0.0 { self.gm.leaf + 1 } else { self.gm.leaf.saturating_sub(1) };
        }
        self.gm.leaf = self.gm.leaf.min(leaves - 1);
        for (k, (c, t, on)) in list.iter().skip(self.gm.leaf * page).take(page).enumerate() {
            let (bx, by) = (x + 24.0 + (k % GRID.0) as f32 * 206.0, top + (k / GRID.0) as f32 * 40.0);
            let hot = hit(bx, by, 200.0, 35.0);
            let tone = skin::cell(u, (bx, by, 200.0, 35.0), hot, *on);
            u.label(bx + 12.0, by + 8.0, 16.0, tone, t);
            if hot && input.lmb_down {
                order = Some(c.clone());
            }
        }
        if leaves > 1 {
            u.label(x + 24.0, y + bh - 156.0, 15.0, DIM, &format!("第 {} 页，共 {leaves} 页，滚轮翻页", self.gm.leaf + 1));
        }
        for (k, s) in self.gm.said.iter().enumerate() {
            u.label(x + 24.0, y + bh - 126.0 + k as f32 * 23.0, 15.0, if k + 1 == self.gm.said.len() { GOLD } else { DIM }, s);
        }
        u.rect(x + 24.0, y + bh - 52.0, bw - 48.0, 36.0, 7.0, [0.0, 0.0, 0.0, 0.5]);
        if self.gm.line.is_empty() {
            u.label(x + 36.0, y + bh - 43.0, 16.0, DIM, "也可以直接敲指令，回车执行，Tab 填上一条");
        } else {
            let line = format!("{}_", self.gm.line);
            u.label(x + 36.0, y + bh - 43.0, 16.0, INK, &line);
        }
        if let Some(c) = order {
            self.gm_run(&c);
        }
    }
    /// 右下角一直写着，免得忘了这一局不存
    pub(super) fn gm_mark(&self, u: &mut Ui) {
        if !self.gm.used || self.mode == Mode::Title {
            return;
        }
        let mut s = String::from("GM 测试中，这一局不存档");
        for (on, t) in [(self.gm.god, "不受伤"), (self.gm.fly, "飞行")] {
            if on {
                s += &format!("　{t}");
            }
        }
        let w = u.width(&s, 15.0);
        u.rect(u.w() - w - 40.0, u.h() - 35.0, w + 22.0, 27.0, 7.0, PLATE);
        u.label(u.w() - w - 29.0, u.h() - 31.0, 15.0, GOLD, &s);
    }
}
