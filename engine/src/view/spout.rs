//! 口子里喷出来的气，和快憋不住的容器。
//! 喷多远、多粗、多浓，全由喷流自己的力度推；水蒸气刚出口看不见，掺了冷空气、凉到露点以下才凝成白雾，
//! 掺得太稀又化掉。别的气按它本来的颜色。快撑破的容器，壁一鼓一鼓、嘎吱作响，从最弱的那块边上漏气。
//! 只看气和壁的特性，不认是哪种气、哪种罐子。没有喷着的、没有憋着的就不花时间。
use super::audio::Stuff;
use super::fx::smooth;
use super::guise;
use super::render::{Extra, FxInst};
use crate::base::math::*;
use crate::content::matter::{MatId, Matter};
use crate::world::chem::press::{ATM, Head};
use crate::world::sim::{Mix, Sim};
use std::collections::HashMap;

/// 喷流出口几倍口径以内不减速；看得见的边每走一米宽出多少米（和 world/sim/jet.rs 的 CORE、WIDEN 是同一股）
const CORE: f32 = 6.2;
const FLARE: f32 = 0.17;
/// 气比动量掺得匀，早一点变淡
const BLEND: f32 = 0.85;
/// 每公斤雾、每公斤有颜色的气挡住多少平方米的光
const FOG: f32 = 170.0;
const TINT: f32 = 40.0;
/// 空气里平常含着几成水汽
const HUMID: f32 = 0.6;
/// 最远画多长（米），一团最多活多久（秒）
const REACH: f32 = 13.0;
const LINGER: f32 = 1.5;
/// 慢到这么多就不再是一股，散进风里了（米/秒）
const TIRED: f32 = 2.2;
/// 一共最多几团在飞；多远以外不画
const MOST: usize = 170;
const SIGHT: f32 = 70.0;
/// 憋到撑破它的几成开始有动静；动静到几成开始漏
const UNEASY: f32 = 0.40;
const LEAKY: f32 = 0.30;
/// 封死的容器里，液体离烧开还差多少度就开始不安分（水壶烧开前会响）；只凭这个最多到几成
const SIMMER: f32 = 38.0;
const SINGS: f32 = 0.6;

