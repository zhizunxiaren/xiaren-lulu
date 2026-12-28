//! 拿住飞在天上那面布的线，让风把人吊起来。认的是“绳子那头是不是一面兜得住风的大布”，不认它叫什么。
//! 光拿着线，人会一路被拖往下风，风筝跟着人走就借不到风；得另有一根绳子把人拴在地上，才离得了地。
//! 从桩子上拿线时，那根地绳顺手就系好了：按一下拿住，风把人带起来，按住放线、收线，再按一下松手。
//! 绳子怎么绷、拉力多大由世界算（`Sim::hang`、`Sim::hung`），这里管手上的操作和脚下的支撑。
use engine::base::math::*;
use engine::content::matter::MatId;
use engine::world::sim::{Sim, DT};
use engine::world::soft::Knot;

use super::cues::Cue;
use super::life::KG;
use super::player::Player;
use super::{Game, Input};
use crate::hero::{sail as hero, Deed};

/// 布有这么大（平方米）才拉得动人
const SAIL: f32 = 2.5;
/// 手够得着多远
const REACH: f32 = 4.2;
/// 线头离人这么近（米），不用对准也能拿
const BESIDE: f32 = 2.6;
/// 手举在身体中心往上多高
const HOLD: f32 = 0.85;
/// 地绳最长、最短多少米，每秒放多少、收多少
const LONGEST: f32 = 14.0;
const SHORTEST: f32 = 1.5;
const PAY: f32 = 1.6;
const REEL: f32 = 2.2;
/// 刚拿住线时不用按键，地绳自己慢慢放到这么长（米）
const FIRST: f32 = 9.0;
/// 离地高过这么多才来得及张开滑翔布
const JUMP: f32 = 2.5;
/// 两只手往回收绳子的劲（牛）
const ARM: f32 = 2200.0;
/// 风筝线滚一格放多少米，最短多长
const NOTCH: f32 = 0.5;
const CLOSE: f32 = 8.0;
/// 一根线最长多少米
const LONG: f32 = 29.9;
/// 后面两根提线比前面多收多少（米），尾巴被拽低，风筝就抬头借力；放出去就压平卸力。最多收、最多放，每秒调多少
const TRIM: (f32, f32, f32) = (1.3, -0.5, 0.35);
/// 左右两根线每秒捋匀多少米
const EVEN: f32 = 0.1;
/// 想要几倍体重的托力：等着起飞、吊在半空、收绳子往下、贴着桩子落地。
/// 吊着时比体重多出来的那份把地绳绷直，风筝往下风拽的劲才不会把人拖低
const WANT: (f32, f32, f32, f32) = (1.6, 1.7, 1.75, 0.85);
/// 地绳收到这么短就开始往下落
const NEAR: f32 = 3.2;
/// 鞋底的摩擦
const GRIP: f32 = 0.8;
/// 离地这么高才算吊起来了
const HIGH: f32 = 0.35;

