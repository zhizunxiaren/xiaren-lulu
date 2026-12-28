//! 弹回去的只改外形，压过屈服的才改原尺寸。
use super::*;
use crate::world::signs::Strike;
use crate::world::store::Bin;
use std::collections::{BTreeMap, BTreeSet};

const BOUNCE: f32 = 0.15;
/// 碰得比这还慢就不弹了（米每秒），不然挤着的一堆会一直轻轻抖
pub(crate) const GENTLE: f32 = 0.1;
const CHANGE: f32 = 0.02;
/// 顺着压的那一边比另外的边长过这么多倍，就是弯，不是压扁
const SLENDER: f32 = 2.0;
/// 最薄压到原来的几成。往旁边最多也只摊开这么多
const THIN: f32 = 0.15;
const MPA: f32 = 1e6;
/// `press` 用的记号：还没看过、压不扁
pub(super) const UNSEEN: f32 = -1.0;
const FIRM: f32 = -2.0;
pub(super) type Loads = BTreeMap<usize, Vec3>;

#[derive(Default)]
pub(super) struct Strikes(Vec<(Strike, Vec3, f32, bool)>);
impl Strikes {
    /// 地面是拼的，同时碰着几块只算一下。轻的也能摔扁，响声和伤害仍照旧
    pub(super) fn add(&mut self, one: Strike, n: Vec3, bounce: f32, light: bool) {
        let hit = (one, n, bounce, light);
        match self.0.iter_mut().find(|s| s.0.parts == one.parts) {
            Some(s) if s.3 && !light || s.3 == light && s.0.e < one.e => *s = hit,
            Some(_) => {}
            None => self.0.push(hit),
        }
    }
}

#[derive(Default)]
pub(super) struct Springs {
    bouncy: BTreeSet<usize>,
    /// 碰撞体上次跟上外形时的比例
    fitted: Map<usize, Vec3>,
    /// 第一回压扁前的尺寸，免得每次再压都能更薄
    original: Map<usize, Vec3>,
}

fn hooks(e: f32) -> ActiveHooks {
    if e >= BOUNCE { ActiveHooks::MODIFY_SOLVER_CONTACTS } else { ActiveHooks::empty() }
}
impl Springs {
    fn fit(&mut self, i: usize, squeezed: Option<&Vec3>) {
        if let Some(k) = squeezed {
            self.fitted.insert(i, *k);
        } else {
            self.fitted.remove(&i);
        }
    }
    pub(super) fn contact(&mut self, b: ColliderBuilder, i: usize, p: &Part, m: &Material, squeezed: Option<&Vec3>) -> ColliderBuilder {
        self.fit(i, squeezed);
        if m.bounce < BOUNCE {
            self.bouncy.remove(&i);
            return b.restitution(m.bounce);
        }
        self.bouncy.insert(i);
        let e = m.bounce_at(p.t);
        b.restitution(e).active_hooks(hooks(e))
    }
}
impl Seams<'_> {
    pub(crate) fn rebound(&self, a: u128, b: u128) -> f32 {
        let side = |id: u128| {
            if id >= NOT_PART {
                return (0.0, 200.0);
            }
            let p = &self.0[id as usize];
            let m = self.1.get(p.mat);
            (m.bounce_at(p.t), m.stiff_at(p.t))
        };
        let ((x, a), (y, b)) = (side(a), side(b));
        // 软的一边多变形，弹回的能量也多听它的
        ((x * x * b + y * y * a) / (a + b)).sqrt()
    }
}

/// 沿一轴缩短，另两轴平分多出来的面积
fn flat(axis: usize, left: f32) -> Vec3 {
    let mut k = Vec3::splat(1.0 / left.sqrt());
    k[axis] = left;
    k
}
/// 圆柱压成了椭的。小数误差不算，不然圆轮子会变成多边的，滚不动
pub(super) fn uneven(s: Vec3) -> bool {
    (s.x - s.z).abs() > 0.005 * s.x.max(s.z)
}
pub(super) fn oval(t: f32, size: Vec3) -> Hull {
    let mut h = Hull::cylinder(1.0, 1.0, t, 12);
    h.verts.iter_mut().for_each(|v| *v *= size);
    h
}

