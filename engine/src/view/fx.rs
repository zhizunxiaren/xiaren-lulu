//! 粒子与动态光：火、烟、蒸汽、火星、水花、闪电都从模拟状态直接生成。
use crate::view::audio::{Audio, Crunch, Knock, Puff, Rumble, Stuff, Voice};
use crate::base::math::*;
use crate::view::guise;
use crate::view::render::{FxInst, Light, WEAK};
use crate::view::rubble::Rubble;
use crate::view::spout::Spouts;
use crate::view::veil;
use crate::view::torrent::{Torrent, Wet};
use crate::content::matter::{MatId, Phase};
use crate::world::field;
use crate::world::signs::Strike;
use crate::world::sim::{Cloud, Fx, Part, Sim};
use std::collections::{HashMap, HashSet};

struct P {
    kind: f32,
    p: Vec3,
    v: Vec3,
    age: f32,
    life: f32,
    s0: f32,
    s1: f32,
    c: Vec3,
    a: f32,
    grav: f32,
    drag: f32,
    seed: f32,
    /// 拉伸秒数（火星、水滴）；不透光度
    stretch: f32,
    solid: f32,
}
struct Bolt {
    pts: Vec<Vec3>,
    age: f32,
    /// 粗细。小电弧又细又短，不照亮周围
    big: f32,
}
/// 材料变了样，要出一声
#[derive(Clone, Copy, PartialEq)]
enum Cry {
    /// 冻硬了
    Froze,
    /// 铁烧热、放凉时叮的一声
    Tick,
    /// 电弧噼啪
    Zap,
    /// 绳子断开，嘣的一声
    Snap,
    /// 布撕破
    Rip,
    /// 铁水冒泡，咕嘟一声
    Glug,
    /// 炉料里迸出火星，噼啪
    Spit,
    /// 铁水、玻璃液凝住了：结壳，一路收缩着叮叮响
    Set(Stuff),
    /// 憋着气的容器嘎吱一声：壁是什么声、多大一件、离撑破几成
    Groan(Stuff, f32, f32),
}
#[derive(Clone, Copy)]
struct Pool {
    p: Vec3,
    t: f32,
    freeze: f32,
    to: Stuff,
}
#[derive(Clone, Copy)]
struct Bob {
    way: Vec3,
    amp: f32,
    age: f32,
    rate: f32,
    stop: f32,
}
struct Flash {
    p: Vec3,
    age: f32,
    r: f32,
}
pub struct Effects {
    ps: Vec<P>,
    bolts: Vec<Bolt>,
    flashes: Vec<Flash>,
    /// 飞着的碎块和弹坑上的烟柱
    pub rubble: Rubble,
    /// 喷着气的口子，快撑破的容器
    pub spout: Spouts,
    /// 急水、落水和冒的汽
    pub torrent: Torrent,
    /// 刚才哪里有沼气在烧、过去多久了：那里的爆响是呼的一下，不是炸药
    /// 第三项是火有多猛：沼气 1，扬着的粉 2
    gas: Vec<(Vec3, f32, f32)>,
    /// 撞过还在一弹一弹的部件：往哪边扁、起先扁了几成、过去多久、每秒弹几下、多快停
    bobs: HashMap<usize, Bob>,
    /// 哪几堆粉落进液里多久了
    silt: HashMap<usize, f32>,
    rng: Rng,
    /// 爆炸带来的镜头震动
    pub shake: f32,
    pub push: Vec3,
    /// 听得见的火平均在哪里
    pub blaze: Vec3,
    /// 那里大约有几处在烧（一堆柴算一处），离得多远
    pub pyre: (f32, f32),
    /// 画质档，0 时材料和身上的粒子减到三分之一
    pub tier: u8,
    /// 带电的东西嗡嗡响、烫的东西和酸滋滋响：多响，在哪里
    pub hum: (f32, Vec3),
    pub fizz: (f32, Vec3),
    /// 重东西在地上拖着走、滚着走：多响，在哪里
    pub drag: (f32, Vec3),
    pub roll: (f32, Vec3),
    /// 冒泡和蒸汽刚刚带来的滋滋声，慢慢落下去
    froth: (f32, Vec3),
    cries: Vec<(Vec3, Cry)>,
    /// 已经冻住的部件，冻上的那一刻才响
    icy: HashSet<usize>,
    /// 哪个世界里，每根绳子剩多长、每块布破了几格，变了就响一声
    whole: (u32, HashMap<usize, usize>),
    /// 上一帧还是化开的东西：地上的一格或一口锅，在哪、多热、凉到多少会凝住、凝成什么。没了又够凉，就是刚凝住
    pools: HashMap<(bool, usize), Pool>,
}
/// 落地的变形放大几倍，看得见才算
const EAGER: f32 = 4.5;
impl Bob {
    fn now(&self) -> f32 {
        // 头一下就扁到底，不从零慢慢来
        let k = (self.age * self.rate * 4.0).min(1.0);
        self.amp * k * (-self.age * self.stop).exp() * (self.age * self.rate * std::f32::consts::TAU).cos()
    }
}
const FLAME: Vec3 = vec3(4.2, 1.45, 0.32);

