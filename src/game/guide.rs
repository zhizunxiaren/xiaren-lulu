//! 开头的引导：看玩家此刻的处境，说出下一步该做什么、按什么键。
//! 步骤写在 content/story.lulu 的 guide 里，每条是“条件 => 说法”，从上往下第一条成立的算数。
//! 只给建议，不影响任务能不能完成。
//!
//! 条件用 & 连接，前面加 ! 表示相反：
//!   near(地点, 米)  人在这个范围里     hold(物体)  手里拿着它，不写名字表示拿着任何东西
//!   tool(工具)      正拿着这件工具     late(秒)    任务已经做了这么久
//!   north(甲, 乙)   过了北边的甲线，直到退回南边的乙线
//!   swim()          正在水里
//!   其余的和任务的 when 一样，例如 burning(地点)
//!   any(名字)       有这样东西
//!   full(名字)      有这样一件，里头还盛着东西或者正烧着
//!   heat(多烫)      火烤在身上有这么厉害，12 往上歇不成
//!   water(公斤)     任务地点的锅里有这么多水
//!   has(工具)       法杖的这件本事已经醒了
//!   high(地点, 米)  人在这个地点上方这么高
//!   laid(物体, 地点, 米)  它就放在那里，不在手上
//!   hurt(几成)      身上的伤有这么重     cord()  背包里有绳子
//!   pack(名称)      背包里收着它，写显示出来的名字
//!   lamp()          灯塔的灯此刻有电
//!   tall(物体)      还高高地立着，没被放倒
//!   worn(名称)      正穿着它
//!   warm(名字, ℃)   它比这还烫，认 axle（灯轴）、lens（正在凉的那块玻璃，在锅里也算）和 kettle（熬油锅）
//!   soil(方)        背着这么多刨出来的土
//!   sunk()          那块玻璃埋在土里
//!   mired(秒)       灯轴陷进熔岩的壳里，这么久没挪动
//!   made()          手里是自己绑成的工具
//! 任务的 before 写法一样，在去找人接任务的路上说，教一样顺手的本事。不照做也行，说够 45 秒或者走远了就不再提。
//! 说法可以写几句，用 | 分开：在同一步停得越久，说得越具体。
//! 说法里的 {名字} 换成方向和距离，{@名字} 只标在画面上，不写进句子。名字可以是物体（最近的一件）、地点，或者
//!   lump 能拿去交差的散铁  glow 其中烫手的
//!   grass 附近的密草  dead 电缆上还没通电的那个断口
//!   damp 任务地点还没干透的大木料  blaze 正烧着的大木料  stray 落在木工场外头的好木料
//!   lens 一整块十五公斤以上的玻璃  cast 盛着整块玻璃的坩埚  shard 裂下来的碎玻璃  coal 还没塞进窑膛的木炭  mud 还露着、在冒气的泥
//!   axle 冰谷里的灯轴  rime 还挡着它的大块冰  breach 灯轴停在熔岩上时，路上或它背后还没结壳的地方
//!   fire 最近的火苗  sheep 还没进圈的羊  parched 还干着的地  ice 还冻着的地方
//!   shore 最近的岸，头顶有桥板、中间有桩子的方向不算近
//! {drop} 是放下手里东西的键，有柄的东西和别的不一样。
//! {dry} {water} {heat} {wet} {soak} {glow} 换成任务地点的柴烘干了几成、锅里多少水、多烫、地湿了几成、最近的湿木料含水几成、灯轴多烫。{cast} 单写时是正在凉的玻璃多烫，{oil} {reed} 是熬油锅里有多少油、多少芦苇段。
use std::collections::HashMap;

use engine::base::math::*;
use engine::content::lang::Def;

use super::{Game, Input, Mode};
use crate::story::{call, content, holds, mired, Stage, NAMES};

/// 同一步停留多少秒以后换下一句
const TIERS: [f32; 2] = [25.0, 60.0];

/// 路上教的一句话最多说多久
const LESSON: f32 = 45.0;
/// 比这烫的铁先别抱（℃）
const SCALD: f32 = 90.0;
/// 多重的一块玻璃才够磨透镜（公斤）
const WHOLE: f32 = 15.0;

/// 隔多久重新想一次
const STEP: f32 = 0.2;

