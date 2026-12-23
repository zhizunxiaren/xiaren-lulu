//! 化学：传热、燃烧、相变、反应、气体和电。
//! 原则：质量和热量守恒；化学过程的时间整体加快 `SPEED` 倍，这是唯一的“游戏化”倍率。
use crate::world::field::*;
use crate::base::math::*;
use crate::content::matter::*;
use crate::world::sim::*;

pub const SPEED: f32 = 8.0;

fn radiate(t: f32, air: f32) -> f32 {
    // 对流 + 辐射散热 kW/m²
    let k = |t: f32| (t + 273.0).max(0.0).powi(4);
    0.02 * (t - air) + 5.67e-11 * 0.9 * (k(t) - k(air))
}

impl Sim {
    /// 参与换热的热容 kJ/K：热量只来得及进入表层，金属则整体升温
    fn capacity(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let lib = self.lib();
        if let Some(x) = &p.mix {
            return x.items.iter().map(|(m, k)| k * lib.get(*m).cp).sum::<f32>().max(0.05);
        }
        let m = lib.get(p.mat);
        let skin = match m.look {
            3 | 9 => 0.3,
            5 | 6 => 0.004, // 草叶和布又薄又松
            _ => 0.015,
        };
        let kg = p.mass.min(p.area * p.scale * p.scale * skin * m.density).max(0.02);
        kg * m.cp + p.wet * 4.18
    }
    /// 给部件加热 q（kJ，可为负）。先蒸发水分，再熔化，剩余的才升温
    pub fn heat_part(&mut self, i: usize, q: f32) {
        if !self.parts[i].alive || q == 0.0 {
            return;
        }
        let c = self.capacity(i);
        let m = self.pg.lib.get(self.parts[i].mat).clone();
        let is_mix = self.parts[i].mix.is_some();
        let p = &mut self.parts[i];
        let mut t = p.t + q / c;
        if p.wet > 0.0 && t > 100.0 {
            let x = ((t - 100.0) * c / 2257.0).min(p.wet);
            p.wet -= x;
            t -= x * 2257.0 / c;
            let dry = p.wet <= 1e-4 && p.mass > 0.5;
            let at = self.pos(i);
            if self.rng.f() < 0.3 {
                self.fx.push(Fx::Steam { p: at, kg: x });
            }
            if dry {
                self.parts[i].wet = 0.0;
                if self.lib().get(self.parts[i].mat).name == "wood" {
                    self.event("dried");
                }
            }
        }
        if let (Some(to), false) = (m.melts, is_mix) {
            if t > m.melt {
                let x = ((t - m.melt) * c / m.latent).min(self.parts[i].mass);
                t = m.melt;
                self.parts[i].mass -= x;
                let at = self.part_aabb(i);
                let at = vec3((at.0.x + at.1.x) / 2.0, at.0.y, (at.0.z + at.1.z) / 2.0);
                self.emit(to, x, at, m.melt + 5.0);
                self.shrunk(i);
            }
        }
        self.parts[i].t = t.clamp(-120.0, 3000.0);
    }
    fn shrunk(&mut self, i: usize) {
        if self.parts[i].alive {
            if self.parts[i].mass < self.parts[i].mass0 * 0.06 {
                self.remove(i);
            } else {
                self.resize(i);
                // 焊点最先被蚀穿，少了三成就撑不住了
                let p = &self.parts[i];
                if p.mass < p.mass0 * 0.7 && !p.bonds.is_empty() && p.mix.is_none() {
                    for j in p.bonds.iter().map(|b| b.0).collect::<Vec<_>>() {
                        self.unbond(i, j);
                    }
                }
            }
        }
    }
    /// 把反应产物放回世界：气体成云，液体落到地表，固体成块
    pub fn emit(&mut self, m: MatId, kg: f32, at: Vec3, t: f32) {
        if kg <= 0.0 {
            return;
        }
        let phase = self.lib().get(m).phase;
        match phase {
            Phase::Gas => {
                let near = self.clouds.iter().position(|c| c.mat == m && c.p.distance(at) < 0.8 && c.age < 1.5);
                match near {
                    Some(k) => {
                        let c = &mut self.clouds[k];
                        c.t = (c.t * c.kg + t * kg) / (c.kg + kg);
                        c.kg += kg;
                    }
                    None if self.clouds.len() < 160 => self.clouds.push(Cloud {
                        p: at,
                        v: Vec3::ZERO,
                        r: 0.4,
                        mat: m,
                        kg,
                        t,
                        age: 0.0,
                    }),
                    None => {}
                }
            }
            Phase::Liquid => {
                let pg = self.pg.clone();
                self.field.add_liquid(&pg.lib, at, m, kg, t)
            }
            _ if self.pile_up(m, kg, at, t) => {}
            _ if kg <= 0.25 && self.lib().find("ash") != Some(m) => {
                // 一次只生成一点点，攒够了再落成一块
                let k = self.crumbs.iter().position(|c| c.0 == m && c.1.distance(at) < 0.6).unwrap_or_else(|| {
                    if self.crumbs.len() >= 48 {
                        self.crumbs.remove(0);
                    }
                    self.crumbs.push((m, at, 0.0, t));
                    self.crumbs.len() - 1
                });
                let c = &mut self.crumbs[k];
                c.3 = (c.3 * c.2 + t * kg) / (c.2 + kg);
                c.2 += kg;
                if c.2 > 0.25 {
                    let (m, p, kg, t) = self.crumbs.swap_remove(k);
                    let v = self.rng.v() * 0.3;
                    self.spawn_loose(m, kg, p + Vec3::Y * 0.05, v, t);
                }
            }
            _ if kg > 0.25 => {
                let v = self.rng.v() * 0.4;
                self.spawn_loose(m, kg, at + Vec3::Y * 0.05, v, t);
            }
            _ => {
                if let Some(c) = self.field.cell(at.x, at.z) {
                    self.field.soot[c] = (self.field.soot[c] + kg * 0.4).min(1.0);
                }
            }
        }
    }
    /// 生成物并入近旁同种材料的小堆
    fn pile_up(&mut self, m: MatId, kg: f32, at: Vec3, t: f32) -> bool {
        // 烧得通红的产物流到一起，凝成一块
        let e = Vec3::splat(if t > 1000.0 { 0.9 } else { 0.45 });
        let j = self.near(at - e, at + e).into_iter().find(|j| {
            let p = &self.parts[*j];
            p.mat == m && p.mix.is_none() && p.mass < 40.0 && self.siblings(*j).len() == 1 && !self.is_fixed(*j)
        });
        let Some(j) = j else { return false };
        let cp = self.lib().get(m).cp;
        let c = self.capacity(j);
        let p = &mut self.parts[j];
        p.t = (p.t * c + t * kg * cp) / (c + kg * cp);
        p.mass += kg;
        // 堆得再大也按基准质量缩放
        if p.mass > p.mass0 * 7.0 {
            p.mass0 = p.mass;
            p.size *= p.scale;
            p.vol *= p.scale.powi(3);
            p.area *= p.scale.powi(2);
            p.scale = 1.0;
            self.collider(j);
        }
        self.resize(j);
        true
    }
    pub(crate) fn pending_spill(&mut self, i: usize) {
        self.spill(i);
    }
    /// 容器破裂或倾倒：内容物全部流出
    pub fn spill(&mut self, i: usize) {
        let Some(mut x) = self.parts[i].mix.take() else { return };
        let (p, t) = (self.pos(i), self.parts[i].t);
        let open = x.open;
        if open && !x.items.is_empty() {
            // 敞口容器倒空后还能继续用
            let empty = Mix { items: vec![], ..x.clone() };
            self.parts[i].mix = Some(empty);
        }
        for (m, mut k) in std::mem::take(&mut x.items) {
            if self.lib().get(m).phase == Phase::Liquid {
                k -= self.splash(m, k * 0.7, p, t);
            }
            let r = self.rng.v() * vec3(0.3, 0.0, 0.3);
            // 粉末分成几堆，火药遇火才好连锁
            let n = if self.lib().get(m).phase == Phase::Powder && k > 8.0 { 3 } else { 1 };
            for j in 0..n {
                let o = vec3((j as f32 * 2.1).cos(), 0.1 * j as f32, (j as f32 * 2.1).sin()) * (0.18 * (n - 1) as f32);
                self.emit(m, k / n as f32, p + r + o, t);
            }
        }
        if !open {
            self.parts[i].mix = Some(Mix::default());
            self.remove(i);
        }
    }
    /// 液体溅到近旁能与它反应的部件上，返回用掉的质量
    fn splash(&mut self, m: MatId, kg: f32, at: Vec3, t: f32) -> f32 {
        let pg = self.pg.clone();
        let e = Vec3::splat(1.2);
        let hit: Vec<(usize, usize)> = self
            .near(at - e, at + e)
            .into_iter()
            .filter_map(|j| Some((j, *pg.lib.pair.get(&(self.parts[j].mat, m))?)))
            .filter(|(j, r)| self.parts[*j].mix.is_none() && self.parts[*j].t.max(t) >= pg.lib.reactions[*r].at)
            .collect();
        // 离破口越近，沾到的越多
        let share: Vec<f32> = hit
            .iter()
            .map(|(j, _)| {
                let (lo, hi) = self.part_aabb(*j);
                // 又长又重的东西只湿到一小段
                let part = (12.0 / self.parts[*j].mass).min(1.0).sqrt();
                (1.0 - at.distance(at.clamp(lo, hi)) / 1.4).max(0.05).powi(2) * part
            })
            .collect();
        let sum: f32 = share.iter().sum();
        let mut used = 0.0;
        for ((j, r), w) in hit.iter().zip(share) {
            let rx = &pg.lib.reactions[*r];
            let ka = rx.input.iter().find(|x| x.0 == self.parts[*j].mat).unwrap().1;
            let x = (kg * w / sum / (1.0 - ka)).min(self.parts[*j].mass / ka);
            self.parts[*j].mass -= x * ka;
            used += x * (1.0 - ka);
            let q = self.pos(*j);
            let tn = (self.parts[*j].t + x * rx.heat / self.capacity(*j)).min(rx.flame.max(self.parts[*j].t));
            self.parts[*j].t = tn;
            for (o, w) in &rx.out {
                self.emit(*o, x * w, q, tn);
            }
            self.react_event(*r, q);
            self.shrunk(*j);
        }
        used
    }
    fn oxygen(&self, p: Vec3) -> bool {
        let co2 = self.lib().find("co2");
        !self.clouds.iter().any(|c| Some(c.mat) == co2 && c.kg > 0.25 && c.t < 200.0 && c.p.distance(p) < c.r)
    }
    fn under(&self, p: Vec3) -> bool {
        self.field.level(p.x, p.z).is_some_and(|(l, c)| p.y < l && self.field.main_liquid(c) != self.lib().find("oil"))
    }
    fn react_event(&mut self, r: usize, at: Vec3) {
        let n = self.pg.lib.reactions[r].name.clone();
        if self.happened.insert(n) {
            let t = self.pg.lib.reactions[r].title.clone();
            self.log.push(t);
        }
        if self.rng.f() < 0.25 {
            let c = self.pg.lib.reactions[r].out.first().map_or([1.0; 3], |o| self.pg.lib.get(o.0).color);
            self.fx.push(Fx::Bubble { p: at, color: c });
        }
    }

