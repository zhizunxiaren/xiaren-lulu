//! 受力：撞击、浮力和爆炸。
use super::*;

impl Sim {
    pub(super) fn impacts(&mut self) {
        let mut hits = vec![];
        let mut bumps = vec![];
        for c in self.phys.contact_pairs() {
            let j = c.total_impulse_magnitude();
            if j < 2.0 {
                continue;
            }
            let id = |h: ColliderHandle| {
                self.phys.colliders.get(h).filter(|c| c.user_data < NOT_PART).map(|c| c.user_data as usize)
            };
            let (a, b) = (id(c.collider1), id(c.collider2));
            let inv = |i: Option<usize>| match i {
                Some(i) if !self.is_fixed(i) => 1.0 / self.phys.bodies[self.parts[i].body].mass().max(0.01),
                _ => 0.0,
            };
            let w = inv(a) + inv(b);
            if w <= 0.0 {
                continue;
            }
            // 冲量折算成撞击能量；静置的重力冲量对应的能量极小
            let e = j * j * w * 0.5;
            if e < 1.5 {
                continue;
            }
            let i = a.or(b).unwrap();
            for h in [c.collider1, c.collider2] {
                let u = self.phys.colliders.get(h).map_or(0, |c| c.user_data);
                if u >= AGENT && u < u128::MAX {
                    bumps.push(((u - AGENT) as usize, e));
                }
            }
            let at = c
                .find_deepest_contact()
                .and_then(|(_, p)| {
                    self.phys.colliders.get(c.collider1).map(|k| k.position().transform_point(p.local_p1))
                })
                .unwrap_or(self.pos(i));
            hits.push((a, b, e, at));
        }
        self.bumps.extend(bumps);
        for (a, b, e, at) in hits {
            let careful = [a, b].iter().flatten().any(|i| Some(self.parts[*i].body) == self.held);
            // 手里的东西顶着墙推，不能一直积累伤害
            let e = if careful { (e * 0.12).min(100.0) } else { e };
            let safe = |s: &Sim, i: usize| {
                let e = &s.ents[s.parts[i].ent];
                Some(s.parts[i].body) == s.held || e.src.is_some() && s.ticks < e.born + 40
            };
            if let Some(i) = a.or(b) {
                if e > 4.0 {
                    let mat = self.parts[i].mat;
                    self.fx.push(Fx::Hit { p: at, mat, e });
                }
            }
            // 软的一方吸收更多能量
            let tough = |s: &Sim, i: Option<usize>| i.map_or(60.0, |i| s.lib().get(s.parts[i].mat).tough);
            let (ta, tb) = (tough(self, a), tough(self, b));
            if let Some(i) = a.filter(|i| !safe(self, *i)) {
                self.damage(i, e * tb / (ta + tb), at);
            }
            if let Some(i) = b.filter(|i| !safe(self, *i)) {
                self.damage(i, e * ta / (ta + tb), at);
            }
        }
    }
    pub(super) fn buoyancy(&mut self) {
        let lib = &self.pg.lib;
        let mut splash = vec![];
        for (h, b) in &self.bodies {
            if b.fixed {
                continue;
            }
            let Some(rb) = self.phys.bodies.get_mut(*h) else { continue };
            if rb.is_sleeping() && self.ticks % 30 != 0 {
                continue;
            }
            rb.reset_forces(false);
            rb.reset_torques(false);
            let (pose, com) = (*rb.position(), rb.center_of_mass());
            let mut any = false;
            for i in &b.parts {
                let p = &mut self.parts[*i];
                let w = pose * p.local;
                let he = geom::half_extents(&p.geo, p.size * p.scale);
                // 长条分成几段各算各的，这样斜插进水里的木头会自己放平
                let a = (0..3).max_by(|a, b| he[*a].total_cmp(&he[*b])).unwrap();
                let n = if he[a] > 0.6 && he[a] > 1.5 * (he.x + he.y + he.z - he[a]) { 5 } else { 1 };
                let mut seg = he;
                seg[a] /= n as f32;
                let mut wet = 0.0;
                for k in 0..n {
                    let c = w.translation + w.rotation * (Vec3::AXES[a] * seg[a] * (2 * k + 1 - n) as f32);
                    let Some((lv, cell)) = self.field.level(c.x, c.z) else { continue };
                    let (lo, hi) = aabb(c, w.rotation, seg);
                    let f = ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.0, 1.0);
                    if f <= 0.0 || self.field.depth(cell) < 0.1 || self.field.ice[cell] > ICE_HOLD && c.y > lv {
                        continue;
                    }
                    let rho = self.field.main_liquid(cell).map_or(1000.0, |m| lib.get(m).density);
                    let part = 1.0 / n as f32;
                    let mut v = p.vol * p.scale.powi(3) * f * part;
                    if lib.get(p.mat).soft {
                        // 叶丛里大半是空隙
                        v = v.min(p.mass * part * f / 600.0);
                    }
                    let vel = rb.linvel() + rb.angvel().cross(c - com);
                    if p.float == 0.0 && vel.y < -1.5 {
                        splash.push(Fx::Splash { p: vec3(c.x, lv, c.z), v: -vel.y * (p.mass * part).sqrt() });
                    }
                    let m = rho * v;
                    // 阻力按排开的水量取，避免轻物抖动
                    let drag = vel * -(m * 1.6 + p.mass * 0.6 * f * part) - vel * vel.length() * p.area * f * part * 60.0;
                    let cap = p.mass * part * vel.length() / DT * 0.35;
                    let drag = drag.clamp_length_max(cap.max(1e-4));
                    rb.add_force_at_point(vec3(0.0, m * 9.81, 0.0) + drag, c, true);
                    wet += f * part;
                }
                p.float = wet;
                if wet <= 0.0 {
                    continue;
                }
                any = true;
            }
            if any {
                let av = rb.angvel() * 0.985;
                rb.set_angvel(av, false);
                let mass = rb.mass();
                let sub: f32 = b.parts.iter().map(|i| self.parts[*i].float * self.parts[*i].mass).sum();
                if sub / mass.max(0.01) < 0.97 && sub > 0.0 && rb.linvel().length() < 0.8 && mass > 1.0 {
                    let p0 = b.parts[0];
                    self.parts[p0].age += DT;
                    if self.parts[p0].age > 0.8 {
                        self.happened.insert("float".into());
                    }
                }
            }
        }
        self.fx.extend(splash);
    }
    // ───────────── 爆炸 ─────────────
    pub(super) fn explode_pending(&mut self) {
        for (p, e) in std::mem::take(&mut self.pending) {
            self.explode(p, e);
        }
    }
    /// e 为真实放热（kJ）；作用半径按立方根压缩到适合游戏的尺度
    pub fn explode(&mut self, at: Vec3, e: f32) {
        let k = (e / 1000.0).max(0.02).cbrt();
        let r = 2.2 * k;
        self.fx.push(Fx::Boom { p: at, r });
        self.event("boom");
        let list = self.near(at - Vec3::splat(r), at + Vec3::splat(r));
        let force = |s: &Sim, i: usize| {
            let d = (s.pos(i) - at).length();
            let f = (1.0 - d / r).max(0.0);
            f * f * (s.parts[i].area * 0.4).min(1.5)
        };
        for i in &list {
            let f = force(self, *i);
            self.heat_part(*i, f * 900.0);
            self.damage(*i, f * 5200.0 * k / 4.0, at);
        }
        self.rebuild();
        for i in self.near(at - Vec3::splat(r), at + Vec3::splat(r)) {
            if self.is_fixed(i) {
                continue;
            }
            let f = force(self, i);
            let d = (self.pos(i) - at).normalize_or(Vec3::Y);
            let j = (d + Vec3::Y * 0.45) * f * 230.0 * k;
            let p = self.pos(i);
            let b = &mut self.phys.bodies[self.parts[i].body];
            b.apply_impulse_at_point(j, p, true);
            let v = b.linvel().clamp_length_max(24.0);
            b.set_linvel(v, true);
            let w = b.angvel().clamp_length_max(12.0);
            b.set_angvel(w, true);
        }
        // 贴着地面炸会留下坑
        let depth = r - (at.y - self.field.ground(at.x, at.z)).max(0.0) * 1.5;
        if depth > 0.8 {
            self.reshape(at, depth * 0.55, -depth * 0.16);
        }
        for i in self.field.around(vec2(at.x, at.z), r) {
            self.field.wake(i);
            let q = self.field.pos(i);
            let d = vec3(q.x, self.field.h[i], q.y).distance(at) / r;
            if d < 0.7 {
                self.field.soot[i] = self.field.soot[i].max(1.0 - d);
                self.field.grass[i] *= d;
                self.field.ice[i] = 0.0;
                self.field.t[i] += 120.0 * (0.7 - d);
            }
            if d < 0.9 && self.rng.f() < 0.10 {
                self.field.ignite(i);
            }
        }
    }
}
