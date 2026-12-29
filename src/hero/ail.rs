//! 第四层：身上的状况。着火、湿透、发冷、烤热、触电、呛烟、受伤，可以同时有，叠在前三层上面。
//! 伤到 1 就昏过去：腿一软坐倒，再往后躺；伤轻了就反过来，坐起身，再站起来。
//! 只改画出来的身体和声音，不改位置和速度。手上有活时让着手上的活：瞄准、抡锤、搬东西都照旧准。
use super::{ease, mix, smooth, Beat, Body, Plight, PLASTIC, TAU};
use engine::base::math::*;
use engine::view::render::{Extra, LIVE};

/// 看得见的变化从多大的数开始
const LEAST: f32 = 0.08;

#[derive(Default)]
pub struct Ail {
    /// 跟着玩法给的数慢慢走，忽大忽小时身体不会一跳一跳
    pub now: Plight,
    /// 身上熏黑了几成。火灭以后慢慢褪掉
    pub soot: f32,
    /// 检查用：不管玩法怎么说，就当是这样
    pub force: Option<Plight>,
    time: f32,
    /// 从这一阵咳嗽开始算起
    cough: f32,
    /// 刚疼过一下，先不再叫
    wince: f32,
    /// 离下一次咳嗽、磕牙、滴水、电一下、喘气还有多久
    wait: [f32; 5],
    seed: u32,
    /// 急着要走，赶紧爬起来
    pub haste: bool,
    /// 正昏着；倒下去的程度，直线走，0 站着 1 躺平
    out: bool,
    low: f32,
    /// 昏过去、醒过来多久了
    since: f32,
    /// 离下一次心跳还有多久，上一下跳了多久
    pulse: (f32, f32),
}
/// 这一刻身体要变多少。角度都是弧度，长度是米
#[derive(Clone, Copy, Default)]
pub(super) struct Pose {
    pub lean: f32,
    pub roll: f32,
    pub twist: f32,
    /// 往下缩
    pub sink: f32,
    /// 头低下去、左右甩
    pub nod: f32,
    pub shake: f32,
    /// 抱紧自己、拍打身上的火、捂嘴、电得张开、擦汗。都是 0..1
    pub hug: f32,
    pub pat: f32,
    pub mouth: f32,
    pub stiff: f32,
    pub wipe: f32,
    /// 湿衣服贴着身子，两只胳膊架开一点
    pub drape: f32,
    /// 手抖多少
    pub shiver: Vec3,
    /// 拍打的节拍，-1..1
    pub beat: f32,
    /// 皱眉、睁大眼
    pub frown: f32,
    pub wide: f32,
    /// 左腿疼得不敢踩、手按着腰上的伤
    pub limp: f32,
    pub hold: f32,
    /// 坐在地上、往后躺平
    pub sit: f32,
    pub lie: f32,
    /// 闭着眼
    pub shut: f32,
}
/// 伤得比这轻就什么都看不出来
const SCRATCH: f32 = 0.25;
/// 一阵咳嗽里的三下：各在什么时候、多重
const HACKS: [(f32, f32); 3] = [(0.0, 1.0), (0.34, 0.75), (0.62, 0.45)];
impl Ail {
    pub fn new() -> Ail {
        Ail { cough: 9.0, seed: 1, since: 9.0, pulse: (0.0, 9.0), ..Default::default() }
    }
    fn roll(&mut self, a: f32, b: f32) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        a + (b - a) * (self.seed >> 8) as f32 / 16777216.0
    }
    /// 身上有没有状况。没有就什么都不用算
    pub fn any(&self) -> bool {
        let p = &self.now;
        p.burn.max(p.wet).max(p.cold).max(p.hot).max(p.shock).max(p.choke).max(self.soot) > LEAST * 0.5 || p.hurt > SCRATCH || self.low > 0.0
    }
    /// 难受得顾不上别的。只是淋湿了不算
    pub fn busy(&self) -> bool {
        let p = &self.now;
        p.burn.max(p.cold).max(p.hot).max(p.shock).max(p.choke) > LEAST * 0.5 || p.hurt > SCRATCH || self.low > 0.0
    }
    pub fn update(&mut self, to: &Plight, dt: f32, beats: &mut Vec<Beat>) {
        let to = self.force.unwrap_or(*to);
        self.time += dt;
        let was = self.now;
        let n = &mut self.now;
        for (a, b, k) in [
            (&mut n.burn, to.burn, 7.0),
            (&mut n.wet, to.wet, 5.0),
            (&mut n.cold, to.cold, 3.0),
            (&mut n.hot, to.hot, 3.0),
            (&mut n.shock, to.shock, if to.shock > was.shock { 40.0 } else { 9.0 }),
            (&mut n.choke, to.choke, 5.0),
            // 挨一下马上就疼，好起来是慢慢的
            (&mut n.hurt, to.hurt, if to.hurt > was.hurt { 14.0 } else { 2.5 }),
        ] {
            let b = if b.is_finite() { b.clamp(0.0, 1.0) } else { 0.0 };
            ease(a, b, k, dt);
        }
        let p = self.now;
        self.faint(if to.hurt.is_finite() { to.hurt } else { 0.0 }, was.hurt, dt, beats);
        if p.burn > 0.15 {
            self.soot = (self.soot + p.burn * 0.11 * dt).min(0.50);
        } else {
            // 半分钟褪干净，水冲得更快
            self.soot = (self.soot - (0.018 + 0.08 * p.wet) * dt).max(0.0);
        }
        if was.burn <= 0.25 && p.burn > 0.25 {
            beats.push(Beat::Ouch);
        }
        if was.burn >= 0.2 && p.burn < 0.2 {
            beats.push(Beat::Doused);
        }
        self.cough += dt;
        for w in &mut self.wait {
            *w -= dt;
        }
        if p.choke > 0.2 && self.wait[0] < 0.0 {
            self.cough = 0.0;
            self.wait[0] = self.roll(1.1, 1.5) + 1.8 * (1.0 - p.choke);
        }
        for (at, hard) in HACKS {
            if self.cough >= at && self.cough - dt < at && p.choke > 0.15 {
                beats.push(Beat::Cough { hard: hard * mix(0.6, 1.0, p.choke) });
            }
        }
        if p.cold > 0.35 && self.wait[1] < 0.0 {
            self.wait[1] = self.roll(1.0, 2.4) / p.cold;
            beats.push(Beat::Shiver { cold: p.cold });
        }
        if p.wet > 0.25 && self.wait[2] < 0.0 {
            self.wait[2] = self.roll(0.10, 0.42) / p.wet;
            beats.push(Beat::Drip);
        }
        if p.shock > 0.25 && self.wait[3] < 0.0 {
            self.wait[3] = self.roll(0.07, 0.16);
            beats.push(Beat::Zap { hard: p.shock });
        }
        if p.hot > 0.45 && p.choke < 0.2 && p.burn < 0.2 && self.wait[4] < 0.0 {
            self.wait[4] = mix(1.9, 1.25, p.hot);
            beats.push(Beat::Pant { hot: p.hot });
        }
    }
    /// 受伤：疼一下、心跳、昏过去和醒来
    fn faint(&mut self, to: f32, was: f32, dt: f32, beats: &mut Vec<Beat>) {
        self.since += dt;
        self.wince -= dt;
        if to > was + 0.06 && self.wince < 0.0 && !self.out {
            self.wince = 0.6;
            beats.push(Beat::Wince { hard: (to - was).min(1.0) });
        }
        if to >= 0.99 && !self.out {
            (self.out, self.since) = (true, 0.0);
        } else if to < 0.9 && self.out {
            (self.out, self.since) = (false, 0.0);
            beats.push(Beat::Wake);
        }
        let old = self.low;
        self.low = (self.low + if self.out { dt / 0.95 } else { -dt / if self.haste { 0.45 } else { 2.3 } }).clamp(0.0, 1.0);
        if old < 0.93 && self.low >= 0.93 {
            beats.push(Beat::Fall);
        }
        // 伤得重时听得见自己的心跳，越重越急
        self.pulse.1 += dt;
        self.pulse.0 -= dt;
        if self.now.hurt > 0.62 && self.pulse.0 < 0.0 && (!self.out || self.since < 1.4) {
            self.pulse = (mix(1.05, 0.68, (self.now.hurt - 0.62) / 0.38), 0.0);
            beats.push(Beat::Heart { hard: smooth(0.62, 0.95, self.now.hurt) });
        }
    }
    /// 直接放平，不演倒下去的过程
    pub fn lay(&mut self) {
        (self.out, self.low, self.since, self.now.hurt) = (true, 1.0, 9.0, 1.0);
    }
    /// 倒在地上，还没站起来
    pub fn down(&self) -> bool {
        self.low > 0.0
    }
    /// 眼前发黑几成：伤重时画面边缘暗下来，跟着心跳轻轻一紧；昏过去全黑；醒来时眼皮挣扎两下才睁开
    pub fn dim(&self) -> f32 {
        let t = self.since;
        let throb = (self.pulse.1 * 14.0).min(3.2).sin().max(0.0) * 0.03;
        let edge = smooth(0.35, 1.0, self.now.hurt) * (0.40 + throb);
        let black = if self.out {
            smooth(0.45, 1.5, t)
        } else {
            // 先睁一条缝，合上，再睁开
            (1.0 - 0.55 * smooth(0.1, 0.5, t) * (1.0 - smooth(0.55, 0.8, t))) * (1.0 - smooth(0.9, 1.7, t))
        };
        edge.max(black)
    }
    /// 这一下咳得多厉害，0..1
    fn hack(&self) -> f32 {
        let one = |(at, hard): (f32, f32)| {
            let t = self.cough - at;
            if t < 0.0 { 0.0 } else { hard * smooth(0.0, 0.06, t) * (1.0 - smooth(0.08, 0.30, t)) }
        };
        HACKS.into_iter().map(one).sum::<f32>().min(1.0) * smooth(0.1, 0.4, self.now.choke)
    }
    /// free 是手上有多闲，still 是站着的程度
    pub(super) fn pose(&self, free: f32, still: f32) -> Pose {
        let mut o = Pose::default();
        if !self.any() {
            return o;
        }
        let (p, t) = (&self.now, self.time);
        let on = |x: f32| smooth(LEAST, 0.8, x);
        let (cold, hot, burn, choke, wet) = (on(p.cold), on(p.hot), on(p.burn), on(p.choke), on(p.wet));
        let shock = smooth(LEAST, 0.35, p.shock);
        // 手上有活时身子只抖一点，免得瞄不准
        let loose = mix(0.25, 1.0, free);
        let calm = 1.0 - shock;

        // 冷：缩着脖子抱紧自己，一阵一阵地哆嗦
        let gust = 0.55 + 0.45 * (t * 1.7).sin().max(-0.4);
        let quake = cold * gust * calm * loose;
        o.roll += (t * 71.0).sin() * 0.020 * quake;
        o.twist += (t * 83.0 + 1.0).sin() * 0.045 * quake;
        o.lean -= 0.12 * cold * calm;
        o.sink += 0.030 * cold * still;
        o.nod += 0.16 * cold * calm + (t * 97.0).sin() * 0.025 * quake;
        o.hug = cold * calm * (1.0 - burn) * free * mix(0.35, 1.0, still);
        o.shiver += vec3((t * 89.0).sin(), (t * 73.0).sin(), (t * 101.0).sin()) * 0.008 * quake;

        // 着火：左右扭着，两只手轮流往身上拍
        o.beat = (t * 13.0).sin();
        o.pat = burn * calm * free;
        o.twist += (t * 13.0 + 0.5).sin() * 0.20 * burn * calm * loose;
        o.roll += (t * 6.5).sin() * 0.07 * burn * calm * loose;
        o.shake += (t * 10.0).sin() * 0.28 * burn * calm;

        // 热：弯着腰喘，隔一会儿抬手擦一把汗
        let breath = (t * TAU * 0.72).sin();
        o.lean -= (0.13 + 0.035 * breath) * hot * calm * loose;
        o.nod += (0.20 + 0.05 * breath) * hot * calm;
        o.sink += (0.018 + 0.010 * breath) * hot * still;
        let k = (t / 5.2).fract() * 5.2;
        o.wipe = hot * smooth(0.0, 0.30, k) * (1.0 - smooth(0.85, 1.2, k)) * calm * free * (1.0 - burn) * (1.0 - choke);

        // 湿：胳膊架开，不让湿衣服贴着
        o.drape = wet * calm * (1.0 - cold) * (1.0 - burn);

        // 呛：一只手捂着嘴，咳一下身子往前一躬
        let hack = self.hack() * calm;
        o.lean -= (0.07 * choke + 0.30 * hack) * calm * loose;
        o.nod += 0.10 * choke + 0.30 * hack;
        o.sink += 0.045 * hack * still;
        o.mouth = choke * calm * smooth(0.0, 0.5, choke) * mix(1.0, 0.70, smooth(0.9, 1.3, self.cough)) * free * (1.0 - burn);

        // 电：浑身绷直往后一挺，手指张开，细细地颤
        let buzz = vec3((t * 157.0).sin(), (t * 181.0).sin(), (t * 139.0).sin());
        o.stiff = shock * free;
        o.lean += 0.15 * shock * loose;
        o.nod -= 0.24 * shock;
        o.roll += buzz.x * 0.030 * shock * loose;
        o.twist += buzz.y * 0.050 * shock * loose;
        o.shake += buzz.z * 0.050 * shock;
        o.shiver += buzz * 0.013 * shock * loose;

        // 受伤：佝着身子，一只手按着腰，左腿一踩就疼。刚挨那一下猛地一缩
        let hurt = smooth(SCRATCH, 0.85, p.hurt);
        let sting = smooth(0.0, 0.45, self.wince) * loose;
        o.limp = hurt * loose;
        o.lean -= (0.13 * hurt + 0.12 * sting) * calm * loose;
        o.nod += 0.13 * hurt * calm + 0.16 * sting;
        o.sink += 0.022 * hurt * still + 0.02 * sting * still;
        o.roll += 0.05 * hurt * still * calm;
        o.hold = hurt * calm * (1.0 - burn) * (1.0 - o.hug);
        // 先坐倒，再躺下。起来时反着走
        (o.sit, o.lie) = (smooth(0.0, 0.58, self.low), smooth(0.45, 1.0, self.low).powf(if self.out { 1.6 } else { 1.0 }));
        o.shut = if self.out { smooth(0.15, 0.5, self.low) } else { self.low.min(1.0) * (1.0 - smooth(0.9, 1.3, self.since)) };
        if o.sit > 0.0 {
            // 没知觉了，别的动作都停下
            let k = 1.0 - o.sit;
            for x in [&mut o.lean, &mut o.roll, &mut o.twist, &mut o.sink, &mut o.nod, &mut o.shake, &mut o.hug, &mut o.pat, &mut o.mouth, &mut o.stiff, &mut o.wipe, &mut o.drape, &mut o.hold, &mut o.limp] {
                *x *= k;
            }
            o.shiver *= k;
            // 坐倒时头先垂下来
            o.nod += 0.5 * o.sit * (1.0 - o.lie);
        }
        o.frown = cold.max(hot).max(choke).max(burn).max(hurt * 0.9);
        o.wide = shock.max(burn * 0.8);
        o
    }
    /// 把状况画到拼好的身体上：湿了发亮，熏黑，结霜，带电；再插上几朵积木火苗
    /// spots 是能长火苗的地方：位置、往外的方向、多大；hang 是能挂冰柱的地方；
    /// 前 flesh 件是身体，后面是手里的工具，工具不跟着变
    pub(super) fn dress(&self, b: &mut Body, (skin, flesh): ([f32; 3], usize), (spots, hang): (&[(Vec3, Vec3, f32)], &[Vec3]), vel: Vec3) {
        if !self.any() {
            return;
        }
        let p = &self.now;
        let frost = smooth(0.45, 1.0, p.cold) * (1.0 - p.burn);
        // 一闪一闪地泛蓝，间隔不齐，也不会全身一下变白
        let live = p.shock > 0.2;
        for e in &mut b.out[..flesh] {
            (e.wet, e.char) = (p.wet, self.soot);
            // 霜只结薄薄一层，看得出原来的颜色
            e.t = 20.0 - 36.0 * frost;
            if live {
                e.look |= LIVE;
            }
            if p.hot > 0.3 && e.color == skin {
                // 脸和手热得发红
                let k = (p.hot - 0.3) * 0.36;
                e.color = [(e.color[0] + k * 0.5).min(1.0), e.color[1] * (1.0 - k), e.color[2] * (1.0 - k)];
            }
        }
        if frost > 0.1 {
            let flat = Quat::from_rotation_x(TAU / 2.0);
            for (n, at) in hang.iter().enumerate() {
                let l = frost * (0.028 + 0.017 * (n as f32 * 0.618).fract());
                b.put(1, *at - Vec3::Y * l, flat, vec3(0.011, l, 0.011), [0.74, 0.90, 0.98], PLASTIC, 0.15);
            }
        }
        flames(&mut b.out, spots, p.burn, self.time, vel);
    }
}
/// 积木火苗：两层上头收尖的圆块，外面橙红，里面黄，跟着跑动往后飘
fn flames(out: &mut Vec<Extra>, spots: &[(Vec3, Vec3, f32)], burn: f32, time: f32, vel: Vec3) {
    let burn = smooth(0.05, 1.0, burn);
    if burn < 0.03 {
        return;
    }
    let drag = -vel * 0.045;
    for (n, (at, side, size)) in spots.iter().enumerate() {
        // 火小的时候只有几处着着
        let k = (burn * 1.5 - n as f32 / spots.len() as f32 * 0.8).clamp(0.0, 1.0);
        if k < 0.05 {
            continue;
        }
        let t = time * (9.0 + n as f32 * 0.7) + n as f32 * 2.4;
        let lick = 0.80 + 0.22 * t.sin() + 0.12 * (t * 2.3).sin();
        let up = (Vec3::Y + *side * 0.35 + drag + vec3((t * 0.7).sin(), 0.0, (t * 0.9).cos()) * 0.14).normalize_or(Vec3::Y);
        let q = Quat::from_rotation_arc(Vec3::Y, up) * Quat::from_rotation_y(n as f32);
        let s = size * k;
        for (r, h, color, glow) in [(0.42, lick, [1.0, 0.27, 0.03], 0.16), (0.27, 0.62 * lick, [1.0, 0.70, 0.14], 0.30)] {
            let half = s * h;
            let pos = *at + up * (half - s * 0.12) + *side * (0.27 - r) * s * 0.6;
            out.push(Extra { kind: 1, pos, rot: q, size: vec3(s * r, half, s * r), color, look: PLASTIC, glow, t: 20.0, wet: 0.0, char: 0.0, taper: 0.16 });
        }
    }
}
/// 羊和野生动物：从第 from 件起是它的身体，照状况改样子，火苗长在最大的几块上面。返回熏黑了几成
pub fn coat(out: &mut Vec<Extra>, from: usize, p: &Plight, time: f32) -> f32 {
    let (frost, soot) = (smooth(0.45, 1.0, p.cold) * (1.0 - p.burn), 0.40 * smooth(0.1, 0.9, p.burn));
    for e in &mut out[from..] {
        (e.wet, e.char, e.t) = (p.wet, soot, 20.0 - 36.0 * frost);
        if p.shock > 0.2 {
            e.look |= LIVE;
        }
    }
    if p.burn > 0.05 {
        let mut big: Vec<(f32, Vec3, Vec3)> = out[from..].iter().map(|e| (e.size.element_product(), e.pos, (e.rot * e.size).abs())).collect();
        big.sort_by(|a, b| b.0.total_cmp(&a.0));
        let spots: Vec<_> = big.iter().take(4).enumerate().map(|(n, (_, at, half))| {
            let s = [0.5, -0.5, 0.1, -0.2][n];
            (*at + vec3(half.x * s, half.y * 0.85, half.z * s), Vec3::ZERO, 0.20)
        }).collect();
        flames(out, &spots, p.burn, time, Vec3::ZERO);
    }
    soot
}
