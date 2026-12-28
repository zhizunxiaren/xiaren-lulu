//! 磁极、感应和线圈。只记通电的这一轮和睡着时受的力，退磁跟着部件走。
use super::field::{pole_mean, AREA, CELL, MIN_LIFT};
use super::sim::{Sim, DT};
use crate::base::math::*;
use crate::base::table::Map;
use crate::content::geom::{half_extents, Shape};
use crate::content::matter::{Material, Matter};
use rapier3d::prelude::{Pose, RigidBody, RigidBodyHandle};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

const MU: f32 = 4e-7 * PI;
const REACH: f32 = 3.0;
const MOST: usize = 64;
const GRAVITY: f32 = 9.81;

#[derive(Default)]
pub(super) struct Magnets {
    permanent: bool,
    powered: bool,
    refresh: bool,
    /// 线圈正吸着铁
    lifting: bool,
    /// 有两块同极近近地顶着
    shoved: bool,
    amps: Map<usize, f32>,
    ids: Vec<usize>,
    fresh: Vec<usize>,
    last: Map<RigidBodyHandle, Load>,
    pressed: Vec<Contact>,
}
/// 贴到这么近算吸住了，顶在一起不到这么远算推开了（米）
const STUCK: f32 = 0.004;
const SHOVE: f32 = 0.12;
impl Magnets {
    pub(super) fn new(lib: &Matter) -> Self {
        Self { permanent: lib.mats.iter().any(|m| m.magnet > 0.0), ..Default::default() }
    }
    pub(super) fn placed(&mut self, i: usize, m: &Material) {
        if m.magnet > 0.0 {
            self.permanent = true;
            if let Err(k) = self.ids.binary_search(&i) {
                self.ids.insert(k, i);
            }
        }
        // 刚放下的碰撞体要等物理走一步，near 才能找到
        if (self.permanent || self.powered) && m.magnetic > 0.0 {
            self.fresh.push(i);
        }
    }
    pub(super) fn disconnect(&mut self) {
        self.amps.clear();
        self.refresh |= self.powered;
        self.powered = false;
    }
}

/// 局部坐标下，朝着 n 看过去有多大
fn section(g: &Shape, h: Vec3, n: Vec3) -> f32 {
    let sides = vec3(h.y * h.z, h.x * h.z, h.x * h.y);
    match g {
        Shape::Cyl(_) => PI * sides.y * n.y.abs() + 4.0 * h.y * (n.x * h.z).hypot(n.z * h.x),
        Shape::Sph => PI * (sides * n).length(),
        _ => 4.0 * sides.dot(n.abs()),
    }
}
/// 扁片沿厚度充磁，线圈总是沿绕线的轴
fn axis(g: &Shape, h: Vec3, coil: bool) -> usize {
    if coil && matches!(g, Shape::Cyl(_)) {
        return 1;
    }
    let k = h.min_position();
    if !coil && 2.0 * h[k] < h[(k + 1) % 3].min(h[(k + 2) % 3]) { k } else { h.max_position() }
}

struct Magnet {
    i: usize,
    ends: [Vec3; 2],
    area: f32,
    a2: f32,
    field: f32,
    q: f32,
}
impl Magnet {
    fn poles(&self) -> [(Vec3, f32); 2] {
        [(self.ends[0], self.q), (self.ends[1], -self.q)]
    }
    fn inset(&self) -> f32 {
        (0.2 * self.a2.sqrt()).min(0.1 * self.ends[0].distance(self.ends[1]))
    }
    /// 算力时极往里收一点：两头贴住了，仍分得清往哪边推
    fn inner(&self) -> [(Vec3, f32); 2] {
        let inset = (self.ends[0] - self.ends[1]).normalize_or_zero() * self.inset();
        [(self.ends[0] - inset, self.q), (self.ends[1] + inset, -self.q)]
    }
    /// 近极按整格积分。无限平面上，一半磁压落在半径 √z 内，用这圈上的远极抵消量。
    fn pressure(&self, p: Vec2, gap: f32, lateral: f32) -> f32 {
        let z = gap * gap + self.a2;
        let r = (gap * gap + z.max(lateral)).sqrt();
        let far = r + self.ends[0].distance(self.ends[1]);
        let net = 1.0 - (r * r + self.a2) / (far * far + self.a2);
        let b = (self.field.abs() * net).min(2.1);
        (b * self.a2).powi(2) * pole_mean(p, z) / (2.0 * MU)
    }
}

