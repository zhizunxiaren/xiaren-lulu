//! 冰怎么化：每公斤要的热量是固定的，热从哪边来就先化哪边，所以大块化得久，小块化得快。
use super::*;
use crate::world::lump::Lump;
use rapier3d::prelude::Pose;

/// 热落在冰的哪里（世界坐标）
#[derive(Clone, Copy)]
pub enum Spot {
    /// 四面八方，比如空气
    All,
    /// 一点附近，和大约多宽，比如火苗
    Near(Vec3, f32),
    /// 这个高度以下，比如泡在水里的部分
    Under(f32),
}
/// 对着一处烧时，有几成热当场化掉表面的冰，其余的让整块变暖
const QUICK: f32 = 0.7;
/// 化断下来不到这么重（公斤）的，算化掉了
const SHARD: f32 = 0.06;
/// 化掉几格的量就换一次画面、换一次碰撞；两次之间至少隔几步
const LOOK: (f32, u64) = (0.4, 3);
const FEEL: (f32, u64) = (3.0, 12);

/// 不用烧红就化得开的：冰、奶酪、蜡、塑料。火对着哪就从哪化起，一层层化
pub(super) fn icy(m: &Material) -> bool {
    m.melts.is_some() && m.melt < 400.0
}
impl Sim {
    /// 两件东西挨着的地方，在 j 上，大约多宽
    pub(super) fn beside(&self, i: usize, j: usize) -> Spot {
        let ((a, b), (lo, hi)) = (self.part_aabb(i), self.part_aabb(j));
        let (from, to) = (a.max(lo), b.min(hi));
        let at = ((from + to) / 2.0).clamp(lo, hi);
        Spot::Near(at, ((to - from).max(Vec3::ZERO).max_element() / 2.0).clamp(0.15, 0.6))
    }
    /// 对着冰的一处加热：先化那里
    pub(super) fn heat_at(&mut self, i: usize, q: f32, spot: Spot) {
        if let (Spot::Near(..), true) = (spot, q > 0.0) {
            let (p, m) = (&self.parts[i], self.lib().get(self.parts[i].mat));
            let part = m.sheds();
            if p.alive && p.mix.is_none() && part > 0.0 {
                let each = m.latent + m.cp * (m.melt - p.t).max(0.0);
                let kg = self.melt(i, q * QUICK * part / each, spot);
                return self.heat_all(i, q - kg * each, spot, 0.0);
            }
        }
        self.heat_all(i, q, spot, 0.0);
    }
    /// 从 spot 那里化掉 kg 公斤，化出来的水流到脚下。返回真的化掉多少
    pub(super) fn melt(&mut self, i: usize, kg: f32, spot: Spot) -> f32 {
        let m = self.lib().get(self.parts[i].mat).clone();
        let Some(to) = m.melts.filter(|_| self.parts[i].alive && kg > 0.0) else { return 0.0 };
        let (lo, hi) = self.part_aabb(i);
        let done = if icy(&m) { self.wear(i, kg, spot) } else { kg.min(self.parts[i].mass) };
        self.parts[i].mass -= done;
        self.unburnt(i, done);
        let mut at = (lo + hi) / 2.0;
        if let Spot::Near(p, _) = spot {
            at = p.clamp(lo, hi);
        }
        at.y = lo.y;
        // 冰化出来的就是冰水，别的化开以后还烫着
        let warm = if m.melt < AMBIENT { 0.5 } else { 5.0 };
        self.emit(to, done, at, m.melt + warm);
        if !icy(&m) {
            self.shrunk(i);
        } else if self.refit(i, false) {
            // 剩下的太薄，成不了形，也是水
            let rest = self.parts[i].mass;
            self.emit(to, rest, at, m.melt + warm);
            self.remove(i);
            return done + rest;
        }
        done
    }
    /// 离开的时候化剩 rest 公斤，水另算
    pub(super) fn dwindle(&mut self, i: usize, rest: f32) {
        if icy(self.lib().get(self.parts[i].mat)) {
            self.wear(i, self.parts[i].mass - rest, Spot::All);
            self.parts[i].mass = rest;
            if rest <= 0.0 || self.refit(i, true) {
                self.remove(i);
            }
        } else {
            self.parts[i].mass = rest;
            self.shrunk(i);
        }
    }
    /// 从小格里去掉这么多
    fn wear(&mut self, i: usize, kg: f32, spot: Spot) -> f32 {
        if self.parts[i].lump.is_none() {
            self.grown.remove(&i);
            let p = &self.parts[i];
            let l = Lump::of(&p.geo, p.size * p.scale, p.area * p.scale * p.scale);
            self.parts[i].lump = Some(Box::new(l));
        }
        let pose = self.pose(i);
        let foot = self.part_aabb(i).0.y + 0.04;
        let p = &mut self.parts[i];
        let l = p.lump.as_mut().unwrap();
        let each = p.mass / l.cells().max(1e-6);
        let back = pose.inverse();
        l.melt(kg.min(p.mass) / each, |at, n| match spot {
            Spot::Near(q, r) => (1.0 + at.distance_squared(back.transform_point(q)) / (r * r)).powi(-3),
            Spot::Under(y) => if pose.transform_point(at).y < y { 1.0 } else { 0.02 },
            // 贴着地的那面晒不到、吹不着
            Spot::All => if (pose.rotation * n).y < -0.7 && pose.transform_point(at).y < foot { 0.15 } else { 1.0 },
        }) * each
    }
    /// 画面和碰撞跟上现在的样子，化断了就分开。返回是不是已经什么也不剩
    pub(super) fn refit(&mut self, i: usize, now: bool) -> bool {
        let tick = self.ticks;
        let Some(l) = &self.parts[i].lump else { return false };
        let due = |s: (f32, u64), k: (f32, u64)| now || s.0 > k.0 && tick >= s.1 + k.1;
        let (look, feel) = (due(l.seen, LOOK), due(l.felt, FEEL));
        if !look && !feel && l.cells() > 0.5 {
            return false;
        }
        if feel {
            self.part_ways(i);
            self.settle_center(i);
        }
        let density = self.lib().get(self.parts[i].mat).density;
        let p = &mut self.parts[i];
        let l = p.lump.as_mut().unwrap();
        let skin = l.skin();
        if skin.verts.is_empty() {
            return true;
        }
        l.seen = (0.0, tick);
        (p.vol, p.area) = (p.mass / density, l.area());
        (p.geo, p.size, p.scale) = (crate::content::geom::Shape::Hull(std::sync::Arc::new(skin)), Vec3::ONE, 1.0);
        if feel {
            l.felt = (0.0, tick);
            let b = p.body;
            self.collider(i);
            if let Some(b) = self.phys.bodies.get_mut(b) {
                b.wake_up(true);
            }
        }
        false
    }
    /// 化断了：小的那几份成为单独的冰块
    fn part_ways(&mut self, i: usize) {
        let mut v = self.parts[i].lump.as_ref().unwrap().split();
        if v.len() < 2 {
            return;
        }
        let p = &self.parts[i];
        let each = p.mass / v.iter().map(|l| l.cells()).sum::<f32>().max(1e-6);
        let (pose, body) = (*self.phys.bodies[p.body].position(), p.body);
        let (vel, spin) = (self.phys.bodies[body].linvel(), self.phys.bodies[body].angvel());
        let small = v.split_off(1);
        let p = &mut self.parts[i];
        let was = p.mass;
        p.mass = v[0].cells() * each;
        // 分出去的不是烧掉的，起头的分量也按这个比例减，不然最后多算出灰来
        p.mass0 *= p.mass / was.max(1e-9);
        p.lump = v.pop().map(Box::new);
        for l in small {
            let p = &self.parts[i];
            let mass = l.cells() * each;
            // 一丁点碎屑当场就化了，不留一地渣
            if mass < SHARD {
                let m = self.lib().get(p.mat);
                let at = pose * p.local * l.heart();
                if let Some((to, t)) = m.melts.map(|to| (to, m.melt + 0.5)) {
                    self.emit(to, mass, at, t);
                }
                continue;
            }
            let part = Part { mass, mass0: mass, level: p.level.max(1), anchor: false, bonds: vec![], col: None, lump: Some(Box::new(l)), ..p.clone() };
            let b = self.new_body(pose, false);
            self.phys.bodies[b].set_linvel(vel, true);
            self.phys.bodies[b].set_angvel(spin, true);
            let id = self.add_part(Part { body: b, ..part });
            let hp = self.toughness(id);
            (self.parts[id].hp, self.parts[id].hp0) = (hp, hp);
            self.parts[id].seed = self.rng.f();
            if self.refit(id, true) {
                self.remove(id);
            }
        }
    }
    /// 部件的坐标跟着重心走，不然化掉半边以后，中心会落在空处
    fn settle_center(&mut self, i: usize) {
        let l = self.parts[i].lump.as_mut().unwrap();
        let c = l.heart();
        if c.length() < 0.01 {
            return;
        }
        l.org -= c;
        self.parts[i].local = self.parts[i].local * Pose::from_translation(c);
        self.shift_ties(i, c);
    }
}