impl Sim {
    pub(super) fn forget_spring(&mut self, i: usize) {
        self.squeeze.remove(&i);
        self.springs.bouncy.remove(&i);
        self.springs.fitted.remove(&i);
        self.springs.original.remove(&i);
    }
    pub(super) fn sync_bounce(&mut self) {
        // 只有平常就弹得起来的，才可能随温度跨过门槛
        for &i in &self.springs.bouncy {
            let p = &self.parts[i];
            let Some(h) = p.col else { continue };
            let e = self.pg.lib.get(p.mat).bounce_at(p.t);
            if self.phys.colliders[h].restitution() != e {
                let c = &mut self.phys.colliders[h];
                c.set_restitution(e);
                c.set_active_hooks(hooks(e));
            }
        }
    }
    /// 叶子这类软料受力是皱起来，不是压扁
    fn squeezable(&self, i: usize) -> bool {
        let p = &self.parts[i];
        if self.pg.lib.get(p.mat).soft {
            return false;
        }
        p.alive && p.bonds.is_empty() && p.mix.is_none() && p.lump.is_none() && self.held != Some(p.body)
            && self.pg.lib.get(p.mat).phase == Phase::Solid && self.bodies.get(&p.body).is_some_and(|b| !b.fixed && b.parts.len() == 1)
    }
    /// 先只记每件一共挨了多大的冲量。返回这一对里有没有压得扁的
    pub(super) fn press(&self, weights: &mut [f32], pair: [Option<usize>; 2], j: f32) -> bool {
        let mut any = false;
        for i in pair.into_iter().flatten() {
            if weights[i] == UNSEEN {
                let body = &self.phys.bodies[self.parts[i].body];
                weights[i] = if body.is_sleeping() || !body.is_dynamic() || !self.squeezable(i) { FIRM } else { 0.0 };
            }
            if weights[i] != FIRM {
                weights[i] += j;
                any = true;
            }
        }
        any
    }
    /// 一堆东西多半是石头和铁，压着也扁不了：全部冲量都朝最长的那边压还不到门槛的，就不用细算
    pub(super) fn loads(&self, mut weights: Vec<f32>) -> Loads {
        let mut some = false;
        for (i, w) in weights.iter_mut().enumerate().filter(|(_, w)| **w > 0.0) {
            let p = &self.parts[i];
            let tall = 2.0 * geom::half_extents(&p.geo, self.girth(i)).max_element();
            let most = *w / (2.0 * DT) * tall / self.bulk(i);
            // 留一点余地给小数误差
            if most < self.pg.lib.get(p.mat).stiff_at(p.t) * MPA * CHANGE * 0.99 && !self.squeeze.contains_key(&i) {
                *w = FIRM;
            } else {
                some = true;
            }
        }
        let mut loads = Loads::new();
        if some {
            for c in self.phys.contact_pairs().filter(|c| c.total_impulse_magnitude() > 0.0) {
                self.load(&mut loads, c, &weights);
            }
        }
        loads
    }
    /// 各接触面先各自投影取绝对值，两头相反的力才不会抵消
    fn load(&self, loads: &mut Loads, c: &ContactPair, weights: &[f32]) {
        for h in [c.collider1, c.collider2] {
            let Some(i) = self.phys.colliders.get(h).map(|c| c.user_data).filter(|u| *u < NOT_PART).map(|u| u as usize) else { continue };
            if weights[i] <= 0.0 {
                continue;
            }
            let turn = self.pose(i).rotation.inverse();
            let load = loads.entry(i).or_default();
            for m in c.solver_manifolds() {
                *load += (turn * m.data.normal).abs() * m.points.iter().map(|p| p.data.impulse).sum::<f32>();
            }
        }
    }
    fn yield_stress(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let m = self.pg.lib.get(p.mat);
        // 冷了是更脆，不是更软：冻脆那半张表管的是裂
        let k = if m.made.metal > 0.0 || m.brk == Break::Ductile { fracture::temper(p.t.max(0.0), m.hard) } else { 1.0 };
        m.yields_at(p.t) * k * MPA
    }
    fn bulk(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        p.vol * (p.scale * self.grown.get(&i).copied().unwrap_or(1.0)).powi(3)
    }
    pub(super) fn compress(&mut self, mut loads: Loads, strikes: Strikes) {
        // 撞的那一下按损失的动能算，不能再拿同一笔冲量压一次
        for (s, n, bounce, light) in strikes.0 {
            if !light {
                self.signs.strike(s);
            }
            // 平常弹得高的，这回弹起来了，还是冻透了没弹起来
            for (i, m) in s.parts.iter().zip(s.mats).filter_map(|(i, m)| Some(((*i)?, m?))) {
                let m = self.pg.lib.get(m);
                if s.speed > 2.0 && m.bounce > 0.5 {
                    let dead = m.bounce_at(self.parts[i].t) < 0.5 * m.bounce;
                    let name = if dead { "dead_bounce" } else { "bounce" };
                    if (dead || bounce > 0.4) && !self.happened.contains(name) {
                        self.event(name);
                    }
                }
            }
            let [a, b] = s.parts.map(|i| i.map_or(0.3 * MPA, |i| self.yield_stress(i)));
            let lost = s.e * (1.0 - bounce * bounce);
            for (i, other) in s.parts.into_iter().zip([b, a]) {
                if let Some(i) = i {
                    loads.remove(&i);
                    self.dent(i, n, lost * other / (a + b));
                }
            }
        }
        // 松开以后可能一个接触也没有，仍按部件编号回弹
        for &i in self.squeeze.keys() {
            loads.entry(i).or_default();
        }
        for (i, j) in loads {
            let p = &self.parts[i];
            if !p.alive || self.phys.bodies[p.body].is_sleeping() {
                continue;
            }
            let axis = j.max_position();
            let height = 2.0 * geom::half_extents(&p.geo, self.girth(i))[axis];
            let pressure = j[axis] / (2.0 * DT) * height / self.bulk(i);
            let stiff = self.pg.lib.get(p.mat).stiff_at(p.t) * MPA;
            let strain = (pressure / stiff).min(0.6);
            if strain < CHANGE && !self.squeeze.contains_key(&i) {
                continue;
            }
            let limit = self.yield_stress(i);
            // 面积和高度成反比，压到原高的 屈服/压强 就能撑住
            let dent = if pressure > limit && strain >= CHANGE { (1.0 - limit / pressure).min(0.02) } else { 0.0 };
            let changed = dent > 0.0 && self.flatten(i, axis, dent);
            if self.relax(i, axis, strain) || changed {
                self.reshape_part(i);
            }
        }
    }
    /// 返回碰撞体是否也该跟着变
    fn relax(&mut self, i: usize, mut axis: usize, mut strain: f32) -> bool {
        let old = self.squeeze.get(&i).copied().unwrap_or(Vec3::ONE);
        if strain < CHANGE {
            strain = 0.0;
        }
        if old != Vec3::ONE && old.min_position() != axis {
            // 换个方向压，先让原来那边松开
            axis = old.min_position();
            strain = 0.0;
        }
        let left = old[axis] + (1.0 - strain - old[axis]) * 0.1;
        let was = self.springs.fitted.get(&i).copied().unwrap_or(Vec3::ONE);
        if strain == 0.0 && left > 1.0 - CHANGE {
            self.squeeze.remove(&i);
            return was != Vec3::ONE;
        }
        let k = flat(axis, left);
        self.squeeze.insert(i, k);
        (k - was).abs().max_element() >= CHANGE
    }
    /// 工具给的是已打进去的能量，碰撞给的是分到这一边的能量
    pub(crate) fn dent(&mut self, i: usize, dir: Vec3, e: f32) {
        if !self.squeezable(i) {
            return;
        }
        let loss = e / (self.bulk(i) * self.yield_stress(i));
        let axis = (self.pose(i).rotation.inverse() * dir).abs().max_position();
        if loss >= 0.01 && self.flatten(i, axis, loss.min(0.5)) {
            self.reshape_part(i);
        }
    }
    fn flatten(&mut self, i: usize, axis: usize, loss: f32) -> bool {
        let p = &mut self.parts[i];
        let m = self.pg.lib.get(p.mat);
        // 纤维互相缠着，压了不会像泥那样往旁边流开
        if m.made.fiber > 0.5 || m.hard_at(p.t) > 0.2 && matches!(m.brk_at(p.t), Break::Crumble | Break::Shatter | Break::Splinter) {
            return false;
        }
        let he = geom::half_extents(&p.geo, p.size);
        if he[axis] > SLENDER * he[(axis + 1) % 3].min(he[(axis + 2) % 3]) {
            return false;
        }
        let original = self.springs.original.entry(i).or_insert(p.size);
        let wide = (0..3).filter(|k| *k != axis).map(|k| p.size[k] / original[k]).fold(0.0, f32::max);
        let left = (1.0 - loss).max(THIN * original[axis] / p.size[axis]).max(THIN * wide * wide);
        if left >= 1.0 {
            return false;
        }
        p.size *= flat(axis, left);
        let round = match p.geo {
            Geo::Sph => Some(Hull::sphere(Vec3::ONE)),
            Geo::Cyl(t) if uneven(p.size) => Some(oval(t, Vec3::ONE)),
            _ => None,
        };
        if let Some(mut h) = round {
            // 内接多面体少掉的体积补到两侧，受压方向不再变
            let mut wide = Vec3::splat((p.vol / (h.measure().0 * p.size.element_product())).sqrt());
            wide[axis] = 1.0;
            h.verts.iter_mut().for_each(|v| *v *= wide);
            p.geo = Geo::Hull(Arc::new(h));
        }
        p.area = geom::measure(&p.geo, p.size).1;
        if !self.happened.contains("squashed") {
            self.event("squashed");
        }
        true
    }
    fn reshape_part(&mut self, i: usize) {
        let p = &self.parts[i];
        let Some(c) = p.col else { return };
        let h = p.body;
        let crumb = p.level > 0 && p.vol * p.scale.powi(3) < CRUMB;
        let shape = self.collision_shape(i, crumb).shape;
        self.phys.colliders[c].set_shape(shape);
        self.springs.fit(i, self.squeeze.get(&i));
        self.bodies.get_mut(&h).unwrap().size = 0.0;
        // 变宽后转动惯量可能更大，不能凭空多出转动能
        let b = &mut self.phys.bodies[h];
        let w = b.angvel();
        let spin = |b: &RigidBody| w.dot(b.mass_properties().effective_angular_inertia() * w);
        let was = spin(b);
        b.recompute_mass_properties_from_colliders(&self.phys.colliders);
        let now = spin(b);
        if now > was && now > 0.0 {
            b.set_angvel(w * (was.max(0.0) / now).sqrt(), false);
        }
    }
    pub(crate) fn squashed(&self, i: usize) -> bool {
        self.springs.original.contains_key(&i) || self.squeeze.contains_key(&i)
    }
    /// 原尺寸用来限高，还没松开的也得记，免得读档时把重物顶起来
    pub(crate) fn keep_sizes(&mut self, b: &mut Bin, ids: &[usize]) {
        let mut sizes = vec![];
        if b.write && (!self.springs.original.is_empty() || !self.squeeze.is_empty()) {
            for (k, &i) in ids.iter().enumerate().filter(|(_, i)| self.squashed(**i)) {
                sizes.push((k, self.springs.original.get(&i).copied().unwrap_or_default(), self.squeeze.get(&i).copied().unwrap_or(Vec3::ONE)));
            }
        }
        if b.write && sizes.is_empty() {
            return;
        }
        let n = b.len(sizes.len());
        if n > ids.len() {
            b.bad = true;
            return;
        }
        sizes.resize(n, (0, Vec3::ZERO, Vec3::ONE));
        for (k, size, scale) in &mut sizes {
            b.n(k);
            b.v3(size);
            b.v3(scale);
            if b.write {
                continue;
            }
            if *k >= ids.len() || !size.is_finite() || size.min_element() < 0.0 || !scale.is_finite() || scale.min_element() <= 0.0 {
                b.bad = true;
                return;
            }
            let i = ids[*k];
            if *size != Vec3::ZERO {
                self.springs.original.insert(i, *size);
            }
            if *scale != Vec3::ONE {
                self.squeeze.insert(i, *scale);
                self.reshape_part(i);
            }
        }
    }
}