#[derive(Default)]
pub(super) struct Guide {
    /// 陷住的灯轴在哪，多久没动了
    still: Option<(Vec3, f32)>,
    /// 现在显示的话
    pub text: String,
    wait: f32,
    /// 走过多远、转过多少镜头，两样都试过才算会了
    walked: f32,
    turned: f32,
    /// 柴最湿的时候有多湿
    soak: f32,
    /// 玩家算在河的哪一边
    north: Option<bool>,
    /// 人在南岸、过河的路断了多久
    cut: f32,
    /// 这句话指着哪里
    at: Option<Vec3>,
    /// 任务要用、现在找不着的东西：哪个任务、叫什么、说了多久
    gone: Option<(String, String, f32)>,
    /// 在每一步上一共停了多久
    stay: HashMap<(String, usize), f32>,
}
/// 提示里的叫法是补货单上的哪一样
fn made_of(name: &str) -> &str {
    match name {
        "coal" => "charcoal_pile",
        "reeds" => "reed_sheaf",
        _ => name,
    }
}
impl Guide {
    fn moved(&self) -> bool {
        self.walked > 2.0 && self.turned > 0.4
    }
    /// 马上重新想一遍
    pub fn hurry(&mut self) {
        self.wait = 0.0;
    }
}
impl Game {
    /// 现在该做什么；不需要说时为空
    pub fn guide(&self) -> &str {
        &self.guide.text
    }
    /// 这句话指着的地方，画面上的圆点画在这里
    pub fn guide_at(&self) -> Option<Vec3> {
        self.guide.at
    }
    pub(super) fn advise(&mut self, i: &Input, dt: f32) {
        self.guide.walked += self.me.pace * dt;
        self.guide.turned += i.look.length();
        self.guide.wait -= dt;
        if self.guide.wait > 0.0 {
            return;
        }
        self.guide.wait = STEP;
        self.guide.at = None;
        self.guide.text = if self.mode == Mode::Island { self.advice() } else { String::new() };
        // 贴着墙时两只手都占着，要动手的事先等一等
        if self.me.climb && ["左键", "右键", "按 E", "按 F", "按 G"].iter().any(|k| self.guide.text.contains(k)) {
            self.guide.text = "你正贴在墙上，腾不出手。往上爬到顶，或者按 E 松手".into();
        }
    }
    /// 在这一步停得越久，说得越具体
    fn tier(&mut self, q: &Def, line: usize, say: &str) -> String {
        let t = self.guide.stay.entry((q.name.clone(), line)).or_insert(0.0);
        if self.story.talk.is_none() {
            *t += STEP;
        }
        let slow = self.settings.ease.patience();
        let k = TIERS.iter().filter(|x| **x * slow <= *t).count();
        let v: Vec<&str> = say.split('|').collect();
        v[k.min(v.len() - 1)].trim().to_string()
    }
    fn advice(&mut self) -> String {
        let pg = self.sim.pg.clone();
        let Some((q, stage)) = self.story.focus(&self.sim).map(|(q, s)| (q.name.clone(), s)) else { return String::new() };
        let Some(q) = pg.def("quest", &q) else { return String::new() };
        if let Some(t) = self.cut_off(&q.name) {
            return t;
        }
        if stage != Stage::Active {
            if self.story.done.is_empty() && q.str("after").is_empty() && q.num("side", 0.0) == 0.0 && !self.guide.moved() && self.facing().is_none() {
                return "按 W A S D 走动，移动鼠标看看四周".into();
            }
            for (k, l) in q.lines("before").iter().enumerate() {
                let Some((cond, say)) = l.split_once("=>") else { continue };
                // 养伤的话要说到伤好：说一阵就换别的，会变成“坐下歇着”和“到营火边来”轮着说
                let old = !cond.contains("hurt(") && self.guide.stay.get(&(q.name.clone(), 100 + k)).is_some_and(|t| *t > LESSON * self.settings.ease.patience());
                if !old && cond.split('&').all(|c| self.fits_step(q, c.trim())) {
                    let say = self.tier(q, 100 + k, say);
                    return self.fill(q, &say);
                }
            }
            let Some(n) = self.people.npc(q.str("who")) else { return String::new() };
            let (name, at) = (n.title.clone(), n.pos);
            self.guide.at = Some(at + Vec3::Y * 1.2);
            let way = self.way(vec2(at.x, at.z));
            return self.tier(q, 99, &format!("走到{name}跟前，按 E 说话：{way} | 跟着画面上的金色圆点走，走到{name}跟前按 E：{way}"));
        }
        if let Some(t) = self.gone(q) {
            return t;
        }
        for (k, l) in q.lines("guide").iter().enumerate() {
            let (cond, say) = l.split_once("=>").unwrap_or(("", l));
            if cond.split('&').all(|c| self.fits_step(q, c.trim())) {
                let say = self.tier(q, k, say);
                let text = self.fill(q, &say);
                if let Some(t) = self.gone(q) {
                    return t;
                }
                let known = text.contains('刨') || text.contains("凉着");
                return if known { text } else { self.unearth(q).or_else(|| self.sunk(q)).unwrap_or(text) };
            }
        }
        // 没写步骤的任务：至少说清去哪
        match self.people.spot(q.str("at")) {
            Some(s) if self.off(s.at) > s.r + 6.0 => format!("去{}：{}", s.title, self.way(s.at)),
            _ => String::new(),
        }
    }
    /// 桥早就修过，可人又到了南岸（昏倒后在营地醒来），冰桥化了、木板烧了：往后的事都在北边，先说怎么过河
    fn cut_off(&mut self, q: &str) -> Option<String> {
        let (x, y) = (self.me.pos.x, -self.me.pos.z);
        let south = (-80.0..-36.0).contains(&y) && x.abs() < 60.0;
        let cut = q != "q2" && south && !self.me.swim && self.story.done.iter().any(|d| d == "q2") && !self.people.linked("south", "bank_n");
        // 路通不通要查一会儿才知道，连着几秒都不通才说
        self.guide.cut = if cut { self.guide.cut + STEP } else { 0.0 };
        if self.guide.cut < 4.0 {
            return None;
        }
        let (near, far) = (self.people.spot("bank_s")?.at, self.people.spot("bank_n")?.at);
        let to = |s: &mut Self, p: Vec2| {
            s.guide.at = Some(vec3(p.x, s.sim.ground(p.x, p.y) + 0.6, p.y));
            s.way(p)
        };
        Some(if y < -48.0 {
            format!("桥又断了，得再过一次河。走到水边：{}", to(self, near))
        } else if self.me.tool != 4 || self.me.held.is_some() {
            to(self, far);
            "桥又断了。按 5 拿出寒气，把水面冻出一条路".into()
        } else {
            format!("对准脚前的水面按住左键，冻硬了再往前走，一直冻到北岸：{}", to(self, far))
        })
    }
    fn fits_step(&mut self, q: &Def, c: &str) -> bool {
        if let Some(c) = c.strip_prefix('!') {
            return !self.fits_step(q, c.trim());
        }
        let (f, a) = call(c);
        let first = a.first().copied().unwrap_or("");
        let num = |i: usize| a.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
        match f {
            "" => true,
            "near" => self.locate(q, first).is_some_and(|p| self.off(vec2(p.x, p.z)) < num(1)),
            "any" => self.locate(q, first).is_some(),
            // 有一件里头还盛着东西，或者正烧着
            "full" => self.sim.parts.iter().any(|p| p.alive && self.sim.ents[p.ent].name == first && (p.burning || content(p) > 1.0)),
            "high" => self.people.spot(first).is_some_and(|s| {
                self.off(s.at) < s.r && self.me.pos.y - 0.87 > self.sim.field.ground(s.at.x, s.at.y) + num(1)
            }),
            // 人站的地方海拔有多少米
            "up" => self.me.pos.y - 0.87 > num(0),
            // 头顶两米内压着东西，比如人在桥底下
            "under" => self.sim.ray(self.me.pos + Vec3::Y * 0.5, Vec3::Y, 2.0).is_some(),
            "tool" => self.me.held.is_none() && NAMES.get(self.me.tool) == Some(&first),
            "has" => NAMES.iter().position(|n| *n == first).is_some_and(|k| self.story.tools[k]),
            "swim" => self.me.swim,
            "lamp" => self.sim.parts.iter().any(|p| p.alive && p.lamp && p.power > 0.0),
            "hurt" => self.me.state.hurt >= num(0),
            // 身上烤得有多厉害，12 往上就歇不成
            "heat" => self.me.felt.heat >= num(0),
            "cord" => self.me.bag.items.iter().any(|p| p.title == "绳子"),
            "pack" => self.me.bag.items.iter().any(|p| p.title == first),
            "tall" => (0..self.sim.parts.len()).any(|i| {
                let (p, at) = (&self.sim.parts[i], self.sim.pos(i));
                p.alive && self.sim.ents[p.ent].name == first && self.sim.is_fixed(i) && at.y > self.sim.field.ground(at.x, at.z) + 4.0
            }),
            "soil" => self.me.soil >= num(0),
            // 灯轴陷在壳里，好一会儿没挪动
            "mired" => {
                let Some(i) = self.axle().filter(|i| mired(&self.sim, *i)) else {
                    self.guide.still = None;
                    return false;
                };
                let p = self.sim.pos(i);
                let (was, t) = self.guide.still.filter(|s| s.0.distance(p) < 0.5).unwrap_or((p, 0.0));
                self.guide.still = Some((was, t + STEP));
                t > num(0)
            }
            "sunk" => self.lens().is_some_and(|i| self.sim.pos(i).y < self.sim.ground(self.sim.pos(i).x, self.sim.pos(i).z)),
            "warm" if first == "lens" => self.lens().or_else(|| self.cast()).is_some_and(|i| self.sim.parts[i].t > num(1)),
            "warm" if first == "kettle" => self.kettle().is_some_and(|i| self.sim.parts[i].t > num(1)),
            "warm" => self.axle().is_some_and(|i| self.sim.parts[i].t > num(1)),
            "worn" => self.me.bag.worn.iter().any(|p| p.title == first),
            "made" => self.me.held.as_ref().is_some_and(|h| h.wield.is_some() && self.sim.siblings(h.part).len() > 1),
            "laid" => self.people.spot(a.get(1).unwrap_or(&"")).is_some_and(|l| {
                let (s, mine) = (&self.sim, self.me.held.as_ref().map(|h| self.sim.parts[h.part].body));
                (0..s.parts.len()).any(|i| {
                    let (p, at) = (&s.parts[i], s.pos(i));
                    p.alive && p.level == 0 && Some(p.body) != mine && s.ents[p.ent].name == first && vec2(at.x, at.z).distance(l.at) < num(2) && self.full(first, i)
                })
            }),
            // 过了河就算在北岸，回到南岸才改口；站在河中间时不变
            "north" => {
                let y = -self.me.pos.z;
                let was = self.guide.north.unwrap_or(y > (num(0) + num(1)) / 2.0);
                let now = y > num(0) || was && y > num(1);
                self.guide.north = Some(now);
                now
            }
            "late" => self.story.active.get(&q.name).is_some_and(|t| *t >= num(0)),
            "water" => self.pot(q).0 >= num(0),
            "hold" => self.me.held.as_ref().is_some_and(|h| {
                first.is_empty() || first == "lens" && self.held_glass(h.part) >= WHOLE || first == "shard" && (0.8..WHOLE).contains(&self.held_glass(h.part)) || first == "lump" && self.scrap(h.part) || self.sim.ents[self.sim.parts[h.part].ent].name == first
            }),
            _ => holds(&mut self.sim, &mut self.people, c),
        }
    }
    fn fill(&mut self, q: &Def, say: &str) -> String {
        let mut out = String::new();
        let mut rest = say;
        while let Some((a, b)) = rest.split_once('{') {
            let (key, tail) = b.split_once('}').unwrap_or((b, ""));
            out += a;
            match key {
                "drop" => out += if self.wielding() { "按 E " } else { "按左键" },
                "dry" => out += &format!("{:.0}%", self.dry(q.str("at")) * 100.0),
                "water" => out += &format!("{:.0} 公斤", self.pot(q).0),
                "heat" => out += &format!("{:.0} ℃", self.pot(q).1),
                "oil" | "reed" => out += &format!("{:.0} 公斤", self.boiling(if key == "oil" { "oil" } else { "cut_reed" })),
                "glow" => out += &format!("{:.0} ℃", self.axle().map_or(0.0, |i| self.sim.parts[i].t)),
                "cast" => out += &format!("{:.0} ℃", self.lens().or_else(|| self.cast()).map_or(0.0, |i| self.sim.parts[i].t)),
                "soak" => out += &format!("{:.0}%", self.logs(q).iter().map(|l| l.1).next().unwrap_or(0.0) * 100.0),
                "wet" => out += &format!("{:.0}%", self.damp(q) * 100.0),
                _ => {
                    let (quiet, name) = key.strip_prefix('@').map_or((false, key), |k| (true, k));
                    if let Some(p) = self.locate(q, name) {
                        self.guide.at = Some(p);
                        if !quiet {
                            out += &self.way(vec2(p.x, p.z));
                        }
                    } else if self.supplied(q, name).is_some_and(|p| self.off(p) < 60.0 && self.sim.awake_at(p)) {
                        self.guide.gone = Some((q.name.clone(), name.into(), 0.0));
                    }
                }
            }
            rest = tail;
        }
        out + rest
    }
    /// 会补的东西原来放在哪
    fn supplied(&self, q: &Def, name: &str) -> Option<Vec2> {
        let name = made_of(name);
        q.lines("stock").iter().find_map(|l| {
            let mut v = l.split_whitespace();
            let (n, x, y) = (v.next()?, v.next()?.parse::<f32>().ok()?, v.next()?.parse::<f32>().ok()?);
            (n == name).then_some(vec2(x, -y))
        })
    }
    /// 要用的东西一件都没有了：补货只在人不在跟前时来，得叫人先走开，不然守着等不到
    fn gone(&mut self, q: &Def) -> Option<String> {
        let (of, name, t) = self.guide.gone.take()?;
        if of != q.name || t > 90.0 || self.locate(q, &name).is_some() {
            return None;
        }
        self.guide.at = None;
        let title = self.sim.pg.assets.get(made_of(&name)).map_or(name.clone(), |a| a.title.clone());
        self.guide.gone = Some((of, name, t + STEP));
        Some(format!("{title}没了，会有人补上。先走开二十步，等半分钟再回来"))
    }
    /// 圆点指着的东西被土埋住了：先刨出来，别的都做不了
    fn unearth(&mut self, q: &Def) -> Option<String> {
        // 做事的地方埋了，去拿别的东西来也没用，先看它
        let spot = self.people.spot(q.str("at")).filter(|l| self.off(l.at) < 90.0).map(|l| vec3(l.at.x, self.sim.ground(l.at.x, l.at.y), l.at.y));
        let at = [spot, self.guide.at].into_iter().flatten().find(|at| self.under(*at))?;
        self.guide.at = Some(at);
        Some(if self.me.tool == 1 { format!("被土埋住了。对准那里按右键，把土刨开：{}", self.way(vec2(at.x, at.z))) } else { "要用的东西被土埋住了。按 2 拿出锤子".into() })
    }
    /// 要点着的柴和人一个在坑里、一个在坑外，火全打在坑沿上。柴在坑里就站到坑边对着坑底喷
    fn sunk(&mut self, q: &Def) -> Option<String> {
        if !q.str("when").starts_with("burning(") || self.me.held.is_some() || !self.story.tools[2] {
            return None;
        }
        let l = self.people.spot(q.str("at")).filter(|l| self.off(l.at) < l.r + 6.0)?;
        let (s, feet, eye) = (&self.sim, self.me.pos.y - 0.9, self.me.pos + Vec3::Y * 0.6);
        let logs = (0..s.parts.len()).filter(|i| self.wood(*i) && vec2(s.pos(*i).x, s.pos(*i).z).distance(l.at) < l.r);
        let i = logs.max_by(|a, b| s.pos(*a).y.total_cmp(&s.pos(*b).y))?;
        let p = s.pos(i);
        let (d, way) = (p - eye, self.way(vec2(p.x, p.z)));
        let hit = s.ray(eye, d.normalize(), d.length() + 0.1).filter(|h| h.0.is_none());
        let seen = hit.is_none();
        // 反过来，人自己站在坑里：火全打在跟前的坑壁上
        if p.y > feet + 0.6 && hit.is_some_and(|h| h.1.distance(eye) < 3.0) {
            self.guide.at = Some(p);
            return Some(format!("你站在坑里，火全打在坑壁上。朝着坑壁一直走就能爬上去：{way}"));
        }
        if p.y > feet - 0.8 {
            return None;
        }
        self.guide.at = Some(p);
        Some(match seen {
            false => format!("柴掉进坑里了，坑沿挡着火。走到坑边上，能看见坑底：{way}"),
            true if self.me.tool != 2 => "柴在坑底。按 3 拿出火杖".into(),
            true => "就站在坑边，对准坑底的柴一直按住左键".into(),
        })
    }
    fn wood(&self, i: usize) -> bool {
        self.sim.parts[i].alive && Some(self.sim.parts[i].mat) == self.sim.lib().find("wood")
    }
    /// 这个地方剩下的东西是不是全在土里
    fn under(&self, at: Vec3) -> bool {
        let s = &self.sim;
        let off = |i: usize| vec2(s.pos(i).x - at.x, s.pos(i).z - at.z).length();
        let counts = |i: &usize| s.parts[*i].alive && off(*i) < 1.2 && (s.pos(*i).y - at.y).abs() < 4.0 && s.parts[*i].mass > 0.3 && (self.timber(*i) || !s.is_fixed(*i));
        let under = |i: usize| {
            let (a, b) = s.part_aabb(i);
            // 只露个尖也够不着
            a.y + (b.y - a.y) * 0.75 < s.ground((a.x + b.x) / 2.0, (a.z + b.z) / 2.0) - 0.05
        };
        let mut all: Vec<usize> = (0..s.parts.len()).filter(counts).collect();
        // 指的就是某一件时只看它，指的是地点时看那里剩下的全部
        if let Some(i) = all.iter().copied().find(|i| s.pos(*i).distance(at) < 0.05) {
            all = vec![i];
        } else if all.iter().any(|i| self.wood(*i)) {
            // 围着的石头露在外面不算数，要点的是柴
            all.retain(|i| self.wood(*i));
        }
        !all.is_empty() && all.into_iter().all(under)
    }
    /// 从水里往哪边上岸最近。每个方向找到头一块干地，一路上头顶有东西压着的要多算些路
    fn shore(&self) -> Option<Vec3> {
        let (s, me) = (&self.sim, vec2(self.me.pos.x, self.me.pos.z));
        let way = |k: usize| {
            let v = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 32.0);
            let r = (1..80).map(|i| i as f32 * 0.5).find(|r| s.ground(me.x + v.x * r, me.y + v.y * r) > 1.0)?;
            let shut = |d: f32| {
                [-0.4, 0.0, 0.4].iter().any(|o| {
                    let p = me + v * d + v.perp() * *o;
                    s.ray(vec3(p.x, s.ground(p.x, p.y).max(-0.4) + 0.2, p.y), Vec3::Y, 2.0).is_some_and(|h| h.0.is_some())
                })
            };
            let hard = (0..=(r * 2.0) as usize + 1).filter(|i| shut(*i as f32 * 0.5)).count();
            let p = me + v * (r + 0.5);
            Some((r + hard as f32 * 4.0, vec3(p.x, s.ground(p.x, p.y) + 0.3, p.y)))
        };
        (0..32).filter_map(way).min_by(|a, b| a.0.total_cmp(&b.0)).map(|w| w.1)
    }
    /// 一个名字指的是哪里，见文件开头
    fn locate(&self, q: &Def, name: &str) -> Option<Vec3> {
        let s = &self.sim;
        let spot = self.people.spot(q.str("at"));
        let cells = |ok: &dyn Fn(usize) -> bool, grow: f32| {
            let l = spot?;
            let v = s.field.around(l.at, l.r + grow).into_iter().filter(|c| ok(*c));
            v.map(|c| s.field.pos(c)).min_by(|a, b| self.off(*a).total_cmp(&self.off(*b)))
        };
        let near = |a: &Vec3, b: &Vec3| a.distance(self.me.pos).total_cmp(&b.distance(self.me.pos));
        let floor = |p: Vec2| vec3(p.x, s.ground(p.x, p.y).max(0.0) + 0.3, p.y);
        match name {
            "fire" => {
                let l = spot?;
                let part = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].burning).map(|i| s.pos(i));
                let part = part.filter(|p| vec2(p.x, p.z).distance(l.at) < l.r + 1.5);
                part.chain(cells(&|c| s.field.fire[c] > 0.0, 1.5).map(floor)).min_by(near)
            }
            // 明火压灭了、里头还闷着冒烟的，停手早了会复燃
            "smoke" => {
                let l = spot?;
                let ok = |i: &usize| s.ember(*i).is_some() && vec2(s.pos(*i).x, s.pos(*i).z).distance(l.at) < l.r + 1.5;
                (0..s.parts.len()).filter(ok).map(|i| s.pos(i)).min_by(near)
            }
            "shore" => self.shore(),
            // 任务地点还湿着的、正烧着的大木料
            "damp" => self.logs(q).first().map(|l| s.pos(l.0)),
            // 还好好的大木料，落在木工场外头
            "stray" => {
                let yard = self.people.spot("birch_yard")?;
                let ok = |i: &usize| {
                    let (p, d) = (&s.parts[*i], vec2(s.pos(*i).x, s.pos(*i).z).distance(yard.at));
                    p.alive && s.ents[p.ent].name == "timber" && !p.burning && p.mass >= 25.0 && p.char < 0.5 && (yard.r..yard.r + 40.0).contains(&d)
                };
                (0..s.parts.len()).filter(ok).map(|i| s.pos(i)).min_by(near)
            }
            "blaze" => {
                let l = spot?;
                let ok = |i: &usize| self.timber(*i) && s.parts[*i].burning && vec2(s.pos(*i).x, s.pos(*i).z).distance(l.at) < l.r + 4.0;
                (0..s.parts.len()).filter(ok).map(|i| s.pos(i)).min_by(near)
            }
            "lump" | "glow" => {
                let l = spot?;
                let ok = |i: &usize| self.scrap(*i) && self.me.held.as_ref().is_none_or(|h| s.parts[h.part].body != s.parts[*i].body);
                let v = (0..s.parts.len()).filter(ok).filter(|i| name == "lump" || s.parts[*i].t > SCALD && !s.parts[*i].burning);
                v.map(|i| s.pos(i)).filter(|p| vec2(p.x, p.z).distance(l.at) > l.r).min_by(near)
            }
            "sheep" => {
                let l = spot?;
                let out = self.people.npcs.iter().filter(|n| n.beast && vec2(n.pos.x, n.pos.z).distance(l.at) > l.r + 0.4);
                out.map(|n| n.pos).min_by(near)
            }
            "axle" => self.axle().map(|i| s.pos(i)),
            // 灯轴停在熔岩上的一块壳上，和任务地点不相连。先说人怎么到它跟前，再说它怎么滚回去
            "breach" => {
                let (i, l) = (self.axle()?, spot?.at);
                let flat = |i: usize| vec2(s.pos(i).x, s.pos(i).z);
                let at = flat(i);
                s.field.cell(at.x, at.y).filter(|c| s.field.molten(*c))?;
                // 轮子底下那一小片不看
                let by = |from: Vec2| at + (from - at).clamp_length_max(0.8);
                let me = vec2(self.me.pos.x, self.me.pos.z);
                if let Some(back) = self.red(by(l), l) {
                    return Some(self.red(me, by(me)).unwrap_or(back));
                }
                // 推它得站在后面：它只朝垂直于轴的方向滚，背着石台的那一侧要站得住人
                let wheel = s.siblings(i).iter().copied().max_by(|a, b| flat(*a).distance(at).total_cmp(&flat(*b).distance(at)))?;
                let n = (flat(wheel) - at).try_normalize()?.perp();
                let foot = at - n * n.dot(l - at).signum() * 1.3;
                self.red(foot, foot)
            }
            "lens" => self.lens().map(|i| s.pos(i)),
            "kettle" => self.kettle().map(|i| s.pos(i)),
            // 已经塞进窑膛的不算
            "mud" => {
                let ok = |i: &usize| s.parts[*i].alive && s.lib().get(s.parts[*i].mat).seeps.is_some() && s.rooted(*i) && s.ground(s.pos(*i).x, s.pos(*i).z) < s.pos(*i).y + 0.2;
                (0..s.parts.len()).filter(ok).map(|i| s.pos(i)).min_by(near)
            }
            "coal" => {
                let fire = self.people.spot("sand_fire")?;
                let ok = |i: &usize| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "charcoal_pile" && vec2(s.pos(*i).x, s.pos(*i).z).distance(fire.at) > fire.r + 0.4;
                (0..s.parts.len()).filter(ok).map(|i| s.pos(i)).min_by(near)
            }
            "cast" => self.cast().map(|i| s.pos(i)),
            // 摆好的大捆，或者自己砍下来的
            "reeds" => self.thing("reed_sheaf", false).or_else(|| self.thing("reed_pile", false)),
            // 只管旧窑这一片的，别处的窗玻璃不算
            "shard" => {
                let kiln = self.people.spot("sand_kiln")?.at;
                self.glass(|kg| (0.8..WHOLE).contains(&kg)).map(|i| s.pos(i)).filter(|p| vec2(p.x, p.z).distance(kiln) < 30.0)
            }
            "rime" => {
                let i = self.axle()?;
                let (c, ice) = (s.pos(i), s.lib().find("ice"));
                // 先是还冻在灯轴上的，剩下零碎的加起来不到五公斤就不管了，一推就掉；再是十八公斤以上、挡着轮子的
                let all = |ok: &dyn Fn(usize) -> bool| {
                    let ok = |j: &usize| s.parts[*j].alive && Some(s.parts[*j].mat) == ice && s.pos(*j).distance(c) < 2.4 && ok(*j);
                    (0..s.parts.len()).filter(ok).collect::<Vec<_>>()
                };
                let first = |v: Vec<usize>| v.into_iter().map(|j| s.pos(j)).min_by(near);
                let held = all(&|j| s.parts[j].body == s.parts[i].body);
                if held.iter().map(|j| s.parts[*j].mass).sum::<f32>() > 5.0 {
                    return first(held.into_iter().filter(|j| s.parts[*j].mass > 1.0).collect());
                }
                let to = self.people.spot("snow_crate")?.at;
                let to = (vec3(to.x, c.y, to.y) - c).normalize_or(Vec3::Z);
                first(all(&|j| s.parts[j].mass > 18.0 || s.parts[j].mass > 9.0 && s.pos(j).distance(c) < 1.0 && (s.pos(j) - c).dot(to) > 0.1))
            }
            // 中间那段有电，说明东边接好了，坏在西边
            "dead" => {
                let (e, w) = (self.people.spot("wire_e")?.at, self.people.spot("wire_w")?.at);
                let copper = s.lib().find("copper");
                let live = (0..s.parts.len()).any(|i| s.parts[i].alive && Some(s.parts[i].mat) == copper && s.parts[i].power > 0.0 && vec2(s.pos(i).x, s.pos(i).z).distance((e + w) / 2.0) < 0.6);
                Some(floor(if live { w } else { e }))
            }
            "grass" => {
                let me = vec2(self.me.pos.x, self.me.pos.z);
                let v = s.field.around(me, 16.0).into_iter().filter(|c| s.field.grass[*c] > 0.6 && s.field.depth(*c) < 0.01);
                // 一把够搓一根绳：四周也都得长着
                let thick = |c: &usize| {
                    let near = s.field.around(s.field.pos(*c), 0.8);
                    near.iter().map(|n| s.field.grass[*n]).sum::<f32>() > near.len() as f32 * 0.6
                };
                let v = v.filter(thick).map(|c| s.field.pos(c));
                v.min_by(|a, b| a.distance(me).total_cmp(&b.distance(me))).map(floor)
            }
            "parched" => cells(&|c| s.field.damp[c] <= 0.35 && s.field.depth(c) <= 0.01, 0.0).map(floor),
            // 先指身前够得着的，脚边的留到最后，免得把自己站的地方砸开
            "ice" => {
                let ice = |c: usize| s.field.ice[c] >= 0.02;
                let p = cells(&|c| ice(c) && self.off(s.field.pos(c)) > 2.0, 0.0).or_else(|| cells(&ice, 0.0))?;
                Some(vec3(p.x, s.field.level(p.x, p.y)?.0, p.y))
            }
            "pot" => self.pots(q).map(|i| s.pos(i)).next(),
            // 能搬走的东西看它现在在哪，其余的看地点
            _ => self.thing(name, false).or_else(|| self.people.spot(name).filter(|l| !l.item || !s.awake_at(l.at)).map(|l| floor(l.at) + Vec3::Y * 1.3)).or_else(|| self.thing(name, true)),
        }
    }
    /// 最近的一根灯轴，说的是中间那根长铁
    /// 离人最近的一块玻璃，不在锅里的；ok 挑公斤数
    fn glass(&self, ok: impl Fn(f32) -> bool) -> Option<usize> {
        let (s, glass) = (&self.sim, self.sim.lib().find("glass"));
        let far = |i: &usize| s.pos(*i).distance(self.me.pos);
        let fit = |i: &usize| s.parts[*i].alive && Some(s.parts[*i].mat) == glass && s.parts[*i].mix.is_none() && !s.is_fixed(*i) && ok(s.parts[*i].mass) && far(i) < 90.0;
        (0..s.parts.len()).filter(fit).min_by(|a, b| far(a).total_cmp(&far(b)))
    }
    fn held_glass(&self, i: usize) -> f32 {
        let p = &self.sim.parts[i];
        if p.mix.is_none() && Some(p.mat) == self.sim.lib().find("glass") { p.mass } else { 0.0 }
    }
    fn lens(&self) -> Option<usize> {
        self.glass(|kg| kg >= WHOLE)
    }
    /// 盛着一整块玻璃或玻璃液的锅
    fn cast(&self) -> Option<usize> {
        let s = &self.sim;
        let is = [s.lib().find("glass"), s.lib().find("molten_glass")];
        let full = |i: &usize| s.parts[*i].alive && s.pos(*i).distance(self.me.pos) < 90.0 && s.parts[*i].mix.as_ref().is_some_and(|x| x.items.iter().filter(|q| is.contains(&Some(q.0))).map(|q| q.1).sum::<f32>() >= WHOLE);
        // 里头是碎的不算，倒出来还是一堆碎片，得重新烧化
        (0..s.parts.len()).filter(full).find(|i| s.strained(*i).is_finite())
    }
    /// 熬油锅里盛东西的那一件
    fn kettle(&self) -> Option<usize> {
        let s = &self.sim;
        (0..s.parts.len()).find(|i| s.parts[*i].alive && s.parts[*i].mix.is_some() && s.ents[s.parts[*i].ent].name == "kettle")
    }
    /// 熬油锅里有多少公斤某样东西
    fn boiling(&self, mat: &str) -> f32 {
        let (s, mat) = (&self.sim, self.sim.lib().find(mat));
        self.kettle().and_then(|i| s.parts[i].mix.as_ref()).map_or(0.0, |x| x.items.iter().filter(|q| Some(q.0) == mat).map(|q| q.1).sum::<f32>()) + 0.0
    }
    fn axle(&self) -> Option<usize> {
        let (s, iron) = (&self.sim, self.sim.lib().find("iron"));
        let ok = |i: &usize| {
            let p = &s.parts[*i];
            p.alive
                && Some(p.mat) == iron
                && p.mass > 100.0
                && p.level == 0
                && ["axle", "axle_ice"].contains(&s.ents[p.ent].name.as_str())
        };
        (0..s.parts.len()).filter(ok).min_by(|a, b| {
            s.pos(*a)
                .distance(self.me.pos)
                .total_cmp(&s.pos(*b).distance(self.me.pos))
        })
    }
    /// 一块搬得动、分量也够看的散铁
    fn scrap(&self, i: usize) -> bool {
        let (s, p) = (&self.sim, &self.sim.parts[i]);
        p.alive && p.mix.is_none() && p.mass > 3.0 && Some(p.mat) == s.lib().find("iron") && !s.is_fixed(i) && s.body_mass(i) < super::hands::LIGHT && !["anvil", "cauldron"].contains(&s.ents[p.ent].name.as_str())
    }
    /// 坛子和桶碎了、漏空了，就不算还在
    fn full(&self, name: &str, i: usize) -> bool {
        !["acid_jar", "powder_keg", "oil_keg"].contains(&name) || self.sim.siblings(i).iter().any(|j| self.sim.parts[*j].mix.is_some())
    }
    /// 从 a 直着走到 b，头一处踩不得的熔岩
    fn red(&self, a: Vec2, b: Vec2) -> Option<Vec3> {
        let f = &self.sim.field;
        let open = |p: &Vec2| f.cell(p.x, p.y).is_some_and(|c| f.molten(c) && !f.holds(c) && !f.baked(c));
        let p = (0..=(a.distance(b) / 0.3) as usize).map(|k| a + (b - a).normalize_or_zero() * k as f32 * 0.3).find(open)?;
        Some(vec3(p.x, f.level(p.x, p.y)?.0, p.y))
    }
    /// 最近的一件还完好的物体
    fn thing(&self, name: &str, fixed: bool) -> Option<Vec3> {
        let s = &self.sim;
        let mut all: HashMap<usize, (usize, Vec3)> = HashMap::new();
        let whole = |i: &usize| self.full(name, *i);
        let mine = |i: &usize| s.parts[*i].alive && s.parts[*i].char < 0.5 && (fixed || !s.is_fixed(*i)) && s.ents[s.parts[*i].ent].name == name;
        // 有完好的就不去找碎片
        let sound = (0..s.parts.len()).filter(whole).any(|i| mine(&i) && s.parts[i].level == 0);
        for i in (0..s.parts.len()).filter(whole).filter(|i| mine(i) && (!sound || s.parts[*i].level == 0)) {
            let e = all.entry(s.parts[i].ent).or_insert((0, s.pos(i)));
            e.0 += 1;
        }
        let most = all.values().map(|e| e.0).max()?;
        let good = all.values().filter(|e| e.0 * 3 >= most * 2).map(|e| e.1);
        good.min_by(|a, b| a.distance(self.me.pos).total_cmp(&b.distance(self.me.pos)))
    }
    /// 任务地点里能盛东西的容器
    fn pots(&self, q: &Def) -> impl Iterator<Item = usize> + '_ {
        let (s, l) = (&self.sim, self.people.spot(q.str("at")));
        (0..s.parts.len()).filter(move |i| {
            let p = s.pos(*i);
            s.parts[*i].alive && s.parts[*i].mix.is_some() && l.is_some_and(|l| vec2(p.x, p.z).distance(l.at) < l.r)
        })
    }
    /// 任务地点的锅里有多少水、多烫
    fn pot(&self, q: &Def) -> (f32, f32) {
        let (s, water) = (&self.sim, self.sim.lib().find("water"));
        let v = self.pots(q).filter_map(|i| {
            let x = s.parts[i].mix.as_ref()?;
            Some((x.items.iter().filter(|w| Some(w.0) == water).map(|w| w.1).sum::<f32>().max(0.0), s.parts[i].t))
        });
        v.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0.0))
    }
    /// 任务地点的地湿了几成
    fn damp(&self, q: &Def) -> f32 {
        let Some(l) = self.people.spot(q.str("at")) else { return 0.0 };
        let (f, c) = (&self.sim.field, self.sim.field.around(l.at, l.r));
        c.iter().filter(|i| f.damp[**i] > 0.35 || f.depth(**i) > 0.01).count() as f32 / c.len().max(1) as f32
    }
    /// 这个地点最干的一块木头干到几成
    fn dry(&mut self, spot: &str) -> f32 {
        let Some(s) = self.people.spot(spot) else { return 0.0 };
        let wood = self.sim.lib().find("wood");
        let near = |i: &usize| {
            let (p, q) = (&self.sim.parts[*i], self.sim.pos(*i));
            p.alive && Some(p.mat) == wood && vec2(q.x, q.z).distance(s.at) < s.r + 0.3
        };
        let wet = (0..self.sim.parts.len()).filter(near).map(|i| self.sim.parts[i].wet).fold(f32::MAX, f32::min);
        self.guide.soak = if wet < 1e5 { self.guide.soak.max(wet) } else { 0.0 };
        if self.guide.soak > 0.01 { 1.0 - wet / self.guide.soak } else { 1.0 }
    }
    /// 做料用得上的整块木头
    fn timber(&self, i: usize) -> bool {
        let p = &self.sim.parts[i];
        p.alive && p.mass > 40.0 && !self.sim.is_fixed(i) && Some(p.mat) == self.sim.lib().find("wood")
    }
    /// 任务地点还不够干的大木料和各自的含水几成，近的在前
    fn logs(&self, q: &Def) -> Vec<(usize, f32)> {
        let Some(l) = self.people.spot(q.str("at")) else { return vec![] };
        let s = &self.sim;
        let far = |i: usize| s.pos(i).distance(self.me.pos);
        let ok = |i: &usize| self.timber(*i) && !s.parts[*i].burning && s.parts[*i].wet > 0.04 * s.parts[*i].mass && vec2(s.pos(*i).x, s.pos(*i).z).distance(l.at) < l.r + 6.0;
        let mut v: Vec<(usize, f32)> = (0..s.parts.len()).filter(ok).map(|i| (i, s.parts[i].wet / s.parts[i].mass)).collect();
        v.sort_by(|a, b| far(a.0).total_cmp(&far(b.0)));
        v
    }
    fn off(&self, p: Vec2) -> f32 {
        p.distance(vec2(self.me.pos.x, self.me.pos.z))
    }
    /// 从镜头看过去的方向和距离
    fn way(&self, p: Vec2) -> String {
        let d = p - vec2(self.me.pos.x, self.me.pos.z);
        let (f, r) = (vec2(-self.me.yaw.sin(), -self.me.yaw.cos()), vec2(self.me.yaw.cos(), -self.me.yaw.sin()));
        let a = d.dot(r).atan2(d.dot(f)).to_degrees();
        let side = if a > 0.0 { "右" } else { "左" };
        let dir = match a.abs() {
            x if x < 20.0 => "正前方".into(),
            x if x < 65.0 => format!("{side}前方"),
            x if x < 115.0 => format!("{side}边"),
            x if x < 155.0 => format!("{side}后方"),
            _ => "身后".into(),
        };
        format!("{dir} {:.0} 米", d.length())
    }
}