    // ───────────── 主循环 ─────────────
    pub(crate) fn chemistry(&mut self, dt: f32) {
        let ct = dt * SPEED;
        self.touch_liquids(ct);
        self.contacts(ct);
        for i in 0..self.parts.len() {
            if !self.parts[i].alive {
                continue;
            }
            self.parts[i].power = (self.parts[i].power - dt).max(0.0);
            if self.parts[i].mix.is_some() {
                self.vessel(i, dt, ct);
            } else {
                self.thermal(i, ct);
            }
        }
        self.gases(dt);
        let pg = self.pg.clone();
        let mut rng = self.rng.clone();
        self.field.step(&pg.lib, dt, &mut rng);
        self.rng = rng;
        self.field_reacts(ct);
        if self.ticks % 16 == 0 {
            let src: Vec<usize> =
                (0..self.parts.len()).filter(|i| self.parts[*i].alive && self.parts[*i].battery).collect();
            if !src.is_empty() {
                self.electrify(&src, 0.6);
            }
        }
    }
    /// 部件与地表液体：浸湿、换热、材料反应
    fn touch_liquids(&mut self, ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let water = lib.find("water");
        for i in 0..self.parts.len() {
            if !self.parts[i].alive {
                continue;
            }
            let c = self.pos(i);
            let (lo, hi) = self.part_aabb(i);
            let Some((lv, cell)) = self.field.contact(lo, hi) else { continue };
            if lo.y > lv + 0.05 || self.field.ice[cell] > ICE_HOLD && c.y > lv {
                continue;
            }
            let deep = ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.01, 1.0);
            let f = deep.max(0.15);
            let liquid = self.field.main_liquid(cell);
            if self.parts[i].mix.is_some() {
                continue;
            }
            let m = lib.get(self.parts[i].mat);
            if liquid == water {
                let p = &mut self.parts[i];
                let cap = (m.absorb * p.mass).min(p.area * 1.2);
                if p.wet < cap * deep && (p.t < 90.0 || deep > 0.3) {
                    p.wet = (p.wet + cap * ct * 0.12).min(cap * deep);
                }
                if f > 0.6 {
                    p.burning = false;
                }
            }
            // 换热：热量从部件转到水里
            let (tp, tl) = (self.parts[i].t, self.field.t[cell]);
            if (tp - tl).abs() > 1.0 {
                let a = self.parts[i].area * deep;
                let cp = self.capacity(i);
                let q = ((tp - tl).abs() * a * 1.2 * ct).min((tp - tl).abs() * cp * 0.5) * (tp - tl).signum();
                self.heat_part(i, -q);
                let s = self.field.heat(lib, cell, q);
                if s > 0.002 {
                    self.fx.push(Fx::Steam { p: vec3(c.x, lv, c.z), kg: s });
                }
                if tl > 400.0 {
                    self.ignite_part(i);
                }
            }
            // 与液体反应（钠 + 水、铁 + 酸……）
            for k in 0..self.field.kinds.len() {
                let lm = self.field.kinds[k];
                if self.field.liq[k][cell] <= 0.0005 || !self.parts[i].alive {
                    continue;
                }
                let Some(&r) = lib.pair.get(&(self.parts[i].mat, lm)) else { continue };
                let rx = &lib.reactions[r];
                if self.parts[i].t.max(self.field.t[cell]) < rx.at {
                    continue;
                }
                let ka = rx.input.iter().find(|x| x.0 == self.parts[i].mat).unwrap().1;
                let kb = 1.0 - ka;
                let have = self.field.liq[k][cell] * AREA * lib.get(lm).density;
                // 粉末会把液体吸进去，整堆一起反应
                let powder = lib.get(self.parts[i].mat).phase == Phase::Powder;
                let want = rx.rate * self.parts[i].area * if powder { 3.0 } else { f } * ct;
                let x = want.min(self.parts[i].mass / ka).min(have / kb);
                if x <= 0.0 {
                    continue;
                }
                self.parts[i].mass -= x * ka;
                self.field.liq[k][cell] -= x * kb / lib.get(lm).density / AREA;
                self.field.wake(cell);
                let t = (self.parts[i].t + x * rx.heat / self.capacity(i)).min(rx.flame.max(self.parts[i].t));
                self.parts[i].t = t;
                let at = vec3(c.x, lv + 0.1, c.z);
                for (o, w) in &rx.out {
                    self.emit(*o, x * w, at, t);
                }
                self.react_event(r, at);
                self.shrunk(i);
            }
        }
    }
    /// 部件之间的接触：导热、粉末反应、投料进锅
    fn contacts(&mut self, ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let mut pairs = vec![];
        for c in self.phys.contact_pairs() {
            if !c.has_any_active_contact() {
                continue;
            }
            let id = |h| {
                self.phys.colliders.get(h).filter(|c| c.user_data < NOT_PART).map(|c| c.user_data as usize)
            };
            if let (Some(a), Some(b)) = (id(c.collider1), id(c.collider2)) {
                let (p, q) = (&self.parts[a], &self.parts[b]);
                if (p.t - q.t).abs() > 3.0 || lib.pair.contains_key(&(p.mat, q.mat)) {
                    pairs.push((a, b));
                }
            }
        }
        // 烧起来的粉末会互相散进去，被产物隔开一点也接着反应
        for a in 0..self.parts.len() {
            let p = &self.parts[a];
            if !p.alive || p.t < 500.0 || p.mix.is_some() || lib.get(p.mat).phase != Phase::Powder {
                continue;
            }
            let (m, c) = (p.mat, self.pos(a));
            let e = Vec3::splat(0.35);
            for b in self.near(c - e, c + e) {
                let q = &self.parts[b];
                if q.mix.is_none() && lib.get(q.mat).phase == Phase::Powder && lib.pair.contains_key(&(m, q.mat)) && !pairs.contains(&(a, b)) && !pairs.contains(&(b, a)) {
                    pairs.push((a, b));
                }
            }
        }
        for (a, b) in pairs {
            if !self.parts[a].alive || !self.parts[b].alive {
                continue;
            }
            self.conduct(a, b, ct);
            let Some(&r) = lib.pair.get(&(self.parts[a].mat, self.parts[b].mat)) else { continue };
            let rx = &lib.reactions[r];
            if self.parts[a].t.max(self.parts[b].t) < rx.at {
                continue;
            }
            let ka = rx.input.iter().find(|x| x.0 == self.parts[a].mat).unwrap().1;
            let kb = 1.0 - ka;
            let ar = self.parts[a].area.min(self.parts[b].area);
            let x = (rx.rate * ar * ct * 4.0).min(self.parts[a].mass / ka).min(self.parts[b].mass / kb);
            self.parts[a].mass -= x * ka;
            self.parts[b].mass -= x * kb;
            let at = (self.pos(a) + self.pos(b)) / 2.0;
            let t = self.parts[a].t.max(self.parts[b].t);
            let t = (t + x * rx.heat / (self.capacity(a) + self.capacity(b))).min(rx.flame.max(t));
            self.parts[a].t = t;
            self.parts[b].t = t;
            for (o, w) in &rx.out {
                self.emit(*o, x * w, at, t);
            }
            self.react_event(r, at);
            self.shrunk(a);
            self.shrunk(b);
        }
    }
    fn conduct(&mut self, a: usize, b: usize, ct: f32) {
        let d = self.parts[a].t - self.parts[b].t;
        if d.abs() < 1.0 {
            return;
        }
        let lib = self.lib();
        let (ka, kb) = (lib.get(self.parts[a].mat).k, lib.get(self.parts[b].mat).k);
        let k = 2.0 * ka * kb / (ka + kb).max(1e-3);
        let area = self.parts[a].area.min(self.parts[b].area) * 0.25;
        let (ca, cb) = (self.capacity(a), self.capacity(b));
        let eq = d * ca * cb / (ca + cb);
        let q = (k * area * d * ct).abs().min(eq.abs() * 0.4) * d.signum();
        self.heat_part(a, -q);
        self.heat_part(b, q);
    }
    pub fn ignite_part(&mut self, i: usize) {
        self.ignite_near(i, 0.0)
    }
    /// 紧挨着比燃点热得多的东西时，局部先着火，整体不必都到燃点
    fn ignite_near(&mut self, i: usize, source: f32) {
        let p = &self.parts[i];
        if !p.alive || p.burning || p.mix.is_some() {
            return;
        }
        let Some(&r) = self.lib().solo.get(&p.mat) else { return };
        let rx = &self.lib().reactions[r];
        let need = if source > rx.at + 150.0 { rx.at * 0.78 } else { rx.at };
        if rx.air <= 0.0 || p.t < need || p.wet > 0.02 * p.mass {
            return;
        }
        let c = self.pos(i);
        if self.under(c) || !self.oxygen(c) {
            return;
        }
        self.parts[i].burning = true;
        self.react_event(r, c);
    }
    /// 单个部件：燃烧、散热、分解、向周围传火
    fn thermal(&mut self, i: usize, ct: f32) {
        if (self.parts[i].t - AMBIENT).abs() <= 1.0 && !self.cold_snap && !self.parts[i].burning {
            return;
        }
        let air = self.air(self.pos(i));
        let hot = (self.parts[i].t - air).abs() > 1.0;
        if !hot && !self.parts[i].burning {
            return;
        }
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let area = self.parts[i].area * self.parts[i].scale.powi(2);
        // 散热；松散的粉末表面积更大
        let area = if lib.get(self.parts[i].mat).phase == Phase::Powder { area * 4.0 } else { area };
        let c = self.capacity(i);
        let dt0 = self.parts[i].t - air;
        let q = (radiate(self.parts[i].t, air) * area * ct).abs().min(dt0.abs() * c * 0.3) * dt0.signum();
        // 冰在常温里化得很慢，用同样的公式即可
        self.heat_part(i, -q);
        // 高温物体把散掉的热辐射给近旁的东西
        if self.parts[i].alive && self.parts[i].t > 180.0 && !self.parts[i].burning && q > 0.5 {
            self.spread(i, q * 0.6);
        }
        if !self.parts[i].alive {
            return;
        }
        for (j, _) in self.parts[i].bonds.clone() {
            if self.parts[j].alive && (j < i || (self.parts[j].t - air).abs() <= 1.0) {
                self.conduct(i, j, ct);
            }
        }
        if !self.parts[i].alive {
            return;
        }
        let Some(&r) = lib.solo.get(&self.parts[i].mat) else { return };
        let rx = &lib.reactions[r];
        let at = self.pos(i);
        if rx.blast {
            if self.parts[i].t >= rx.at && rx.air == 0.0 {
                let kg = self.parts[i].mass;
                self.react_event(r, at);
                self.pending.push((at, kg * rx.heat));
                self.remove(i);
            }
            return;
        }
        if rx.air == 0.0 {
            // 受热分解：用掉高于起始温度的热量
            if self.parts[i].t > rx.at {
                let c = self.capacity(i);
                let x = ((self.parts[i].t - rx.at) * c / (-rx.heat).max(1.0))
                    .min(rx.rate * area * ct)
                    .min(self.parts[i].mass);
                self.parts[i].t += x * rx.heat / c;
                self.parts[i].mass -= x;
                for (o, w) in &rx.out {
                    self.emit(*o, x * w, at, rx.at);
                }
                self.react_event(r, at);
                self.shrunk(i);
            }
            return;
        }
        if !self.parts[i].burning {
            self.ignite_part(i);
            if !self.parts[i].burning {
                return;
            }
        }
        let p = &self.parts[i];
        if p.t < rx.at * 0.75 || p.wet > 0.05 * p.mass || self.under(at) || !self.oxygen(at) {
            self.parts[i].burning = false;
            return;
        }
        let x = (rx.rate * area * ct).min(p.mass);
        let heat = x * rx.heat;
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        p.mass -= x;
        p.char = (p.char + x / p.mass0 * 2.5).min(1.0);
        p.t = (p.t + heat * 0.35 / c).min(rx.flame);
        // 固体残渣最后一次性留下
        let gone = p.mass < p.mass0 * 0.25;
        self.spread(i, heat * 0.45);
        if gone {
            let (m0, rest) = (self.parts[i].mass0, self.parts[i].mass);
            for (o, w) in &rx.out {
                if lib.get(*o).phase != Phase::Gas && *o != self.parts[i].mat {
                    self.emit(*o, (m0 - rest) * w, at, self.parts[i].t * 0.6);
                }
            }
            if let Some(cell) = self.field.cell(at.x, at.z) {
                self.field.soot[cell] = (self.field.soot[cell] + 0.5).min(1.0);
            }
            self.remove(i);
        } else {
            self.resize(i);
        }
    }
    /// 火焰把热量分给周围：上方最多，侧面次之；没有邻居时大部分散到空气里
    fn spread(&mut self, i: usize, budget: f32) {
        let (lo, hi) = self.part_aabb(i);
        let area = self.parts[i].area;
        let r = 0.25 + 0.3 * area.sqrt().min(1.5);
        let up = 0.5 + 0.9 * area.sqrt().min(1.5);
        let near = self.near(lo - vec3(r, 0.15, r), hi + vec3(r, up, r));
        let mut w = vec![];
        for j in near {
            if j == i || self.parts[j].burning && self.parts[j].t > 700.0 {
                continue;
            }
            let (a, b) = self.part_aabb(j);
            let side = (a - hi).max(lo - b).max(Vec3::ZERO);
            let d = vec3(side.x, 0.0, side.z).length() / r;
            let over = b.y > hi.y;
            let k = (1.0 - d).max(0.0) * if over { 1.0 } else { 0.45 };
            w.push((j, k * self.parts[j].area.min(area * 1.5)));
        }
        let total: f32 = w.iter().map(|x| x.1).sum::<f32>() + area * 0.6;
        for (j, k) in w {
            let q = budget * k / total;
            self.heat_part(j, q);
            // 容器壁受热，也让内容物受热
            let inner: Vec<usize> =
                self.parts[j].bonds.iter().map(|b| b.0).filter(|b| self.parts[*b].mix.is_some()).collect();
            for v in inner {
                self.conduct(j, v, 0.5);
            }
            let source = self.parts[i].t;
            self.ignite_near(j, source);
        }
        // 点燃脚下的草，加热地面
        if self.ticks % 12 == 0 {
            let c = (lo + hi) / 2.0;
            for (x, z) in [(c.x, c.z), (lo.x, lo.z), (hi.x, hi.z)] {
                if let Some(k) = self.field.cell(x, z) {
                    if lo.y - self.field.h[k] < 0.5 {
                        self.field.ignite(k);
                    }
                }
            }
        }
    }
    /// 容器：吸收投入的原料、混合反应、沸腾、涨破
    fn vessel(&mut self, i: usize, dt: f32, ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let pose = self.pose(i);
        let (open, r, h) = {
            let x = self.parts[i].mix.as_ref().unwrap();
            (x.open, x.r, x.h)
        };
        if open && (pose.rotation * Vec3::Y).y < 0.45 && self.parts[i].mix.as_ref().unwrap().mass() > 0.0 {
            self.spill(i);
            return;
        }
        if open {
            for j in self.near(pose.translation - vec3(r, h * 0.6, r), pose.translation + vec3(r, h, r)) {
                let q = &self.parts[j];
                let l = pose.inverse_transform_point(self.pos(j));
                let inside = vec2(l.x, l.z).length() < r && l.y > -h * 0.6 && l.y < h * 0.75;
                let ph = lib.get(q.mat).phase;
                let small = ph == Phase::Powder || q.vol < 0.02 && !matches!(lib.get(q.mat).brk, Break::Splinter);
                if q.mix.is_some() || !small || !inside || self.is_fixed(j) || self.siblings(j).len() > 1 {
                    continue;
                }
                if q.body == self.parts[i].body || Some(q.body) == self.held {
                    continue;
                }
                let (m, kg, t, cj) = (q.mat, q.mass, q.t, q.mass * lib.get(q.mat).cp);
                let ci = self.capacity(i);
                self.parts[i].mix.as_mut().unwrap().add(m, kg);
                self.parts[i].t = (self.parts[i].t * ci + t * cj) / (ci + cj);
                let at = self.pos(j);
                let color = lib.get(m).color;
                self.fx.push(Fx::Bubble { p: at, color });
                self.remove(j);
                self.event("mixed");
            }
        }
        // 与容器壁换热
        for (j, _) in self.parts[i].bonds.clone() {
            if (self.parts[j].t - self.parts[i].t).abs() > 1.0 {
                self.conduct(i, j, ct);
            }
        }
        let mut x = self.parts[i].mix.take().unwrap();
        let mut t = self.parts[i].t;
        let cap = |x: &Mix| x.items.iter().map(|(m, k)| k * lib.get(*m).cp).sum::<f32>().max(0.05);
        let at = pose.translation + Vec3::Y * h * 0.5;
        let mut boom = 0.0;
        for (ri, rx) in lib.reactions.iter().enumerate() {
            let have = |m: MatId| x.items.iter().find(|q| q.0 == m).map_or(0.0, |q| q.1);
            if t < rx.at || rx.air > 0.0 && !open || rx.input.iter().any(|(m, _)| have(*m) <= 1e-4) {
                continue;
            }
            let most = rx.input.iter().map(|(m, k)| have(*m) / k).fold(f32::INFINITY, f32::min);
            let surface = std::f32::consts::PI * r * r;
            let mut n = if rx.blast {
                most
            } else if rx.input.len() == 1 {
                rx.rate * surface * ct
            } else {
                most * (1.0 - (-rx.rate * dt * 1.5).exp()) + 0.02 * dt
            }
            .min(most);
            let c = cap(&x);
            if rx.heat < 0.0 {
                n = n.min((t - rx.at) * c / -rx.heat);
            }
            if n <= 1e-6 {
                continue;
            }
            for (m, k) in &rx.input {
                x.add(*m, -n * k);
            }
            if rx.blast {
                boom += n * rx.heat;
                for (m, k) in &rx.out {
                    if lib.get(*m).phase == Phase::Gas {
                        self.emit(*m, n * k, at, 400.0);
                    }
                }
                self.react_event(ri, at);
                continue;
            }
            for (m, k) in &rx.out {
                if lib.get(*m).phase != Phase::Gas {
                    x.add(*m, n * k);
                } else if open {
                    self.emit(*m, n * k, at, t);
                } else {
                    x.gas += n * k;
                }
            }
            t = (t + n * rx.heat / c).min(rx.flame.max(t));
            if rx.flame > 1500.0 && t > 1400.0 && self.rng.f() < 0.5 {
                self.fx.push(Fx::Spark { a: at, b: at + self.rng.v() * 0.6 + Vec3::Y * 0.8 });
            }
            if rx.air > 0.0 {
                self.parts[i].burning = true;
            }
            self.react_event(ri, at);
        }
        // 相变
        for k in 0..x.items.len() {
            let (m, kg) = x.items[k];
            let md = lib.get(m);
            if kg <= 0.0 {
                continue;
            }
            let c = cap(&x);
            let (to, limit, latent, up) = if let (Some(to), true) = (md.boils, t > md.boil) {
                (to, md.boil, md.latent_boil, true)
            } else if let (Some(to), true) = (md.melts, t > md.melt) {
                (to, md.melt, md.latent, true)
            } else if let (Some(to), true) = (md.freezes, t < md.freeze) {
                (to, md.freeze, md.latent, false)
            } else {
                continue;
            };
            let n = ((t - limit).abs() * c / latent).min(kg);
            x.items[k].1 -= n;
            t -= n * latent / c * if up { 1.0 } else { -1.0 };
            if lib.get(to).phase == Phase::Gas {
                if open {
                    self.emit(to, n, at, limit);
                } else {
                    x.gas += n;
                }
            } else {
                x.add(to, n);
            }
        }
        x.items.retain(|q| q.1 > 1e-3);
        let main = x.items.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|q| q.0);
        let mass = x.mass();
        // 密封容器憋气，压力够了就炸开
        let burst = !open && x.gas > 0.25;
        let c = cap(&x);
        let air = self.air(at);
        t -= (radiate(t, air) * 0.1 * r * r * ct / c).clamp(-20.0, 20.0);
        self.parts[i].t = t;
        self.parts[i].mass = mass.max(0.001);
        if let Some(m) = main {
            self.parts[i].mat = m;
        }
        if x.items.is_empty() {
            self.parts[i].burning = false;
        }
        let gas = x.gas;
        self.parts[i].mix = Some(x);
        // 铁水会烧穿容器底
        if t > 1600.0 && self.rng.f() < dt * 1.5 && !self.parts[i].bonds.is_empty() {
            let j = self.parts[i].bonds.iter().map(|b| b.0).min_by(|a, b| {
                self.pos(*a).y.total_cmp(&self.pos(*b).y)
            });
            self.spill(i);
            if let Some(j) = j {
                self.remove(j);
            }
            return;
        }
        if boom > 0.0 || burst {
            let walls: Vec<usize> = self.parts[i].bonds.iter().map(|b| b.0).collect();
            let e = boom + gas * 2500.0;
            if burst {
                self.spill(i);
            }
            let p = pose.translation;
            for w in walls {
                self.damage(w, 200.0 + e * 0.5, p);
            }
            self.pending.push((p, e));
        }
    }
    /// 液体与环境：油着火、铁水遇水、酸蚀
    fn field_reacts(&mut self, ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let oil = lib.find("oil").and_then(|m| self.field.slot(m));
        let molten = lib.find("molten_iron").and_then(|m| self.field.slot(m));
        for i in self.field.live() {
            let p = self.field.pos(i);
            let at = vec3(p.x, self.field.h[i] + self.field.depth(i), p.y);
            let mut flame = 0.0;
            if let Some(o) = oil {
                let d = self.field.liq[o][i];
                if d > 0.0004 {
                    let hot = self.field.t[i] > 250.0 || self.field.fire[i] > 0.0;
                    if hot && self.oxygen(at) {
                        let x = (0.03 * AREA * ct).min(d * AREA * 850.0);
                        self.field.liq[o][i] -= x / 850.0 / AREA;
                        self.field.heat(lib, i, x * 42000.0 * 0.12);
                        self.field.soot[i] = (self.field.soot[i] + 0.02).min(1.0);
                        self.field.fire[i] = 1.0;
                        flame = x * 42000.0 * 0.3;
                        // 油面连着烧
                        for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(N), i + N] {
                            if j < N * N && self.field.liq[o][j] > 0.0004 && self.rng.f() < 0.25 {
                                self.field.t[j] = self.field.t[j].max(300.0);
                            }
                        }
                        if self.happened.insert("burn_oil".into()) {
                            self.log.push("油燃烧".into());
                        }
                    } else if hot {
                        self.field.fire[i] = 0.0;
                    }
                    if self.field.liq[o][i] <= 0.0005 {
                        self.field.liq[o][i] = 0.0;
                        self.field.fire[i] = 0.0;
                    }
                }
            }
            if self.field.fire[i] > 0.3 && flame == 0.0 {
                flame = 45.0 * AREA * ct;
            }
            if let Some(m) = molten {
                let d = self.field.liq[m][i];
                if d > 0.0 {
                    flame += 60.0 * AREA * ct;
                    // 冷却凝固
                    if self.field.t[i] < 1500.0 {
                        self.field.liq[m][i] = 0.0;
                        let kg = d * AREA * 7000.0;
                        let iron = lib.get(self.field.kinds[m]).freezes.unwrap();
                        self.emit(iron, kg, at + Vec3::Y * 0.05, 1200.0);
                    }
                }
            }
            if flame > 0.0 {
                for j in self.near(at - vec3(0.25, 0.3, 0.25), at + vec3(0.25, 0.9, 0.25)) {
                    let k = (self.parts[j].area * 1.5).min(1.0);
                    self.heat_part(j, flame * k);
                    self.ignite_part(j);
                }
            }
        }
    }
    fn gases(&mut self, dt: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let mut k = 0;
        while k < self.clouds.len() {
            let c = &mut self.clouds[k];
            c.age += dt;
            let m = lib.get(c.mat);
            // 实际体积随温度膨胀，扩散时半径继续变大
            let v = c.kg / m.density * (c.t + 273.0) / 291.0;
            let rest = (v * 0.24).cbrt().clamp(0.3, 4.0);
            c.r += ((rest + c.age * 0.12) - c.r) * dt * 1.5;
            c.t += (AMBIENT - c.t) * dt * 0.4;
            let lift = (1.2 - m.density * 291.0 / (c.t + 273.0)) * 2.2;
            c.v.y += lift.clamp(-1.5, 3.0) * dt;
            c.v *= 1.0 - dt * 0.8;
            let w = self.field.wind * 0.6;
            c.p += (c.v + vec3(w.x, 0.0, w.y)) * dt;
            let g = self.field.ground(c.p.x, c.p.z);
            if c.p.y < g + c.r * 0.5 {
                c.p.y = g + c.r * 0.5;
                c.v.y = c.v.y.max(0.0);
            }
            let (p, r, mat, kg, t, age) = (c.p, c.r, c.mat, c.kg, c.t, c.age);
            let mut dead = age > 14.0;
            if let Some(&ri) = lib.solo.get(&mat) {
                let rx = &lib.reactions[ri];
                // 可燃气体遇到明火或高温物体
                if rx.blast && kg > 0.004 && age > 0.4 {
                    let cell = self.field.cell(p.x, p.z);
                    let lit = t > rx.at
                        || cell.is_some_and(|c| self.field.fire[c] > 0.0 && p.y - r < self.field.h[c] + 1.0)
                        || self
                            .near(p - Vec3::splat(r), p + Vec3::splat(r))
                            .into_iter()
                            .any(|i| self.parts[i].burning || self.parts[i].t > rx.at);
                    if lit {
                        self.react_event(ri, p);
                        self.pending.push((p, kg * rx.heat));
                        dead = true;
                    }
                }
            }
            if dead {
                self.clouds.swap_remove(k);
            } else {
                k += 1;
            }
        }
    }

    // ───────────── 电 ─────────────
    fn conductive(&self, i: usize) -> bool {
        let p = &self.parts[i];
        match &p.mix {
            Some(x) => x.items.iter().any(|(m, k)| self.lib().get(*m).conducts && *k > 0.5),
            None => self.lib().get(p.mat).conducts || p.wet > 0.05 * p.mass.min(8.0) && p.wet > 0.05,
        }
    }
    /// 从源头沿导体和水面传导
    pub fn electrify(&mut self, src: &[usize], secs: f32) {
        let mut seen: std::collections::HashSet<usize> = src.iter().copied().collect();
        let mut cells = std::collections::HashSet::new();
        let mut q: Vec<usize> = src.to_vec();
        let mut k = 0;
        while k < q.len() && q.len() < 600 {
            let i = q[k];
            k += 1;
            self.parts[i].power = secs;
            if self.parts[i].lamp {
                self.event("powered");
            }
            // 真正由电池供电才算接通电路，徒手放电不算
            if src.iter().all(|s| self.parts[*s].battery) && (self.parts[i].lamp || self.has_motor(i)) {
                self.event("circuit");
            }
            let e = Vec3::splat(0.05);
            let (lo, hi) = self.part_aabb(i);
            for j in self.near(lo - e, hi + e) {
                if !seen.contains(&j) && self.conductive(j) && self.gap(i, j) < 0.045 {
                    seen.insert(j);
                    q.push(j);
                }
            }
            // 接触导电液体：整片相连的液面一起带电
            let c = self.pos(i);
            let Some((lv, cell)) = self.field.level(c.x, c.z) else { continue };
            if lo.y > lv || !cells.insert(cell) || !self.wet_cell(cell) {
                continue;
            }
            let mut fl = vec![cell];
            let mut f = 0;
            while f < fl.len() && fl.len() < 900 {
                let c = fl[f];
                f += 1;
                for n in [c.wrapping_sub(1), c + 1, c.wrapping_sub(N), c + N] {
                    if n < N * N && self.wet_cell(n) && cells.insert(n) {
                        fl.push(n);
                    }
                }
                let p = self.field.pos(c);
                let y = self.field.h[c];
                for j in self.near(vec3(p.x - 0.25, y - 0.1, p.y - 0.25), vec3(p.x + 0.25, y + self.field.depth(c), p.y + 0.25))
                {
                    if !seen.contains(&j) && self.conductive(j) {
                        seen.insert(j);
                        q.push(j);
                    }
                }
            }
        }
    }
    fn wet_cell(&self, c: usize) -> bool {
        self.field.ice[c] < ICE_HOLD
            && self.field.kinds.iter().zip(&self.field.liq).any(|(m, l)| l[c] > 0.003 && self.lib().get(*m).conducts)
    }

    // ───────────── 玩家手段 ─────────────
    /// 火：向命中处输入热量，最高 1300 ℃
    pub fn tool_fire(&mut self, at: Vec3, dt: f32) {
        let r = 0.45;
        for i in self.near(at - Vec3::splat(r), at + Vec3::splat(r)) {
            if self.parts[i].t < 1300.0 {
                let a = self.parts[i].area.min(0.8);
                self.heat_part(i, 5000.0 * a * dt);
                self.ignite_part(i);
                let inner: Vec<usize> =
                    self.parts[i].bonds.iter().map(|b| b.0).filter(|b| self.parts[*b].mix.is_some()).collect();
                for v in inner {
                    self.conduct(i, v, dt * SPEED * 2.0);
                }
            }
        }
        for i in self.contents_at(at) {
            if self.parts[i].t < 1300.0 {
                self.heat_part(i, 12000.0 * dt);
            }
        }
        if let Some(c) = self.field.cell(at.x, at.z) {
            if at.y - self.field.h[c] < 0.6 + self.field.depth(c) {
                let pg = self.pg.clone();
                if self.field.ice[c] > 0.0 {
                    // 对着冰面烧：火舌贴着冰铺开，化得快
                    for i in self.field.around(vec2(at.x, at.z), 0.8) {
                        self.field.heat(&pg.lib, i, 16000.0 * dt);
                    }
                } else if self.field.t[c] < 1300.0 {
                    self.field.heat(&pg.lib, c, 700.0 * dt);
                }
                self.field.ignite(c);
            }
        }
        for c in &mut self.clouds {
            if c.p.distance(at) < c.r + 0.4 {
                c.t = c.t.max(600.0);
            }
        }
    }
    /// 敞口容器里、位于该点附近的内容物
    fn contents_at(&self, at: Vec3) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|i| {
                let p = &self.parts[*i];
                p.alive
                    && p.mix.as_ref().is_some_and(|x| {
                        x.open && {
                            let l = self.pose(*i).inverse_transform_point(at);
                            vec2(l.x, l.z).length() < x.r + 0.05 && l.y.abs() < x.h * 0.75
                        }
                    })
            })
            .collect()
    }
    pub fn tool_water(&mut self, at: Vec3, dir: Vec3, dt: f32) {
        let pg = self.pg.clone();
        let Some(w) = pg.lib.find("water") else { return };
        let mut kg = 14.0 * dt;
        for i in self.contents_at(at) {
            self.parts[i].mix.as_mut().unwrap().add(w, kg);
            kg = 0.0;
        }
        let r = 0.45;
        for i in self.near(at - Vec3::splat(r), at + Vec3::splat(r)) {
            let m = pg.lib.get(self.parts[i].mat);
            let p = &mut self.parts[i];
            if p.mix.is_some() {
                continue;
            }
            let cap = (m.absorb * p.mass).min(p.area * 1.2).max(0.0);
            p.wet = (p.wet + 2.5 * dt * p.area.min(1.0)).min(cap.max(p.wet));
            p.burning = false;
            // 冲水带走热量
            if p.t > 60.0 {
                let c = self.capacity(i);
                let q = ((self.parts[i].t - 40.0) * c * 0.5).min(3200.0 * dt);
                self.heat_part(i, -q);
                let at = self.pos(i);
                self.fx.push(Fx::Steam { p: at, kg: q / 2600.0 });
            }
            if self.lib().pair.contains_key(&(self.parts[i].mat, w)) {
                // 会和水反应的材料：水留在它脚下
                let at = self.pos(i);
                self.field.add_liquid(&pg.lib, at, w, kg * 0.5, AMBIENT);
            }
            if !self.is_fixed(i) {
                let at = self.pos(i);
                self.phys.bodies[self.parts[i].body].apply_impulse_at_point(dir * 60.0 * dt, at, true);
            }
        }
        if kg > 0.0 {
            self.field.add_liquid(&pg.lib, at, w, kg, AMBIENT);
        }
        for (x, z) in [(0.0, 0.0), (0.5, 0.0), (-0.5, 0.0), (0.0, 0.5), (0.0, -0.5f32)] {
            if let Some(c) = self.field.cell(at.x + x, at.z + z) {
                self.field.wet(c, 0.3);
            }
        }
    }
    pub fn tool_cold(&mut self, at: Vec3, dt: f32) {
        let pg = self.pg.clone();
        let r = 0.6;
        for i in self.near(at - Vec3::splat(r), at + Vec3::splat(r)) {
            if self.parts[i].t > -60.0 {
                let a = self.parts[i].area.min(1.0);
                self.heat_part(i, -2200.0 * a * dt);
                self.parts[i].burning &= self.parts[i].t > 300.0;
            }
        }
        for i in self.contents_at(at) {
            if self.parts[i].t > -60.0 {
                self.heat_part(i, -4000.0 * dt);
            }
        }
        for i in self.field.around(vec2(at.x, at.z), 1.5) {
            let d = self.field.pos(i).distance(vec2(at.x, at.z));
            if d < 1.5 && self.field.t[i] > -40.0 {
                self.field.fire[i] = 0.0;
                // 寒气对水面的功率特别大，几秒内就能冻出承重冰层
                self.field.heat(&pg.lib, i, -9000.0 * (1.2 - d / 1.5) * dt);
            }
        }
    }
    pub fn tool_zap(&mut self, from: Vec3, at: Vec3, hit: Option<usize>) {
        self.fx.push(Fx::Spark { a: from, b: at });
        if let Some(i) = hit {
            self.heat_part(i, 500.0 * self.parts[i].area.min(1.0));
            self.ignite_part(i);
            self.damage(i, 120.0, at);
            if self.parts[i].alive {
                self.electrify(&[i], 1.5);
            }
        } else {
            let near = self.near(at - Vec3::splat(0.4), at + Vec3::splat(0.4));
            let c: Vec<usize> = near.into_iter().filter(|i| self.conductive(*i)).collect();
            if !c.is_empty() {
                self.electrify(&c, 1.5);
            }
            if let Some(c) = self.field.cell(at.x, at.z) {
                self.field.ignite(c);
            }
        }
        for c in &mut self.clouds {
            let ab = at - from;
            let s = ((c.p - from).dot(ab) / ab.length_squared().max(1e-4)).clamp(0.0, 1.0);
            if (from + ab * s).distance(c.p) < c.r {
                c.t = c.t.max(700.0);
            }
        }
    }
    /// 砸：返回是否命中部件
    pub fn tool_hit(&mut self, i: usize, at: Vec3, dir: Vec3) {
        let mat = self.parts[i].mat;
        self.fx.push(Fx::Hit { p: at, mat, e: 600.0 });
        if !self.is_fixed(i) {
            let m = self.body_mass(i);
            self.phys.bodies[self.parts[i].body].apply_impulse_at_point(dir * (m * 2.5).min(130.0), at, true);
        }
        self.chop = Some(self.pos(i) - self.focus);
        // 铁条比木头和砖难砸得多，抡锤子的力道加倍才不至于砸半天
        let e = if self.lib().get(mat).brk == Break::Ductile { 2600.0 } else { 1300.0 };
        self.damage(i, e, at);
        self.rebuild();
        self.chop = None;
    }
    /// 砸开一小片冰面，返回有没有冰
    pub fn crack(&mut self, at: Vec3, r: f32) -> bool {
        let mut hit = false;
        for i in self.field.around(vec2(at.x, at.z), r) {
            if self.field.ice[i] > 0.0 {
                // 碎冰被推开，露出底下的活水
                self.field.ice[i] = 0.0;
                self.field.t[i] = self.field.t[i].max(2.0);
                self.field.wake(i);
                hit = true;
            }
        }
        hit
    }
    /// 容器或部件的可读说明，供界面和测试使用
    pub fn describe(&self, i: usize) -> Vec<String> {
        let p = &self.parts[i];
        let lib = self.lib();
        let m = lib.get(p.mat);
        let mut v = vec![format!("{}　{}", self.ents[p.ent].title, m.title)];
        v.push(format!("{:.0} ℃　{:.1} kg", p.t, p.mass));
        let mut s = vec![];
        if p.burning {
            s.push("燃烧中".to_string());
        }
        if p.wet > 0.02 {
            s.push(format!("含水 {:.1} kg", p.wet));
        }
        if p.power > 0.0 {
            s.push("带电".into());
        }
        if let Some(r) = lib.solo.get(&p.mat).map(|r| &lib.reactions[*r]) {
            s.push(if r.blast { format!("{:.0} ℃ 爆炸", r.at) } else { format!("{:.0} ℃ {}", r.at, if r.air > 0.0 { "可燃" } else { "分解" }) });
        }
        if m.melt < 5000.0 {
            s.push(format!("熔点 {:.0} ℃", m.melt));
        }
        if m.conducts {
            s.push("导电".into());
        }
        if !s.is_empty() {
            v.push(s.join("　"));
        }
        // 所在容器的内容物
        let body = self.siblings(i);
        for j in body {
            if let Some(x) = &self.parts[*j].mix {
                if self.gap(i, *j) > 0.4 {
                    continue;
                }
                let l: Vec<String> =
                    x.items.iter().map(|(m, k)| format!("{} {:.1} kg", lib.get(*m).title, k)).collect();
                let l = if l.is_empty() { "空".into() } else { l.join("、") };
                v.push(format!("里面：{l}（{:.0} ℃）", self.parts[*j].t));
            }
        }
        v
    }
}
