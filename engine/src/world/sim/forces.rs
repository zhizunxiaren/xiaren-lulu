//! 受力：撞击、浮力和爆炸。
use super::*;
use crate::world::signs::{Rub, Strike};

/// 一个人多重（公斤）
pub(crate) const BODY: f32 = 70.0;

/// 耐久按这么重封顶（公斤，见 `hp`）；更重的石头要按比例多撞才裂
const SOLID_KG: f32 = 40.0;

/// 量撞上来多快时留的余量（米每秒）：一步里重力添的那点
const SLACK: f32 = 0.15;
/// 放热 e（kJ）的爆炸波及多远（米）
pub(crate) fn blast_reach(e: f32) -> f32 {
    2.2 * (e / 1000.0).max(0.02).cbrt()
}

impl Sim {
    pub(super) fn impacts(&mut self) {
        let mut hits = vec![];
        let mut strikes = squeeze::Strikes::default();
        let mut rubs: Vec<Rub> = vec![];
        let mut weights = vec![squeeze::UNSEEN; self.parts.len()];
        let mut bumps = vec![];
        let mut knocks: Vec<(RigidBodyHandle, Vec3, f32, Vec3)> = vec![];
        for c in self.phys.contact_pairs() {
            let j = c.total_impulse_magnitude();
            if j <= 0.0 {
                continue;
            }
            let id = |h: ColliderHandle| {
                self.phys.colliders.get(h).filter(|c| c.user_data < NOT_PART).map(|c| c.user_data as usize)
            };
            let (a, b) = (id(c.collider1), id(c.collider2));
            let light = j < 2.0;
            if !self.press(&mut weights, [a, b], j) && light {
                continue;
            }
            let inv = |i: Option<usize>| match i {
                Some(i) if !self.is_fixed(i) => 1.0 / self.phys.bodies[self.parts[i].body].mass().max(0.01),
                _ => 0.0,
            };
            // 都睡着了，留着的是睡前那一步的受力，不能反复算作撞击
            let still = |i: Option<usize>| i.is_none_or(|i| self.asleep(i));
            let w = inv(a) + inv(b);
            if w <= 0.0 || still(a) && still(b) {
                continue;
            }
            let spot = c.find_deepest_contact().and_then(|(m, p)| Some((m.data.normal, self.phys.colliders.get(c.collider1)?.position().transform_point(p.local_p1), m.data.restitution)));
            // 碰到的那一点朝对方压过去有多快。滚着、蹭着的再快，也不等于撞得重
            let toward = |i: Option<usize>| {
                let (Some(i), Some((n, at, _))) = (i, spot) else { return 0.0 };
                self.pace.get(&self.parts[i].body).map_or(0.0, |p| (p.0 + p.1.cross(at - self.phys.bodies[self.parts[i].body].center_of_mass())).dot(n))
            };
            if let Some((n, at, bounce)) = spot {
                let mats = [a, b].map(|i| i.map(|i| self.parts[i].mat));
                let (hit, on) = ((toward(a) - toward(b)).abs(), |i: Option<usize>| {
                    let b = i.and_then(|i| self.phys.bodies.get(self.parts[i].body))?;
                    Some((b.linvel(), b.linvel() + b.angvel().cross(at - b.center_of_mass())))
                });
                if hit > 0.3 {
                    let one = Strike { at, parts: [a, b], mats, speed: hit, kg: 1.0 / w, e: hit * hit * 0.5 / w };
                    strikes.add(one, n, bounce, light);
                } else if !light {
                    let (p, q) = (on(a).unwrap_or_default(), on(b).unwrap_or_default());
                    let flat = |v: Vec3| (v - n * v.dot(n)).length();
                    let (slide, roll) = (flat(p.1 - q.1), flat(p.0 - q.0));
                    if slide.max(roll) > 0.08 {
                        let (id, load) = (Rub::pair(a, b), j / DT);
                        match rubs.iter_mut().find(|r| r.id == id) {
                            Some(r) => {
                                r.load += load;
                                r.at += (at - r.at) * (load / r.load);
                            }
                            None => rubs.push(Rub { id, at, parts: [a, b], mats, slide, roll, load }),
                        }
                    }
                }
            }
            if light {
                continue;
            }
            // 贴地的东西被人踩着，体重直接传到地上：那是压，不是撞。架空的板另算，压弯了会断
            let j = match (a, b) {
                (Some(i), None) | (None, Some(i)) => j - self.trod.iter().filter(|t| t.0 == self.parts[i].body).map(|t| t.1).sum::<f32>(),
                _ => j,
            }
            .max(0.0);
            // 冲量折算成撞击能量；静置的重力冲量对应的能量极小
            let e = j * j * w * 0.5;
            // 几块石头卡在一起互相顶着时冲量极大，却几乎没动。石头耐压，只怕撞：能量不超过撞上来之前的动能。
            // 木板压弯了会断，照旧按冲量算
            let near = (toward(a) - toward(b)).abs();
            let v = near + SLACK;
            // 端在手里的，碰上了手会让一让：蹭一下不算什么，跑着撞上去才算
            let hand = !self.wielded && self.held.is_some_and(|h| [a, b].iter().flatten().any(|i| self.parts[*i].body == h));
            let blow = e.min(if hand { near.powi(2) * 0.25 / w } else { v * v / w });
            if e < 1.5 {
                continue;
            }
            // 贴着地滑、稳稳搁着的没朝对方压过去，留的余量不能当成撞：不然推着走的坛子一步步磨碎了底。撞得越慢余量越小
            let blow = blow * if spot.is_some() { ((near + SLACK * (near / SLACK / 2.0).min(1.0).powi(2)) / v).powi(2) } else { 1.0 };
            let i = a.or(b).unwrap();
            for h in [c.collider1, c.collider2] {
                let u = self.phys.colliders.get(h).map_or(0, |c| c.user_data);
                if u >= AGENT && u < u128::MAX {
                    bumps.push(((u - AGENT) as usize, e));
                }
            }
            let at = spot.map_or(self.pos(i), |s| s.1);
            // 朝着人飞过来、砸在人身上的；人自己撞上去、推着走的不算
            let man = [c.collider1, c.collider2].into_iter().filter_map(|h| self.phys.colliders.get(h)).find(|c| c.user_data >= NOT_PART && c.collision_groups().memberships.bits() & G_PLAYER != 0);
            if let (Some(m), Some((v, _))) = (man, self.pace.get(&self.parts[i].body)) {
                let mid = m.translation();
                let to = (vec3(mid.x, at.y.clamp(mid.y - 0.5, mid.y + 0.5), mid.z) - at).normalize_or_zero();
                let (v, kg) = (v.dot(to), self.body_mass(i));
                if v > 1.0 {
                    let e = 0.5 * v * v * kg * BODY / (kg + BODY);
                    match knocks.iter_mut().find(|k| k.0 == self.parts[i].body && k.1.distance(mid) < 0.01) {
                        Some(k) => k.2 = k.2.max(e),
                        None => knocks.push((self.parts[i].body, mid, e, to * (v * kg / (kg + BODY)))),
                    }
                }
            }
            hits.push((a, b, e, blow, at, spot.map_or(Vec3::Y, |s| s.0)));
        }
        self.trod.clear();
        self.bumps.extend(bumps);
        self.signs.rubs = rubs;
        for (_, at, e, push) in knocks {
            self.knock(at, e, push);
        }
        for (a, b, e, blow, at, n) in hits {
            // 抡着的工具打下去的力气由 strike 算过了，不再算一遍；刚摆好的东西头一会儿不算
            let safe = |s: &Sim, i: usize| {
                let e = &s.ents[s.parts[i].ent];
                s.wielded && Some(s.parts[i].body) == s.held || e.src.is_some() && s.ticks < e.born + 40
            };
            if let Some(i) = a.or(b) {
                if e > 4.0 {
                    let mat = self.parts[i].mat;
                    self.fx.push(Fx::Hit { p: at, mat, e });
                }
            }
            let shares = self.clash(a, b);
            for (i, share) in [(a, shares.0), (b, shares.1)] {
                let Some(i) = i.filter(|i| !safe(self, *i)) else { continue };
                let brittle = matches!(self.lib().get(self.parts[i].mat).brk, Break::Crumble | Break::Shatter);
                // 撞裂石头要看每公斤摊到多少：几吨的大石头晃一下、磕一下裂不了
                // 刚放下的和石头挤在一起，被顶开的那一下不算撞
                let put = self.let_go.is_some_and(|(b, at)| b == self.parts[i].body && self.ticks < at + 30);
                // 还卡在一起互相顶着，就接着不算
                if put && e > blow * 3.0 {
                    self.let_go = Some((self.parts[i].body, self.ticks));
                }
                // 竖着的柱子顺着木头受压，稳稳压着的重量压不坏它，只怕撞；横着的梁和板压弯了才会断
                let e = if brittle { blow * (SOLID_KG / self.parts[i].mass).min(1.0) } else if self.end_on(i, n) { blow } else if put { e.min(blow * 3.0) } else { e };
                self.damage(i, e * share, at);
            }
        }
        self.compress(self.loads(weights), strikes);
    }
    /// 力是不是顺着这件东西最长的方向压过来：两头顶着的柱子
    fn end_on(&self, i: usize, n: Vec3) -> bool {
        let s = crate::content::geom::half_extents(&self.parts[i].geo, self.parts[i].size);
        let k = s.max_position();
        let axis = [Vec3::X, Vec3::Y, Vec3::Z][k];
        let thick = s[(k + 1) % 3].max(s[(k + 2) % 3]);
        s[k] > thick * 3.0 && (self.pose(i).rotation * axis).dot(n).abs() > 0.9
    }
    /// 是不是立在那里，正撑着比自己重得多的东西
    pub(super) fn props(&self, i: usize) -> bool {
        let Some(h) = self.parts[i].col else { return false };
        // 飞着、滚着的撞到头上不算撑着
        if self.pace.get(&self.parts[i].body).is_some_and(|v| v.0.length() > 0.5) {
            return false;
        }
        let held = self.phys.contact_pairs_with(h).filter(|c| c.find_deepest_contact().is_some_and(|(m, _)| self.end_on(i, m.data.normal)));
        // 上下两头各压一遍，取重的那头
        held.map(|c| c.total_impulse_magnitude()).fold(0.0, f32::max) / DT > self.parts[i].mass * 9.81 * 3.0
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
                    if f <= 0.0 || self.field.depth(cell) < 0.1 || self.field.holds(cell) && c.y > lv {
                        continue;
                    }
                    let rho = self.field.main_liquid(cell).map_or(1000.0, |m| lib.get(m).density);
                    let part = 1.0 / n as f32;
                    let mut v = p.vol * p.scale.powi(3) * f * part;
                    if lib.get(p.mat).soft {
                        // 叶丛里大半是空隙
                        v = v.min(p.mass * part * f / 600.0);
                    }
                    if lib.get(p.mat).open() {
                        // 孔里灌进去的水托不起它
                        v = (v - p.wet * part / rho).max(0.0);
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
    /// 让碎块安静下来：几乎不动的小块多加一点阻力，免得一堆东西互相挤着抖，谁也睡不着；
    /// 被重物压进地里的小块立刻顶回地面
    pub(super) fn calm(&mut self) {
        for (h, b) in &mut self.bodies {
            if b.fixed || Some(*h) == self.held {
                continue;
            }
            let Some(rb) = self.phys.bodies.get_mut(*h) else { continue };
            // 填土埋住的，留在下面
            if !rb.is_enabled() {
                continue;
            }
            if rb.is_sleeping() {
                // 记住它睡前就晃个不停，被邻居吵醒时不用再等一遍
                (b.slow, b.stay, b.calm) = (0, 0, b.calm || b.stay > 240);
                continue;
            }
            if b.size == 0.0 {
                let c = rb.center_of_mass();
                b.size = b.parts.iter().map(|i| {
                    let p = &self.parts[*i];
                    (*rb.position() * p.local).translation.distance(c) + geom::half_extents(&p.geo, p.size * p.scale).length()
                }).fold(0.01, f32::max);
            }
            let (c, v, w) = (rb.center_of_mass(), rb.linvel(), rb.angvel());
            if b.size < 0.7 && self.field.cell(c.x, c.z).is_some() {
                let up = self.field.ground(c.x, c.z) - c.y;
                if up > 0.02 {
                    let at = rb.translation() + Vec3::Y * (up + 0.03);
                    rb.set_translation(at, true);
                    rb.set_linvel(vec3(v.x * 0.5, v.y.max(0.0), v.z * 0.5), true);
                    continue;
                }
            }
            // 高的、长的东西开始歪的时候也很慢，不能拦着它倒
            let afloat = b.parts.iter().any(|i| self.parts[*i].float > 0.0);
            // 冰是滑的，慢慢滑也是真在滑，靠它自己的摩擦停下
            let slides = b.parts.iter().all(|i| self.pg.lib.get(self.parts[*i].mat).friction < 0.2);
            let still = v.length() + w.length() * b.size.min(1.0) < if slides { 0.03 } else { 0.35 };
            b.slow = if still && !afloat { b.slow.saturating_add(1) } else { 0 };
            let hinged = self.phys.impulse_joints.attached_joints(*h).next().is_some();
            // 挤在碎堆里原地晃的，每一秒看一次挪了多远，连着两秒几乎没挪窝就让它停
            b.stay = b.stay.saturating_add(1);
            if afloat || hinged || c.distance(b.spot) > if b.calm || b.stay % 60 == 0 { 0.12 } else { 0.4 } {
                (b.spot, b.stay, b.calm) = (c, 0, false);
            } else if b.stay % 60 == 0 {
                b.spot = c;
            }
            let small = b.size < 1.6 || b.parts.iter().all(|i| self.parts[*i].level > 0);
            // 平地上慢慢滚的有滚动阻力，不会没完没了地滚；稍有坡度重力就压过它
            // 被绳子拽着的不算自己在滚
            let towed = std::mem::take(&mut b.towed);
            if !towed && !slides && !afloat && !hinged && b.size < 1.6 && v.length() < 0.9 && v.y.abs() < 0.04 {
                rb.set_linvel(v * 0.985, false);
                rb.set_angvel(w * 0.985, false);
            }
            // 小块抖得很轻就算停了；大件要慢慢倒，门槛低一些；一直原地晃的不许吵醒整堆
            let calm = match b.size {
                _ if small && (b.calm || b.stay > 240) => 9.0,
                r if r < 1.6 => 0.2,
                _ => 0.06,
            };
            // 被大石头压在缝里的会一直颤，动静再大也不许吵醒整堆。
            // 碰一下这个设置物理引擎就当它醒着，所以变了才改
            if rb.activation().normalized_linear_threshold != calm {
                rb.activation_mut().normalized_linear_threshold = calm;
            }
            // 五秒还停不下来的小碎块是被几块大石头死死夹着，松开它，让它落到缝底
            if b.stay > 300 && !still && b.size < 1.2 && b.parts.iter().all(|i| self.parts[*i].level > 0) {
                for c in rb.colliders() {
                    if let Some(c) = self.phys.colliders.get_mut(*c) {
                        c.set_collision_groups(groups(G_CRUMB, G_TERRAIN | G_PLAYER));
                    }
                }
                b.stay = 0;
            }
            let (v, w) = (rb.linvel(), rb.angvel());
            if small && v.y > -0.2 && (b.slow > 12 || b.stay > 120) {
                let k = if b.slow > 60 || b.stay > 120 { 0.6 } else { 0.85 };
                rb.set_linvel(v * k, false);
                rb.set_angvel(w * k, false);
            }
        }
    }
    /// 有绳子正拽着它：重新数它静了多久
    pub(crate) fn tugged(&mut self, i: usize) {
        if let Some(b) = self.bodies.get_mut(&self.parts[i].body) {
            (b.slow, b.stay, b.towed) = (0, 0, true);
        }
    }
    /// 倒着的结构先整个歪过去，再一处处散架
    pub(super) fn tear(&mut self) {
        let now = self.ticks;
        // 铁和铁焊在一起的，歪倒了也不散
        let metal = |s: &Self, i: usize| s.pg.lib.get(s.parts[i].mat).brk == Break::Ductile;
        for (ids, from) in std::mem::take(&mut self.falling) {
            // 读档以后步数从头数，起点可能在“零步以前”
            let age = now.wrapping_sub(from);
            if age >= 24 && age % 8 == 0 {
                for i in &ids {
                    for (j, _) in self.parts[*i].bonds.clone() {
                        if self.parts[*i].alive && j < *i && self.parts[j].mix.is_none() && !(metal(self, *i) && metal(self, j)) && self.rng.f() < 0.17 {
                            self.unbond(*i, j);
                        }
                    }
                }
            }
            if age < 112 {
                self.falling.push((ids, from));
            }
        }
    }
    /// 这些部件是不是正在塌，塌了多少步
    pub(crate) fn fallen(&self, ids: &[usize]) -> Option<u32> {
        let f = self.falling.iter().find(|f| f.0.iter().any(|i| ids.contains(i)))?;
        Some(self.ticks.wrapping_sub(f.1) as u32)
    }
    /// 收起来或存档时塌到一半的，接着塌
    pub(crate) fn fall_on(&mut self, ids: Vec<usize>, age: u32) {
        self.falling.push((ids, self.ticks.wrapping_sub(age as u64)));
    }
    /// 上一步没来得及碎的接着碎
    pub(super) fn crack_on(&mut self) {
        self.cracks = 0;
        for (i, at) in std::mem::take(&mut self.cracking) {
            // 等的时候已经躺稳了，就只裂不碎，不再吵醒整堆
            if self.asleep(i) && !self.is_fixed(i) {
                self.parts[i].hp = self.parts[i].hp0 * 0.5;
            } else {
                self.shatter(i, at);
            }
        }
    }
    /// 睡着的，或者本来就不动的
    fn asleep(&self, i: usize) -> bool {
        self.phys.bodies.get(self.parts[i].body).is_some_and(|b| b.is_fixed() || b.is_sleeping())
    }
    /// 每步最多碎这么多件，剩下的等下一步
    pub(super) fn shatter(&mut self, i: usize, at: Vec3) {
        if self.cracks < 10 {
            self.cracks += 1;
            self.fracture(i, at);
        } else if !self.cracking.iter().any(|c| c.0 == i) {
            self.cracking.push((i, at));
        }
    }
    // ───────────── 爆炸 ─────────────
    pub(crate) fn explode_pending(&mut self) {
        for (p, e) in std::mem::take(&mut self.pending) {
            self.explode(p, e);
        }
        for (p, e) in std::mem::take(&mut self.puffs) {
            self.push_out(p, e, false, false);
        }
    }
    /// 早就炸过的：东西可能刚放出来，碰撞查询里还没有；人不在场，不会被震到
    pub(crate) fn explode_late(&mut self, at: Vec3, e: f32) {
        self.push_out(at, e, true, true);
        while !self.cracking.is_empty() {
            self.crack_on();
        }
        self.rebuild();
    }
    /// 下一步里炸：两步之间叫它的话要用这个，人才挨得到冲击
    pub fn explode_next(&mut self, at: Vec3, e: f32) {
        self.pending.push((at, e));
    }
    /// e 为真实放热（kJ）；作用半径按立方根压缩到适合游戏的尺度
    pub fn explode(&mut self, at: Vec3, e: f32) {
        self.push_out(at, e, true, false)
    }
    /// digs：会不会在地上炸出坑；late：早就炸过的，见 explode_late
    fn push_out(&mut self, at: Vec3, e: f32, digs: bool, late: bool) {
        let r = blast_reach(e);
        let k = r / 2.2;
        self.fx.push(Fx::Boom { p: at, r });
        self.event("boom");
        self.soft_blast(at, r);
        if !late {
            self.note_blast(at, r, k);
        }
        let around = |s: &Sim| {
            let (a, b) = (at - Vec3::splat(r), at + Vec3::splat(r));
            if late { s.close(a, b) } else { s.near(a, b) }
        };
        let list = around(self);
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
        self.blast = true;
        self.rebuild();
        self.blast = false;
        for i in around(self) {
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
        // 闷闷一推的气爆掀不动地皮，也掀不起粉堆
        if digs && !late {
            self.whip_up(at, r);
        }
        // 贴着地面炸会留下坑
        let depth = r - (at.y - self.ground(at.x, at.z)).max(0.0) * 1.5;
        if digs && depth > 0.8 {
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