/// 手里的一根线：编号、多长、风筝那头系在哪（部件自己的坐标）、原来系在哪
#[derive(Clone, Copy, Debug)]
struct Cord {
    id: usize,
    len: f32,
    kite: (usize, Vec3),
    home: (Option<usize>, Vec3),
    /// 系在风筝的前头还是后头，-1 到 1
    aft: f32,
}
/// 拴在地上的那根
#[derive(Clone, Copy, Debug)]
struct Stake {
    id: usize,
    len: f32,
    part: Option<usize>,
    /// 系在部件上时是部件自己的坐标
    at: Vec3,
}
#[derive(Clone, Debug)]
pub(crate) struct Line {
    cords: Vec<Cord>,
    stake: Option<Stake>,
    mat: MatId,
    /// 脚底被拖着滑的速度，和自己迈步走的分开算
    pub slide: Vec3,
    /// 这一帧里世界已经走过几步，身体挪了多少
    ahead: Vec3,
    /// 在空中多久了，离地多高，拉力多大（牛，抹平了的）
    pub aloft: f32,
    pub high: f32,
    pull: f32,
    /// 往上的那一份拉力，和后面的提线多收了多少
    lift: f32,
    trim: f32,
    /// 正收绳子下来，落地就松手
    down: bool,
    /// 在高处要松手，已经提醒过一次
    sure: bool,
    /// 这一帧正往回收地绳
    reel: bool,
    /// 没拴地，被拖出去多远
    dragged: f32,
    told: bool,
    /// 还没自己动过绳子：地绳自动放
    auto: bool,
}
fn place(sim: &Sim, (part, at): (Option<usize>, Vec3)) -> Option<Vec3> {
    match part {
        None => Some(at),
        Some(i) => sim.parts.get(i).filter(|p| p.alive).map(|_| sim.pose(i).transform_point(at)),
    }
}
fn local(sim: &Sim, part: Option<usize>, at: Vec3) -> Vec3 {
    part.map_or(at, |i| sim.pose(i).inverse_transform_point(at))
}
fn hand(me: &Player) -> Vec3 {
    me.pos + Vec3::Y * HOLD
}
impl Player {
    /// 被风筝吊在半空
    pub fn hoisted(&self) -> bool {
        self.line.as_ref().is_some_and(|l| l.aloft > 0.0)
    }
}
impl Game {
    /// 准星指着的、或者指着的东西上系着的风筝线：一头是大布，另一头挨在一起的都算一把
    fn kite_lines(&self) -> Option<Vec<Cord>> {
        if self.me.line.is_some() || self.me.held.is_some() || self.rope.holding() {
            return None;
        }
        let (o, d) = (self.cam.origin(&self.me), self.me.dir());
        let aim = self.aim(REACH);
        let far = aim.as_ref().map_or(REACH + 1.5, |a| a.dist + 0.1);
        let near = |p: Vec3| p.distance(self.me.eye()) < REACH + 0.2;
        let on = self.sim.strand_at(o, d, far).filter(|s| near(s.1)).map(|s| s.0);
        let part = aim.and_then(|a| a.part);
        let post = part.map(|p| self.sim.parts[p].ent);
        // 没对准也行：准星上没有别的能拿的东西，线头又在身边几步以内
        let idle = part.is_none_or(|p| self.sim.is_fixed(p));
        let beside = |p: Vec3| idle && (p - self.me.pos).with_y(0.0).length() < BESIDE && (p.y - self.me.pos.y).abs() < 2.0;
        // 每根绳子的低头、高头；高头得在一面大布上
        let all: Vec<(Cord, Vec3)> = self.sim.strands().iter().filter_map(|s| {
            let [a, b] = self.sim.ends(s.id)?;
            let (low, top) = if a.1.y < b.1.y { (a, b) } else { (b, a) };
            let i = top.0.filter(|_| s.id == on.unwrap_or(s.id) || near(low.1))?;
            let lofty = !self.sim.is_fixed(i) && top.1.y - low.1.y > 2.0;
            let cord = Cord { id: s.id, len: self.sim.length(s.id), kite: (i, local(&self.sim, Some(i), top.1)), home: (low.0, local(&self.sim, low.0, low.1)), aft: 0.0 };
            lofty.then_some((cord, low.1))
        }).collect();
        let mine = |c: &&(Cord, Vec3)| on.map_or(false, |id| id == c.0.id) || c.0.home.0.is_some_and(|p| Some(self.sim.parts[p].ent) == post);
        let gap = |c: &&(Cord, Vec3)| c.1.distance(self.me.pos);
        let first = all.iter().find(mine).or_else(|| all.iter().filter(|c| beside(c.1)).min_by(|a, b| gap(a).total_cmp(&gap(b))))?;
        let body = self.sim.parts[first.0.kite.0].body;
        let area: f32 = self.sim.sail(first.0.kite.0).iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum();
        if area < SAIL {
            return None;
        }
        Some(all.iter().filter(|c| self.sim.parts[c.0.kite.0].body == body && c.1.distance(first.1) < 1.0).map(|c| c.0).collect())
    }
    /// 把几根线从一处换到另一处：各自变长、变短多少，风筝的样子不变
    fn rehang(&mut self, cords: &[Cord], mat: MatId, to: impl Fn(&Sim, &Cord) -> Option<(Option<usize>, Vec3)>) -> Vec<Cord> {
        let mut out = vec![];
        for c in cords {
            let (Some(top), Some([a, b])) = (place(&self.sim, (Some(c.kite.0), c.kite.1)), self.sim.ends(c.id)) else { continue };
            let was = if a.0 == Some(c.kite.0) { b.1 } else { a.1 };
            let Some((part, at)) = to(&self.sim, c) else { continue };
            let len = (c.len + top.distance(at) - top.distance(was)).max(top.distance(at)).clamp(0.3, LONG);
            self.sim.untie(c.id);
            if let Some(id) = self.sim.tie_with(mat, Knot { part: Some(c.kite.0), at: top }, Knot { part, at }, len) {
                out.push(Cord { id, len, ..*c });
            }
        }
        out
    }
    /// 解下桩上的线，攥在手里
    pub(super) fn take_line(&mut self) -> bool {
        let Some(cords) = self.kite_lines() else { return false };
        let Some(mat) = self.sim.strands().iter().find(|s| s.id == cords[0].id).map(|s| s.mat) else { return false };
        let (at, home) = (hand(&self.me), cords[0].home);
        let cords = self.rehang(&cords, mat, |_, _| Some((None, at)));
        if cords.is_empty() {
            return false;
        }
        // 风筝总在人的下风头：离人远的是后提线
        let w = (self.sim.pos(cords[0].kite.0) - at).with_y(0.0).normalize_or_zero();
        let along: Vec<f32> = cords.iter().map(|c| place(&self.sim, (Some(c.kite.0), c.kite.1)).map_or(0.0, |p| p.dot(w))).collect();
        let (lo, hi) = along.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        let cords: Vec<Cord> = cords.iter().zip(&along).map(|(c, x)| Cord { aft: if hi - lo > 0.5 { (x - (lo + hi) / 2.0).signum() } else { 0.0 }, ..*c }).collect();
        self.me.tool = 0;
        self.do_now(Deed::Lash, 0.4);
        self.cue(Cue::Grab);
        self.me.line = Some(Line { cords, stake: None, mat, slide: Vec3::ZERO, ahead: Vec3::ZERO, aloft: 0.0, high: 0.0, pull: 0.0, lift: 0.0, trim: 0.0, down: false, sure: false, reel: false, dragged: 0.0, told: false, auto: true });
        // 线原来系在哪，地绳就系在哪
        if let Some((part, foot)) = place(&self.sim, home).map(|p| (home.0, p)).filter(|_| home.0.is_none_or(|p| self.holds(p))) {
            self.root(part, foot);
        }
        true
    }
    /// 松手。桩子就在跟前就系回去，不然线头落在脚下，绊在地上，随时能再捡起来
    pub(super) fn drop_line(&mut self) {
        let Some(l) = self.me.line.take() else { return };
        self.sim.let_down();
        if let Some(s) = l.stake {
            self.sim.untie(s.id);
        }
        let me = self.me.pos;
        let floor = vec3(me.x, self.sim.ground(me.x, me.z) + 0.03, me.z);
        // 几根线绊在同一处，按最远的那根算
        let tops: Vec<Vec3> = l.cords.iter().filter_map(|c| place(&self.sim, (Some(c.kite.0), c.kite.1))).collect();
        let far = tops.iter().copied().max_by(|a, b| a.distance(me).total_cmp(&b.distance(me))).unwrap_or(me);
        self.rehang(&l.cords, l.mat, |sim, c| {
            // 拴着地绳的，顺着绳子就能把线送回桩上
            let Some(home) = place(sim, c.home).filter(|p| c.home.0.is_some() && (l.stake.is_some() || p.distance(me) < 5.0)) else { return Some((None, floor)) };
            if tops.iter().all(|p| p.distance(home) < LONG) {
                return Some((c.home.0, home));
            }
            // 风筝飞得太远，线够不着桩子：就绊在离桩子最近、够得着的地上
            let near = (1..20).map(|k| home.lerp(floor, k as f32 / 20.0)).map(|p| p.with_y(sim.ground(p.x, p.z) + 0.03));
            Some((None, near.into_iter().find(|p| p.distance(far) < LONG - 2.0).unwrap_or(floor)))
        });
        self.me.vel += l.slide;
        self.cue(Cue::Place);
    }
    /// 存档时先系回桩上，存完原样拿回来：世界一步没走，什么都不变
    pub(super) fn park(&mut self) -> Option<Line> {
        let l = self.me.line.take()?;
        self.sim.let_down();
        if let Some(s) = l.stake {
            self.sim.untie(s.id);
        }
        let me = self.me.pos;
        let floor = vec3(me.x, self.sim.ground(me.x, me.z) + 0.03, me.z);
        let cords = self.rehang(&l.cords, l.mat, |sim, c| {
            // 离桩子太远、线够不着的，就近绊在脚下的地上
            let top = place(sim, (Some(c.kite.0), c.kite.1))?;
            Some(place(sim, c.home).filter(|p| c.home.0.is_some() && p.distance(top) < LONG).map_or((None, floor), |p| (c.home.0, p)))
        });
        Some(Line { cords, ..l })
    }
    pub(super) fn unpark(&mut self, l: Option<Line>) {
        let Some(l) = l else { return };
        let at = hand(&self.me);
        let cords = self.rehang(&l.cords, l.mat, |_, _| Some((None, at)));
        let stake = l.stake.and_then(|s| {
            let foot = place(&self.sim, (s.part, s.at))?;
            let id = self.sim.tie_with(l.mat, Knot { part: s.part, at: foot }, Knot { part: None, at }, s.len.max(foot.distance(at)))?;
            Some(Stake { id, ..s })
        });
        if !cords.is_empty() {
            self.me.line = Some(Line { cords, stake, ..l });
        }
    }
    /// 搬不动的东西才拴得住人
    fn holds(&self, part: usize) -> bool {
        self.sim.is_fixed(part) || self.sim.body_mass(part) >= 400.0
    }
    /// 从 at 拉一根地绳到手上
    fn root(&mut self, part: Option<usize>, at: Vec3) -> bool {
        let Some(mat) = self.me.line.as_ref().map(|l| l.mat) else { return false };
        let to = hand(&self.me);
        let len = (at.distance(to) + 0.3).max(SHORTEST);
        let Some(id) = self.sim.tie_with(mat, Knot { part, at }, Knot { part: None, at: to }, len) else { return false };
        let stake = Stake { id, len, part, at: local(&self.sim, part, at) };
        let l = self.me.line.as_mut().unwrap();
        (l.stake, l.dragged) = (Some(stake), 0.0);
        true
    }
    /// 拴上、解开地绳
    fn stake(&mut self) {
        let Some(l) = &self.me.line else { return };
        if let Some(s) = l.stake {
            if l.aloft > 0.0 && l.high > 1.5 {
                return self.say("人还在半空，先按住左键收绳子下来");
            }
            self.sim.untie(s.id);
            self.me.line.as_mut().unwrap().stake = None;
            return self.cue(Cue::Grab);
        }
        let spot = self.sight().spot.filter(|s| s.1.distance(self.me.eye()) < REACH + 0.2);
        let Some((part, at)) = spot else {
            self.refuse();
            return self.say("对准木桩或脚边的地面再按 G");
        };
        // 要拴在搬不动的东西上
        if part.is_some_and(|p| !self.holds(p)) {
            self.refuse();
            return self.say("这个太轻，拴不住人，换个扎在地里的");
        }
        if !self.root(part, at) {
            self.refuse();
            return self.say("这里系不住");
        }
        self.sim.event("tie");
        self.do_now(Deed::Lash, 0.4);
        self.cue(Cue::Place);
    }
    /// 每帧：看按了什么键，放线收线。返回手上是不是被它占着
    pub(super) fn line_step(&mut self, i: &Input, dt: f32) -> bool {
        if self.me.line.is_none() {
            return false;
        }
        let gone = |c: &Cord, sim: &Sim| sim.ends(c.id).is_none() || !sim.parts[c.kite.0].alive;
        let l = self.me.line.as_mut().unwrap();
        l.ahead = Vec3::ZERO;
        l.cords.retain(|c| !gone(c, &self.sim));
        if l.stake.is_some_and(|s| self.sim.ends(s.id).is_none()) {
            l.stake = None;
            self.say("地绳断了");
        }
        let l = self.me.line.as_mut().unwrap();
        if l.cords.is_empty() || self.me.swim || self.me.state.stiff() || self.me.life.down > 0.0 {
            self.drop_line();
            return true;
        }
        if i.tie {
            self.stake();
        }
        let l = self.me.line.as_mut().unwrap();
        let up = l.aloft > 0.0;
        if i.take {
            // 高处松手，背上有滑翔布就张开飘下去
            if up && l.high > JUMP && self.me.bail(&self.sim) {
                self.drop_line();
                return true;
            }
            let l = self.me.line.as_mut().unwrap();
            if up && l.high > 1.5 && l.stake.is_some() && !l.down {
                l.down = true;
                self.say("正收着绳子下来，落地就松手");
                return true;
            }
            if l.high > JUMP && !l.sure {
                l.sure = true;
                let s = format!("离地还有 {:.0} 米，松手会摔。真要松就再按一次 E", l.high);
                self.say(s);
                return true;
            }
            self.drop_line();
            return true;
        }
        if l.down && (self.me.grounded || l.high < 0.25) {
            self.drop_line();
            return true;
        }
        // 按住右键放绳子、按住左键收绳子；吊着的时候前后键也行
        let drive = (i.rmb as i32 as f32 - i.lmb as i32 as f32 + if up { i.fwd } else { 0.0 }).clamp(-1.0, 1.0);
        if up && drive > 0.0 {
            (l.down, l.sure) = (false, false);
        }
        l.auto &= drive == 0.0 && !l.down;
        let easy = l.auto && up && l.stake.is_some_and(|s| s.len < FIRST);
        let by = if l.down { -REEL } else if easy { PAY } else if up { drive * if drive > 0.0 { PAY } else { REEL } } else { 0.0 };
        l.reel = by < 0.0;
        let at = self.me.pos + Vec3::Y * HOLD;
        if let Some(s) = l.stake.as_mut().filter(|_| by != 0.0) {
            // 快放到头了慢慢放，不会猛地一顿
            let by = by.min((LONGEST - s.len) * 1.5 + 0.1);
            // 收不动的时候绳子还是那么长，不会先短下去
            let foot = place(&self.sim, (s.part, s.at)).map_or(0.0, |f| f.distance(at) - 0.15);
            let to = (s.len + by * dt).max(foot.min(s.len)).clamp(SHORTEST, LONGEST);
            if self.sim.pay(s.id, to) {
                s.len = to;
            }
        }
        // 手上一直在调提线：要力气就让风筝抬头，要下去就压平
        let kg = (KG + self.me.bag.kg()) * 9.81;
        let want = match l.stake {
            None => None,
            Some(s) if up && l.reel => Some(if s.len < NEAR { WANT.3 } else { WANT.2 }),
            Some(_) => Some(if up { WANT.1 } else { WANT.0 }),
        };
        let to = want.map_or((-l.trim).clamp(-1.0, 1.0), |w| (w - l.lift / kg) * 3.0).clamp(-4.0, 1.0) * TRIM.2 * dt;
        let to = (l.trim + to).clamp(TRIM.1, TRIM.0);
        // 左右两根慢慢捋成一样长，风筝才不往一边歪
        let even = |aft: f32| {
            let of: Vec<f32> = l.cords.iter().filter(|c| c.aft == aft).map(|c| c.len).collect();
            of.iter().sum::<f32>() / of.len().max(1) as f32
        };
        let mean = [even(-1.0), even(1.0)];
        for c in l.cords.iter_mut().filter(|c| c.aft != 0.0) {
            let level = (mean[(c.aft > 0.0) as usize] - c.len).clamp(-EVEN * dt, EVEN * dt);
            let len = c.len + level - (to - l.trim) * c.aft * 0.5;
            if self.sim.pay(c.id, len) {
                c.len = len;
            }
        }
        l.trim = to;
        // 滚轮管风筝线：四根一起放、一起收
        if i.wheel != 0.0 {
            let most = l.cords.iter().map(|c| c.len).fold(0.0, f32::max);
            let least = l.cords.iter().map(|c| c.len).fold(f32::MAX, f32::min);
            let by = (i.wheel * NOTCH).clamp((CLOSE - least).min(0.0), (28.0 - most).max(0.0));
            for c in &mut l.cords {
                if self.sim.pay(c.id, c.len + by) {
                    c.len += by;
                }
            }
        }
        // 没拴地，被拖着走了一段：说一次为什么
        if l.stake.is_none() && l.dragged > 5.0 && !l.told {
            l.told = true;
            self.say("人跟着风跑，风筝就借不到风。把自己拴在地上才吊得起来");
        }
        true
    }
    /// 世界走一步之前：线头都在手里，下面吊着多重的人
    pub(super) fn line_hang(&mut self) {
        let Some(l) = &self.me.line else { return };
        let at = hand(&self.me) + l.ahead;
        for id in l.cords.iter().map(|c| c.id).chain(l.stake.map(|s| s.id)) {
            self.sim.haul(id, 1, at);
        }
        let kg = KG + self.me.bag.kg();
        let (mut v, mut hung) = (self.me.vel + l.slide, at);
        // 地绳快绷直了，膝盖和胳膊先缓一缓，不会硬生生一下扯断
        if let Some((s, foot)) = l.stake.and_then(|s| Some((s, place(&self.sim, (s.part, s.at))?))) {
            let out = at - foot;
            let u = out.normalize_or_zero();
            let slack = s.len - out.length();
            // 已经过头的往回收，不让世界一把拽回来
            let most = if slack > 0.0 || self.me.grounded { slack.max(0.0) / 0.5 + 0.25 } else { (slack / 0.25).max(-3.0) };
            hung = foot + u * out.length().min(s.len);
            v -= u * (v.dot(u) - most).max(0.0);
            // 往下收：两只手倒着绳子把自己拽过去，手劲就这么大
            if l.reel && out.length() > SHORTEST {
                v -= u * (v.dot(u) + REEL).clamp(0.0, ARM / kg * DT);
            }
        }
        self.sim.hang(hung, v, kg);
    }
    /// 世界走了一步：绳子、风和重量把人带成什么速度
    pub(super) fn line_hung(&mut self) {
        let floor = super::fly::floor(&self.sim, self.me.pos);
        let me = &mut self.me;
        let Some(l) = &mut me.line else { return };
        let Some((v, _)) = self.sim.hung() else { return };
        // 只算风筝那几根的劲。地绳绷着的那份跟它对着干，算在一起就看不出风筝拉得太狠
        let f: Vec3 = l.cords.iter().map(|c| self.sim.tug(c.id)).sum();
        l.pull += (f.length() - l.pull) * (1.0 - (-DT * 4.0).exp());
        l.lift += (f.y - l.lift) * (1.0 - (-DT * 4.0).exp());
        let flat = |v: Vec3| v.with_y(0.0);
        if me.grounded {
            // 脚踩着地：拉力先跟鞋底的摩擦较劲，剩下的才拖得动人
            let load = GRIP * (-v.y).max(0.0);
            let slide = l.slide + flat(v - me.vel - l.slide);
            l.slide = slide - slide.clamp_length_max(load);
            me.vel.y = if v.y > 0.02 { v.y } else { 0.0 };
            l.aloft = 0.0;
        } else {
            // 离了地，走路的速度和被拖的速度就是一回事
            me.vel = v;
            l.slide = Vec3::ZERO;
            l.aloft += DT;
        }
        l.high = me.pos.y + l.ahead.y - floor;
        l.ahead += (me.vel + l.slide) * DT;
        if l.stake.is_none() {
            l.dragged += flat(l.slide + if me.grounded { Vec3::ZERO } else { me.vel }).length() * DT;
        }
        if l.stake.is_some() && l.high > 3.0 && l.aloft > 1.5 {
            self.sim.event("hoist");
        }
    }
    /// 手举在头上攥着线，交给画人的
    pub(super) fn line_pose(&self) -> Option<hero::Sail> {
        let l = self.me.line.as_ref()?;
        let kite = self.sim.pos(l.cords.first()?.kite.0);
        let d = kite - self.me.pos;
        let yaw = if l.aloft > 0.0 { (-d.x).atan2(-d.z) } else { self.me.yaw };
        let turn = Quat::from_rotation_y(yaw);
        let at = hand(&self.me);
        Some(hero::Sail {
            hold: [-1.0, 1.0].map(|k| at + turn * Vec3::X * k * 0.09),
            turn,
            air: self.sim.wind_at(self.me.pos) - self.me.vel,
            lift: (l.pull / ((KG + self.me.bag.kg()) * 9.81)).min(1.2),
            stall: 0.0,
            high: l.high,
        })
    }
    pub(super) fn line_note(&self) -> Option<(String, Option<&'static str>)> {
        let l = self.me.line.as_ref()?;
        let pull = format!("线上拉力 {:.0} 公斤", l.pull / 9.81);
        let Some(s) = l.stake else {
            let warn = (l.dragged > 1.5).then_some("被风筝拖着跑：得有根绳子把人拴在地上");
            return Some((pull, warn));
        };
        Some((if l.high > HIGH { format!("离地 {:.0} 米　地绳放出 {:.0} 米　{pull}", l.high, s.len) } else { format!("拴好了　{pull}") }, None))
    }
    pub(super) fn line_keys(&self) -> Option<&'static str> {
        let l = self.me.line.as_ref()?;
        Some(match (l.aloft > 0.0, l.stake.is_some()) {
            _ if l.down => "正收绳子下来　按住右键 不下了，接着往上飞",
            (true, true) if self.sim.happened.contains(crate::story::GLIDE) => "按住右键 放绳子往上升　按住左键 收绳子往下降　E 松手，张开滑翔布",
            (true, true) => "按住右键 放绳子往上升　按住左键 收绳子往下降　E 下来松手",
            (false, true) => "站着别动，等风把人提起来　E 松手",
            (_, false) => "对准木桩或地面按 G，把自己拴在地上　E 松手",
        })
    }
    /// 准星指着能拿的风筝线时的提示
    pub(super) fn line_tip(&self) -> Option<String> {
        self.kite_lines().map(|_| "E　拿住风筝线，让风把人带起来".into())
    }
    /// 正拿着风筝线：离地多高、地绳多长（没拴是 0）、拉力多少牛
    pub fn hoist(&self) -> Option<(f32, f32, f32)> {
        self.me.line.as_ref().map(|l| (l.high, l.stake.map_or(0.0, |s| s.len), l.pull))
    }
}
