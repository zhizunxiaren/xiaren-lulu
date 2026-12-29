//! 现场说明：按 F2，把周围有什么、身上怎样、最近发生了什么写成一份文字，给 AI 读。
//! 只读这局游戏，不改动它。坐标和 content 文件里写的一样：x 往东，y 往北，单位米。
use std::collections::{BTreeMap, VecDeque};

use engine::base::math::*;
use engine::world::sim::*;

use super::{Game, Input, Mode, TOOLS};
use crate::people;
use crate::story::Stage;
use crate::wild;

pub const FILE: &str = "lulu-scene.txt";
/// 看多远（米），一段里最多写几行，记住最近多少件事
const FAR: f32 = 20.0;
const ROWS: usize = 40;
const KEEP: usize = 60;
/// 比周围热这么多才值得说
const WARM: f32 = 15.0;

/// 最近发生的事
#[derive(Default)]
pub(super) struct Diary(VecDeque<Note>);
struct Note {
    /// 世界时间（秒）
    at: f64,
    what: String,
    /// 连着发生了几次
    n: u32,
}
impl Diary {
    pub fn note(&mut self, at: f64, what: String) {
        // 三秒内同样的事记成一件
        if let Some(o) = self.0.iter_mut().rev().take_while(|o| at - o.at < 3.0).find(|o| o.what == what) {
            o.n += 1;
            return;
        }
        if self.0.len() == KEEP {
            self.0.pop_front();
        }
        self.0.push_back(Note { at, what, n: 1 });
    }
}

/// 八个方向里的哪一个
fn compass(d: Vec2) -> &'static str {
    let k = (d.x.atan2(-d.y) / std::f32::consts::FRAC_PI_4).round() as i32;
    ["北", "东北", "东", "东南", "南", "西南", "西", "西北"][k.rem_euclid(8) as usize]
}
/// content 里的写法
fn spot(p: Vec3) -> String {
    // 加上 0 是为了不写出“-0.0”
    let r = |x: f32| (x * 10.0).round() / 10.0 + 0.0;
    format!("({:.1} {:.1})", r(p.x), r(-p.z))
}
fn section(out: &mut String, title: &str, mut rows: Vec<String>) {
    let more = rows.len().saturating_sub(ROWS);
    rows.truncate(ROWS);
    *out += &format!("\n【{title}】\n");
    if rows.is_empty() {
        *out += "没有\n";
    }
    rows.iter().for_each(|r| *out += &format!("- {r}\n"));
    if more > 0 {
        *out += &format!("- 还有 {more} 样，离得更远，没写\n");
    }
}

/// 周围的一件东西
struct Thing {
    ent: usize,
    /// 最近的一块，和它有多远
    near: (f32, Vec3),
    kg: f32,
    t: f32,
    parts: usize,
    burning: usize,
    char: f32,
    wet: f32,
    power: bool,
    speed: f32,
    fixed: bool,
    inside: Vec<String>,
}
impl Thing {
    /// 没什么特别的，同样的可以并成一行
    fn plain(&self, air: f32) -> bool {
        self.burning == 0 && self.char < 0.05 && self.wet < 0.1 && !self.power && self.speed < 0.2 && self.inside.is_empty() && (self.t - air).abs() < WARM
    }
}

