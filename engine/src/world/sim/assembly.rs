//! 重组：连接断开以后重新分成几个刚体，判断有没有支撑，更新铰链。
use super::*;

impl Sim {
    /// 连接改变后，按连通性重新划分刚体；失去支撑的结构会倒下
    pub fn rebuild(&mut self) {
        for _ in 0..8 {
            let list: Vec<_> = {
                let mut v: Vec<_> = self.dirty.drain().collect();
                v.sort_by_key(|h| h.into_raw_parts());
                v
            };
            if list.is_empty() {
                break;
            }
            for h in list {
                self.rebuild_body(h);
            }
        }
        for k in 0..self.joints.len() {
            self.update_joint(k);
        }
        self.joints.retain(|j| self.parts[j.a].alive && self.parts[j.b].alive);
    }
    fn rebuild_body(&mut self, h: RigidBodyHandle) {
        let Some(b) = self.bodies.get(&h) else { return };
        let (parts, was_fixed) = (b.parts.clone(), b.fixed);
        if parts.is_empty() {
            self.bodies.remove(&h);
            self.wake_near_body(h);
            self.touch_body(h);
            self.phys.remove_body(h);
            return;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        let mut comps: Vec<Vec<usize>> = vec![];
        for s in &parts {
            if !seen.insert(*s) {
                continue;
            }
            let (mut c, mut k) = (vec![*s], 0);
            while k < c.len() {
                for (j, _) in &self.parts[c[k]].bonds {
                    if seen.insert(*j) {
                        c.push(*j);
                    }
                }
                k += 1;
            }
            comps.push(c);
        }
        comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let info: Vec<bool> = comps.iter().map(|c| self.supported(c)).collect();
        if comps.len() == 1 && info[0] == was_fixed {
            self.land_leaves(&comps[0]);
            return;
        }
        self.wake_near_body(h);
        self.touch_body(h);
        let src = self.phys.bodies.get(h).unwrap();
        let (pose, lin, ang, com) = (*src.position(), src.linvel(), src.angvel(), src.center_of_mass());
        let mut reused = false;
        for (n, (c, fixed)) in comps.into_iter().zip(info).enumerate() {
            if !fixed {
                c.iter().for_each(|i| self.parts[*i].anchor = false);
                if was_fixed && c.len() >= 10 {
                    self.event("collapse");
                    // 平常先整个歪过去，再一处处散架（见 tear）；被炸的当场散开。树倒下来不散
                    if !self.blast && !c.iter().any(|i| self.pg.lib.get(self.parts[*i].mat).soft) {
                        self.falling.push((c.clone(), self.ticks));
                    }
                    let now = self.blast;
                    for i in c.iter().filter(|_| now) {
                        for (j, _) in self.parts[*i].bonds.clone() {
                            if j < *i && self.parts[j].mix.is_none() && self.rng.f() < 0.85 {
                                self.unbond(*i, j);
                            }
                        }
                    }
                }
            }
            if n == 0 && fixed == was_fixed {
                self.land_leaves(&c);
                let b = self.bodies.get_mut(&h).unwrap();
                (b.parts, b.size) = (c, 0.0);
                reused = true;
                continue;
            }
            let nh = self.new_body(pose, fixed);
            let mc = c.iter().map(|i| (self.pos(*i) * self.parts[*i].mass, self.parts[*i].mass));
            let (sp, sm) = mc.fold((Vec3::ZERO, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            if !fixed && !was_fixed {
                let v = lin + ang.cross(sp / sm.max(1e-6) - com);
                self.phys.bodies[nh].set_linvel(v, true);
                self.phys.bodies[nh].set_angvel(ang, true);
            }
            let soft = |s: &Sim, i: usize| s.pg.lib.get(s.parts[i].mat).soft;
            let trunk = !fixed && self.trunk(&c);
            for i in &c {
                self.parts[*i].body = nh;
                self.collider(*i);
                // 倒下的树由树干着地，枝叶会被压塌，不撑着它
                if trunk && soft(self, *i) {
                    if let Some(k) = self.parts[*i].col.and_then(|k| self.phys.colliders.get_mut(k)) {
                        k.set_collision_groups(groups(G_SOFT, 0));
                    }
                }
            }
            self.phys.bodies[nh].recompute_mass_properties_from_colliders(&self.phys.colliders);
            if let (Some(d), true) = (self.chop, was_fixed && !fixed) {
                let (lo, hi) = c.iter().map(|i| self.part_aabb(*i)).fold((f32::MAX, f32::MIN), |a, b| (a.0.min(b.0.y), a.1.max(b.1.y)));
                if hi - lo > 2.5 {
                    let w = Vec3::Y.cross(vec3(d.x, 0.0, d.z).normalize_or_zero()) * 0.8;
                    let up = sp.y / sm.max(1e-6) - lo;
                    self.phys.bodies[nh].set_angvel(w, true);
                    let b = &mut self.phys.bodies[nh];
                    b.set_linvel(w.cross(Vec3::Y * up), true);
                    // 枝叶兜风，倒得沉稳，落地不弹
                    b.set_angular_damping(1.0);
                    b.set_linear_damping(0.35);
                    for i in &c {
                        if let Some(k) = self.parts[*i].col.and_then(|k| self.phys.colliders.get_mut(k)) {
                            k.set_restitution(0.0);
                            k.set_restitution_combine_rule(CoefficientCombineRule::Min);
                        }
                    }
                }
            }
            if !fixed && was_fixed && c.len() >= 10 {
                self.dirty.insert(nh);
            }
            self.bodies.get_mut(&nh).unwrap().parts = c;
        }
        if !reused {
            self.bodies.remove(&h);
            self.phys.remove_body(h);
            return;
        }
        // 别的都搬走了，剩下的轻了、重心也挪了：马上重新称，不等下一步。转着的时候，新重心本来就有自己的速度
        let b = &mut self.phys.bodies[h];
        b.recompute_mass_properties_from_colliders(&self.phys.colliders);
        if b.is_dynamic() {
            b.set_linvel(lin + ang.cross(b.center_of_mass() - com), true);
        }
    }
    /// 有没有一截像样的树干撑着枝叶
    fn trunk(&self, c: &[usize]) -> bool {
        let (hard, soft) = c.iter().fold((0.0, 0.0), |a, i| {
            let p = &self.parts[*i];
            if self.pg.lib.get(p.mat).soft { (a.0, a.1 + p.mass) } else { (a.0 + p.mass, a.1) }
        });
        hard > soft * 0.1
    }
    /// 倒下的树树干没了，或只剩一小截，枝叶就自己着地，不会穿过地面掉下去
    fn land_leaves(&mut self, c: &[usize]) {
        if self.trunk(c) || c.iter().all(|i| !self.pg.lib.get(self.parts[*i].mat).soft) {
            return;
        }
        for i in c {
            if let Some(k) = self.parts[*i].col.and_then(|k| self.phys.colliders.get_mut(k)) {
                if k.collision_groups().filter.bits() == 0 {
                    k.set_collision_groups(groups(G_SOFT, G_TERRAIN));
                }
            }
        }
        // 树干断开以前枝叶可能陷在地里，托到地面上
        // 刚体自己记的重心这时还算着树干，按剩下的重新算
        let (m, kg) = c.iter().fold((Vec3::ZERO, 0.0), |a, i| (a.0 + self.pos(*i) * self.parts[*i].mass, a.1 + self.parts[*i].mass));
        let (m, h) = (m / kg.max(1e-6), self.parts[c[0]].body);
        let Some(b) = self.phys.bodies.get_mut(h).filter(|b| b.is_dynamic()) else { return };
        if self.field.cell(m.x, m.z).is_some() {
            let up = self.field.ground(m.x, m.z) - m.y;
            if up > 0.0 {
                let to = b.translation() + Vec3::Y * (up + 0.03);
                b.set_translation(to, true);
            }
        }
    }
    /// 把刚体 b 并进 a：两件东西从此是一件。位置不变，动量合在一起
    pub(crate) fn fuse(&mut self, a: RigidBodyHandle, b: RigidBodyHandle) {
        self.hold(None);
        let of = |s: &Sim, h: RigidBodyHandle| {
            let r = &s.phys.bodies[h];
            (*r.position(), r.linvel(), s.bodies[&h].parts.iter().map(|i| s.parts[*i].mass).sum::<f32>())
        };
        let ((pa, va, ma), (pb, vb, mb)) = (of(self, a), of(self, b));
        let ids = self.bodies.remove(&b).map(|b| b.parts).unwrap_or_default();
        for i in &ids {
            let p = &mut self.parts[*i];
            (p.local, p.body) = (pa.inverse() * pb * p.local, a);
            self.collider(*i);
        }
        self.phys.remove_body(b);
        let to = self.bodies.get_mut(&a).unwrap();
        to.parts.extend(ids);
        (to.size, to.slow) = (0.0, 0);
        self.phys.bodies[a].set_linvel((va * ma + vb * mb) / (ma + mb).max(1e-6), true);
        for k in 0..self.joints.len() {
            self.update_joint(k);
        }
    }
    /// 承重判断：重心必须落在着地支点围成的范围里
    fn supported(&self, c: &[usize]) -> bool {
        let mut pts: Vec<Vec2> = vec![];
        for i in c.iter().filter(|i| self.parts[**i].anchor) {
            let (a, b) = self.part_aabb(*i);
            let e = 0.06;
            for (x, z) in [(a.x - e, a.z - e), (b.x + e, a.z - e), (a.x - e, b.z + e), (b.x + e, b.z + e)] {
                pts.push(vec2(x, z));
            }
        }
        if pts.is_empty() {
            return false;
        }
        let (s, m) = c.iter().fold((Vec3::ZERO, 0.0), |a, i| {
            let p = &self.parts[*i];
            (a.0 + self.pos(*i) * p.mass, a.1 + p.mass)
        });
        let g = vec2(s.x, s.z) / m.max(1e-6);
        // 凸包内判定：不存在把重心和所有支点分开的方向
        (0..48).all(|k| {
            let a = std::f32::consts::TAU * k as f32 / 48.0;
            let d = vec2(a.cos(), a.sin());
            pts.iter().any(|p| (*p - g).dot(d) >= 0.0)
        })
    }
    /// 通知寻路这一带变了
    pub(super) fn touch_body(&mut self, h: RigidBodyHandle) {
        let t = self.settled();
        let Some(b) = self.phys.bodies.get(h) else { return };
        for c in b.colliders() {
            let a = self.phys.colliders[*c].compute_aabb();
            self.nav.touch(a.mins, a.maxs, t);
        }
    }
    fn wake_near_body(&mut self, h: RigidBodyHandle) {
        let Some(b) = self.phys.bodies.get(h) else { return };
        let mut bb: Option<rapier3d::parry::bounding_volume::Aabb> = None;
        for c in b.colliders() {
            let a = self.phys.colliders[*c].compute_aabb();
            use rapier3d::parry::bounding_volume::BoundingVolume;
            bb = Some(bb.map_or(a, |x| x.merged(&a)));
        }
        if let Some(a) = bb {
            self.wake_box(a.mins - Vec3::splat(0.1), a.maxs + Vec3::splat(0.1));
        }
    }
    pub(crate) fn wake_box(&mut self, a: Vec3, b: Vec3) {
        for i in self.near(a, b) {
            let h = self.parts[i].body;
            if let Some(b) = self.phys.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }
    fn update_joint(&mut self, k: usize) {
        let j = &self.joints[k];
        let (a, b) = (&self.parts[j.a], &self.parts[j.b]);
        let valid = j.handle.and_then(|h| self.phys.impulse_joints.get(h));
        let powered = matches!(j.kind, JointKind::Hinge { powered: Some(_), .. })
            && [j.a, j.b].iter().any(|i| self.siblings(*i).iter().any(|p| self.parts[*p].power > 0.0));
        if a.alive
            && b.alive
            && a.body != b.body
            && valid.is_some_and(|v| v.body1() == a.body && v.body2() == b.body)
            && powered == j.on
        {
            return;
        }
        if let Some(h) = j.handle {
            self.phys.remove_impulse_joint(h);
        }
        let j = &self.joints[k];
        if !a_alive(&self.parts, j) || self.parts[j.a].body == self.parts[j.b].body {
            self.joints[k].handle = None;
            return;
        }
        let (a, b) = (&self.parts[j.a], &self.parts[j.b]);
        let (p1, p2) = (a.local.transform_point(j.la), b.local.transform_point(j.lb));
        let data: GenericJoint = match &j.kind {
            JointKind::Ball => SphericalJointBuilder::new().local_anchor1(p1).local_anchor2(p2).into(),
            JointKind::Hinge { min, max, powered: tgt, .. } => {
                // 两个局部坐标系：x 轴沿铰链轴，并在初始姿态下重合，这样角度 0 就是摆放时的角度
                let (x1, x2) = (a.local.rotation * j.xa, b.local.rotation * j.xb);
                let q1 = Quat::from_rotation_arc(Vec3::X, x1);
                let rel = a.local.rotation * j.ra * b.local.rotation.inverse();
                let q2 = rel.inverse() * q1;
                debug_assert!((q2 * Vec3::X - x2).length() < 0.05);
                // 转得了整圈的是轮子，不设限位：限位按半角的正弦算，超过一圈就乱了，会把轮子卡住
                let free = max - min >= std::f32::consts::TAU;
                let hinge = RevoluteJointBuilder::new(Vec3::X);
                let mut r: GenericJoint = if free { hinge } else { hinge.limits([*min, *max]) }.into();
                r.local_frame1 = Pose::from_parts(p1, q1);
                r.local_frame2 = Pose::from_parts(p2, q2);
                if let (true, Some(t)) = (powered, tgt) {
                    r.set_motor_position(JointAxis::AngX, *t, 30.0, 12.0);
                } else {
                    r.set_motor_velocity(JointAxis::AngX, 0.0, 0.4);
                }
                r
            }
        };
        let mut data = data;
        data.contacts_enabled = false;
        let h = self.phys.insert_impulse_joint(self.parts[j.a].body, self.parts[j.b].body, data);
        self.joints[k].handle = Some(h);
        self.joints[k].on = powered;
        if powered {
            self.event("powered");
        }
    }
}