/// 凝得成液的那一份：多少开烧开，潜热除以气体常数，气体常数，占几成
#[derive(Clone, Copy, Debug)]
struct Dew {
    at: f32,
    steep: f32,
    r: f32,
    share: f32,
    /// 空气里本来就有它
    common: bool,
}
/// 一口气：什么颜色、多浓的颜色、多热、热容多大、凝不凝
#[derive(Clone, Copy, Debug)]
pub(super) struct Breath {
    color: Vec3,
    tint: f32,
    t: f32,
    cp: f32,
    dew: Option<Dew>,
}
impl Dew {
    /// 气温 t（开）时空气里最多容得下几成（按重量）
    fn hold(&self, t: f32) -> f32 {
        let y = (self.steep * (1.0 / self.at - 1.0 / t.max(120.0))).exp().min(1.0);
        let (a, b) = (y / self.r, (1.0 - y) / 287.0);
        a / (a + b)
    }
}
impl Breath {
    /// 这几样气掺在一起、t 度
    pub fn of(lib: &Matter, gases: &[(MatId, f32)], t: f32, common: impl Fn(MatId) -> bool) -> Breath {
        let sum = gases.iter().map(|g| g.1).sum::<f32>();
        let mut b = Breath { color: Vec3::ONE, tint: 0.0, t: t + 273.0, cp: 1.0, dew: None };
        if sum <= 0.0 {
            return b;
        }
        let (mut color, mut cp, mut seen) = (Vec3::ZERO, 0.0, 0.0);
        for (m, kg) in gases {
            let (m, share, g) = (*m, kg / sum, lib.get(*m));
            cp += g.cp * share;
            let own = Vec3::from_array(g.color);
            let (lum, vivid) = (own.dot(vec3(0.30, 0.55, 0.15)), own.max_element() - own.min_element());
            // 有颜色的、发黑的看得见；灰白没颜色的气是透明的
            let tint = smooth(0.06, 0.30, vivid).max(smooth(0.58, 0.42, lum)) * share;
            seen += tint;
            let grey = Vec3::splat(lum);
            color += (grey + (own - grey) * 1.15).clamp(Vec3::splat(0.02), Vec3::ONE) * tint;
            let from = lib.mats.iter().filter(|x| x.boils == Some(m) && x.leaves.is_none()).min_by(|a, b| a.boil.total_cmp(&b.boil));
            if let Some(w) = from.filter(|_| b.dew.is_none_or(|d| share > d.share)) {
                let at = w.boil + 273.0;
                let r = ATM / (g.density.max(0.01) * at.max(291.0));
                b.dew = Some(Dew { at, steep: w.latent_boil * 1000.0 / r, r, share, common: common(m) });
            }
        }
        b.cp = cp;
        b.tint = seen;
        if seen > 0.0 {
            b.color = color / seen;
        }
        b
    }
    /// 掺了空气、只剩 f 成的时候，凝出来的雾占几成
    fn fog(&self, f: f32, air: f32) -> f32 {
        let Some(d) = self.dew else { return 0.0 };
        let air = air + 273.0;
        let damp = if d.common { HUMID * d.hold(air) } else { 0.0 };
        let t = air + (self.t - air) * f * self.cp / (f * self.cp + 1.0 - f);
        // 凝的时候放热，凝不了那么多
        (f * d.share + (1.0 - f) * damp - d.hold(t)).max(0.0) * 0.7
    }
    /// 看过去几成被挡住，和什么颜色。f 是还剩几成，wide 是那里多宽
    fn veil(&self, f: f32, wide: f32, air: f32) -> (f32, Vec3) {
        let (fog, own) = (FOG * self.fog(f, air), TINT * self.tint * f);
        let a = 1.0 - (-(fog + own) * 1.2 * wide).exp();
        (a, (Vec3::splat(0.93) * fog + self.color * own) / (fog + own).max(1e-6))
    }
}
/// 一股气此刻怎么喷：从哪、朝哪、折成一样密的空气从多宽的口子出来、多快
#[derive(Clone, Copy, Debug)]
pub(super) struct Gush {
    pub at: Vec3,
    pub dir: Vec3,
    pub wide: f32,
    pub fast: f32,
}
impl Gush {
    pub fn new(at: Vec3, dir: Vec3, force: f32, fast: f32) -> Gush {
        let fast = fast.max(1.0);
        Gush { at, dir, wide: 2.0 * (force.max(0.0) / (1.2 * std::f32::consts::PI * fast * fast)).sqrt(), fast }
    }
    /// 喷出去 t 秒走了多远
    fn gone(&self, t: f32) -> f32 {
        let core = CORE * self.wide;
        let early = core / self.fast;
        if t < early { self.fast * t } else { (core * core + 2.0 * core * self.fast * (t - early)).sqrt() }
    }
    /// 走到 x 要几秒
    fn takes(&self, x: f32) -> f32 {
        let core = CORE * self.wide;
        if x < core { x / self.fast } else { core / self.fast + (x * x - core * core) / (2.0 * core * self.fast) }
    }
    /// x 处还剩几成是它
    fn left(&self, x: f32) -> f32 {
        (CORE * BLEND * self.wide / x.max(1e-4)).min(1.0)
    }
    fn girth(&self, x: f32) -> f32 {
        self.wide * 0.6 + FLARE * x
    }
    /// 看得见的是从哪到哪
    fn span(&self, b: &Breath, air: f32) -> Option<(f32, f32)> {
        let (mut from, mut to) = (None, 0.0);
        let mut x = self.wide.max(0.002);
        while x < REACH && self.takes(x) < LINGER && self.fast * CORE * self.wide > TIRED * x {
            if b.veil(self.left(x), self.girth(x) * 2.0, air).0 > 0.035 {
                from = from.or(Some(x));
                to = x;
            }
            x *= 1.12;
        }
        from.map(|a| (a, to))
    }
}
/// 飞出去的一团
struct Wad {
    g: Gush,
    b: Breath,
    age: f32,
    end: f32,
    seed: f32,
    air: f32,
    wind: Vec3,
    /// 前面多远有东西挡着，它的面朝哪
    wall: Option<(f32, Vec3)>,
}
impl Wad {
    fn show(&self, k: f32) -> FxInst {
        let x = self.g.gone(self.age);
        let r = self.g.girth(x);
        let turn = self.seed * std::f32::consts::TAU;
        let (u, v) = self.g.dir.any_orthonormal_pair();
        let mut p = self.g.at + self.g.dir * x + (u * turn.cos() + v * turn.sin()) * r * 0.38;
        if let Some((far, n)) = self.wall.filter(|w| x > w.0) {
            // 撞上了：顺着面往四下摊开
            let side = (u * turn.cos() + v * turn.sin()).reject_from_normalized(n).normalize_or(u);
            let on = self.g.dir.reject_from_normalized(n);
            p = self.g.at + self.g.dir * far + (side + on).normalize_or(side) * (x - far) * 0.6 + n * r * 0.5;
        }
        // 慢下来以后就随风走，比空气热的往上飘
        let late = self.age / self.end;
        p += self.wind * self.age * late * 0.7 + Vec3::Y * ((self.b.t - self.air - 273.0) / 300.0).clamp(-0.4, 1.2) * self.age * self.age * 0.5;
        let (a, c) = self.b.veil(self.g.left(x), r * 2.0, self.air);
        let a = a.min(0.62) * k * (1.0 - late).powf(0.8) * smooth(0.0, 0.06, late);
        FxInst { ps: [p.x, p.y, p.z, r * 1.25], c: [c.x, c.y, c.z, a], k: [1.0, turn + self.age * (self.seed - 0.5) * 5.0, self.seed, self.age * 3.0], vel: [0.0, 0.0, 0.0, 0.15 + 0.75 * late] }
    }
}
/// 一处在喷的
struct Line {
    g: Gush,
    b: Breath,
    span: Option<(f32, f32)>,
    wall: Option<(f32, Vec3)>,
    air: f32,
    /// 攒到几团了，刚才还在不在喷
    due: f32,
    live: bool,
    k: f32,
    /// 口子多粗（米）
    bore: f32,
    leak: bool,
}
/// 快撑不住的容器：离撑破几成，下一声还要多久，刚才那一下过去多久
#[derive(Clone, Copy, Default)]
struct Tense {
    k: f32,
    next: f32,
    since: f32,
    seen: bool,
}
/// 嘎吱一声：在哪、什么声、多大一件、离撑破几成
pub(super) struct Groan {
    pub at: Vec3,
    pub stuff: Stuff,
    pub size: f32,
    pub k: f32,
}
#[derive(Default)]
pub struct Spouts {
    lines: HashMap<(usize, u32), Line>,
    wads: Vec<Wad>,
    tense: HashMap<usize, Tense>,
    /// 各块壁往外鼓了多少
    bulge: HashMap<usize, Vec3>,
    /// 刚才还憋着气的容器：在哪、里头是什么气、过去多久了。它在那儿炸开，就是憋破的
    held: Vec<(Vec3, Breath, f32)>,
    clock: f32,
    /// 嘶嘶声：多响、在哪、中间的音有多高
    pub hiss: (f32, Vec3, f32),
}
/// 喷气有多响（离一米远，0 到 1）和音有多高：响度跟着喷流的功率走，口子越小、喷得越快声音越尖
pub fn voice(force: f32, fast: f32, bore: f32) -> (f32, f32) {
    let watts = 0.5 * force * fast;
    ((watts / 40_000.0).powf(0.26).min(1.5), (0.12 * fast / bore.max(1e-4)).clamp(200.0, 5200.0))
}
/// 离撑破几成
fn strain(sim: &Sim, i: usize) -> f32 {
    sim.pressure(i).map_or(0.0, |(p, most)| ((p - ATM) / (most - ATM).max(1.0)).clamp(0.0, 1.0))
}
/// 封死的容器里装着快烧开的东西：开了会成什么气，离开还有多近（0 到 1）。留了口子的憋不起来
fn simmer(sim: &Sim, x: &Mix, t: f32) -> Option<(MatId, f32)> {
    if !x.vents.is_empty() {
        return None;
    }
    let near = |m: &(MatId, f32)| {
        let w = sim.lib().get(m.0);
        w.boils.filter(|_| m.1 > 0.02).map(|g| (g, smooth(w.boil - SIMMER, w.boil, t)))
    };
    x.items.iter().filter_map(near).filter(|n| n.1 > 0.0).max_by(|a, b| a.1.total_cmp(&b.1))
}
fn breath(sim: &Sim, x: &Mix, t: f32) -> Breath {
    Breath::of(sim.lib(), &x.gases, t, |m| sim.steamy(m))
}
impl Spouts {
    /// 过一帧。返回这一帧嘎吱响的
    pub(super) fn update(&mut self, sim: &Sim, rng: &mut Rng, dt: f32, eye: Vec3, less: bool) -> Vec<Groan> {
        self.clock = (self.clock + dt) % 1000.0;
        self.lines.values_mut().for_each(|l| l.live = false);
        self.tense.values_mut().for_each(|l| l.seen = false);
        self.bulge.clear();
        self.held.iter_mut().for_each(|h| h.2 += dt);
        self.held.retain(|h| h.2 < 0.3);
        for j in sim.jets() {
            let Some(p) = sim.parts.get(j.part).filter(|p| p.alive) else { continue };
            let w = sim.seen(j.part);
            let g = Gush::new(w.transform_point(j.vent.at + j.vent.aim * neck(j.vent.r)), w.rotation * j.vent.aim, j.force, j.fast);
            if let Some(x) = p.mix.as_ref().filter(|_| g.at.distance(eye) < SIGHT) {
                let (b, key) = (breath(sim, x, p.t), j.vent.at.to_array().map(|v| (v * 500.0) as i32 as u32));
                self.feed(sim, (j.part, key[0] ^ key[1] << 10 ^ key[2] << 20), g, (!x.gases.is_empty()).then_some(b), j.vent.r * 2.0, false);
            }
        }
        let mut groans = vec![];
        for (i, p) in sim.parts.iter().enumerate() {
            if let Some(x) = p.mix.as_ref().filter(|x| p.alive && !x.open) {
                let far = sim.pos(i).distance(eye);
                if far < SIGHT && (x.gas > 1e-4 || p.t > 60.0) {
                    self.brace(sim, rng, dt, i, x, far, &mut groans);
                }
            }
        }
        self.tense.retain(|_, t| t.seen);
        self.puff(sim, rng, dt, eye, less);
        groans
    }
    /// 这一处现在喷成这样
    fn feed(&mut self, sim: &Sim, key: (usize, u32), g: Gush, b: Option<Breath>, bore: f32, leak: bool) {
        let air = sim.air(g.at);
        let l = self.lines.entry(key).or_insert_with(|| Line { g, b: Breath::of(sim.lib(), &[], 20.0, |_| false), span: None, wall: None, air, due: 0.0, live: true, k: 0.0, bore, leak });
        (l.g, l.bore, l.live, l.air) = (g, bore, true, air);
        l.b = b.unwrap_or(l.b);
    }
    fn puff(&mut self, sim: &Sim, rng: &mut Rng, dt: f32, eye: Vec3, less: bool) {
        let mut loud = (0.0f32, Vec3::ZERO, 0.0f32);
        let room = MOST / if less { 3 } else { 1 };
        for l in self.lines.values_mut() {
            l.k += (l.live as u8 as f32 - l.k) * (dt / if l.live { 0.05 } else { 0.10 }).min(1.0);
            if !l.live {
                continue;
            }
            let far = l.g.at.distance(eye);
            let (gain, hz) = voice(l.g.wide.powi(2) * l.g.fast.powi(2) * 0.942, l.g.fast, l.bore);
            let near = gain / (1.0 + far * far * 0.035);
            loud = (loud.0.max(near), loud.1 + (l.g.at - eye) * near, loud.2 + hz * near);
            l.span = l.g.span(&l.b, l.air);
            let Some((from, to)) = l.span else { continue };
            // 挡在前面的东西，先让开自己的壁
            let o = l.g.at + l.g.dir * 0.06;
            l.wall = sim.ray(o, l.g.dir, to).map(|h| (h.1.distance(l.g.at), h.2));
            let life = l.g.takes(to).max(0.12);
            let n = (if l.leak { 7.0 } else { 9.0 + 3.0 * to.min(6.0) }) * if less || far > 25.0 { 0.45 } else { 1.0 };
            l.due += dt * n / life;
            while l.due >= 1.0 {
                l.due -= 1.0;
                if self.wads.len() < room {
                    let wind = sim.field.wind_on(vec2(l.g.at.x, l.g.at.z));
                    self.wads.push(Wad { g: l.g, b: l.b, age: l.g.takes(from) + l.due * life / n, end: life * rng.r(0.85, 1.1), seed: rng.f(), air: l.air, wind: vec3(wind.x, 0.0, wind.y), wall: l.wall });
                }
            }
            l.due = l.due.min(1.0);
        }
        self.lines.retain(|_, l| l.live || l.k > 0.02);
        for w in &mut self.wads {
            w.age += dt;
        }
        self.wads.retain(|w| w.age < w.end);
        // 几处一起喷，听最响的那处，方向和高低按响度平均
        let sum = self.lines.values().filter(|l| l.live).map(|l| voice(l.g.wide.powi(2) * l.g.fast.powi(2) * 0.942, l.g.fast, l.bore).0 / (1.0 + l.g.at.distance_squared(eye) * 0.035)).sum::<f32>().max(1e-6);
        self.hiss = if loud.0 > 1e-3 { (loud.0, eye + loud.1 / sum, loud.2 / sum) } else { (0.0, eye, 3000.0) };
    }
    /// 憋着气的容器：壁往外鼓，隔一会儿嘎吱一声；快到头了，从最弱的一块两边漏气
    #[allow(clippy::too_many_arguments)]
    fn brace(&mut self, sim: &Sim, rng: &mut Rng, dt: f32, i: usize, x: &Mix, far: f32, out: &mut Vec<Groan>) {
        let soon = simmer(sim, x, sim.parts[i].t);
        let k = ((strain(sim, i) - UNEASY) / (1.0 - UNEASY)).max(soon.map_or(0.0, |s| s.1 * SINGS));
        if k <= 0.0 {
            return;
        }
        let t = self.tense.entry(i).or_insert(Tense { next: 0.4, since: 9.0, ..Default::default() });
        (t.k, t.seen) = (k, true);
        t.since += dt;
        t.next -= dt * (0.5 + 7.0 * k * k);
        let (pose, now) = (sim.seen(i), self.clock);
        let walls: Vec<usize> = sim.parts[i].bonds.iter().map(|b| b.0).filter(|j| sim.parts[*j].alive).collect();
        let side = |j: usize| {
            let l = pose.inverse_transform_point(sim.seen(j).translation);
            (vec2(l.x, l.z).length() > x.r * 0.5).then_some(l)
        };
        // 最撑不住的一块：烫软的、砸过的、烧焦的
        let weak = walls.iter().copied().filter(|j| side(*j).is_some()).min_by(|a, b| firm(sim, *a).total_cmp(&firm(sim, *b)));
        if t.next <= 0.0 {
            (t.next, t.since) = (rng.r(0.6, 1.4), 0.0);
            if let Some(j) = weak {
                let m = sim.lib().get(sim.parts[j].mat);
                let build = guise::Build { thin: 0.8, hollow: 1.0, full: x.level(sim.lib()) };
                out.push(Groan { at: sim.pos(j), stuff: guise::voice(m, sim.parts[j].t, 0.0, build), size: (x.h.max(x.r * 2.0)).clamp(0.1, 1.6), k });
            }
        }
        // 憋着什么漏什么；还没烧开的，先冒的是它自己的汽
        let b = if x.gas > 1e-4 { breath(sim, x, sim.parts[i].t) } else if let Some((m, _)) = soon { Breath::of(sim.lib(), &[(m, 1.0)], sim.parts[i].t.max(100.0), |m| sim.steamy(m)) } else { return };
        // 里头有自己会炸的，炸开就是炸药的样子
        let lib = sim.lib();
        if !lib.mixed(x.items.iter().map(|q| q.0)).into_iter().any(|r| lib.reactions[r].blast) {
            self.held.push((pose.translation, b, 0.0));
        }
        if far > 30.0 {
            return;
        }
        // 每响一下往外一挣，再慢慢回一点；越到后来越停不下来
        let kick = (-t.since * 9.0).exp();
        for j in walls {
            let Some(l) = side(j) else {
                let up = (pose.inverse_transform_point(sim.seen(j).translation).y).signum();
                self.bulge.insert(j, pose.rotation * Vec3::Y * up * x.r * 0.035 * (k * k + 0.5 * k * kick));
                continue;
            };
            let shake = (now * (31.0 + 3.0 * (j % 5) as f32) + j as f32 * 1.7).sin() * k.powi(3) * 0.25;
            let far = x.r * (0.065 * k * k + 0.045 * k * kick + 0.02 * shake) * if Some(j) == weak { 1.6 } else { 1.0 };
            self.bulge.insert(j, pose.rotation * vec3(l.x, 0.0, l.z).normalize_or_zero() * far);
        }
        let (Some(j), Some(h)) = (weak, sim.cooped(i)) else { return };
        if k > LEAKY {
            self.seep(sim, i, j, x, h, b, (k - LEAKY) / (1.0 - LEAKY));
        }
    }
    /// 从 j 这块壁的两条边上往外漏
    #[allow(clippy::too_many_arguments)]
    fn seep(&mut self, sim: &Sim, i: usize, j: usize, x: &Mix, h: Head, b: Breath, k: f32) {
        let pose = sim.seen(i);
        let l = pose.inverse_transform_point(sim.seen(j).translation);
        let n = sim.parts[i].bonds.iter().filter(|b| { let q = pose.inverse_transform_point(sim.seen(b.0).translation); vec2(q.x, q.z).length() > x.r * 0.5 }).count().max(3);
        let (a, half) = (l.z.atan2(l.x), std::f32::consts::PI / n as f32);
        let fast = h.puff.speed(h.p, h.t);
        for (n, (turn, up)) in [(half, 0.30), (-half, 0.18), (half, 0.02), (-half, 0.40)].into_iter().enumerate() {
            // 缝一条条地开，刚开的时候一阵一阵
            let open = smooth(n as f32 * 0.22, n as f32 * 0.22 + 0.25, k);
            let beat = 0.5 + 0.5 * (self.clock * (5.0 + n as f32 * 1.7) + n as f32 * 2.0).sin();
            let open = open * (beat + (1.0 - beat) * k);
            if open < 0.05 {
                continue;
            }
            let dir = Vec2::from_angle(a + turn);
            let at = pose.transform_point(vec3(dir.x * l_out(l, x.r), x.h * up, dir.y * l_out(l, x.r)));
            // 缝宽不到一毫米，长几厘米
            let area = 2.6e-6 * open * (x.r / 0.15).min(3.0);
            let force = (h.p - ATM) * area * 1.6;
            let tilt = (pose.rotation * vec3(dir.x, 0.25, dir.y)).normalize();
            self.feed(sim, (i, u32::MAX - n as u32), Gush::new(at, tilt, force, fast), Some(b), (area * 0.2).sqrt(), true);
        }
    }
    /// 各块壁往外挪多少，交给渲染
    pub fn swollen(&self) -> HashMap<usize, Vec3> {
        self.bulge.clone()
    }
    /// 炸在 p 处的，是不是刚才憋着气的容器撑破了：冲出来的那团气什么颜色、有多浓（0 到 1）
    pub(super) fn gave_way(&self, p: Vec3) -> Option<(Vec3, f32)> {
        let h = self.held.iter().filter(|h| h.0.distance(p) < 0.6).min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p)))?;
        // 一下子冲出来，掺进两三倍的冷空气
        let (a, c) = h.1.veil(0.25, 0.8, 18.0);
        Some((c, a))
    }
    /// 这附近正有一股喷着：那里冒的汽就是它，不再另画
    pub(super) fn covers(&self, p: Vec3) -> bool {
        self.lines.values().any(|l| p.distance(l.g.at) < 0.75)
    }
    pub(super) fn instances(&self, out: &mut Vec<FxInst>) {
        out.extend(self.wads.iter().map(|w| w.show(1.0)));
        for l in self.lines.values() {
            let Some((from, to)) = l.span else { continue };
            // 口子近处气走得太快，一团团跟不上眼：连成一根锥，里头的纹路飞快地往外窜
            let end = (to * 0.55).min(l.wall.map_or(9.0, |w| w.0));
            let n = if l.leak { 7 } else { 11 };
            for i in 0..n {
                let f = (i as f32 + (self.clock * 7.0 + i as f32 * 0.37).fract()) / n as f32;
                let x = from + (end - from) * f * f;
                if end <= from || x > end {
                    continue;
                }
                let r = l.g.girth(x);
                let (a, c) = l.b.veil(l.g.left(x), r * 2.0, l.air);
                let r = r * (0.85 + 0.4 * ((i as f32 * 0.37 + self.clock * 7.0).floor() * 0.618 + i as f32 * 0.27).fract());
                let a = a.min(0.75) * l.k * (1.0 - f * 0.55) * smooth(0.0, 0.12, f);
                let p = l.g.at + l.g.dir * x;
                let v = l.g.dir * (end - from) * (0.25 + 0.5 * f);
                out.push(FxInst { ps: [p.x, p.y, p.z, r * 0.95], c: [c.x, c.y, c.z, a * 0.38 * (1.0 - f)], k: [3.0, 0.0, 1.0, 0.0], vel: [v.x, v.y, v.z, 0.5] });
                let s = i as f32 * 0.61;
                out.push(FxInst { ps: [p.x, p.y, p.z, r * 1.25], c: [c.x, c.y, c.z, a * 0.62], k: [1.0, s * 9.0 + self.clock * 2.0, (s + (self.clock * 7.0 + i as f32 * 0.37).floor() * 0.31).fract(), self.clock * 9.0], vel: [0.0, 0.0, 0.0, 0.1] });
            }
        }
    }
    /// 口子本身：一小截和壁一样料的短管
    pub fn necks(sim: &Sim, eye: Vec3) -> Vec<Extra> {
        let mut out = vec![];
        for (i, p) in sim.parts.iter().enumerate() {
            let Some(x) = p.mix.as_ref().filter(|x| p.alive && !x.vents.is_empty()) else { continue };
            let pose = sim.seen(i);
            if pose.translation.distance(eye) > 40.0 {
                continue;
            }
            for v in &x.vents {
                let near = p.bonds.iter().map(|b| b.0).filter(|j| sim.parts[*j].alive).min_by(|a, b| {
                    let d = |j: usize| pose.inverse_transform_point(sim.seen(j).translation).distance_squared(v.at);
                    d(*a).total_cmp(&d(*b))
                });
                let Some(j) = near else { continue };
                let (q, long) = (&sim.parts[j], neck(v.r));
                let m = sim.lib().get(q.mat);
                let (at, dir) = (pose.transform_point(v.at), pose.rotation * v.aim);
                let rot = Quat::from_rotation_arc(Vec3::Y, dir);
                let color = Vec3::from_array(q.color.unwrap_or(m.color));
                let one = |off: f32, r: f32, l: f32, c: Vec3| Extra { kind: 1, pos: at + dir * off, rot, size: vec3(r, l, r), color: c.to_array(), look: m.look, glow: 0.0, t: q.t, wet: 0.0, char: q.char, taper: 1.0 };
                out.push(one(long * 0.5 - 0.015, v.r * 1.55 + 0.003, long * 0.5 + 0.015, color * 0.85));
                out.push(one(long * 0.88, v.r * 1.85 + 0.005, long * 0.12, color * 0.7));
                out.push(one(long * 0.9 + 0.001, v.r, long * 0.1, Vec3::splat(0.01)));
            }
        }
        out
    }
}
/// 口子上那截短管多长（米）
fn neck(r: f32) -> f32 {
    (r * 2.2).max(0.024)
}
fn l_out(l: Vec3, r: f32) -> f32 {
    vec2(l.x, l.z).length().max(r)
}
/// 这块壁还有几成结实
fn firm(sim: &Sim, j: usize) -> f32 {
    let p = &sim.parts[j];
    sim.lib().get(p.mat).yields_at(p.t) * (1.0 - 0.9 * p.char) * (p.hp / p.hp0.max(1e-3)).clamp(0.05, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::matter::Phase;

    fn gas(density: f32, color: [f32; 3], boils: Option<(f32, f32)>) -> (Matter, MatId) {
        let mut lib = Matter::default();
        let g = lib.add("some_gas", "某种气");
        let m = &mut lib.mats[g.0 as usize];
        (m.phase, m.density, m.cp, m.color) = (Phase::Gas, density, 2.0, color);
        if let Some((boil, latent)) = boils {
            let w = lib.add("some_liquid", "某种液");
            let m = &mut lib.mats[w.0 as usize];
            (m.boil, m.latent_boil, m.boils) = (boil, latent, Some(g));
        }
        (lib, g)
    }
    /// 会凝的气刚出口看不见，凉一点变白，太稀了又看不见；越有劲画得越远；冷天比热天远
    #[test]
    fn white_only_after_it_cools() {
        let (lib, g) = gas(0.6, [0.95, 0.96, 0.97], Some((100.0, 2257.0)));
        let b = Breath::of(&lib, &[(g, 1.0)], 125.0, |_| true);
        assert!(b.fog(1.0, 18.0) == 0.0 && b.fog(0.95, 18.0) == 0.0, "刚出口是透明的");
        assert!(b.fog(0.2, 18.0) > 0.03);
        assert!(b.fog(0.002, 18.0) == 0.0, "化进空气里");
        let jet = |f: f32| Gush::new(Vec3::ZERO, Vec3::X, f, 500.0);
        let (small, big) = (jet(2.0).span(&b, 18.0).unwrap(), jet(60.0).span(&b, 18.0).unwrap());
        eprintln!("两牛的白汽从 {:.3} 到 {:.2} 米，六十牛的从 {:.3} 到 {:.2} 米", small.0, small.1, big.0, big.1);
        assert!(big.1 > small.1 * 1.8 && big.0 > small.0 && small.0 > jet(2.0).wide);
        let (cold, hot) = (jet(8.0).span(&b, -15.0).unwrap().1, jet(8.0).span(&b, 38.0).unwrap().1);
        eprintln!("零下十五度 {cold:.2} 米，三十八度 {hot:.2} 米");
        assert!(cold > hot * 1.2);
        // 更热的蒸汽要走远一点才白
        let dry = Breath::of(&lib, &[(g, 1.0)], 220.0, |_| true);
        assert!(jet(60.0).span(&dry, 18.0).unwrap().0 > big.0 * 1.5);
    }
    /// 有颜色的从口子上就是那个颜色；没颜色又凝不了的看不见
    #[test]
    fn others_keep_their_colour() {
        let look = |c: [f32; 3]| {
            let (lib, g) = gas(2.0, c, None);
            let b = Breath::of(&lib, &[(g, 1.0)], 20.0, |_| false);
            (Gush::new(Vec3::ZERO, Vec3::X, 20.0, 250.0).span(&b, 18.0), b)
        };
        let (span, b) = look([0.75, 0.85, 0.35]);
        assert!(span.unwrap().0 < 0.05 && b.color.y > b.color.z * 1.8);
        assert!(look([0.62, 0.62, 0.66]).0.is_none());
        assert!(look([0.2, 0.2, 0.2]).0.is_some(), "黑烟看得见");
    }
    /// 走了多远和走到那里要多久是同一条式子
    #[test]
    fn there_and_back() {
        let g = Gush::new(Vec3::ZERO, Vec3::X, 30.0, 500.0);
        for x in [0.01, 0.05, 0.5, 4.0] {
            assert!((g.gone(g.takes(x)) / x - 1.0).abs() < 0.01);
        }
        assert!(g.left(0.01) == 1.0 && g.left(1.0) < 0.1);
    }
    /// 劲大的响；口子小的尖
    #[test]
    fn hiss_follows_force_and_bore() {
        let (small, big) = (voice(1.0, 500.0, 0.002), voice(400.0, 500.0, 0.10));
        assert!(big.0 > small.0 * 3.0 && small.1 > big.1 * 4.0);
    }
}
