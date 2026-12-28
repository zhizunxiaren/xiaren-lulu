//! 看得见的风。镜头周围铺一张 8×8 的风表，每格是那个地方的风（横着两个数、往上一个数），
//! 草和树在着色器里照着它倒；再放一些顺着风走的东西：贴地的尘、细长的风痕、上升气流里的草屑。
//! 哪里风大、往哪边吹，全从 `wind` 取，这里不认地点。
use crate::base::math::*;
use crate::view::render::FxInst;
use crate::world::sim::Sim;

/// 一格多宽（米），表有几格
pub const STEP: f32 = 14.0;
pub const SIDE: i32 = 8;
const ALL: usize = (SIDE * SIDE) as usize;
/// 每帧重新量几格。风变得慢，一圈下来不到十分之一秒
const FRESH: usize = 8;
/// 风痕、尘、草屑最多各几个
const TRAILS: usize = 11;
const DUST: usize = 46;
const CHAFF: usize = 60;
/// 一条风痕记几个点，隔多久记一个
const LINKS: usize = 14;
const LINK: f32 = 0.045;

/// 那一点的风（米/秒）。整张表只从这里取
pub fn wind(sim: &Sim, p: Vec3) -> Vec3 {
    let w = sim.field.wind;
    let h = |x: f32, z: f32| sim.ground(x, z).max(0.0);
    let d = 12.0;
    let slope = vec2(h(p.x + d, p.z) - h(p.x - d, p.z), h(p.x, p.z + d) - h(p.x, p.z - d)) / (2.0 * d);
    vec3(w.x, w.dot(slope).clamp(-3.0, 10.0), w.y)
}
/// 风有多硬，0 到 1：平常的微风是 0，和着色器里的 stiff 同一个式子
pub fn stiff(v: f32) -> f32 {
    let k = ((v - 3.5) / 9.5).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Trail,
    Dust,
    Chaff,
}
#[derive(Clone)]
struct Mote {
    kind: Kind,
    p: Vec3,
    v: Vec3,
    age: f32,
    life: f32,
    seed: f32,
    color: [f32; 3],
    /// 走过的地方，新的在前
    path: Vec<Vec3>,
    next: f32,
}
pub struct Breeze {
    cells: [Vec4; ALL],
    /// 表的左上角是世界上第几格
    org: IVec2,
    turn: usize,
    /// 阵风的波纹顺着风漂到哪了
    roll: Vec2,
    time: Option<f32>,
    motes: Vec<Mote>,
    rng: u32,
}
impl Default for Breeze {
    fn default() -> Breeze {
        Breeze { cells: [Vec4::ZERO; ALL], org: IVec2::ZERO, turn: 0, roll: Vec2::ZERO, time: None, motes: vec![], rng: 0x9E37_79B1 }
    }
}
fn slot(c: IVec2) -> usize {
    (c.y.rem_euclid(SIDE) * SIDE + c.x.rem_euclid(SIDE)) as usize
}
impl Breeze {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_216.0
    }
    fn measure(sim: &Sim, c: IVec2) -> Vec4 {
        let (x, z) = (c.x as f32 * STEP, c.y as f32 * STEP);
        let w = wind(sim, vec3(x, sim.ground(x, z).max(0.0) + 2.0, z));
        if w.is_finite() { vec4(w.x, w.z, w.y, 0.0) } else { Vec4::ZERO }
    }
    /// 表里那一点的风，四格之间平滑过渡
    pub fn at(&self, p: Vec3) -> Vec3 {
        let q = (vec2(p.x, p.z) / STEP).clamp(self.org.as_vec2(), (self.org + SIDE - 1).as_vec2() - 1e-3);
        let (i, f) = (q.floor().as_ivec2(), q - q.floor());
        let g = |x, y| self.cells[slot(i + ivec2(x, y))];
        let w = g(0, 0).lerp(g(1, 0), f.x).lerp(g(0, 1).lerp(g(1, 1), f.x), f.y);
        vec3(w.x, w.z, w.y)
    }
    /// 交给着色器的：左上角、格宽、最硬的地方有几成硬；阵风漂到哪；整张表
    pub(super) fn sheet(&self) -> (Vec4, Vec4, [Vec4; ALL]) {
        let most = self.cells.iter().map(|c| stiff(vec2(c.x, c.y).length())).fold(0.0, f32::max);
        (vec4(self.org.x as f32, self.org.y as f32, STEP, most), self.roll.extend(0.0).extend(0.0), self.cells)
    }
    /// 过一帧。time 是画面的时刻，eye、dir 是镜头
    pub fn step(&mut self, sim: &Sim, eye: Vec3, dir: Vec3, time: f32) {
        let dt = self.time.map_or(9.0, |t| time - t);
        self.time = Some(time);
        let org = (vec2(eye.x, eye.z) / STEP).round().as_ivec2() - SIDE / 2;
        let moved = org - self.org;
        // 刚进来、被传送、停了很久：整张表重量，再把飘着的东西先走上一会儿，第一眼就有
        let jump = !(0.0..0.4).contains(&dt) || moved.abs().max_element() > 2;
        self.org = org;
        for k in 0..ALL {
            let c = org + ivec2(k as i32 % SIDE, k as i32 / SIDE);
            // 新露出来的一排，或者轮到它了
            let old = (c - (org - moved)).cmplt(IVec2::ZERO).any() || (c - (org - moved)).cmpge(IVec2::splat(SIDE)).any();
            if jump || old {
                self.cells[slot(c)] = Self::measure(sim, c);
            } else if k % (ALL / FRESH) == self.turn {
                let i = slot(c);
                self.cells[i] = self.cells[i].lerp(Self::measure(sim, c), (dt * 14.0).min(1.0));
            }
        }
        self.turn = (self.turn + 1) % (ALL / FRESH);
        if jump {
            self.motes.clear();
            for _ in 0..45 {
                self.blow(sim, eye, dir, 0.04);
            }
        } else {
            self.blow(sim, eye, dir, dt);
        }
    }
    fn blow(&mut self, sim: &Sim, eye: Vec3, dir: Vec3, dt: f32) {
        let here = self.at(eye);
        self.roll += vec2(here.x, here.z) * 0.85 * dt;
        let mut all = std::mem::take(&mut self.motes);
        all.retain_mut(|m| {
            m.age += dt;
            let w = self.at(m.p);
            let hard = vec2(w.x, w.z);
            let t = m.age * 3.1 + m.seed * 40.0;
            let side = vec3(-hard.y, 0.0, hard.x).normalize_or_zero();
            let low = sim.ground(m.p.x, m.p.z).max(0.0);
            match m.kind {
                // 风痕：顺着风走，左右、上下轻轻拐
                Kind::Trail => m.v = w * 0.95 + side * (t.sin() * 1.5) + Vec3::Y * ((t * 0.8).cos() * 0.8 + (0.5 - (m.p.y - low)).max(0.0) * 6.0),
                Kind::Dust => m.v = vec3(w.x * 0.55, w.y.max(0.0) * 0.4 + 0.10 + (low + 0.10 - m.p.y).max(0.0) * 8.0, w.z * 0.55),
                Kind::Chaff => {
                    let to = w * vec3(0.85, 1.0, 0.85) + side * (t * 1.7).sin() * 1.1 + Vec3::Y * ((t * 2.3).sin() * 0.7 - 0.55 + (low + 0.15 - m.p.y).max(0.0) * 7.0);
                    m.v += (to - m.v) * (dt * 5.0).min(1.0);
                }
            }
            m.p += m.v * dt;
            if m.kind == Kind::Trail {
                m.next -= dt;
                if m.next <= 0.0 {
                    m.next += LINK;
                    m.path.insert(0, m.p);
                    m.path.truncate(LINKS);
                }
            }
            m.age < m.life && m.p.distance(eye) < 46.0 && !(m.kind == Kind::Trail && hard.length() < 4.0)
        });
        self.motes = all;
        let of = |s: &Breeze, k: Kind| s.motes.iter().filter(|m| m.kind == k).count();
        let count = [(Kind::Trail, TRAILS), (Kind::Dust, DUST), (Kind::Chaff, CHAFF)].map(|(k, most)| (k, most, of(self, k)));
        for (kind, most, mut n) in count {
            // 一帧最多添几个，慢慢铺满
            for _ in 0..if kind == Kind::Chaff { 8 } else { 3 } {
                n += (n < most && self.sow(sim, kind, eye, dir)) as usize;
            }
        }
    }
    /// 在镜头前后随便挑一处，那里的风够得上就放一个。没风的地方什么也不放
    fn sow(&mut self, sim: &Sim, kind: Kind, eye: Vec3, dir: Vec3) -> bool {
        let (a, r, h, s, pick) = (self.rand() * std::f32::consts::TAU, self.rand().sqrt(), self.rand(), self.rand(), self.rand());
        let ahead = vec3(dir.x, 0.0, dir.z).normalize_or_zero();
        let far = if kind == Kind::Dust { 20.0 } else { 26.0 };
        let mut p = eye + ahead * far * 0.62 + vec3(a.cos(), 0.0, a.sin()) * r * far;
        let w = self.at(p);
        let flat = vec2(w.x, w.z).length();
        let ground = sim.ground(p.x, p.z);
        let hard = stiff(flat);
        let low = ground.max(0.0);
        // 往上风处退一段，飘到跟前时正好看得清
        let back = vec3(w.x, 0.0, w.z) * 0.5;
        match kind {
            Kind::Trail => {
                if pick > hard * 0.9 {
                    return false;
                }
                // 人在高处时风痕跟到高处，贴着地时离地半米到六米
                p.y = (low + 0.5 + h * h * 6.0).max(eye.y - 7.0 + h * 11.0);
                p -= back * 1.6;
            }
            Kind::Dust => {
                // 干的、露着土的地才起尘；湿了、有草、有水就没有
                let f = &sim.field;
                let Some(c) = f.cell(p.x, p.z) else { return false };
                let bare = 1.0 - (f.grass[c] * 1.6).min(1.0);
                let dry = 1.0 - (f.damp[c].max(f.soak) * 1.5).min(1.0);
                if f.depth(c) > 0.002 || pick > hard * bare * dry || eye.y - ground > 24.0 {
                    return false;
                }
                p.y = ground + 0.06 + h * 0.25;
                p -= back * 0.6;
            }
            Kind::Chaff => {
                let grass = sim.field.cell(p.x, p.z).map_or(0.0, |c| sim.field.grass[c]);
                // 往上的风把草屑带起来；平着的大风里也有几片
                let rise = ((w.y - 0.4) / 2.5).clamp(0.0, 1.0);
                if pick > (rise + hard * 0.22) * grass.min(1.0) {
                    return false;
                }
                p.y = ground + 0.1 + h * (0.6 + 9.0 * rise);
                p -= back * 0.5;
            }
        }
        let color = match kind {
            Kind::Trail => [1.0, 1.0, 1.0],
            Kind::Dust => {
                let z = sim.wild_spot(vec2(p.x, p.z)).zone;
                let c = vec3(0.62, 0.53, 0.40).lerp(vec3(0.94, 0.95, 0.98), z[0]).lerp(vec3(0.80, 0.55, 0.34), z[1]).lerp(vec3(0.24, 0.22, 0.22), z[2]);
                c.to_array()
            }
            Kind::Chaff => vec3(0.42, 0.46, 0.13).lerp(vec3(0.74, 0.62, 0.30), s).to_array(),
        };
        let life = match kind {
            Kind::Trail => 1.5 + s * 1.1,
            Kind::Dust => 1.2 + s * 1.2,
            Kind::Chaff => 2.2 + s * 2.4,
        };
        self.motes.push(Mote { kind, p, v: w, age: 0.0, life, seed: s, color, path: vec![p], next: LINK });
        true
    }
    /// 把飘着的东西变成这一帧要画的粒子
    pub fn motes(&self, eye: Vec3, out: &mut Vec<FxInst>) {
        for m in &self.motes {
            let k = m.age / m.life;
            let fade = (k * 5.0).min(1.0) * ((1.0 - k) * 3.0).min(1.0);
            let far = m.p.distance(eye);
            // 太近的糊住眼睛，太远的看不清也不画
            let near = ((far - 1.6) / 2.0).clamp(0.0, 1.0) * ((44.0 - far) / 12.0).clamp(0.0, 1.0);
            let w = self.at(m.p);
            let hard = stiff(vec2(w.x, w.z).length());
            let c = m.color;
            match m.kind {
                Kind::Trail => {
                    let n = m.path.len();
                    let wide = 0.009 + far * 0.0012;
                    for (i, s) in m.path.windows(2).enumerate() {
                        let d = s[0] - s[1];
                        if d.length() < 1e-3 {
                            continue;
                        }
                        // 中间实，两头细
                        let t = (i as f32 + 0.5) / (n - 1).max(1) as f32;
                        let a = (t * std::f32::consts::PI).sin() * fade * near * (0.15 + 0.35 * hard);
                        let p = (s[0] + s[1]) / 2.0;
                        out.push(FxInst { ps: [p.x, p.y, p.z, wide], c: [c[0], c[1], c[2], a], k: [3.0, 0.0, 0.5, 0.0], vel: [d.x, d.y, d.z, 0.85] });
                    }
                }
                // 一半是贴着地窜的一缕缕，一半是扬起来的一团团
                Kind::Dust if m.seed < 0.5 => {
                    let d = vec3(m.v.x, 0.0, m.v.z);
                    let l = (0.5 + 2.2 * m.seed) * (0.5 + hard);
                    out.push(FxInst { ps: [m.p.x, m.p.y, m.p.z, 0.10 + 0.14 * m.seed + 0.10 * k], c: [c[0] * 1.15, c[1] * 1.15, c[2] * 1.15, 0.34 * fade * near * hard], k: [3.0, 0.0, 1.0, 0.0], vel: [d.x, d.y, d.z, l / d.length().max(0.5)] });
                }
                Kind::Dust => {
                    let r = 0.22 + 0.75 * k + 0.25 * m.seed;
                    out.push(FxInst { ps: [m.p.x, m.p.y + r * 0.25, m.p.z, r], c: [c[0], c[1], c[2], 0.42 * fade * near * hard], k: [1.0, m.seed * 6.0 + m.age * 0.8, m.seed, m.age], vel: [0.0, 0.0, 0.0, 0.35 + 0.5 * k] });
                }
                Kind::Chaff => {
                    // 一片片翻着飞：朝向自己转，侧过来时变窄
                    let t = m.age * (6.0 + 5.0 * m.seed) + m.seed * 30.0;
                    let d = vec3(t.sin(), (t * 0.7).cos() * 0.8, (t * 1.3).cos()) + m.v * 0.05;
                    let r = (0.014 + 0.012 * m.seed) * (0.45 + 0.55 * (t * 1.9).sin().abs()) + far * 0.0004;
                    let l = 0.045 + 0.055 * m.seed;
                    out.push(FxInst { ps: [m.p.x, m.p.y, m.p.z, r], c: [c[0], c[1], c[2], fade * near], k: [3.0, 0.0, 1.0, 0.0], vel: [d.x, d.y, d.z, l / d.length().max(0.1)] });
                }
            }
        }
    }
}