#[derive(Default, Clone, Copy)]
struct Load {
    force: Vec3,
    torque: Vec3,
    impulse: Vec3,
    spin: Vec3,
}
impl Load {
    fn changed(&self, old: Self) -> bool {
        let different = |a: Vec3, b: Vec3| a.distance_squared(b) > 0.01 * b.length_squared().max(1e-8);
        different(self.force, old.force) || different(self.torque, old.torque)
    }
    /// 两极一起限速，不能用先到的刹车冲量去抵消这一步里才加上的力。
    fn surface(&mut self, b: &RigidBody, x: Vec3, gap: f32, pressure: Self) {
        let n = -Vec3::Y * gap.signum();
        let arm = x - b.center_of_mass();
        let mass = b.mass_properties();
        let accel = mass.effective_inv_mass * pressure.force + (mass.effective_world_inv_inertia * pressure.torque).cross(arm);
        // 留一点舍入余量，免得极刚好越过液面，下一步吸力反向
        let room = (gap.abs() - 1e-5).max(0.0) / DT - n.dot(b.velocity_at_point(x));
        let gain = n.dot(accel) * DT;
        let scale = if gain > 0.0 { (room / gain).clamp(0.0, 1.0) } else { 1.0 };
        self.force += pressure.force * scale;
        self.torque += pressure.torque * scale;
        if room < 0.0 && gain > 0.0 {
            let stop = n * (room.max(-gain) / n.dot(response(b, x, n)).max(1e-9));
            self.impulse += stop;
            self.spin += arm.cross(stop);
        }
    }
}

type Point<'a> = (RigidBodyHandle, &'a RigidBody, Vec3);
/// 在两端同时施力，力矩各自绕重心算
fn pull(loads: &mut Map<RigidBodyHandle, Load>, a: Point, b: Point, f: Vec3, stop: Vec3) {
    for ((h, body, at), force, j) in [(a, f, stop), (b, -f, -stop)] {
        if body.is_dynamic() {
            let l = loads.entry(h).or_default();
            l.force += force;
            l.torque += (at - body.center_of_mass()).cross(force);
            l.impulse += j;
            l.spin += (at - body.center_of_mass()).cross(j);
        }
    }
}