impl Effects {
    pub fn new() -> Effects {
        Effects { ps: vec![], bolts: vec![], flashes: vec![], rubble: Rubble::default(), spout: Spouts::default(), torrent: Torrent::default(), gas: vec![], bobs: HashMap::new(), silt: HashMap::new(), rng: Rng::new(5), shake: 0.0, push: Vec3::ZERO, blaze: Vec3::ZERO, pyre: (0.0, 0.0), tier: 2, hum: (0.0, Vec3::ZERO), fizz: (0.0, Vec3::ZERO), drag: (0.0, Vec3::ZERO), roll: (0.0, Vec3::ZERO), froth: (0.0, Vec3::ZERO), cries: vec![], icy: HashSet::new(), whole: (0, HashMap::new()), pools: HashMap::new() }
    }
    fn add(&mut self, p: P) {
        if self.ps.len() < 4200 {
            self.ps.push(p);
        }
    }
    fn flame(&mut self, p: Vec3, s: f32, v: Vec3) {
        let seed = self.rng.f();
        let life = self.rng.r(0.5, 0.95);
        let v = v + vec3(0.0, self.rng.r(0.25, 0.8), 0.0) + self.rng.v() * 0.25;
        let c = FLAME * self.rng.r(0.7, 1.2);
        self.add(P { kind: 0.0, p, v, age: 0.0, life, s0: s * 0.7, s1: s, c, a: 0.95, grav: -0.5, drag: 0.8, seed, stretch: 0.0, solid: 0.0 });
    }
    fn smoke(&mut self, p: Vec3, s: f32, v: Vec3, c: Vec3, a: f32, life: f32) {
        let seed = self.rng.f();
        self.add(P { kind: 1.0, p, v, age: 0.0, life, s0: s, s1: s * 3.2, c, a, grav: -0.25, drag: 0.7, seed, stretch: 0.0, solid: 0.0 });
    }
    fn spark(&mut self, p: Vec3, v: Vec3, c: Vec3, life: f32) {
        let seed = self.rng.f();
        self.add(P { kind: 3.0, p, v, age: 0.0, life, s0: 0.012, s1: 0.006, c, a: 1.0, grav: 7.0, drag: 0.3, seed, stretch: 0.035, solid: 0.0 });
    }
    fn drop(&mut self, p: Vec3, v: Vec3, c: Vec3, s: f32) {
        let seed = self.rng.f();
        self.add(P { kind: 3.0, p, v, age: 0.0, life: 0.8, s0: s, s1: s * 0.7, c, a: 0.55, grav: 9.8, drag: 0.2, seed, stretch: 0.03, solid: 1.0 });
    }
    /// 水面荡开的波纹
    fn ripple(&mut self, p: Vec3, s: f32, a: f32, life: f32) {
        let seed = self.rng.f();
        self.add(P { kind: 5.0, p: p + Vec3::Y * 0.02, v: Vec3::ZERO, age: 0.0, life, s0: s * 0.4, s1: s, c: Vec3::ONE, a, grav: 0.0, drag: 0.0, seed, stretch: 0.0, solid: 0.0 });
    }
    /// 声音和动作里的一点随机
    pub fn roll(&mut self, a: f32, b: f32) -> f32 {
        self.rng.r(a, b)
    }
    /// 脚下扬尘
    pub fn dust(&mut self, p: Vec3, n: usize) {
        for _ in 0..n {
            let j = self.rng.v();
            self.smoke(p + vec3(j.x * 0.12, 0.05, j.z * 0.12), 0.07, vec3(j.x * 0.6, 0.35, j.z * 0.6), vec3(0.52, 0.44, 0.33), 0.20, 0.7);
        }
    }
    // ── 身上和材料表面的小效果 ──
    /// 贴着身体的一小朵火
    pub fn lick(&mut self, p: Vec3, s: f32, v: Vec3) {
        self.flame(p, s, v);
    }
    /// 一缕烟或者白汽：g 是深浅，0 黑 1 白
    pub fn wisp(&mut self, p: Vec3, s: f32, v: Vec3, g: f32, a: f32, life: f32) {
        self.smoke(p, s, v, Vec3::splat(g), a, life);
    }
    /// 滴下来的水
    pub fn drip(&mut self, p: Vec3, v: Vec3) {
        let s = self.rng.r(0.006, 0.011);
        self.drop(p, v, vec3(0.62, 0.78, 0.9), s);
    }
    /// 往上飘的火星
    pub fn ember(&mut self, p: Vec3) {
        let v = self.rng.v() * 0.7 + Vec3::Y * 1.8;
        let seed = self.rng.f();
        self.add(P { kind: 3.0, p, v, age: 0.0, life: 1.1, s0: 0.008, s1: 0.003, c: vec3(9.0, 3.5, 0.7), a: 1.0, grav: -0.6, drag: 0.6, seed, stretch: 0.012, solid: 0.0 });
    }
    /// 一道小电弧
    pub fn arc(&mut self, a: Vec3, b: Vec3) {
        if self.bolts.len() > 40 {
            return;
        }
        let mut pts = vec![a];
        let l = a.distance(b);
        for i in 1..5 {
            let j = self.rng.v() * l * 0.16;
            pts.push(a.lerp(b, i as f32 / 5.0) + j);
        }
        pts.push(b);
        self.bolts.push(Bolt { pts, age: 0.12, big: 0.35 });
    }
    /// 材料此刻的样子带出来的小东西：带电的跳电弧，快着火的冒青烟，湿东西烤着冒汽，冻透的往下淌白气
    fn mood(&mut self, sim: &Sim, i: usize, p: &Part, dt: f32, eye: Vec3, left: &mut usize) {
        let c = sim.seen(i).translation;
        let d = c.distance(eye);
        if d > 24.0 {
            return;
        }
        let near = 1.0 / (1.0 + d * d * 0.03);
        let k = p.area.sqrt().clamp(0.15, 1.4);
        let few = if self.tier == 0 { 0.33 } else { 1.0 };
        let (pose, half) = (sim.seen(i), p.size * p.scale);
        // 表面上随便一点
        let skin = |rng: &mut Rng| {
            let mut l = rng.v().clamp(-Vec3::ONE, Vec3::ONE);
            let a = (rng.f() * 2.999) as usize;
            l[a] = if l[a] < 0.0 { -1.0 } else { 1.0 };
            pose.transform_point(l * half)
        };
        let mut roll = |rng: &mut Rng, rate: f32| *left > 0 && rng.f() < rate * few * dt && { *left -= 1; true };
        let to = |h: &mut (f32, Vec3), g: f32| *h = (h.0 + g, h.1 + (c - eye) * g);
        if p.power > 0.0 && !p.lamp {
            // 电池那点弱电要凑近才听得见，也不打火花
            let weak = p.power <= WEAK;
            let close = (1.0 - d / if weak { 5.0 } else { 14.0 }).max(0.0);
            to(&mut self.hum, close * close * k * if weak { 0.22 } else { 1.0 });
            // 线圈包着漆，只嗡嗡响，不打火花
            if !weak && p.turns <= 0.0 && roll(&mut self.rng, 7.0 * k) {
                let (a, b) = (skin(&mut self.rng), skin(&mut self.rng));
                let l = (0.35 / a.distance(b).max(0.01)).min(1.0);
                self.arc(a, a.lerp(b, l) + (a - c) * 0.12);
                if self.rng.f() < 0.4 {
                    self.cries.push((a, Cry::Zap));
                }
            }
        }
        if p.t > 85.0 && p.wet > 0.02 {
            to(&mut self.fizz, near * k * 0.8);
            if roll(&mut self.rng, 5.0 * k) {
                let at = skin(&mut self.rng);
                self.smoke(at, 0.09, vec3(0.0, 0.7, 0.0), Vec3::splat(0.95), 0.20, 1.3);
            }
        } else if p.t > 120.0 && !p.burning {
            let lib = sim.lib();
            let rx = lib.solo.get(&p.mat).map(|r| &lib.reactions[*r]).filter(|r| r.air > 0.0);
            if let Some(near) = rx.map(|r| smooth(r.at * 0.5, r.at, p.t)) {
                if p.char > 0.03 && p.wet < 0.02 {
                    // 火灭了却没灭透：还在闷烧，冒灰白的烟，缝里偶尔飞出一粒暗红的火星
                    let deep = smooth(0.0, 0.7, near);
                    if roll(&mut self.rng, 5.0 * k * deep) {
                        let at = skin(&mut self.rng);
                        self.smoke(at, 0.09, vec3(0.04, 0.65, 0.0), Vec3::splat(0.42), 0.16 + 0.14 * deep, 2.8);
                    }
                    if roll(&mut self.rng, 2.4 * k * deep) {
                        let at = skin(&mut self.rng);
                        let (seed, v) = (self.rng.f(), self.rng.v() * 0.25 + Vec3::Y * 0.7);
                        self.add(P { kind: 3.0, p: at, v, age: 0.0, life: 1.4, s0: 0.009, s1: 0.003, c: vec3(3.6, 0.62, 0.08), a: 1.0, grav: -0.25, drag: 0.7, seed, stretch: 0.010, solid: 0.0 });
                    }
                }
                // 越接近着火，青烟越浓
                if roll(&mut self.rng, 7.0 * k * near) {
                    let at = skin(&mut self.rng);
                    self.smoke(at, 0.07, vec3(0.05, 0.9, 0.0), Vec3::splat(0.50), 0.10 + 0.16 * near, 2.0);
                }
            } else {
                if lib.get(p.mat).look == 3 && roll(&mut self.rng, 0.7 * k) {
                    self.cries.push((c, Cry::Tick));
                }
                // 烫手的石头和铁上面热气往上飘，淡淡的
                if roll(&mut self.rng, 4.0 * k * smooth(150.0, 400.0, p.t)) {
                    let at = skin(&mut self.rng);
                    self.smoke(at, 0.06, vec3(0.03, 0.9, 0.0), vec3(1.0, 0.90, 0.78), 0.09, 1.2);
                }
            }
        }
        if p.t < -8.0 {
            let cold = ((sim.air(c) - 12.0 - p.t) / 30.0).clamp(0.0, 1.0);
            if cold > 0.0 {
                if self.icy.insert(i) && p.age > 0.5 {
                    self.cries.push((c, Cry::Froze));
                }
                if roll(&mut self.rng, 3.0 * k * cold) {
                    let at = skin(&mut self.rng);
                    let seed = self.rng.f();
                    self.add(P { kind: 1.0, p: at, v: vec3(0.0, -0.12, 0.0), age: 0.0, life: 1.5, s0: 0.08, s1: 0.30, c: vec3(0.90, 0.96, 1.0), a: 0.13, grav: 0.35, drag: 0.8, seed, stretch: 0.0, solid: 0.0 });
                }
            }
        }
    }
    /// 炉料炼着、锅里和地上淌着铁水：迸火星，咕嘟冒泡。c 是液面上的一点，r 是半宽
    fn forge(&mut self, c: Vec3, r: f32, k: f32, dt: f32, left: &mut usize) {
        let few = if self.tier == 0 { 0.33 } else { 1.0 };
        let at = |rng: &mut Rng| {
            let j = rng.v();
            c + vec3(j.x, 0.0, j.z) * r * 0.7
        };
        if *left > 0 && self.rng.f() < 7.0 * k * few * dt {
            // 一次迸出一小簇，散成伞形
            let p = at(&mut self.rng);
            let n = 2 + (self.rng.f() * 5.0 * k.min(1.5)) as usize;
            *left = left.saturating_sub(n);
            for _ in 0..n {
                let j = self.rng.v();
                let v = vec3(j.x * 1.5, 3.0 + j.y * 1.0, j.z * 1.5) * (0.7 + 0.4 * k.min(1.2));
                let life = self.rng.r(0.35, 0.85);
                self.spark(p, v, vec3(10.0, 5.2, 1.6), life);
            }
            if self.rng.f() < 0.5 {
                self.cries.push((p, Cry::Spit));
            }
        }
        if self.rng.f() < 0.9 * k.min(1.0) * dt {
            let p = at(&mut self.rng);
            self.cries.push((p, Cry::Glug));
        }
    }
    /// 刚凝住的那一刻：结壳的声音，溅出几点暗红的火星
    fn set(&mut self, now: HashMap<(bool, usize), Pool>, eye: Vec3) {
        let was = std::mem::replace(&mut self.pools, now);
        let mut done: Vec<Pool> = was.into_iter().filter(|(k, w)| !self.pools.contains_key(k) && w.t < w.freeze + 60.0 && w.p.distance(eye) < 20.0).map(|w| w.1).collect();
        // 一摊铁水几格前后脚凝住，挨着的只响一声
        done.sort_by(|a, b| a.p.distance_squared(eye).total_cmp(&b.p.distance_squared(eye)));
        let mut said: Vec<Vec3> = vec![];
        for w in done {
            if said.len() > 2 || said.iter().any(|p| p.distance(w.p) < 1.2) {
                continue;
            }
            said.push(w.p);
            self.cries.push((w.p, Cry::Set(w.to)));
            for _ in 0..5 {
                let v = self.rng.v() * 0.8 + Vec3::Y * 1.0;
                self.spark(w.p, v, vec3(4.5, 1.1, 0.2), 0.45);
            }
            self.smoke(w.p + Vec3::Y * 0.05, 0.10, vec3(0.03, 0.8, 0.0), vec3(1.0, 0.90, 0.78), 0.12, 1.6);
        }
    }
    /// 绳子和布：烧着的地方冒火苗，湿的滴水，断开和撕破出声。返回火有多响、从哪边来，并把火光加进 fires
    fn cords(&mut self, sim: &Sim, dt: f32, eye: Vec3, few: bool, fires: &mut Vec<(Vec3, f32, Vec3)>) -> (f32, Vec3) {
        let (mut loud, mut from) = (0.0, Vec3::ZERO);
        if self.whole.0 != sim.stream.uid {
            self.whole = (sim.stream.uid, HashMap::new());
        }
        let was = std::mem::take(&mut self.whole.1);
        // 所有绳和布合起来每秒最多这么多朵火苗，一片营地烧起来也不会再多
        let mut room = if few { 50.0 } else { 130.0 } * dt;
        let few = if self.tier == 0 { 0.33 } else { 1.0 };
        for s in &sim.softs {
            let n = s.pts.len();
            let state = if s.w == 1 { n } else { s.gone.iter().filter(|g| !**g).count() };
            self.whole.1.insert(s.id, state);
            let mid = (s.lo + s.hi) / 2.0;
            let d = mid.distance(eye);
            let lit: Vec<usize> = (0..n).filter(|k| s.lit[*k]).collect();
            // 烧断的不响，火声已经在了
            if d < 30.0 && lit.is_empty() && was.get(&s.id).is_some_and(|w| *w > state) {
                self.cries.push((mid, if s.w == 1 { Cry::Snap } else { Cry::Rip }));
            }
            if !lit.is_empty() {
                let k = (lit.len() as f32 * s.du.max(0.1) * s.dv).sqrt().clamp(0.2, 1.4);
                let c = lit.iter().map(|k| s.pts[*k]).sum::<Vec3>() / lit.len() as f32;
                let near = k / (1.0 + d * d * 0.05);
                loud += near;
                from += (c - eye) * near;
                fires.push((c + Vec3::Y * 0.2, k * 1.5, vec3(1.7, 0.72, 0.22)));
                let want = (lit.len() as f32 * 5.0).min(60.0) * dt * if d > 25.0 { 0.35 } else { 1.0 };
                let mut left = want.min(room);
                room -= left;
                while left > self.rng.f() {
                    left -= 1.0;
                    let at = s.pts[lit[(self.rng.f() * (lit.len() as f32 - 0.01)) as usize]];
                    let size = self.rng.r(0.13, 0.24) * (0.7 + k * 0.4);
                    let j = self.rng.v() * 0.05;
                    self.flame(at + j + Vec3::Y * size * 0.9, size, Vec3::ZERO);
                }
                if self.rng.f() < 1.6 * k * dt {
                    let g = self.rng.r(0.08, 0.2);
                    self.smoke(c + Vec3::Y * 0.5, 0.2 * (0.6 + k), vec3(0.15, 1.4, 0.05), Vec3::splat(g), 0.32, 3.2);
                }
                if self.rng.f() < 2.0 * k * few * dt {
                    self.ember(c);
                }
            } else if d < 14.0 {
                // 随便挑一点看：湿透了滴水，快着了冒烟
                let i = (self.rng.f() * (n as f32 - 0.01)) as usize;
                let size = (n as f32 / 60.0).clamp(0.3, 1.5) * few;
                let (at, roll) = (s.pts[i], self.rng.f());
                if s.wet[i] > 0.5 && s.t[i] > 0.0 && roll < 5.0 * (s.wet[i] - 0.4) * size * dt {
                    self.drip(at, Vec3::ZERO);
                } else if s.t[i] > 120.0 && roll < 9.0 * size * dt {
                    self.wisp(at, 0.07, vec3(0.05, 0.9, 0.0), 0.5, 0.2, 2.0);
                }
            }
        }
        (loud, from)
    }
    /// 炸出来的火团：先是炽热的火球，再冷成翻滚的黑烟
    fn blast(&mut self, p: Vec3, v: Vec3, s: f32, life: f32) {
        let (seed, g) = (self.rng.f(), self.rng.r(0.07, 0.15));
        self.add(P { kind: 4.0, p, v, age: 0.0, life, s0: s * 0.55, s1: s * 2.3, c: vec3(g * 1.08, g, g * 0.92), a: 0.92, grav: -1.5, drag: 2.6, seed, stretch: 0.0, solid: 0.0 });
    }
    /// 塌下来的东西扬起的一团尘，贴着地滚开，慢慢落定
    fn billow(&mut self, p: Vec3, v: Vec3, s: f32, c: Vec3) {
        let (seed, life, g) = (self.rng.f(), self.rng.r(2.2, 4.2), self.rng.r(0.85, 1.1));
        self.add(P { kind: 1.0, p, v, age: 0.0, life, s0: s, s1: s * 3.6, c: c * g, a: 0.42, grav: -0.05, drag: 1.5, seed, stretch: 0.0, solid: 0.0 });
    }
    /// 大火上方的烟柱
    fn plume(&mut self, p: Vec3, k: f32, wind: Vec2) {
        let (seed, g, j) = (self.rng.f(), self.rng.r(0.10, 0.24), self.rng.v());
        let s = 0.45 + 0.35 * k;
        let v = vec3(wind.x * 0.5 + j.x * 0.4, 1.6 + k * 0.5, wind.y * 0.5 + j.z * 0.4);
        let life = self.rng.r(5.0, 8.5);
        self.add(P { kind: 1.0, p: p + j * 0.3 * k, v, age: 0.0, life, s0: s, s1: s * 5.5, c: Vec3::splat(g), a: 0.50, grav: -1.0 - 0.35 * k, drag: 0.55, seed, stretch: 0.0, solid: 0.0 });
    }
    /// 工具喷流
    pub fn jet(&mut self, tool: usize, from: Vec3, to: Vec3, dt: f32) {
        let d = to - from;
        let l = d.length().max(0.1);
        let u = d / l;
        let n = (dt * 90.0 + self.rng.f()) as usize;
        for _ in 0..n {
            let j = self.rng.v();
            match tool {
                0 => {
                    let s = self.rng.r(0.10, 0.2);
                    let at = from + u * l * self.rng.f() * 0.5;
                    let life = (l / 9.0).clamp(0.18, 0.5);
                    let seed = self.rng.f();
                    self.add(P { kind: -1.0, p: at, v: u * 9.0 + j * 0.6, age: 0.0, life, s0: s * 0.5, s1: s * 1.9, c: FLAME, a: 0.8, grav: -1.0, drag: 0.3, seed, stretch: 0.0, solid: 0.0 });
                }
                1 => {
                    let v = u * 11.0 + j * 0.5 + Vec3::Y * l * 0.42;
                    self.drop(from + j * 0.03, v, vec3(0.62, 0.78, 0.9), 0.016);
                }
                _ => {
                    let c = vec3(0.86, 0.94, 1.0);
                    let life = (l / 7.0).clamp(0.2, 0.9);
                    let seed = self.rng.f();
                    self.add(P { kind: 1.0, p: from + u * 0.3, v: u * 8.0 + j * 0.7, age: 0.0, life, s0: 0.06, s1: 0.5, c, a: 0.16, grav: 0.3, drag: 0.4, seed, stretch: 0.0, solid: 0.0 });
                }
            }
        }
    }
    /// 这附近那种材料的东西现在多热。只有样子由特性推出来的才用得上，别的不找
    fn warmth(sim: &Sim, mat: MatId, p: Vec3) -> f32 {
        if guise::unknown(sim.pg.lib.get(mat)) {
            return 18.0;
        }
        let near = (0..sim.parts.len()).filter(|i| sim.parts[*i].alive && sim.parts[*i].mat == mat).map(|i| (sim.pos(i).distance_squared(p), sim.parts[i].t));
        near.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|n| n.0 < 9.0).map_or(18.0, |n| n.1)
    }
    /// 从耳朵听过去：剩多响、偏左还是偏右、多远、晚多久传到
    fn ear(eye: Vec3, right: Vec3, p: Vec3) -> (f32, f32, f32, f32) {
        let d = p - eye;
        let l = d.length();
        (1.0 / (1.0 + l * l * 0.02), d.dot(right) / (l + 1.0), l, (l / 340.0).min(3.0))
    }
    fn sound(&self, au: &Audio, eye: Vec3, right: Vec3, p: Vec3, freq: f32, noise: f32, decay: f32, gain: f32) {
        let d = p - eye;
        let l = d.length();
        let gain = gain / (1.0 + l * l * 0.02);
        if gain > 0.004 {
            au.play(Voice { freq, noise, decay, gain: gain.min(1.4), pan: d.dot(right) / (l + 1.0) });
        }
    }
    /// 刚落地、挨了一下的软东西：先扁下去再弹回来。变形多大是 v·√(密度/模量)，看着明显，放大几倍
    fn squash(&mut self, sim: &Sim, hits: &[Strike]) {
        for s in hits {
            for i in s.parts.iter().flatten().copied() {
                let p = &sim.parts[i];
                if !p.alive || p.mix.is_some() || sim.is_fixed(i) || sim.siblings(i).len() > 1 {
                    continue;
                }
                let m = sim.lib().get(p.mat);
                let stiff = m.stiff_at(p.t) * 1e6;
                if m.phase != Phase::Solid || stiff <= 0.0 {
                    continue;
                }
                let amp = (EAGER * s.speed * (m.density / stiff).sqrt()).min(0.32);
                if amp < 0.02 || self.bobs.get(&i).is_some_and(|b| b.now().abs() > amp) {
                    continue;
                }
                let way = (sim.pos(i) - s.at).normalize_or(Vec3::Y);
                // 越软越大弹得越慢，越没弹性停得越快
                let size = (p.mass / m.density).cbrt().max(0.02);
                let rate = ((stiff / m.density).sqrt() / size * 0.10).clamp(2.5, 9.0);
                self.bobs.insert(i, Bob { way, amp, age: 0.0, rate, stop: 14.0 - 8.0 * m.bounce_at(p.t).min(1.0) });
            }
        }
    }
    /// 此刻哪些部件往哪边扁了几成，交给渲染
    pub fn wobble(&self) -> HashMap<usize, (Vec3, f32)> {
        self.bobs.iter().map(|(i, b)| (*i, (b.way, b.now()))).collect()
    }
    /// 吃掉模拟产生的一次性事件
    pub fn consume(&mut self, sim: &mut Sim, au: &Audio, eye: Vec3, right: Vec3) {
        let pg = sim.pg.clone();
        let hits = sim.signs.take_strikes();
        self.squash(sim, &hits);
        let mut room = 5;
        for (p, c) in std::mem::take(&mut self.cries) {
            let (near, pan, far, wait) = Self::ear(eye, right, p);
            if near < 0.03 || room == 0 {
                continue;
            }
            room -= 1;
            let knock = |stuff, size, hard, gain: f32| au.knock(Knock { stuff, size, hard, gain: gain * near, pan, far, wait });
            match c {
                // 冰霜爬上来，咔啦啦一阵
                Cry::Froze => {
                    knock(Stuff::Ice, self.rng.r(0.15, 0.4), 0.6, 0.22);
                    au.crunch(Crunch { freq: 4600.0, grains: 160.0, time: 0.45, gain: 0.20 * near, pan, far, wait });
                }
                Cry::Snap => {
                    knock(Stuff::Soft, 0.22, 0.9, 0.5);
                    au.crunch(Crunch { freq: 2100.0, grains: 300.0, time: 0.09, gain: 0.32 * near, pan, far, wait });
                }
                Cry::Rip => au.crunch(Crunch { freq: self.rng.r(2600.0, 3400.0), grains: 520.0, time: 0.26, gain: 0.26 * near, pan, far, wait }),
                Cry::Glug => au.puff(Puff { from: self.rng.r(150.0, 210.0), to: self.rng.r(300.0, 420.0), time: 0.10, peak: 0.5, gain: 0.26 * near, pan, wait, throat: Some(0.02) }),
                Cry::Spit => au.crunch(Crunch { freq: self.rng.r(2600.0, 4800.0), grains: 240.0, time: self.rng.r(0.05, 0.12), gain: 0.26 * near, pan, far, wait }),
                Cry::Set(to) => {
                    au.crunch(Crunch { freq: 2700.0, grains: 130.0, time: 0.85, gain: 0.22 * near, pan, far, wait });
                    let mut late = 0.12;
                    for n in 0..5 {
                        // 越来越慢，越来越低
                        let size = 0.07 + 0.03 * n as f32 + self.rng.r(0.0, 0.02);
                        au.knock(Knock { stuff: to, size, hard: 0.35, gain: (0.17 - 0.022 * n as f32) * near, pan, far, wait: wait + late });
                        late += 0.10 + 0.07 * n as f32 + self.rng.r(0.0, 0.05);
                    }
                }
                Cry::Groan(stuff, size, k) => {
                    // 壁被撑得绷紧，闷闷地一拱，接着料里一串细碎的开裂声；越快到头越响越急
                    knock(stuff, size * self.rng.r(0.85, 1.25), 0.25 + 0.5 * k, 0.10 + 0.24 * k);
                    au.crunch(Crunch { freq: self.rng.r(380.0, 720.0) + 900.0 * k, grains: 40.0 + 110.0 * k, time: self.rng.r(0.12, 0.28), gain: (0.08 + 0.17 * k) * near, pan, far, wait });
                }
                Cry::Tick => knock(Stuff::Metal, self.rng.r(0.05, 0.12), 0.25, 0.05),
                Cry::Zap => au.crunch(Crunch { freq: self.rng.r(3200.0, 6000.0), grains: 420.0, time: 0.05, gain: 0.22 * near, pan, far, wait }),
            }
        }
        for f in std::mem::take(&mut sim.fx) {
            match f {
                Fx::Hit { p, mat, e } => {
                    let m = pg.lib.get(mat);
                    let k = (e / 500.0).sqrt().min(1.5);
                    if k < 0.07 {
                        continue;
                    }
                    let (near, pan, far, wait) = Self::ear(eye, right, p);
                    let t = Self::warmth(sim, mat, p);
                    let look = guise::like(m, t);
                    if k * near > 0.01 {
                        // 找得到是哪一件，就按它多大、是不是空的；找不到的，撞得越重多半越大
                        let near_it = hits.iter().filter(|s| s.at.distance_squared(p) < 0.12).flat_map(|s| s.parts).flatten();
                        let one = near_it.filter(|i| sim.parts[*i].alive && sim.parts[*i].mat == mat).max_by(|a, b| sim.parts[*a].mass.total_cmp(&sim.parts[*b].mass));
                        let (build, wet) = one.map_or(Default::default(), |i| (guise::Build::of(sim, i), sim.wetness(i)));
                        let size = one.map_or(0.14 + 0.40 * k, |i| (sim.girth(i).max_element() * 1.3).clamp(0.05, 1.6)) * self.rng.r(0.9, 1.1);
                        au.knock(Knock { stuff: guise::voice(m, t, wet, build), size, hard: k * 0.8, gain: k * 0.62 * near, pan, far, wait });
                    }
                    // 人手边的敲打才崩得出碎屑，滚过去的石头不算
                    let struck = k > 0.35 && p.distance(eye) < 3.6;
                    if look == 3 && k > 0.4 {
                        // 敲在烧红的铁上，火花又多又亮
                        let red = struck && sim.parts.iter().enumerate().any(|(i, q)| q.alive && q.t > 600.0 && q.mix.is_none() && sim.pos(i).distance(p) < (q.size * q.scale).length() + 0.1);
                        for _ in 0..(k * if red { 24.0 } else { 10.0 }) as usize {
                            let v = self.rng.v() * if red { 4.5 } else { 3.5 } + Vec3::Y * 1.5;
                            let life = if red { self.rng.r(0.35, 0.8) } else { 0.35 };
                            self.spark(p, v, vec3(9.0, 5.0, 1.8), life);
                        }
                    } else if look == 2 && struck {
                        // 敲石头和矿石：越硬火星越多、声音越脆，崩出带颜色的碎屑
                        let hard = smooth(0.4, 0.9, m.hard);
                        for _ in 0..(k * 16.0 * hard) as usize {
                            let v = self.rng.v() * 3.2 + (eye - p).normalize_or(Vec3::Y) * 1.2 + Vec3::Y;
                            self.spark(p, v, vec3(9.0, 6.0, 2.6), 0.30);
                        }
                        if hard > 0.3 {
                            au.knock(Knock { stuff: Stuff::Metal, size: 0.10, hard: 0.7, gain: 0.20 * k * hard * near, pan, far, wait });
                        }
                        let c = Vec3::from_array(m.color);
                        for _ in 0..(k * 9.0) as usize {
                            let v = self.rng.v() * 1.7 + (eye - p).normalize_or(Vec3::Y) * 0.8 + Vec3::Y * 1.2;
                            let (s, g, seed) = (self.rng.r(0.010, 0.026), self.rng.r(0.7, 1.1), self.rng.f());
                            self.add(P { kind: 3.0, p, v, age: 0.0, life: 0.9, s0: s, s1: s, c: c * g, a: 1.0, grav: 9.8, drag: 0.15, seed, stretch: 0.006, solid: 1.0 });
                        }
                        for _ in 0..(k * 3.0) as usize {
                            let v = self.rng.v() * 0.6;
                            self.smoke(p, 0.09, v, c * 0.6 + 0.2, 0.24, 0.9);
                        }
                    } else if k > 0.75 {
                        // 大件砸在地上，贴着地扬起一圈尘
                        let c = vec3(0.50, 0.43, 0.34).lerp(Vec3::from_array(m.color), 0.2);
                        for _ in 0..self.rubble.ration((k * 3.2).floor()) {
                            let j = self.rng.v();
                            self.billow(p + vec3(j.x * 0.4, 0.1, j.z * 0.4), vec3(j.x, 0.12, j.z).normalize_or(Vec3::Y) * (1.0 + 1.6 * k), 0.28 + 0.16 * k, c);
                        }
                    } else if k > 0.35 {
                        for _ in 0..(k * 3.0) as usize {
                            let v = self.rng.v() * 0.6;
                            self.smoke(p, 0.10, v, Vec3::from_array(m.color) * 0.6 + 0.2, 0.22, 0.8);
                        }
                    }
                }
                Fx::Break { p, mat, size } => {
                    let m = pg.lib.get(mat);
                    let c = Vec3::from_array(m.color);
                    let (near, pan, far, wait) = Self::ear(eye, right, p);
                    // 碎掉的那件已经不在了，挨着的碎块和它一样热
                    let t = Self::warmth(sim, mat, p);
                    let look = guise::like(m, t);
                    if near > 0.01 {
                        let stuff = guise::stuff(m, t, 0.0);
                        let knock = |size: f32, hard, gain: f32, late| au.knock(Knock { stuff, size, hard, gain: gain * near, pan, far, wait: wait + late });
                        // 先是一声断，再是碎块落下来的几声
                        knock(size.clamp(0.1, 1.5), 1.0, 0.75, 0.0);
                        let bits = if matches!(stuff, Stuff::Glass | Stuff::Ice) { 6 } else { 3 };
                        for i in 0..bits {
                            let (n, late) = (self.rng.r(0.18, 0.45), 0.05 + 0.07 * i as f32 + self.rng.r(0.0, 0.08));
                            knock(size * n, 0.7, 0.34 * (1.0 - i as f32 / 8.0), late);
                        }
                        let (freq, grains, time) = match stuff {
                            Stuff::Wood => (1300.0, 260.0, 0.22),
                            Stuff::Glass | Stuff::Ice => (5200.0, 420.0, 0.40),
                            Stuff::Soft | Stuff::Grain => (900.0, 1600.0, 0.25),
                            // 越软碎得越没声：噗的一下
                            Stuff::Made(r) => (700.0 + 4000.0 * r.firm(), 1500.0 - 1000.0 * r.firm(), 0.22),
                            _ => (1100.0, 520.0, 0.34),
                        };
                        au.crunch(Crunch { freq, grains, time, gain: 0.34 * near, pan, far, wait });
                    }
                    for _ in 0..7 {
                        let o = self.rng.v() * size * 0.5;
                        let v = self.rng.v() * 0.7;
                        self.smoke(p + o, size.clamp(0.08, 0.35), v, c * 0.55 + 0.22, 0.26, 1.1);
                    }
                    if size > 0.22 && matches!(look, 1 | 2 | 7) {
                        // 断口迸出茬子，屑和灰腾起来
                        self.rubble.burst(&mut self.rng, p, 5, (size * 0.16).clamp(0.05, 0.12), 3.0, c, look);
                        for _ in 0..self.rubble.ration(3.0) {
                            let j = self.rng.v();
                            self.billow(p + j * size * 0.4, j * 0.8 + Vec3::Y * 0.3, (size * 0.6).clamp(0.2, 0.5), c * 0.4 + vec3(0.32, 0.28, 0.23));
                        }
                    }
                    for _ in 0..12 {
                        let v = self.rng.v() * 2.6 + Vec3::Y * 1.6;
                        let o = self.rng.v() * size * 0.4;
                        self.drop(p + o, v, c * 0.7, 0.018);
                    }
                }
                Fx::Boom { p, r } if self.gas.iter().any(|g| g.0.distance(p) < 2.6) => {
                    // 沼气、扬着的粉烧过去：一团团火往上翻，声音闷，没有白光、土块和尘圈。粉的火更大更猛
                    let fierce = self.gas.iter().filter(|g| g.0.distance(p) < 2.6).fold(1.0f32, |k, g| k.max(g.2));
                    let (_, pan, far, wait) = Self::ear(eye, right, p);
                    au.rumble(Rumble { gain: 0.55 * (r / 2.5).clamp(0.4, 1.4) / (1.0 + far * 0.05), pan, far, time: 0.7, crack: 0.12, wait });
                    let near = (r / ((eye - p).length() + 1.0)).min(1.0);
                    self.shake = self.shake.max(near * 0.18);
                    let k = (r / 5.0).clamp(0.2, 0.6) * fierce;
                    if fierce > 1.0 {
                        self.flashes.push(Flash { p, age: 0.05, r: r * 0.7 });
                    }
                    for _ in 0..(if self.ps.len() > 1800 { 3 } else { 7 }) * fierce as usize * fierce as usize {
                        let u = self.rng.v();
                        let (s, life) = (self.rng.r(0.7, 1.3) * k, self.rng.r(0.7, 1.3));
                        self.blast(p + vec3(u.x, u.y.abs() * 0.4, u.z) * 1.6 * k, vec3(u.x * 1.6, 2.2 + 2.0 * u.y.abs(), u.z * 1.6) * (0.5 + k), s, life);
                    }
                    for _ in 0..8 * fierce as usize {
                        let v = (self.rng.v() + Vec3::Y * 0.9) * 3.0 * fierce;
                        self.spark(p, v, vec3(8.0, 3.2, 0.7), 0.8);
                    }
                }
                Fx::Boom { p, r } => {
                    // 是憋破的，不是炸药：没有火，冲出来的是里头那股气
                    let puffed = self.spout.gave_way(p);
                    // 爆炸传得远，几百米外还听得见闷响，而且比火光晚到
                    let (_, pan, far, wait) = Self::ear(eye, right, p);
                    let gain = 2.4 * (r / 5.0).clamp(0.4, 1.5) / (1.0 + far * 0.035);
                    au.rumble(Rumble { gain, pan, far, time: if puffed.is_some() { 1.1 } else { 1.7 }, crack: 1.0, wait });
                    let d = eye - p;
                    let k = (r * 1.5 / (d.length() + 1.0)).min(1.5);
                    self.shake = self.shake.max(k * 0.6);
                    if d.length() < r * 1.6 {
                        self.push += (d.normalize_or(Vec3::Y) + Vec3::Y * 0.5) * 7.0 * (1.0 - d.length() / (r * 1.6));
                    }
                    let k = r / 5.0;
                    if let Some((c, a)) = puffed {
                        for n in 0..(54.0 * a) as usize {
                            let u = self.rng.v().normalize_or(Vec3::Y);
                            let u = if n % 4 == 0 { vec3(u.x * 0.4, 1.0, u.z * 0.4) } else { vec3(u.x, u.y.abs() * 0.7, u.z) };
                            let (sp, s, life, seed) = (self.rng.r(3.0, 15.0) * k, self.rng.r(0.35, 0.8) * k, self.rng.r(0.9, 2.6), self.rng.f());
                            let c = c * self.rng.r(0.9, 1.05);
                            self.add(P { kind: 1.0, p: p + u * 0.3 * k, v: u * sp, age: 0.0, life, s0: s, s1: s * 3.2, c, a: 0.75, grav: -0.5, drag: 2.6, seed, stretch: 0.0, solid: 0.0 });
                        }
                    } else {
                        self.flashes.push(Flash { p, age: 0.0, r });
                    }
                    for n in 0..if puffed.is_some() { 0 } else { 46 } {
                        let u = self.rng.v().normalize_or(Vec3::Y);
                        // 三分之一往上冲，成一根柱子
                        let u = if n % 3 == 0 { vec3(u.x * 0.3, 1.0 + u.y.abs() * 0.6, u.z * 0.3) } else { vec3(u.x, u.y.abs() * 0.8, u.z) };
                        let (sp, s, life) = (self.rng.r(3.0, 13.0) * k, self.rng.r(0.6, 1.15) * k, self.rng.r(1.5, 3.4));
                        self.blast(p + u * 0.35 * k, u * sp, s, life);
                    }
                    // 贴着地面推开的一圈尘土
                    for n in 0..40 {
                        let a = (n as f32 + self.rng.f()) / 40.0 * std::f32::consts::TAU;
                        let u = vec3(a.cos(), 0.06, a.sin());
                        let (sp, life) = (self.rng.r(7.0, 13.0) * k, self.rng.r(1.4, 3.0));
                        let g = self.rng.r(0.8, 1.1);
                        let seed = self.rng.f();
                        self.add(P { kind: 1.0, p: p + u * 0.6 * k, v: u * sp, age: 0.0, life, s0: 0.4 * k, s1: 1.9 * k, c: vec3(0.42, 0.35, 0.26) * g, a: 0.42, grav: -0.12, drag: 2.4, seed, stretch: 0.0, solid: 0.0 });
                    }
                    // 飞起来的土块和火星
                    self.rubble.burst(&mut self.rng, p, (60.0 * k.min(1.5)) as usize, 0.26 * k.min(1.4), 9.5 * k.min(1.4), vec3(0.24, 0.17, 0.11), 2);
                    if puffed.is_none() {
                        self.rubble.smoulder(p, k.min(1.6));
                    }
                    for _ in 0..34 {
                        let v = (self.rng.v() + Vec3::Y * 1.1) * 7.0 * k;
                        let (s, seed) = (self.rng.r(0.02, 0.06), self.rng.f());
                        self.add(P { kind: 3.0, p, v, age: 0.0, life: 1.8, s0: s, s1: s, c: vec3(0.10, 0.08, 0.06), a: 1.0, grav: 9.8, drag: 0.15, seed, stretch: 0.006, solid: 1.0 });
                    }
                    for _ in 0..if puffed.is_some() { 0 } else { 90 } {
                        let v = (self.rng.v() + Vec3::Y * 0.5) * 13.0 * k;
                        self.spark(p, v, vec3(10.0, 4.5, 1.2), 1.1);
                    }
                }
                // 汽的样子在 torrent 里，按每秒冒多少来画；这里只管滋滋声
                Fx::Steam { p, kg } => {
                    if self.rng.f() < 0.12 + kg * 30.0 {
                        self.froth(p, 0.35, eye);
                    }
                }
                Fx::Spark { a, b } => {
                    let l = a.distance(b);
                    let n = (l * 4.0).clamp(4.0, 60.0) as usize;
                    let mut pts = vec![a];
                    for i in 1..n {
                        let j = self.rng.v() * (0.13f32).min(l * 0.1);
                        pts.push(a.lerp(b, i as f32 / n as f32) + j);
                    }
                    pts.push(b);
                    self.bolts.push(Bolt { pts, age: 0.0, big: 1.0 });
                    self.sound(au, eye, right, b, 2600.0, 0.9, 0.045, 0.6);
                    for _ in 0..8 {
                        let v = self.rng.v() * 3.0;
                        self.spark(b, v, vec3(4.0, 6.0, 12.0), 0.3);
                    }
                }
                Fx::Thunder { a, b } => {
                    let mut pts = vec![a];
                    for i in 1..26 {
                        let j = self.rng.v() * 1.3;
                        pts.push(a.lerp(b, i as f32 / 26.0) + j);
                    }
                    pts.push(b);
                    self.bolts.push(Bolt { pts, age: 0.0, big: 1.0 });
                    // 先看见闪电，过一会儿才听见雷；越远越闷，拖得越长
                    let (_, pan, far, _) = Self::ear(eye, right, b);
                    let gain = (2.2 / (1.0 + far * 0.012)).min(2.0);
                    au.rumble(Rumble { gain, pan: pan * 0.6, far, time: 2.2 + (far * 0.012).min(2.5), crack: (1.2 - far * 0.012).max(0.0), wait: (far / 340.0).min(4.0) });
                    for _ in 0..24 {
                        let v = self.rng.v() * 5.0 + Vec3::Y * 2.0;
                        self.spark(b, v, vec3(6.0, 7.0, 12.0), 0.5);
                    }
                }
                Fx::Splash { p, v } => {
                    let k = (v / 14.0).clamp(0.1, 1.6);
                    self.sound(au, eye, right, p, 620.0 / (0.6 + k), 1.0, 0.16 + 0.1 * k, k * 0.5);
                    let (tint, up) = (vec3(0.72, 0.84, 0.92), 1.0 + k * 1.1);
                    // 一圈水花往外翻，中间再顶起一股
                    for n in 0..(k * 60.0) as usize {
                        let j = self.rng.v();
                        let a = self.rng.r(0.0, std::f32::consts::TAU);
                        let out = vec3(a.cos(), 0.0, a.sin());
                        let v = if n % 4 == 0 { vec3(j.x * 0.4, 3.0 + j.y, j.z * 0.4) } else { out * (1.3 + j.x * 0.5) + Vec3::Y * (2.0 + j.y * 0.8) };
                        let s = self.rng.r(0.012, 0.034);
                        self.drop(p + out * 0.22 * (n % 4).min(1) as f32, v * up, tint, s);
                    }
                    for _ in 0..(k * 9.0) as usize {
                        let j = self.rng.v();
                        let v = vec3(j.x * 0.9, 1.3 + j.y * 0.5, j.z * 0.9) * up;
                        let (s, a) = (0.10 + 0.10 * k, 0.12);
                        let seed = self.rng.f();
                        self.add(P { kind: 1.0, p: p + j * 0.12, v, age: 0.0, life: 0.9, s0: s, s1: s * 2.6, c: Vec3::splat(0.9), a, grav: 2.5, drag: 1.4, seed, stretch: 0.0, solid: 0.0 });
                    }
                    self.ripple(p, 0.7 + 1.5 * k, 0.40, 1.9);
                }
                Fx::Bubble { p, color } => {
                    let j = self.rng.v();
                    let o = vec3(j.x * 0.2, 0.05, j.z * 0.2);
                    let up = vec3(0.0, 0.5, 0.0);
                    self.smoke(p + o, 0.10, up, Vec3::from_array(color) * 0.7 + 0.25, 0.3, 1.0);
                    self.sound(au, eye, right, p, 900.0, 0.7, 0.03, 0.05);
                    self.froth(p, 0.45, eye);
                }
            }
        }
    }
    fn froth(&mut self, p: Vec3, k: f32, eye: Vec3) {
        let g = k / (1.0 + p.distance_squared(eye) * 0.03);
        if g > self.froth.0 * 0.5 {
            self.froth = ((self.froth.0 + g).min(1.0), p);
        }
    }
    /// 贴着别的东西动的重物：接触点在蹭就是拖，不蹭就是滚
    fn trundle(&mut self, sim: &Sim, eye: Vec3) {
        (self.drag, self.roll) = ((0.0, Vec3::ZERO), (0.0, Vec3::ZERO));
        let mut moving = HashMap::new();
        for p in sim.parts.iter().filter(|p| p.alive) {
            let Some(b) = sim.phys.bodies.get(p.body).filter(|b| b.is_dynamic() && !b.is_sleeping() && b.mass() > 4.0) else { continue };
            let (v, c) = (b.linvel(), b.center_of_mass());
            if v.length() > 0.12 && c.distance(eye) < 26.0 {
                moving.insert(p.body, (v, b.angvel(), c, b.mass()));
            }
        }
        if moving.is_empty() {
            return;
        }
        for c in sim.phys.contact_pairs().filter(|c| c.has_any_active_contact()) {
            for h in [c.collider1, c.collider2] {
                let Some(b) = sim.phys.colliders.get(h).and_then(|k| k.parent()) else { continue };
                // 每件只算一次
                let Some((v, w, c, kg)) = moving.remove(&b) else { continue };
                let low = sim.phys.colliders[h].compute_aabb().mins.y;
                let slip = v + w.cross(Vec3::NEG_Y * (c.y - low).max(0.02));
                let (slip, go) = (vec2(slip.x, slip.z).length(), vec2(v.x, v.z).length());
                let g = (kg / 120.0).powf(0.35).clamp(0.3, 1.5) / (1.0 + c.distance_squared(eye) * 0.02);
                let (rub, roll) = (smooth(0.08, 1.4, slip) * g, smooth(0.10, 2.2, go - slip) * g);
                self.drag = (self.drag.0 + rub, self.drag.1 + (c - eye) * rub);
                self.roll = (self.roll.0 + roll, self.roll.1 + (c - eye) * roll);
            }
        }
    }
    /// 推进粒子，并按燃烧状态补充火焰；返回本帧的光源
    pub fn update(&mut self, sim: &Sim, dt: f32, time: f32, eye: Vec3) -> (Vec<Light>, f32) {
        let mut fires: Vec<(Vec3, f32, Vec3)> = vec![];
        // 粒子已经很多时，材料的小效果先让一让
        let fast = self.ps.len() > 2600;
        let mut loud = 0.0f32;
        let mut from = Vec3::ZERO;
        // 平方和、远近的和：最后推出有几处在烧、离得多远
        let (mut sq, mut away) = (0.0f32, 0.0f32);
        let lib = sim.lib();
        (self.hum, self.fizz) = ((0.0, Vec3::ZERO), (0.0, Vec3::ZERO));
        self.trundle(sim, eye);
        for g in self.spout.update(sim, &mut self.rng, dt, eye, fast || self.tier == 0) {
            self.cries.push((g.at, Cry::Groan(g.stuff, g.size, g.k)));
        }
        let spout = &self.spout;
        for w in self.torrent.update(sim, &mut self.rng, dt, eye, fast || self.tier == 0, &|p| spout.covers(p)) {
            match w {
                Wet::Fleck(p, v, s, a) => {
                    let seed = self.rng.f();
                    self.add(P { kind: 1.0, p, v, age: 0.0, life: 0.9, s0: s, s1: s * 2.0, c: Vec3::splat(0.92), a, grav: 0.0, drag: 0.1, seed, stretch: 0.0, solid: 0.0 });
                }
                Wet::Drop(p, v, s) => self.drop(p, v, vec3(0.80, 0.88, 0.92), s),
                Wet::Mist(p, s, v, a, life) => self.smoke(p, s, v, Vec3::splat(0.95), a, life),
            }
        }
        self.bobs.retain(|i, b| {
            b.age += dt;
            b.age * b.stop < 5.0 && sim.parts.get(*i).is_some_and(|p| p.alive)
        });
        self.silt.retain(|i, _| sim.parts.get(*i).is_some_and(|p| p.alive));
        self.gas.iter_mut().for_each(|g| g.1 += dt);
        self.gas.retain(|g| g.1 < 0.35);
        // 正在烧的沼气：记下在哪，照亮四周
        for c in sim.clouds.iter().filter(|c| c.age < 0.0) {
            self.gas.push((c.p, 0.0, 1.0));
            fires.push((c.p, 1.5, vec3(1.7, 0.75, 0.26)));
        }
        self.froth.0 *= (1.0 - 3.0 * dt).max(0.0);
        // 一帧里最多添这么多，大火时不会越积越多
        let mut left = if fast { 0 } else { 14 };
        let mut pools = HashMap::new();
        for i in 0..sim.parts.len() {
            let p = &sim.parts[i];
            if !p.alive {
                continue;
            }
            if p.mix.is_none() && lib.get(p.mat).phase == Phase::Powder {
                let at = sim.seen(i).translation;
                if sim.field.level(at.x, at.z).is_some_and(|l| at.y < l.0) {
                    *self.silt.entry(i).or_default() += dt;
                } else {
                    self.silt.remove(&i);
                }
            }
            // 扬着的粉：身后拖一缕，烧得着的记下来，一会儿响了好认
            if p.level > 1 && p.mass < 0.11 && guise::aloft(sim, i).is_some() {
                let at = sim.seen(i).translation;
                if lib.burns(p.mat).is_some() || p.burning {
                    self.gas.push((at, 0.0, 2.0));
                }
                if !fast && at.distance(eye) < 40.0 && self.rng.f() < 5.0 * dt {
                    let (seed, life, j) = (self.rng.f(), self.rng.r(1.4, 2.6), self.rng.v());
                    let c = Vec3::from_array(p.color.unwrap_or(lib.get(p.mat).color)) * self.rng.r(0.82, 1.0);
                    self.add(P { kind: 1.0, p: at + j * 0.12, v: j * 0.25, age: 0.0, life, s0: 0.20, s1: 0.75, c, a: 0.20, grav: 0.06, drag: 1.0, seed, stretch: 0.0, solid: 0.0 });
                }
            }
            if p.power > 0.0 || p.t > 85.0 || p.t < -8.0 {
                self.mood(sim, i, p, dt, eye, &mut left);
            } else if p.t > -3.0 && !self.icy.is_empty() {
                self.icy.remove(&i);
            }
            if let Some(x) = p.mix.as_ref().filter(|_| p.t > 850.0) {
                let c = sim.seen(i).translation + Vec3::Y * x.h * (x.level(lib) - 0.5);
                // 锅里化着的，和已经炼出来的铁
                let molten = x.items.iter().find(|m| m.1 > 0.02 && lib.get(m.0).freeze > 400.0);
                if let Some(m) = molten.map(|m| lib.get(m.0)) {
                    pools.insert((true, i), Pool { p: c, t: p.t, freeze: m.freeze, to: m.freezes.map_or(Stuff::Metal, |s| guise::stuff(lib.get(s), 18.0, 0.0)) });
                }
                let iron = x.items.iter().any(|m| m.1 > 0.01 && lib.get(m.0).look == 3);
                if (iron || molten.is_some()) && c.distance(eye) < 24.0 {
                    self.forge(c, x.r, smooth(800.0, 1050.0, p.t) * (x.r * 4.0).clamp(0.5, 1.4), dt, &mut left);
                }
            }
            let burning = p.burning;
            let lamp = p.lamp && p.power > 0.0;
            if !burning && !lamp && p.t < 850.0 {
                continue;
            }
            let c = sim.seen(i).translation;
            let d = c.distance(eye);
            if lamp {
                let col = p.color.unwrap_or(lib.get(p.mat).color);
                fires.push((c, 2.6, Vec3::from_array(col) * 3.0));
                continue;
            }
            if !burning {
                fires.push((c + Vec3::Y * 0.2, (p.area * 1.5).min(2.0), vec3(1.6, 0.55, 0.16)));
                continue;
            }
            let k = p.area.sqrt().clamp(0.25, 1.6);
            let near = k / (1.0 + d * d * 0.05);
            loud += near;
            (sq, away) = (sq + near * near, away + near * d);
            from += (c - eye) * near;
            let fire = guise::blaze(lib, p.mat);
            fires.push((c + Vec3::Y * 0.4, k * 1.5 * fire.tall, vec3(1.7, 0.72, 0.22)));
            let far = if d > 25.0 { 0.35 } else { 1.0 };
            let mut n = 10.0 * k * dt * far;
            let pose = sim.seen(i);
            let h = p.size * p.scale;
            while n > self.rng.f() {
                n -= 1.0;
                let mut l = self.rng.v() * h;
                if let Some(x) = &p.mix {
                    l = vec3(l.x * 0.7, x.h * (x.level(lib) - 0.5), l.z * 0.7);
                }
                let mut w = pose.transform_point(l);
                let s = self.rng.r(0.16, 0.30) * (0.55 + k * 0.6) * fire.tall;
                // 火焰贴着上表面
                w.y = w.y.max(c.y) + 0.04 + s * 1.2;
                self.flame(w, s, Vec3::ZERO);
            }
            if self.rng.f() < 1.4 * k * dt * far * fire.smut {
                let j = self.rng.v() * 0.2;
                // 烟浓的也黑
                let g = self.rng.r(0.08, 0.2) / fire.smut.max(1.0);
                self.smoke(c + Vec3::Y * (0.8 + h.y) + j, 0.22 * (0.6 + k), vec3(0.15, 1.5, 0.05), Vec3::splat(g), 0.34, 3.6);
            }
            if self.rng.f() < 2.0 * k * dt {
                let v = self.rng.v() * 0.7 + Vec3::Y * 2.2;
                let seed = self.rng.f();
                self.add(P { kind: 3.0, p: c + Vec3::Y * 0.3, v, age: 0.0, life: 1.6, s0: 0.010, s1: 0.004, c: vec3(9.0, 3.5, 0.7), a: 1.0, grav: -0.6, drag: 0.6, seed, stretch: 0.012, solid: 0.0 });
            }
        }
        let near = self.cords(sim, dt, eye, fast, &mut fires);
        (loud, from) = (loud + near.0, from + near.1);
        (sq, away) = (sq + near.0 * near.0, away + near.1.length());
        let f = &sim.field;
        // 熔岩照亮四周，但不是火：不出大股的火烟。一大池有几千格，每两米取一格就够
        let mut glow: Vec<(Vec3, f32, Vec3)> = vec![];
        for i in f.live() {
            if f.molten(i) {
                let (x, z) = (i % field::N, i / field::N);
                let open = smooth(700.0, 1050.0, f.t[i]);
                if x % 4 != 1 || z % 4 != 1 || open <= 0.0 {
                    continue;
                }
                let q = f.pos(i);
                let p = vec3(q.x, f.h[i] + f.depth(i), q.y);
                let d = p.distance(eye);
                if d > 70.0 {
                    continue;
                }
                glow.push((p + Vec3::Y * 0.9, 3.0 * open, vec3(1.7, 0.50, 0.11)));
                let few = if self.tier == 0 { 0.4 } else { 1.0 } * if d > 25.0 { 0.4 } else { 1.0 } * open * dt;
                let j = self.rng.v();
                if self.rng.f() < 0.10 * few {
                    self.ember(p + vec3(j.x, 0.05, j.z));
                }
                if self.rng.f() < 0.05 * few {
                    self.smoke(p + vec3(j.x, 0.2, j.z), 0.35, vec3(0.1, 0.7, 0.0), vec3(0.30, 0.20, 0.16), 0.10, 4.0);
                }
                continue;
            }
            let b = f.fire[i];
            let hot = f.t[i] > 700.0 && f.depth(i) > 0.004;
            let at = || {
                let q = f.pos(i);
                vec3(q.x, f.h[i] + f.depth(i), q.y)
            };
            let kind = if f.t[i] > 100.0 { (0..f.kinds.len()).filter(|k| f.liq[*k][i] > 0.0).map(|k| lib.get(f.kinds[k])).find(|m| m.freeze > 400.0) } else { None };
            if let Some(m) = kind {
                pools.insert((false, i), Pool { p: at(), t: f.t[i], freeze: m.freeze, to: m.freezes.map_or(Stuff::Metal, |s| guise::stuff(lib.get(s), 18.0, 0.0)) });
            }
            if b <= 0.01 && !hot {
                continue;
            }
            let p = at();
            if hot {
                fires.push((p + Vec3::Y * 0.3, 0.9, vec3(1.7, 0.55, 0.14)));
                if let Some(m) = kind.filter(|_| p.distance(eye) < 24.0) {
                    self.forge(p, 0.25, 0.30 * smooth(m.freeze - 100.0, m.freeze + 300.0, f.t[i]), dt, &mut left);
                }
                continue;
            }
            let d = p.distance(eye);
            let near = 0.35 / (1.0 + d * d * 0.05);
            loud += near;
            (sq, away) = (sq + near * near, away + near * d);
            from += (p - eye) * near;
            fires.push((p + Vec3::Y * 0.6, 0.9, vec3(1.7, 0.72, 0.22)));
            if self.rng.f() < 6.5 * dt * if d > 25.0 { 0.4 } else { 1.0 } {
                let j = self.rng.v();
                let s = self.rng.r(0.13, 0.24);
                self.flame(p + vec3(j.x * 0.28, s * 1.4, j.z * 0.28), s, Vec3::ZERO);
            }
            if self.rng.f() < 0.5 * dt {
                self.smoke(p + Vec3::Y * 0.6, 0.25, vec3(0.15, 1.2, 0.0), Vec3::splat(0.22), 0.25, 3.0);
            }
        }
        self.set(pools, eye);
        // 挨着的火合成一股烟柱，火越大烟越粗；火多时每股少冒一点，总量封顶
        let mut heaps: Vec<(Vec3, f32)> = vec![];
        for (p, w, _) in fires.iter().filter(|f| f.2.y < f.2.x * 0.5) {
            match heaps.iter_mut().find(|h| h.0.distance(*p) < 3.5) {
                Some(h) => (h.0, h.1) = (h.0.lerp(*p, w / (h.1 + w)), h.1 + w),
                None => heaps.push((*p, *w)),
            }
        }
        let rate = (40.0 / heaps.len().max(1) as f32).min(3.2) * dt;
        for (p, w) in heaps {
            if w > 0.6 && self.rng.f() < rate * (w / 2.0).min(1.0) {
                self.plume(p + Vec3::Y * 0.7, (w / 2.0).sqrt().min(2.2), f.wind_on(vec2(p.x, p.z)));
            }
        }
        fires.extend(glow);
        for (p, s, v, c, a, life) in self.rubble.update(&mut self.rng, dt, f.wind, |x, z| f.ground(x, z)) {
            let seed = self.rng.f();
            self.add(P { kind: 1.0, p, v, age: 0.0, life, s0: s, s1: s * 4.0, c, a, grav: -0.5, drag: 0.6, seed, stretch: 0.0, solid: 0.0 });
        }
        // 雨点砸在眼前的地面和水面上
        let mut drops = f.rain * 70.0 * dt;
        while drops > self.rng.f() {
            drops -= 1.0;
            let (a, d) = (self.rng.r(0.0, std::f32::consts::TAU), 1.0 + 9.0 * self.rng.f());
            let (x, z) = (eye.x + a.cos() * d, eye.z + a.sin() * d);
            let q = vec3(x, f.level(x, z).map_or(f.ground(x, z), |l| l.0), z);
            if !sim.open_sky(q + Vec3::Y * 0.05) {
                continue;
            }
            for _ in 0..3 {
                let j = self.rng.v();
                let seed = self.rng.f();
                self.add(P { kind: 3.0, p: q + Vec3::Y * 0.02, v: vec3(j.x * 0.7, 1.0 + j.y * 0.4, j.z * 0.7), age: 0.0, life: 0.22, s0: 0.007, s1: 0.004, c: vec3(0.66, 0.74, 0.84), a: 0.7, grav: 9.8, drag: 0.2, seed, stretch: 0.02, solid: 0.5 });
            }
        }
        for p in &mut self.ps {
            p.age += dt;
            p.v.y -= p.grav * dt;
            p.v *= 1.0 - (p.drag * dt).min(0.9);
            p.p += p.v * dt;
            if p.kind == 3.0 && p.p.y < f.ground(p.p.x, p.p.z) {
                p.age = p.life;
            }
        }
        self.ps.retain(|p| p.age < p.life);
        for b in &mut self.bolts {
            b.age += dt;
        }
        self.bolts.retain(|b| b.age < 0.22);
        for b in &mut self.flashes {
            b.age += dt;
        }
        self.flashes.retain(|b| b.age < 0.6);
        self.shake *= (1.0 - 3.5 * dt).max(0.0);

        // 相近的火合成一盏灯，保留对画面影响最大的 16 盏
        let mut ls: Vec<(Vec3, f32, Vec3)> = vec![];
        for (p, w, c) in fires {
            match ls.iter_mut().find(|l| l.0.distance(p) < 1.6) {
                Some(l) => {
                    let s = l.1 + w;
                    l.0 = l.0.lerp(p, w / s);
                    l.2 = l.2.lerp(c, w / s);
                    l.1 = s;
                }
                None => ls.push((p, w, c)),
            }
        }
        for b in &self.flashes {
            ls.push((b.p + Vec3::Y, 26.0 * (1.0 - b.age / 0.6).powi(2) * b.r / 5.0, vec3(1.8, 1.0, 0.45)));
        }
        for b in self.bolts.iter().filter(|b| b.big == 1.0) {
            ls.push((*b.pts.last().unwrap(), 5.0 * (1.0 - b.age / 0.22), vec3(0.6, 0.9, 1.8)));
        }
        let rank = |l: &(Vec3, f32, Vec3)| l.1 / (6.0 + l.0.distance(eye));
        ls.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
        ls.truncate(16);
        let out = ls
            .iter()
            .enumerate()
            .map(|(i, (p, w, c))| {
                let w = if *w > 20.0 { *w } else { (w * 1.1).min(4.5) };
                let fl = 0.86 + 0.14 * ((time * 11.0 + i as f32 * 1.7).sin() * (time * 17.3 + i as f32).sin());
                Light { p: *p, r: (5.5 + w * 1.9).min(20.0), c: *c * w * fl }
            })
            .collect();
        self.blaze = eye + from / loud.max(1e-3);
        self.pyre = (loud * loud / sq.max(1e-6), away / loud.max(1e-3));
        for h in [&mut self.hum, &mut self.fizz, &mut self.drag, &mut self.roll] {
            *h = ((h.0 * 0.6).min(1.0), eye + h.1 / h.0.max(1e-3));
        }
        if self.froth.0 > self.fizz.0 {
            self.fizz = self.froth;
        }
        (out, loud.min(2.5) / 2.5)
    }
    pub fn instances(&self, sim: &Sim, eye: Vec3, dir: Vec3) -> Vec<FxInst> {
        let mut v: Vec<(f32, FxInst)> = vec![];
        let mut put = |mut i: FxInst| {
            let z = (Vec3::from_slice(&i.ps[..3]) - eye).dot(dir);
            if i.k[0] == 1.0 || i.k[0] == 4.0 {
                // 贴着脸的烟团只会糊住整个画面，淡掉
                i.c[3] *= smooth(0.0, 0.45, z / i.ps[3].max(0.05));
            }
            if z > -0.5 && i.c[3] > 0.003 {
                v.push((z, i));
            }
        };
        for p in &self.ps {
            let k = p.age / p.life;
            let s = p.s0 + (p.s1 - p.s0) * k.sqrt();
            let a = p.a * (k * 9.0).min(1.0) * (1.0 - k).powf(if p.kind == 1.0 { 1.3 } else if p.kind >= 4.0 { 1.0 } else { 0.7 });
            let c = if p.kind <= 0.0 { p.c * vec3(1.0, 1.0 - 0.55 * k, 1.0 - 0.8 * k) } else { p.c };
            let rot = (p.seed - 0.5) * (6.0 + p.age * 1.6);
            let third = if p.kind == 3.0 { p.solid } else { p.seed };
            put(FxInst { ps: [p.p.x, p.p.y, p.p.z, s], c: [c.x, c.y, c.z, a], k: [p.kind, rot, third, p.age], vel: [p.v.x, p.v.y, p.v.z, if p.kind == 3.0 { p.stretch } else { k }] });
        }
        let lib = sim.lib();
        for (i, c) in sim.clouds.iter().enumerate() {
            let m = lib.get(c.mat);
            // 刚从口子里出来的，喷着的那一股已经画了；飘开了才接着画
            if c.age < 1.5 && self.spout.covers(c.p) {
                continue;
            }
            // 烧得着的气：比空气轻的往上散，重的贴着地面积成一片
            let fuel = lib.solo.get(&c.mat).is_some_and(|r| lib.reactions[*r].air > 0.0);
            if fuel && m.density > 1.0 {
                // 一大片的时候每团少画几个，叠在一起看不出来
                let far = c.p.distance(eye).max(if sim.clouds.len() > 60 { 26.0 } else { 0.0 });
                marsh(c, i, m.color, far).into_iter().for_each(&mut put);
                continue;
            }
            // 吸一点就呛得受不了的
            if m.chokes < 0.01 {
                veil::fume(c, i, c.p.distance(eye), m.color, m.density).into_iter().for_each(&mut put);
                continue;
            }
            // 视觉浓度取自单位截面上的气体质量
            let a = (c.kg / (c.r * c.r) * if fuel { 0.8 } else { 1.0 }).min(0.42);
            let a = a * (c.age * 3.0).min(1.0);
            if a < 0.012 {
                continue;
            }
            let col = m.color;
            for j in 0..3 {
                let s = i as f32 * 0.37 + j as f32 * 2.1;
                let o = vec3(s.sin(), (s * 1.7).sin() * 0.6, (s * 2.3).cos()) * c.r * 0.45;
                let p = c.p + o;
                put(FxInst { ps: [p.x, p.y, p.z, c.r * 0.9], c: [col[0], col[1], col[2], a], k: [1.0, s + c.age * 0.12, s.fract(), c.age], vel: [0.0; 4] });
            }
        }
        for b in &self.bolts {
            let a = 1.0 - b.age / 0.22;
            for w in b.pts.windows(2) {
                let (m, d) = ((w[0] + w[1]) / 2.0, w[1] - w[0]);
                let far = b.big * (1.0 + m.distance(eye) / 22.0);
                for (s, k) in [(0.018 * far, 1.0), (0.10 * far, 0.10)] {
                    put(FxInst { ps: [m.x, m.y, m.z, s], c: [5.0 * k, 9.0 * k, 20.0 * k, a], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 0.62] });
                }
            }
        }
        for b in &self.flashes {
            let a = (1.0 - b.age / 0.25).max(0.0);
            // 最初一瞬间亮一下，火球的样子还看得清
            let w = (1.0 - b.age / 0.09).max(0.0);
            put(FxInst { ps: [b.p.x, b.p.y + 0.6, b.p.z, b.r * 1.5], c: [1.6, 1.1, 0.6, w], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
            put(FxInst { ps: [b.p.x, b.p.y + 0.4, b.p.z, b.r * 1.1], c: [1.5, 0.75, 0.25, a], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        }
        let mut jets = vec![];
        self.spout.instances(&mut jets);
        jets.into_iter().for_each(&mut put);
        blaze(sim, eye).into_iter().chain(veil::motes(sim, eye, &self.silt)).for_each(&mut put);
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().map(|x| x.1).collect()
    }
}
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
/// 不知道是哪种气时的毒烟：比空气重，黄绿发脏。知道的用 veil::fume，颜色和轻重都是它自己的
pub fn fumes(c: &Cloud, i: usize, far: f32) -> Vec<FxInst> {
    veil::fume(c, i, far, [0.80, 0.80, 0.50], 2.6)
}
/// 沼气：贴着地和水面摊开的一层黄绿，边上化成一缕缕；烧着的时候先蓝后黄，火从里往外滚。远处的少画几团
pub fn marsh(c: &Cloud, i: usize, color: [f32; 3], far: f32) -> Vec<FxInst> {
    let mut out = vec![];
    // 着了以后 age 是负的，数到零就烧完；最后一小会儿火散开、淡下去
    let grown = if c.age < 0.0 { (-c.age * 6.0).min(1.0) } else { (c.age * 2.0).min(1.0) };
    let a = (c.kg / (c.r * c.r) * 3.4).min(0.46) * grown;
    let hot = ((c.t - 350.0) / 500.0).clamp(0.0, 1.0) * grown;
    if a < 0.010 {
        return out;
    }
    for j in (0..6).step_by(if far > 25.0 { 2 } else { 1 }) {
        let s = i as f32 * 0.37 + j as f32 * 1.047;
        let turn = s + c.age * 0.09;
        let o = vec3(turn.cos() * 0.62, -0.22 + 0.16 * (s * 5.1 + c.age * 0.5).sin(), turn.sin() * 0.62) * c.r * if j == 0 { 0.1 } else { 1.0 };
        let p = c.p + o;
        let col = vec3(color[0] * 1.02, color[1], color[2] * 0.62) * 0.9;
        out.push(FxInst { ps: [p.x, p.y, p.z, c.r * 0.78], c: [col.x, col.y, col.z, a * (1.0 - hot) * 0.75], k: [1.0, s + c.age * 0.07, (s * 0.71).fract(), 0.30], vel: [0.0, 0.0, 0.0, 0.30] });
        if hot > 0.02 {
            // 一团团翻滚的火：芯子橙黄，外沿和贴水的一层发蓝
            let (up, big) = (c.r * 0.22 * (j % 3) as f32, 0.55 + 0.20 * (c.age * 7.0 + s * 3.0).sin());
            out.push(FxInst { ps: [p.x, p.y + up, p.z, c.r * big], c: [3.4, 1.25, 0.28, 0.75 * hot], k: [-1.0, 0.0, (s * 0.37).fract(), c.age * 1.6 + s], vel: [0.0; 4] });
            out.push(FxInst { ps: [p.x, p.y - c.r * 0.10, p.z, c.r * 0.70], c: [0.20, 0.55, 1.7, 0.16 * hot], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        }
    }
    // 里面一粒粒微光，夜里也认得出来
    for j in 0..if far > 25.0 { 0 } else { 5 } {
        let s = i as f32 * 1.7 + j as f32 * 2.4;
        let o = vec3((s + c.age * 0.35).sin(), -0.15 + 0.35 * (s * 2.1 + c.age * 0.6).sin(), (s * 1.3 + c.age * 0.28).cos()) * c.r * 0.75;
        let p = c.p + o;
        let blink = (0.5f32 + 0.5 * (c.age * 1.6 + s * 4.0).sin()).powi(3);
        out.push(FxInst { ps: [p.x, p.y, p.z, 0.030], c: [1.1, 1.5, 0.4, a * 1.6 * blink], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
    }
    out
}
/// 没加载的地方的草火：火舌、火光和烟柱全由时间算出来，不占粒子
fn blaze(sim: &Sim, eye: Vec3) -> Vec<FxInst> {
    let mut fires = sim.far_fires();
    let mut out = vec![];
    let t = sim.time as f32;
    let hash = |p: Vec3, k: f32| ((p.x * 12.9898 + p.z * 78.233 + k * 37.719).sin() * 43758.547).rem_euclid(1.0);
    fires.sort_by(|a, b| a.0.distance_squared(eye).total_cmp(&b.0.distance_squared(eye)));
    fires.truncate(160);
    // 每 16 米一股烟
    let mut smoke: Vec<(i32, i32, Vec3, f32)> = vec![];
    for (p, k) in &fires {
        let far = p.distance(eye);
        let flick = 0.8 + 0.2 * (t * 9.0 + p.x).sin() * (t * 13.0 + p.z).sin();
        // 走远了也至少占几个像素，夜里看得见一点红光
        let s = 1.6 + far * 0.012;
        out.push(FxInst { ps: [p.x, p.y + 0.8, p.z, s * 1.9], c: [2.2, 0.75, 0.14, 0.30 * k * flick], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        for j in 0..if far < 300.0 { 3 } else { 1 } {
            let (a, b) = (hash(*p, j as f32), hash(*p, j as f32 + 9.0));
            let age = (t * 0.9 + a * 7.0).rem_euclid(1.0);
            let h = (0.55 + 0.6 * b) * (0.5 + 0.5 * k) * (1.0 + far * 0.0022);
            let q = *p + vec3((a - 0.5) * 3.4, h * 1.5, (b - 0.5) * 3.4);
            let fade = (age * 6.0).min(1.0) * (1.0 - age).powf(0.5);
            out.push(FxInst { ps: [q.x, q.y, q.z, h], c: [4.2, 1.45, 0.32, fade], k: [0.0, 0.0, a, t + b * 40.0], vel: [0.0; 4] });
        }
        let c = ((p.x / 16.0).floor() as i32, (p.z / 16.0).floor() as i32);
        match smoke.iter_mut().find(|s| (s.0, s.1) == c) {
            Some(s) => (s.2, s.3) = (s.2.lerp(*p, k / (s.3 + k)), s.3 + k),
            None => smoke.push((c.0, c.1, *p, *k)),
        }
    }
    for (x, z, p, k) in smoke.into_iter().take(22) {
        let w = sim.field.wind_on(vec2(p.x, p.z));
        let (id, big) = (vec3(x as f32, 0.0, z as f32), k.sqrt().min(1.8));
        for i in 0..8 {
            let r = hash(id, i as f32);
            let ph = (t / 15.0 + (i as f32 + r * 0.6) / 8.0).rem_euclid(1.0);
            let q = p + vec3(w.x * ph * 7.0 + (r - 0.5) * 3.0, 1.5 + ph.powf(0.85) * 24.0 * big, w.y * ph * 7.0);
            let a = 0.55 * (ph * 7.0).min(1.0) * (1.0 - ph).powf(1.2);
            let g = 0.15 + 0.10 * r;
            // 刚离开火的烟被照得发红
            let warm = (1.0 - ph * 5.0).max(0.0);
            out.push(FxInst { ps: [q.x, q.y, q.z, (1.5 + ph * 7.5) * big], c: [g + warm * 0.5, g + warm * 0.14, g, a], k: [1.0, r * 6.0 + t * 0.03, r, t * 0.5 + r * 20.0], vel: [0.0, 0.0, 0.0, ph * 0.8] });
        }
    }
    out
}
