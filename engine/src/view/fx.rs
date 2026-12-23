//! 粒子与动态光：火、烟、蒸汽、火星、水花、闪电都从模拟状态直接生成。
use crate::view::audio::{Audio, Loops, Voice};
use crate::base::math::*;
use crate::view::render::{FxInst, Light};
use crate::world::sim::{Fx, Sim};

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
    rng: Rng,
    /// 爆炸带来的镜头震动
    pub shake: f32,
    pub push: Vec3,
}
const FLAME: Vec3 = vec3(4.2, 1.45, 0.32);

impl Effects {
    pub fn new() -> Effects {
        Effects { ps: vec![], bolts: vec![], flashes: vec![], rng: Rng::new(5), shake: 0.0, push: Vec3::ZERO }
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
    fn sound(&self, au: &Audio, eye: Vec3, right: Vec3, p: Vec3, freq: f32, noise: f32, decay: f32, gain: f32) {
        let d = p - eye;
        let l = d.length();
        let gain = gain / (1.0 + l * l * 0.02);
        if gain > 0.004 {
            au.play(Voice { freq, noise, decay, gain: gain.min(1.4), pan: d.dot(right) / (l + 1.0) });
        }
    }
    /// 吃掉模拟产生的一次性事件
    pub fn consume(&mut self, sim: &mut Sim, au: &Audio, eye: Vec3, right: Vec3) {
        let pg = sim.pg.clone();
        for f in std::mem::take(&mut sim.fx) {
            match f {
                Fx::Hit { p, mat, e } => {
                    let m = pg.lib.get(mat);
                    let k = (e / 500.0).sqrt().min(1.5);
                    if k < 0.07 {
                        continue;
                    }
                    let (fr, no, de) = match m.look {
                        3 => (self.rng.r(420.0, 760.0), 0.25, 0.22),
                        1 => (self.rng.r(130.0, 210.0), 0.65, 0.05),
                        4 | 9 => (self.rng.r(1500.0, 2400.0), 0.3, 0.09),
                        5 | 6 | 8 => (self.rng.r(500.0, 800.0), 1.0, 0.05),
                        _ => (self.rng.r(90.0, 160.0), 0.8, 0.06),
                    };
                    self.sound(au, eye, right, p, fr, no, de, k * 0.6);
                    if m.look == 3 && k > 0.4 {
                        for _ in 0..(k * 10.0) as usize {
                            let v = self.rng.v() * 3.5 + Vec3::Y * 1.5;
                            self.spark(p, v, vec3(9.0, 5.0, 1.8), 0.35);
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
                    let (fr, no, de) = match m.look {
                        4 | 9 => (3200.0, 0.55, 0.2),
                        1 => (380.0, 0.85, 0.12),
                        3 => (300.0, 0.4, 0.35),
                        _ => (240.0, 0.95, 0.16),
                    };
                    let fr = fr * self.rng.r(0.85, 1.2);
                    self.sound(au, eye, right, p, fr, no, de, 0.75);
                    for _ in 0..7 {
                        let o = self.rng.v() * size * 0.5;
                        let v = self.rng.v() * 0.7;
                        self.smoke(p + o, size.clamp(0.08, 0.35), v, c * 0.55 + 0.22, 0.26, 1.1);
                    }
                    for _ in 0..12 {
                        let v = self.rng.v() * 2.6 + Vec3::Y * 1.6;
                        let o = self.rng.v() * size * 0.4;
                        self.drop(p + o, v, c * 0.7, 0.018);
                    }
                }
                Fx::Boom { p, r } => {
                    self.sound(au, eye, right, p, 48.0, 0.75, 0.55, 3.0);
                    self.sound(au, eye, right, p, 900.0, 1.0, 0.09, 1.4);
                    let d = eye - p;
                    let k = (r * 1.5 / (d.length() + 1.0)).min(1.5);
                    self.shake = self.shake.max(k * 0.6);
                    if d.length() < r * 1.6 {
                        self.push += (d.normalize_or(Vec3::Y) + Vec3::Y * 0.5) * 7.0 * (1.0 - d.length() / (r * 1.6));
                    }
                    self.flashes.push(Flash { p, age: 0.0, r });
                    let k = r / 5.0;
                    for _ in 0..70 {
                        let u = self.rng.v().normalize_or(Vec3::Y);
                        let u = vec3(u.x, u.y.abs() * 0.9, u.z);
                        let (s, sp) = (self.rng.r(0.35, 0.8) * k, self.rng.r(2.0, 9.0) * k);
                        let seed = self.rng.f();
                        let life = self.rng.r(0.3, 0.75);
                        self.add(P { kind: -1.0, p: p + u * 0.3, v: u * sp, age: 0.0, life, s0: s, s1: s * 2.2, c: FLAME * 1.5, a: 1.0, grav: -1.0, drag: 3.0, seed, stretch: 0.0, solid: 0.0 });
                    }
                    for _ in 0..46 {
                        let u = self.rng.v().normalize_or(Vec3::Y);
                        let u = vec3(u.x, u.y.abs(), u.z);
                        let v = u * self.rng.r(1.0, 5.0) * k;
                        let (g, life) = (self.rng.r(0.10, 0.26), self.rng.r(2.2, 5.0));
                        self.smoke(p + u * 0.5, 0.6 * k, v, Vec3::splat(g), 0.6, life);
                    }
                    for _ in 0..90 {
                        let v = (self.rng.v() + Vec3::Y * 0.5) * 13.0 * k;
                        self.spark(p, v, vec3(10.0, 4.5, 1.2), 1.1);
                    }
                }
                Fx::Steam { p, kg } => {
                    if self.rng.f() < 0.12 + kg * 30.0 {
                        let v = vec3(0.0, 0.9, 0.0) + self.rng.v() * 0.3;
                        let o = self.rng.v() * 0.2;
                        self.smoke(p + o, 0.16, v, Vec3::splat(0.95), 0.22, 1.6);
                        self.sound(au, eye, right, p, 4200.0, 1.0, 0.12, 0.05);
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
                    self.bolts.push(Bolt { pts, age: 0.0 });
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
                    self.bolts.push(Bolt { pts, age: 0.0 });
                    let l = b.distance(eye);
                    let gain = (2.4 / (1.0 + l * 0.02)).min(2.0);
                    au.play(Voice { freq: 55.0, noise: 0.95, decay: 0.7, gain, pan: 0.0 });
                    au.play(Voice { freq: 1400.0, noise: 1.0, decay: 0.12, gain: gain * 0.3, pan: 0.0 });
                    for _ in 0..24 {
                        let v = self.rng.v() * 5.0 + Vec3::Y * 2.0;
                        self.spark(b, v, vec3(6.0, 7.0, 12.0), 0.5);
                    }
                }
                Fx::Splash { p, v } => {
                    let k = (v / 14.0).clamp(0.1, 1.6);
                    self.sound(au, eye, right, p, 620.0 / (0.6 + k), 1.0, 0.16 + 0.1 * k, k * 0.5);
                    for _ in 0..(k * 34.0) as usize {
                        let j = self.rng.v();
                        let u = vec3(j.x * 1.4, 1.6 + j.y, j.z * 1.4) * (1.0 + k * 1.1);
                        self.drop(p + vec3(j.x, 0.0, j.z) * 0.25, u, vec3(0.72, 0.84, 0.92), 0.022);
                    }
                }
                Fx::Bubble { p, color } => {
                    let j = self.rng.v();
                    let o = vec3(j.x * 0.2, 0.05, j.z * 0.2);
                    let up = vec3(0.0, 0.5, 0.0);
                    self.smoke(p + o, 0.10, up, Vec3::from_array(color) * 0.7 + 0.25, 0.3, 1.0);
                    self.sound(au, eye, right, p, 900.0, 0.7, 0.03, 0.07);
                }
            }
        }
    }
    /// 推进粒子，并按燃烧状态补充火焰；返回本帧的光源
    pub fn update(&mut self, sim: &Sim, dt: f32, time: f32, eye: Vec3) -> (Vec<Light>, f32) {
        let mut fires: Vec<(Vec3, f32, Vec3)> = vec![];
        let mut loud = 0.0f32;
        let lib = sim.lib();
        for i in 0..sim.parts.len() {
            let p = &sim.parts[i];
            if !p.alive {
                continue;
            }
            let burning = p.burning;
            let lamp = p.lamp && p.power > 0.0;
            if !burning && !lamp && p.t < 850.0 {
                continue;
            }
            let c = sim.pos(i);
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
            loud += k / (1.0 + d * d * 0.05);
            fires.push((c + Vec3::Y * 0.4, k * 1.5, vec3(1.7, 0.72, 0.22)));
            let far = if d > 25.0 { 0.35 } else { 1.0 };
            let mut n = 10.0 * k * dt * far;
            let pose = sim.pose(i);
            let h = p.size * p.scale;
            while n > self.rng.f() {
                n -= 1.0;
                let mut l = self.rng.v() * h;
                if let Some(x) = &p.mix {
                    l = vec3(l.x * 0.7, x.h * (x.level(lib) - 0.5), l.z * 0.7);
                }
                let mut w = pose.transform_point(l);
                let s = self.rng.r(0.16, 0.30) * (0.55 + k * 0.6);
                // 火焰贴着上表面
                w.y = w.y.max(c.y) + 0.04 + s * 1.2;
                self.flame(w, s, Vec3::ZERO);
            }
            if self.rng.f() < 2.2 * k * dt * far {
                let j = self.rng.v() * 0.2;
                let g = self.rng.r(0.08, 0.2);
                self.smoke(c + Vec3::Y * (0.8 + h.y) + j, 0.22 * (0.6 + k), vec3(0.15, 1.5, 0.05), Vec3::splat(g), 0.34, 3.6);
            }
            if self.rng.f() < 2.0 * k * dt {
                let v = self.rng.v() * 0.7 + Vec3::Y * 2.2;
                let seed = self.rng.f();
                self.add(P { kind: 3.0, p: c + Vec3::Y * 0.3, v, age: 0.0, life: 1.6, s0: 0.010, s1: 0.004, c: vec3(9.0, 3.5, 0.7), a: 1.0, grav: -0.6, drag: 0.6, seed, stretch: 0.012, solid: 0.0 });
            }
        }
        let f = &sim.field;
        for i in f.live() {
            let b = f.fire[i];
            let hot = f.t[i] > 700.0 && f.depth(i) > 0.004;
            if b <= 0.01 && !hot {
                continue;
            }
            let q = f.pos(i);
            let p = vec3(q.x, f.h[i] + f.depth(i), q.y);
            if hot {
                fires.push((p + Vec3::Y * 0.3, 0.9, vec3(1.7, 0.55, 0.14)));
                continue;
            }
            let d = p.distance(eye);
            loud += 0.35 / (1.0 + d * d * 0.05);
            fires.push((p + Vec3::Y * 0.3, 0.7, vec3(1.7, 0.72, 0.22)));
            if self.rng.f() < 6.5 * dt * if d > 25.0 { 0.4 } else { 1.0 } {
                let j = self.rng.v();
                let s = self.rng.r(0.13, 0.24);
                self.flame(p + vec3(j.x * 0.28, s * 1.4, j.z * 0.28), s, Vec3::ZERO);
            }
            if self.rng.f() < 0.5 * dt {
                self.smoke(p + Vec3::Y * 0.6, 0.25, vec3(0.15, 1.2, 0.0), Vec3::splat(0.22), 0.25, 3.0);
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
            ls.push((b.p + Vec3::Y, 60.0 * (1.0 - b.age / 0.6).powi(2) * b.r / 5.0, vec3(1.8, 1.0, 0.45)));
        }
        for b in &self.bolts {
            ls.push((*b.pts.last().unwrap(), 5.0 * (1.0 - b.age / 0.22), vec3(0.6, 0.9, 1.8)));
        }
        let rank = |l: &(Vec3, f32, Vec3)| l.1 / (6.0 + l.0.distance(eye));
        ls.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
        ls.truncate(16);
        let out = ls
            .iter()
            .enumerate()
            .map(|(i, (p, w, c))| {
                let w = if *w > 20.0 { *w } else { (w * 0.55).min(2.8) };
                let fl = 0.86 + 0.14 * ((time * 11.0 + i as f32 * 1.7).sin() * (time * 17.3 + i as f32).sin());
                Light { p: *p, r: (4.0 + w * 1.3).min(18.0), c: *c * w * fl }
            })
            .collect();
        (out, loud.min(2.5) / 2.5)
    }
    pub fn instances(&self, sim: &Sim, eye: Vec3, dir: Vec3) -> Vec<FxInst> {
        let mut v: Vec<(f32, FxInst)> = vec![];
        let mut put = |i: FxInst| {
            let z = (Vec3::from_slice(&i.ps[..3]) - eye).dot(dir);
            if z > -0.5 {
                v.push((z, i));
            }
        };
        for p in &self.ps {
            let k = p.age / p.life;
            let s = p.s0 + (p.s1 - p.s0) * k.sqrt();
            let a = p.a * (k * 9.0).min(1.0) * (1.0 - k).powf(if p.kind == 1.0 { 1.3 } else { 0.7 });
            let c = if p.kind <= 0.0 { p.c * vec3(1.0, 1.0 - 0.55 * k, 1.0 - 0.8 * k) } else { p.c };
            let rot = (p.seed - 0.5) * (6.0 + p.age * 1.6);
            let third = if p.kind == 3.0 { p.solid } else { p.seed };
            put(FxInst { ps: [p.p.x, p.p.y, p.p.z, s], c: [c.x, c.y, c.z, a], k: [p.kind, rot, third, p.age], vel: [p.v.x, p.v.y, p.v.z, p.stretch] });
        }
        let lib = sim.lib();
        for (i, c) in sim.clouds.iter().enumerate() {
            let m = lib.get(c.mat);
            // 视觉浓度取自单位截面上的气体质量
            let a = (c.kg / (c.r * c.r) * if m.name == "hydrogen" { 0.8 } else { 1.0 }).min(0.42);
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
                let far = 1.0 + m.distance(eye) / 22.0;
                for (s, k) in [(0.018 * far, 1.0), (0.10 * far, 0.10)] {
                    put(FxInst { ps: [m.x, m.y, m.z, s], c: [5.0 * k, 9.0 * k, 20.0 * k, a], k: [3.0, 0.0, 0.0, 0.0], vel: [d.x, d.y, d.z, 0.62] });
                }
            }
        }
        for b in &self.flashes {
            let a = (1.0 - b.age / 0.25).max(0.0);
            put(FxInst { ps: [b.p.x, b.p.y + 0.4, b.p.z, b.r * 1.3], c: [9.0, 5.0, 2.0, a], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] });
        }
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().map(|x| x.1).collect()
    }
    pub fn sounds(au: &Audio, fire: f32, tool: Option<usize>, rain: f32, wind: f32) {
        au.loops(Loops {
            fire: fire + if tool == Some(0) { 0.6 } else { 0.0 },
            water: if tool == Some(1) { 1.0 } else { 0.0 },
            hiss: if tool == Some(2) { 1.0 } else { 0.0 },
            wind: 0.25 + wind * 0.10,
            rain,
        });
    }
}