/// 在 at 推一下，作用点本身的速度改变量
pub(super) fn response(b: &RigidBody, at: Vec3, impulse: Vec3) -> Vec3 {
    let m = b.mass_properties();
    let arm = at - b.center_of_mass();
    m.effective_inv_mass * impulse + (m.effective_world_inv_inertia * arm.cross(impulse)).cross(arm)
}
/// 去掉整对一起走的动能
fn relative(a: &RigidBody, b: &RigidBody) -> (Vec3, f32) {
    let kg = (a.mass() + b.mass()).max(1e-6);
    let v = (a.linvel() * a.mass() + b.linvel() * b.mass()) / kg;
    (v, (a.kinetic_energy() + b.kinetic_energy() - 0.5 * kg * v.length_squared()).max(0.0))
}
/// 这一步的力留几成，两边一共的能量才不会变多。pairs 是各对极的位置、强弱和力
fn spend(a: &RigidBody, b: &RigidBody, pairs: &[(Vec3, Vec3, f32, Vec3)], soft: f32) -> f32 {
    let sum = |b: &RigidBody, sign: f32, at: fn(&(Vec3, Vec3, f32, Vec3)) -> Vec3| {
        pairs.iter().fold((Vec3::ZERO, Vec3::ZERO), |(f, t), p| (f + p.3 * sign, t + (at(p) - b.center_of_mass()).cross(p.3 * sign)))
    };
    let kicks = [(a, sum(a, 1.0, |p| p.0)), (b, sum(b, -1.0, |p| p.1))].map(|(b, (f, t))| {
        let m = b.mass_properties();
        (b, m.effective_inv_mass * f * DT, m.effective_world_inv_inertia * t * DT, f * DT, t * DT)
    });
    // 留 k 成时：这一步末尾的磁势能，加上多出来的动能
    let energy = |k: f32| {
        let gain: f32 = kicks.iter().map(|(b, v, w, j, l)| k * (j.dot(b.linvel() + 0.5 * k * *v) + l.dot(b.angvel() + 0.5 * k * *w))).sum();
        let go = |i: usize, p: Vec3| {
            let (b, v, w, ..) = &kicks[i];
            let c = b.center_of_mass();
            c + (b.linvel() + *v * k) * DT + Quat::from_scaled_axis((b.angvel() + *w * k) * DT) * (p - c)
        };
        gain + pairs.iter().map(|(x, y, q, _)| level(*q, go(0, *x).distance(go(1, *y)), soft)).sum::<f32>()
    };
    let now: f32 = pairs.iter().map(|(x, y, q, _)| level(*q, x.distance(*y), soft)).sum();
    // 不使力也会变多的（自己冲过去的），减到零为止也够不着，就以不使力为准
    let most = now.max(energy(0.0)) + 1e-5;
    if energy(1.0) <= most {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..10 {
        let k = 0.5 * (lo + hi);
        if energy(k) <= most { lo = k } else { hi = k }
    }
    lo
}
/// 这一步里一对极的位置、强弱、软化，和真的加上去的力
struct Tug {
    bodies: [RigidBodyHandle; 2],
    at: [Vec3; 2],
    q: f32,
    soft: f32,
    force: Vec3,
}
/// 一对极相距 d 的磁势能，和 `between` 里的力是一套
fn level(k: f32, d: f32, soft: f32) -> f32 {
    2.0 * k / ((d * d + 2.0 * soft).sqrt() + d)
}
struct Contact {
    bodies: [RigidBodyHandle; 2],
    was: [Pose; 2],
    energy: f32,
    impulse: f32,
}
/// 斥力本身也会拉大间距，强磁铁一步会推得太远，所以按这一步末尾的位置算。返回这一步里两边相对挪多少。
/// 几对极要用同一个位移，单独削弱哪一对，合力的方向都会反过来
fn shift(a: &RigidBody, x: Vec3, b: &RigidBody, y: Vec3, force: impl Fn(Vec3) -> Vec3) -> Vec3 {
    let free = (a.velocity_at_point(x) - b.velocity_at_point(y)) * DT;
    let n = force(free).normalize_or_zero();
    let gain = DT * DT * n.dot(response(a, x, n) + response(b, y, n));
    let push = |t: f32| gain * n.dot(force(free + n * t));
    let (mut lo, mut hi) = (0.0, push(0.0));
    if hi > 1e-5 {
        for _ in 0..10 {
            let t = 0.5 * (lo + hi);
            if t < push(t) { lo = t; } else { hi = t; }
        }
    }
    free + n * hi
}
/// 还没贴住时，磁力最多把间隙走完。贴住后由接触面承压，不能把吸力也限成零
fn approach(loads: &Map<RigidBodyHandle, Load>, (ha, a, x): Point, (hb, b, y): Point, n: Vec3, d: f32, soft: f32, f: f32) -> (f32, Vec3) {
    let mut speed = (a.velocity_at_point(x) - b.velocity_at_point(y)).dot(n);
    // 一步就飞过整个软化区时给另一极的力留余量，慢慢靠近时要能贴实
    let allowed = if speed * DT > d && d * d > soft { 0.99 * d / DT } else { d / DT };
    if speed > allowed {
        // 一步掠过好几个极时，前面已经刹掉的速度不能再扣
        let dv = |h, b: &RigidBody, at| loads.get(&h).map_or(Vec3::ZERO, |l| {
            let m = b.mass_properties();
            m.effective_inv_mass * l.impulse + (m.effective_world_inv_inertia * l.spin).cross(at - b.center_of_mass())
        });
        speed += (dv(ha, a, x) - dv(hb, b, y)).dot(n);
    }
    let inv = n.dot(response(a, x, n) + response(b, y, n)).max(1e-9);
    let room = (allowed - speed) / inv;
    let stop = n * room.min(0.0);
    (f.min(room.max(0.0) / DT), stop)
}

impl Sim {
    pub(super) fn demagnetize(&mut self, i: usize) {
        let p = &mut self.parts[i];
        let m = self.pg.lib.get(p.mat);
        if p.alive && m.magnet > 0.0 && p.t >= m.curie && p.faded < 1.0 {
            p.faded = 1.0;
            self.event("demagnetized");
        }
    }
    /// 化开重新凝住的磁铁料：里头朝哪边的都有，合起来没有磁极
    pub(super) fn unaligned(&mut self, i: usize) {
        if self.pg.lib.get(self.parts[i].mat).magnet > 0.0 {
            self.parts[i].faded = 1.0;
        }
    }
    /// 从线圈中点到接头是半条展开的线，每圈只分到截面的 1/n
    pub(super) fn coil_ohms(&self, i: usize, rho: f32) -> f64 {
        let p = &self.parts[i];
        let h = half_extents(&p.geo, self.girth(i));
        let k = axis(&p.geo, h, true);
        let around = match p.geo {
            Shape::Cyl(_) => TAU * h.x,
            _ => 4.0 * (h[(k + 1) % 3] + h[(k + 2) % 3]),
        };
        let wire = section(&p.geo, h, Vec3::AXES[k]) / p.turns;
        (rho * 1e-6 * p.turns * around * 0.5 / wire.max(1e-12)) as f64
    }
    /// 正端流出、负端流入都算正，两个半段取平均。略去求电压时接地的小漏电
    pub(super) fn current(&mut self, i: usize, at: Vec3, out: f32) {
        if out.abs() < 1e-3 {
            return;
        }
        let p = &self.parts[i];
        let k = axis(&p.geo, half_extents(&p.geo, self.girth(i)), true);
        let side = self.pose(i).inverse_transform_point(at)[k];
        *self.magnets.amps.entry(i).or_default() += if side < 0.0 { -0.5 * out } else { 0.5 * out };
        if p.turns > 0.0 {
            self.magnets.powered = true;
            self.magnets.refresh = true;
        }
    }
    fn current_in(&self, i: usize) -> f32 {
        if self.parts[i].turns > 0.0 { self.magnets.amps.get(&i).copied().unwrap_or(0.0) } else { 0.0 }
    }
    /// 铁芯可以和绕组装在同一刚体上，只看轴线是否穿过或碰到它
    fn core(&self, i: usize, ends: [Vec3; 2]) -> f32 {
        let gap = Vec3::splat(0.005);
        let [x, y] = ends;
        let ray = rapier3d::prelude::Ray::new(x, y - x);
        let mut best = 0.0f32;
        for j in self.magnetic_near(x.min(y) - gap, x.max(y) + gap) {
            let p = &self.parts[j];
            let m = self.lib().get(p.mat);
            // 磁铁料自己的磁畴锁着，当不了铁芯
            if i == j || !p.alive || m.magnetic <= 0.0 || m.magnet > 0.0 {
                continue;
            }
            let Some(c) = p.col.and_then(|c| self.phys.colliders.get(c)) else { continue };
            let pose = self.pose(j);
            if c.shape().intersects_ray(&pose, &ray, 1.0) || ends.iter().any(|e| c.shape().distance_to_point(&pose, *e, true) <= 0.005) {
                best = best.max(m.magnetic * m.lure(p.t));
            }
        }
        1.0 + 19.0 * best
    }
    /// 磁铁顺着哪根轴充的磁。碎块没有重新充过，不会照自己的长短另挑方向，凭空多出磁能
    pub(super) fn magnet_axis(&self, i: usize) -> Option<usize> {
        let p = &self.parts[i];
        let own = || axis(&p.geo, half_extents(&p.geo, self.girth(i)), false);
        (self.lib().get(p.mat).magnet > 0.0).then(|| if p.grain > 0 { p.grain as usize - 1 } else { own() })
    }
    fn magnet(&self, i: usize) -> Option<Magnet> {
        let p = &self.parts[i];
        if !p.alive {
            return None;
        }
        let m = self.lib().get(p.mat);
        let amps = self.current_in(i);
        let coil = amps != 0.0;
        let h = half_extents(&p.geo, self.girth(i));
        let k = if coil { axis(&p.geo, h, true) } else { self.magnet_axis(i).unwrap_or(0) };
        let w = self.pose(i);
        let r = w.rotation * Vec3::AXES[k] * h[k];
        let ends = [w.translation + r, w.translation - r];
        let field = if coil {
            (MU * p.turns * amps / (2.0 * h[k]).max(1e-6) * self.core(i, ends)).clamp(-1.6, 1.6)
        } else {
            m.magnet * m.lure(p.t) * (1.0 - p.faded)
        };
        let area = section(&p.geo, h, Vec3::AXES[k]);
        (field != 0.0 && area > 0.0).then_some(Magnet { i, ends, area, a2: area / TAU, field, q: field * area / MU })
    }
    /// 太多时只算离玩家近的
    fn sources(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self.parts.iter().enumerate().filter_map(|(i, p)| {
            (p.alive && (self.lib().get(p.mat).magnet > 0.0 && p.faded < 1.0 || self.current_in(i) != 0.0)).then_some(i)
        }).collect();
        if all.len() > MOST / 2 {
            all.sort_by(|a, b| self.pos(*a).distance_squared(self.focus).total_cmp(&self.pos(*b).distance_squared(self.focus)));
            all.truncate(MOST / 2);
            all.sort_unstable();
        }
        all
    }
    fn magnetic_near(&self, lo: Vec3, hi: Vec3) -> Vec<usize> {
        let mut near = self.near(lo, hi);
        if !self.magnets.fresh.is_empty() {
            near.extend_from_slice(&self.magnets.fresh);
            near.sort_unstable();
            near.dedup();
        }
        near
    }
    /// 当前各极的位置和极强，正的是北极
    pub fn poles(&self) -> Vec<(Vec3, f32)> {
        if !self.magnets.permanent && !self.magnets.powered {
            return vec![];
        }
        self.sources().into_iter().filter_map(|i| self.magnet(i)).take(MOST / 2).flat_map(|m| m.poles()).collect()
    }
    /// 两个极面当作两片圆盘，力是 k/s² · (1 − r/√(r² + 2s²))，k = μ₀ q₁q₂ / 4π，s² 是极面积除以 2π：
    /// 远处照平方反比，两面贴住时正好是 B²A/2μ₀，中间越远越小。对应的势能 U = k/s² · (√(r² + 2s²) − r)
    /// 返回是不是近近地顶着
    fn between(&self, left: &Magnet, right: &Magnet, loads: &mut Map<RigidBodyHandle, Load>, tugs: &mut Vec<Tug>) -> bool {
        let (ha, hb) = (self.parts[left.i].body, self.parts[right.i].body);
        if ha == hb {
            return false;
        }
        let (a, b) = (&self.phys.bodies[ha], &self.phys.bodies[hb]);
        let soft = 0.5 * (left.a2 + right.a2);
        let force = |k: f32, r: Vec3| {
            let d = r.length();
            let far = (d * d + 2.0 * soft).sqrt();
            // 1 − d/far，远了直接减会丢精度
            r.normalize_or_zero() * (2.0 * k / (far * (far + d)))
        };
        let mut pairs = [(Vec3::ZERO, Vec3::ZERO, 0.0, Vec3::ZERO); 4];
        let mut count = 0;
        let mut closest = REACH;
        let mut stiffness = 0.0;
        let mut near = None;
        for (x, q) in left.inner() {
            for (y, p) in right.inner() {
                let d = x.distance(y);
                if d > REACH {
                    continue;
                }
                let k = MU / (4.0 * PI) * q * p;
                if d < closest {
                    closest = d;
                    stiffness = -force(k, Vec3::X * d).x / d.max(1e-4);
                    near = Some(count);
                }
                pairs[count] = (x, y, k, Vec3::ZERO);
                count += 1;
            }
        }
        let pairs = &mut pairs[..count];
        let moved = match near {
            Some(k) if stiffness < 0.0 => shift(a, pairs[k].0, b, pairs[k].1, |u| pairs.iter().map(|(x, y, k, _)| force(*k, *x - *y + u)).sum()),
            _ => Vec3::ZERO,
        };
        for (x, y, k, f) in pairs.iter_mut() {
            *f = force(*k, *x - *y + moved);
        }
        let mut total: Vec3 = pairs.iter().map(|p| p.3).sum();
        // 按四对极的合力限速，否则相消的两股力会被截掉一股
        let mut stop = Vec3::ZERO;
        if let Some(k) = near {
            let (x, y, ..) = pairs[k];
            // 软化区里吸力像弹簧。用下一步的相对速度消掉横向过冲，转动也算进来
            if stiffness > 0.0 && closest * closest < soft {
                let change = |n| n + (response(a, x, n) + response(b, y, n)) * (stiffness * DT * DT);
                let gain = Mat3::from_cols(change(Vec3::X), change(Vec3::Y), change(Vec3::Z)).inverse();
                let v = a.velocity_at_point(x) - b.velocity_at_point(y);
                let limited = gain * (total - v * (stiffness * DT));
                pairs[k].3 += limited - total;
                total = limited;
            }
            let n = (y - x).normalize_or_zero();
            let f = total.dot(n);
            // 极收在里头，能走的间隙要从端面算起
            let gap = (closest - left.inset() - right.inset()).max(0.0);
            let (limit, j) = approach(loads, (ha, a, x), (hb, b, y), n, gap, soft, f);
            if gap > 0.0001 {
                pairs[k].3 += n * (limit - f);
            }
            stop = j;
        }
        // 磁铁小、极又近时，一步能把它拧出几百转，走过头的那段磁力其实已经反过来了。多出的动能不许超过少掉的磁势能。
        let part = if closest * closest < 4.0 * soft { spend(a, b, pairs, soft) } else { 1.0 };
        for (k, &(x, y, q, f)) in pairs.iter().enumerate() {
            tugs.push(Tug { bodies: [ha, hb], at: [x, y], q, soft, force: f * part });
            pull(loads, (ha, a, x), (hb, b, y), f * part, if Some(k) == near { stop } else { Vec3::ZERO });
        }
        stiffness < 0.0 && closest < SHOVE
    }
    /// 每一对都没多给，几块一起推同一块，合起来仍会多给（速度翻倍，动能是四倍）。
    /// 磁铁碎成一堆的时候最厉害。把全部的极合起来算一遍，多出的动能不许超过少掉的磁势能
    fn settle_up(&self, tugs: &[Tug], loads: &mut Map<RigidBodyHandle, Load>) {
        if tugs.iter().all(|t| t.bodies == tugs[0].bodies) {
            return;
        }
        struct Mass<'a> {
            h: RigidBodyHandle,
            b: &'a RigidBody,
            force: Vec3,
            torque: Vec3,
            v: Vec3,
            w: Vec3,
            /// 刹过车以后的快慢
            was: [Vec3; 2],
        }
        let mut all: Vec<Mass> = vec![];
        let mut slots = Map::default();
        let mut ends = Vec::with_capacity(tugs.len());
        for t in tugs {
            ends.push([0, 1].map(|n| {
                let h = t.bodies[n];
                let k = *slots.entry(h).or_insert_with(|| {
                    all.push(Mass { h, b: &self.phys.bodies[h], force: Vec3::ZERO, torque: Vec3::ZERO, v: Vec3::ZERO, w: Vec3::ZERO, was: [Vec3::ZERO; 2] });
                    all.len() - 1
                });
                let (m, f) = (&mut all[k], if n == 0 { t.force } else { -t.force });
                m.force += f;
                m.torque += (t.at[n] - m.b.center_of_mass()).cross(f);
                k
            }));
        }
        if all.iter().all(|m| !m.b.is_dynamic() || m.b.is_sleeping()) {
            return;
        }
        for m in &mut all {
            let p = m.b.mass_properties();
            (m.v, m.w) = (p.effective_inv_mass * m.force * DT, p.effective_world_inv_inertia * m.torque * DT);
            let l = loads.get(&m.h).copied().unwrap_or_default();
            m.was = [m.b.linvel() + p.effective_inv_mass * l.impulse, m.b.angvel() + p.effective_world_inv_inertia * l.spin];
        }
        let energy = |k: f32| {
            let gain: f32 = all.iter().map(|m| k * DT * (m.force.dot(m.was[0] + 0.5 * k * m.v) + m.torque.dot(m.was[1] + 0.5 * k * m.w))).sum();
            let moves: Vec<_> = all.iter().map(|m| ((m.was[0] + m.v * k) * DT, Quat::from_scaled_axis((m.was[1] + m.w * k) * DT))).collect();
            let go = |i: usize, p: Vec3| {
                let c = all[i].b.center_of_mass();
                c + moves[i].0 + moves[i].1 * (p - c)
            };
            gain + tugs.iter().zip(&ends).map(|(t, e)| level(t.q, go(e[0], t.at[0]).distance(go(e[1], t.at[1])), t.soft)).sum::<f32>()
        };
        let now: f32 = tugs.iter().map(|t| level(t.q, t.at[0].distance(t.at[1]), t.soft)).sum();
        let full = energy(1.0);
        let slack = 1e-4 * tugs.iter().map(|t| level(t.q, t.at[0].distance(t.at[1]), t.soft).abs()).sum::<f32>() + 1e-3;
        if full <= now + slack {
            return;
        }
        let most = now.max(energy(0.0)) + slack;
        if full <= most {
            return;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..8 {
            let k = 0.5 * (lo + hi);
            if energy(k) <= most { lo = k } else { hi = k }
        }
        for m in &all {
            if let Some(l) = loads.get_mut(&m.h) {
                l.force -= m.force * (1.0 - lo);
                l.torque -= m.torque * (1.0 - lo);
            }
        }
    }
    fn attract(&self, mag: &Magnet, j: usize, loads: &mut Map<RigidBodyHandle, Load>, pressed: &mut Vec<Contact>) -> bool {
        let p = &self.parts[j];
        let m = self.lib().get(p.mat);
        let h = self.parts[mag.i].body;
        // 自己有磁极的在 between 里算。烧过头失了磁的，和铁一样被吸
        if h == p.body || !p.alive || m.magnetic <= 0.0 || m.magnet > 0.0 && p.faded < 1.0 || self.current_in(j) != 0.0 {
            return false;
        }
        let strength = m.magnetic * m.lure(p.t);
        let Some(c) = p.col.and_then(|c| self.phys.colliders.get(c)) else { return false };
        let (a, b) = (&self.phys.bodies[h], &self.phys.bodies[p.body]);
        let w = self.pose(j);
        let size = half_extents(&p.geo, self.girth(j));
        let length = mag.ends[0].distance(mag.ends[1]);
        let mut stuck = false;
        for x in mag.ends {
            let local = w.inverse_transform_point(x);
            let proj = c.shape().project_local_point(local, false);
            let delta = proj.point - local;
            let d = delta.length();
            if d > REACH {
                continue;
            }
            // 两面贴住时碰撞求解允许轻微嵌入，吸力不能反向
            let n = if d < 1e-6 {
                let from = local * 1.01;
                (c.shape().project_local_point(from, false).point - from).normalize_or_zero()
            } else if proj.is_inside { -delta / d } else { delta / d };
            let area = mag.area.min(section(&p.geo, size, n));
            let gap = if proj.is_inside { 0.0 } else { d };
            // 沿两极连线展开，远端的场与近端相消
            let field = |r: f32| mag.a2 / (r * r + mag.a2);
            let tesla = (mag.field.abs() * (field(gap) - field(gap + length))).min(2.1);
            let f = tesla * tesla * area * strength / (2.0 * MU);
            let (n, y) = (w.rotation * n, w.transform_point(proj.point));
            stuck |= f > 0.0 && gap < STUCK;
            if f > 0.0 {
                let (limit, stop) = approach(loads, (h, a, x), (p.body, b, y), n, gap, mag.a2, f);
                pull(loads, (h, a, x), (p.body, b, y), n * if gap < 0.0001 { f } else { limit }, stop);
                if gap < 0.0001 && a.is_dynamic() && b.is_dynamic() && !(a.is_sleeping() && b.is_sleeping()) {
                    pressed.push(Contact { bodies: [h, p.body], was: [*a.position(), *b.position()], energy: relative(a, b).1, impulse: f * DT });
                }
            }
        }
        stuck
    }
    fn liquid_pull(&mut self, magnets: &[Magnet], loads: &mut Map<RigidBodyHandle, Load>) {
        let update = self.ticks % 4 == 2;
        let f = &self.field;
        let best = if magnets.is_empty() { 0.0 } else {
            f.magnetic.iter().filter(|(k, _)| !f.liq[*k].is_dry()).map(|(_, m)| m.magnetic / m.density).fold(0.0, f32::max)
        };
        if best == 0.0 {
            if update && f.lifted() {
                self.field.set_lift(BTreeMap::new());
            }
            return;
        }
        let mut heads = BTreeMap::new();
        for mag in magnets {
            let h = self.parts[mag.i].body;
            let b = &self.phys.bodies[h];
            if !update && !b.is_dynamic() {
                continue;
            }
            // 忽略远极，按两端各出半毫米反解最远距离
            let peak = mag.field.powi(2) * best / (MU * GRAVITY * MIN_LIFT);
            let range = (mag.a2 * (peak.sqrt() - 1.0)).min(REACH * REACH);
            if range <= 0.0 {
                continue;
            }
            let (mut load, mut near, mut gap_at) = (Load::default(), Vec3::ZERO, REACH);
            for x in mag.ends {
                let at = vec2(x.x, x.z);
                for i in f.around(at, range.sqrt() + CELL * FRAC_1_SQRT_2) {
                    let p = f.pos(i) - at;
                    let lateral = (p.abs() - Vec2::splat(CELL * 0.5)).max(Vec2::ZERO).length_squared();
                    if lateral > range || !f.magnetic_near(i, update) || f.holds(i) {
                        continue;
                    }
                    let depth = f.depth(i);
                    let gap = x.y - (f.h[i] + depth);
                    if gap * gap + lateral > range {
                        continue;
                    }
                    let pressure = mag.pressure(p, gap, lateral);
                    if update {
                        *heads.entry(f.global(i)).or_default() += pressure / GRAVITY;
                    }
                    if !b.is_dynamic() || depth < 0.002 {
                        continue;
                    }
                    // 各种液体按体积分摊受压的面积
                    let strength: f32 = f.magnetic.iter().map(|(k, m)| f.liq[*k].at(i) * m.magnetic * m.lure(f.t[i])).sum();
                    let force = pressure * AREA * strength / depth;
                    let push = -Vec3::Y * (gap.signum() * force);
                    load.force += push;
                    load.torque += (x - b.center_of_mass()).cross(push);
                    if force > 0.0 && gap.abs() < gap_at.abs() {
                        (near, gap_at) = (x, gap);
                    }
                }
            }
            if gap_at.abs() < REACH {
                loads.entry(h).or_default().surface(b, near, gap_at, load);
            }
        }
        if update {
            self.field.set_lift(heads);
        }
    }
    pub(super) fn magnetism(&mut self) {
        if !self.magnets.permanent && !self.magnets.powered && self.magnets.last.is_empty() && !self.field.lifted() {
            return;
        }
        // 断了电，吸着的都掉下去
        if !self.magnets.powered && std::mem::take(&mut self.magnets.lifting) {
            self.event("dropped");
        }
        if self.magnets.refresh || self.ticks % 8 == 0 {
            self.magnets.ids = self.sources();
            self.magnets.refresh = false;
        }
        for k in 0..self.magnets.ids.len() {
            self.demagnetize(self.magnets.ids[k]);
        }
        let magnets: Vec<_> = self.magnets.ids.iter().filter_map(|i| self.magnet(*i)).take(MOST / 2).collect();
        let mut loads = Map::default();
        let mut tugs = vec![];
        let mut pressed = std::mem::take(&mut self.magnets.pressed);
        let pad = Vec3::splat(REACH);
        let (mut stuck, mut lifting, mut shoved) = (false, false, false);
        for (k, mag) in magnets.iter().enumerate() {
            for other in &magnets[..k] {
                shoved |= self.between(mag, other, &mut loads, &mut tugs);
            }
            let [x, y] = mag.ends;
            for j in self.magnetic_near(x.min(y) - pad, x.max(y) + pad) {
                if self.attract(mag, j, &mut loads, &mut pressed) {
                    if self.current_in(mag.i) != 0.0 { lifting = true } else { stuck = true }
                }
            }
        }
        self.settle_up(&tugs, &mut loads);
        if !magnets.is_empty() || self.field.lifted() {
            self.liquid_pull(&magnets, &mut loads);
        }
        for (on, name) in [(stuck, "attract"), (lifting, "lift"), (self.magnets.shoved && !shoved, "repel")] {
            if on && !self.happened.contains(name) {
                self.event(name);
            }
        }
        self.magnets.lifting |= lifting;
        // 顶着又分开了，才算推开
        self.magnets.shoved = shoved;
        self.magnets.fresh.clear();
        self.magnets.pressed = pressed;
        // 力消失也要比较。睡着的以上次醒着时为准，慢慢挪走也叫得醒
        let old = &self.magnets.last;
        let mut bodies: Vec<_> = loads.keys().chain(old.keys()).copied().collect();
        bodies.sort_unstable_by_key(|h| h.into_raw_parts());
        bodies.dedup();
        for h in bodies {
            let Some(b) = self.phys.bodies.get_mut(h) else { continue };
            let load = loads.get(&h).copied().unwrap_or_default();
            if b.is_sleeping() {
                let was = old.get(&h).copied().unwrap_or_default();
                if load.changed(was) {
                    b.reset_forces(false);
                    b.reset_torques(false);
                    b.wake_up(true);
                } else {
                    if let Some(l) = loads.get_mut(&h) {
                        *l = was;
                    }
                    // 浮力每三十步才清一次睡着的刚体的力
                    if self.ticks % 30 != 0 {
                        continue;
                    }
                }
            }
            b.add_force(load.force, false);
            b.add_torque(load.torque, false);
            b.apply_impulse(load.impulse, false);
            b.apply_torque_impulse(load.spin, false);
        }
        self.magnets.last = loads;
    }
    /// 已经贴住，接触压强不能再做正功。只去掉求解多出的相对动能，保留总动量
    pub(super) fn magnetic_contact(&mut self) {
        for Contact { bodies: [h, k], was, energy, impulse } in self.magnets.pressed.drain(..) {
            let (a, b) = (&self.phys.bodies[h], &self.phys.bodies[k]);
            let (v, after) = relative(a, b);
            if after <= energy || a.is_sleeping() || b.is_sleeping() {
                continue;
            }
            // 外力仍然拉得开，校正的冲量不能大过磁力给的
            let reduced = a.mass() * b.mass() / (a.mass() + b.mass());
            let retain = (energy / after).sqrt().max(1.0 - impulse / (2.0 * reduced * after).sqrt());
            // 转过头的角度和走过头的距离也一起收回，否则下一步又会被挤开
            let drift = |b: &RigidBody, w: Pose| b.center_of_mass() - w.transform_point(b.local_center_of_mass());
            let shift = (drift(a, was[0]) * a.mass() + drift(b, was[1]) * b.mass()) / (a.mass() + b.mass());
            // 挪一下位置，物理引擎就把挨着的全叫醒。几乎不动的只收速度，不然一堆磁铁永远睡不着
            let moving = after > 0.5 * reduced * 0.02f32.powi(2);
            for (id, w) in [h, k].into_iter().zip(was) {
                let body = &mut self.phys.bodies[id];
                if moving {
                    let rot = w.rotation.slerp(*body.rotation(), retain);
                    let c = w.transform_point(body.local_center_of_mass()) + shift.lerp(drift(body, w), retain);
                    body.set_position(Pose::from_parts(c - rot * body.local_center_of_mass(), rot), false);
                }
                body.set_linvel(v + (body.linvel() - v) * retain, false);
                body.set_angvel(body.angvel() * retain, false);
            }
        }
    }
}