impl Game {
    /// 最近的事里，这个世界时刻以后的：什么时候、什么事、连着几次
    pub fn events(&self, after: f64) -> Vec<(f64, String, u32)> {
        self.diary.0.iter().filter(|n| n.at > after).map(|n| (n.at, n.what.clone(), n.n)).collect()
    }
    /// 记下这一步里碎的、炸的、劈下来的。要在画面把这些取走之前调用
    pub(super) fn jot(&mut self) {
        let (now, me) = (self.sim.time, self.me.pos);
        for f in &self.sim.fx {
            let (what, p) = match f {
                Fx::Break { p, mat, .. } => (format!("{}碎了", self.sim.lib().get(*mat).title), *p),
                Fx::Boom { p, .. } => ("爆炸".to_string(), *p),
                Fx::Thunder { b, .. } => ("雷劈下来".to_string(), *b),
                _ => continue,
            };
            let d = p - me;
            self.diary.note(now, format!("{what}（{}边约 {:.0} 米）", compass(vec2(d.x, d.z)), (d.length() / 5.0).ceil() * 5.0));
        }
    }
    /// 写成文件，告诉玩家在哪
    pub(super) fn write_brief(&mut self) {
        let s = self.brief();
        self.say(match std::fs::write(FILE, s) {
            Ok(_) => format!("现场说明写好了：{}", std::path::absolute(FILE).map_or(FILE.into(), |p| p.to_string_lossy().into_owned())),
            Err(e) => format!("现场说明没写成：{e}"),
        });
    }
    /// 现在的现场，写成一份文字
    pub fn brief(&self) -> String {
        let (s, me) = (&self.sim, &self.me);
        let mode = match self.mode {
            Mode::Title => "主菜单",
            Mode::Island => "岛上",
            Mode::Lab => "实验场",
        };
        let mut out = format!("灰湾岛 {} 现场说明（{mode}）\n坐标是 (x y)，x 往东，y 往北，单位米，和 content 文件里的写法一样。括号里的英文是 content 里的名字。\n", env!("CARGO_PKG_VERSION"));
        section(&mut out, "时间和天气", self.when());
        section(&mut out, "玩家", self.who());
        section(&mut out, "脚下", self.soil());
        section(&mut out, &format!("周围 {FAR:.0} 米内的东西，从近到远"), self.things());
        let mut live = vec![];
        for n in &self.people.npcs {
            let mood = match n.mood {
                people::Mood::Calm => "平静",
                people::Mood::Flee => "在躲火",
                people::Mood::Shelter => "在躲雨",
                people::Mood::Swim => "泡在水里",
                people::Mood::Douse => "身上着火，跑向水边",
            };
            live.push((n.pos, format!("{}（{}）", n.title, n.name), mood, n.body));
        }
        for b in &self.wild.beasts {
            let mood = match b.mood {
                wild::Mood::Calm => "平静",
                wild::Mood::Alert => "盯着动静",
                wild::Mood::Flee => "在逃",
                wild::Mood::Hunt => "在追猎物",
                wild::Mood::Eat => "在吃东西",
            };
            let k = &self.wild.kinds[b.kind];
            live.push((b.pos, format!("{}（{}）", k.title, k.name), mood, b.body));
        }
        live.retain(|x| x.0.distance(me.pos) < FAR * 3.0);
        live.sort_by(|a, b| a.0.distance(me.pos).total_cmp(&b.0.distance(me.pos)));
        section(&mut out, &format!("周围 {:.0} 米内的人和动物", FAR * 3.0), live.into_iter().map(|(p, who, mood, b)| format!("{who} {}：{mood}{}", self.whence(p), body(&b))).collect());
        if self.mode == Mode::Island {
            section(&mut out, "任务", self.quests());
        }
        let mut old: Vec<String> = self.diary.0.iter().rev().take(ROWS).map(|n| format!("{:.0} 秒前：{}{}", s.time - n.at, n.what, if n.n > 1 { format!(" ×{}", n.n) } else { String::new() })).collect();
        old.reverse();
        section(&mut out, "最近发生的事，从早到晚", old);
        if !self.front.errors.is_empty() {
            section(&mut out, "content 里的错误", self.front.errors.clone());
        }
        out + &format!("\n{}\n", self.front.stats)
    }
    /// 在哪、哪个方向、多远
    fn whence(&self, p: Vec3) -> String {
        let d = p - self.me.pos;
        let up = if d.y.abs() > 1.5 { format!("，{} {:.1} 米", if d.y > 0.0 { "高出" } else { "低" }, d.y.abs()) } else { String::new() };
        format!("{} {}边 {:.1} 米{up}", spot(p), compass(vec2(d.x, d.z)), d.length())
    }
    fn when(&self) -> Vec<String> {
        let (s, f) = (&self.sim, &self.sim.field);
        let mut v = vec![format!("{:02}:{:02}，{}，这一局过了 {:.0} 秒", s.hour as u32, (s.hour.fract() * 60.0) as u32, s.sky.sky.title(), s.time)];
        let wind = f.wind_on(vec2(self.me.pos.x, self.me.pos.z));
        if wind.length() > 0.3 {
            v.push(format!("风每秒 {:.1} 米，往{}吹", wind.length(), compass(wind)));
        }
        if f.rain > 0.01 {
            v.push(format!("雨 {:.0}%", f.rain * 100.0));
        }
        v
    }
    fn who(&self) -> Vec<String> {
        let (s, me) = (&self.sim, &self.me);
        let d = me.dir();
        let look = if d.y > 0.5 { "，抬头" } else if d.y < -0.5 { "，低头" } else { "" };
        let mut v = vec![format!("在 {}，海拔 {:.1} 米，面朝{}{look}", spot(me.pos), me.pos.y, compass(vec2(d.x, d.z)))];
        let near = self.people.spots.iter().map(|p| (vec3(p.at.x, me.pos.y, p.at.y), p)).min_by(|a, b| a.0.distance(me.pos).total_cmp(&b.0.distance(me.pos)));
        if let Some((at, p)) = near {
            v.push(format!("最近的地点：{}（{}）{}", p.title, p.name, self.whence(at)));
        }
        let doing = [(me.climb, "在攀爬"), (me.glide, "在滑翔"), (me.swim, "在游泳"), (!me.grounded && !me.climb && !me.glide && !me.swim, "在半空"), (me.using > 0.0, "正在用工具")];
        let mut now: Vec<String> = doing.iter().filter(|x| x.0).map(|x| x.1.to_string()).collect();
        if me.pace > 0.3 {
            now.push(format!("每秒走 {:.1} 米", me.pace));
        }
        v.push(if now.is_empty() { "站着没动".into() } else { now.join("，") });
        let state = body(&me.state);
        v.push(format!("身上：体力 {:.0}%{}", me.breath * 100.0, if state.is_empty() { "，没有别的状况".into() } else { state }));
        let t = s.touch(me.pos - Vec3::Y * 0.87, 1.74);
        let mut feel = vec![format!("身边空气 {:.0} ℃", t.air)];
        if t.heat > 0.1 {
            feel.push(format!("火烤着 {:.1} 千瓦每平方米", t.heat));
        }
        if t.flame {
            feel.push("火焰挨着身体".into());
        }
        if let Some(m) = t.liquid.filter(|_| t.depth > 0.02) {
            feel.push(format!("{}没过脚 {:.1} 米，{:.0} ℃", s.lib().get(m).title, t.depth, t.liquid_t));
        }
        if t.smoke > 0.02 {
            feel.push(format!("烟 {:.0}%", t.smoke * 100.0));
        }
        if t.shock > 0.0 {
            feel.push("有电流过身体".into());
        }
        v.push(feel.join("，"));
        v.push(format!("当前工具：{}", TOOLS[me.tool].0));
        if let Some(i) = self.held_part() {
            v.push(format!("手里拿着：{}", s.describe(i).join("；")));
        }
        let list = |v: &[engine::world::stream::pocket::Pocketed]| v.iter().map(|p| format!("{} {:.1} 公斤", p.title, p.kg)).collect::<Vec<_>>().join("，");
        if !me.bag.items.is_empty() {
            v.push(format!("背包里（{:.0} / {:.0} 公斤）：{}", me.bag.kg(), me.bag.holds(), list(&me.bag.items)));
        }
        if !me.bag.worn.is_empty() {
            v.push(format!("身上穿戴：{}", list(&me.bag.worn)));
        }
        if self.rope.holding() {
            v.push("手里攥着绳子".into());
        }
        if let Some((at, what)) = self.target() {
            v.push(format!("准星指着 {}：{}", self.whence(at), if what.is_empty() { "地面或液面".into() } else { what.join("；") }));
        }
        v
    }
    fn soil(&self) -> Vec<String> {
        let (f, me) = (&self.sim.field, self.me.pos);
        let Some(c) = f.cell(me.x, me.z) else { return vec!["在加载的地面以外".into()] };
        let mut v = vec![format!("地面高 {:.1} 米，{:.0} ℃，草 {:.0}%，土湿 {:.0}%", f.ground(me.x, me.z), f.t[c], f.grass[c] * 100.0, f.moist(c) * 100.0)];
        if f.ice[c] > 0.01 {
            v.push(format!("冰厚 {:.2} 米", f.ice[c]));
        }
        // 周围地上的火、水和别的液体各有多少
        let (mut fire, mut pools) = ((0, None::<Vec2>), BTreeMap::<u16, (usize, f32, Vec2)>::new());
        let here = vec2(me.x, me.z);
        for i in f.around(here, FAR) {
            let p = f.pos(i);
            if f.fire[i] > 0.0 {
                fire = (fire.0 + 1, fire.1.filter(|q| q.distance(here) < p.distance(here)).or(Some(p)));
            }
            if let Some(m) = f.main_liquid(i).filter(|_| f.depth(i) > 0.03) {
                let e = pools.entry(m.0).or_insert((0, 0.0, p));
                e.0 += 1;
                e.1 = e.1.max(f.depth(i));
                e.2 = if p.distance(here) < e.2.distance(here) { p } else { e.2 };
            }
        }
        let area = engine::world::terrain::CELL.powi(2);
        let at = |p: Vec2| self.whence(vec3(p.x, me.y, p.y));
        if let (n, Some(p)) = fire {
            v.push(format!("地上着火约 {:.0} 平方米，最近的在 {}", n as f32 * area, at(p)));
        }
        for (m, (n, deep, p)) in pools {
            let m = self.sim.lib().get(engine::content::matter::MatId(m));
            v.push(format!("{}（{}）约 {:.0} 平方米，最深 {deep:.1} 米，最近的在 {}", m.title, m.name, n as f32 * area, at(p)));
        }
        let mut smoke = BTreeMap::<u16, (usize, f32)>::new();
        for c in self.sim.clouds.iter().filter(|c| c.p.distance(me) < FAR) {
            let e = smoke.entry(c.mat.0).or_default();
            *e = (e.0 + 1, e.1.max(c.t));
        }
        for (m, (n, t)) in smoke {
            v.push(format!("空中有{} {n} 团，最热 {t:.0} ℃", self.sim.lib().get(engine::content::matter::MatId(m)).title));
        }
        v
    }
    fn things(&self) -> Vec<String> {
        let (s, me) = (&self.sim, self.me.pos);
        let mut all: BTreeMap<usize, Thing> = BTreeMap::new();
        for (i, p) in s.parts.iter().enumerate().filter(|x| x.1.alive) {
            let (lo, hi) = s.part_aabb(i);
            let near = me.clamp(lo, hi).distance(me);
            // 大东西只要有一块够近，整件都算
            let e = all.entry(p.ent).or_insert(Thing { ent: p.ent, near: (f32::MAX, me), kg: 0.0, t: p.t, parts: 0, burning: 0, char: 0.0, wet: 0.0, power: false, speed: 0.0, fixed: false, inside: vec![] });
            if near < e.near.0 {
                e.near = (near, s.pos(i));
            }
            if let Some(m) = &p.mix {
                let l: Vec<String> = m.items.iter().filter(|x| x.1 > 0.01).map(|(m, k)| format!("{} {k:.1} 千克", s.lib().get(*m).title)).collect();
                if !l.is_empty() {
                    e.inside.push(format!("{}，{:.0} ℃", l.join("、"), p.t));
                }
            }
            e.kg += p.mass;
            e.t = if (p.t - 20.0).abs() > (e.t - 20.0).abs() { p.t } else { e.t };
            e.parts += 1;
            e.burning += p.burning as usize;
            e.char = e.char.max(p.char);
            e.wet += p.wet;
            e.power |= p.power > 0.0;
            e.speed = e.speed.max(s.phys.bodies.get(p.body).map_or(0.0, |b| b.linvel().length()));
            e.fixed |= s.is_fixed(i);
        }
        let mut list: Vec<Thing> = all.into_values().filter(|t| t.near.0 < FAR).collect();
        list.sort_by(|a, b| a.near.0.total_cmp(&b.near.0));
        let air = s.field.cell(me.x, me.z).map_or(20.0, |c| s.field.air[c]);
        let mut rows: Vec<(String, usize)> = vec![];
        let mut seen: BTreeMap<(&str, bool), usize> = BTreeMap::new();
        for t in &list {
            let e = &s.ents[t.ent];
            if t.plain(air) {
                if let Some(k) = seen.get(&(e.title.as_str(), t.fixed)) {
                    rows[*k].1 += 1;
                    continue;
                }
                seen.insert((&e.title, t.fixed), rows.len());
            }
            let title = if e.title.is_empty() { "碎块" } else { &e.title };
            let name = if e.name.is_empty() { String::new() } else { format!("（{}）", e.name) };
            let mut v = vec![format!("{:.1} 千克", t.kg)];
            v.extend((t.parts > 1).then(|| format!("{} 块", t.parts)));
            v.extend(t.fixed.then(|| "固定着".into()));
            v.extend((t.burning > 0).then(|| format!("{} 块在烧", t.burning)));
            v.extend(((t.t - air).abs() >= WARM).then(|| format!("{:.0} ℃", t.t)));
            v.extend((t.char >= 0.05).then(|| format!("最焦的一块烧焦 {:.0}%", t.char * 100.0)));
            v.extend((t.wet >= 0.1).then(|| format!("吸了 {:.1} 千克水", t.wet)));
            v.extend(t.power.then(|| "带电".into()));
            v.extend((t.speed >= 0.2).then(|| format!("在动，每秒 {:.1} 米", t.speed)));
            v.extend(t.inside.iter().map(|x| format!("里面有{x}")));
            rows.push((format!("{title}{name} {}：{}", self.whence(t.near.1), v.join("，")), 0));
        }
        let mut out: Vec<String> = rows.into_iter().map(|(r, n)| if n > 0 { format!("{r}；同样的还有 {n} 件") } else { r }).collect();
        // 绳子不属于哪件东西，拴着谁就说谁
        for x in s.strands() {
            let (a, b) = (x.pts[0], x.pts[x.pts.len() - 1]);
            if a.distance(me).min(b.distance(me)) < FAR {
                out.push(format!("绳子，从 {} 到 {}", self.whence(a), spot(b)));
            }
        }
        out
    }
    fn quests(&self) -> Vec<String> {
        let mut v = vec![];
        if let Some((q, stage)) = self.story.focus(&self.sim) {
            let how = if stage == Stage::Active { "在做" } else { "可以去接" };
            let to = self.story.target(&self.sim, &self.people, q).map_or(String::new(), |p| format!("，目标在 {}", self.whence(p)));
            v.push(format!("眼前：{}（{}），{how}{to}", q.title, q.name));
        }
        v.extend(self.story.others(&self.sim).iter().map(|(q, _)| format!("手上还有：{}（{}）", q.title, q.name)));
        if !self.story.done.is_empty() {
            v.push(format!("做完了：{}", self.story.done.join("、")));
        }
        v.push(format!("能用的工具：{}", TOOLS.iter().zip(self.story.tools).filter(|x| x.1).map(|x| x.0 .0).collect::<Vec<_>>().join("、")));
        v
    }
    /// 按下 F2 的那一帧写。菜单开着、暂停时也能写
    pub(super) fn ask_brief(&mut self, i: &Input) {
        if i.brief && self.mode != Mode::Title {
            self.write_brief();
        }
    }
}
/// 身上的状况，前面带逗号；没事是空的
fn body(b: &crate::body::Body) -> String {
    let list = [(b.burn, "着火"), (b.wet, "湿"), (b.cold, "冷"), (b.hot, "热"), (b.shock, "触电"), (b.choke, "呛")];
    list.iter().filter(|x| x.0 > 0.02).map(|x| format!("，{} {:.0}%", x.1, x.0 * 100.0)).collect()
}
