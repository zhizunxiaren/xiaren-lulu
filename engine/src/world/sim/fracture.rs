//! 破坏：部件受伤、断开连接、按材料碎成小块。
use super::*;

/// 木头和金属裂开时分量一点不少，石头会掉灰
fn tough(m: &Material) -> bool {
    matches!(m.brk, Break::Splinter | Break::Ductile)
}
/// 金属在这个温度还剩几成结实。照钢材的实测：400 度起变软，600 度剩一半，800 度只剩一成；
/// 铁这样的硬金属冻透了会变脆，一敲就断，铜不怕冻
pub fn temper(t: f32, hard: f32) -> f32 {
    const SOFT: [(f32, f32); 6] = [(400.0, 1.0), (500.0, 0.78), (600.0, 0.47), (700.0, 0.23), (800.0, 0.11), (900.0, 0.08)];
    // 零下几度还结实，十来度就脆了，再冷也差不多
    const COLD: [(f32, f32); 4] = [(-50.0, 0.30), (-12.0, 0.32), (-5.0, 0.85), (0.0, 1.0)];
    let table = if t < 0.0 && hard > 0.9 { &COLD[..] } else { &SOFT[..] };
    match table.iter().position(|p| t < p.0) {
        Some(0) => table[0].1,
        None => table[table.len() - 1].1,
        Some(k) => {
            let (a, b) = (table[k - 1], table[k]);
            a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
        }
    }
}

impl Sim {
    pub(crate) fn toughness(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        // 还红着的玻璃是软的，压不碎
        let soft = if self.pliant(i) { 20.0 } else { 1.0 };
        self.lib().get(p.mat).tough * p.mass.clamp(0.3, 40.0) * soft
    }
    pub fn surface_dist(&self, i: usize, w: Vec3) -> f32 {
        let p = &self.parts[i];
        let l = self.pose(i).inverse_transform_point(w).abs() - geom::half_extents(&p.geo, p.size * p.scale);
        l.max(Vec3::ZERO).length() + l.max_element().min(0.0) * 0.01
    }
    /// 两个部件表面的距离
    pub fn gap(&self, i: usize, j: usize) -> f32 {
        let c = |i: usize| self.parts[i].col.and_then(|c| self.phys.colliders.get(c));
        match (c(i), c(j)) {
            (Some(a), Some(b)) => {
                let (pa, pb) = (self.pose(i), self.pose(j));
                rapier3d::parry::query::distance(&pa, a.shape(), &pb, b.shape()).map_or(9.0, |d| d.distance)
            }
            // 容器内容物没有碰撞体，用外接盒估算
            _ => {
                let (a, b) = (self.part_aabb(i), self.part_aabb(j));
                (a.0 - b.1).max(b.0 - a.1).max(Vec3::ZERO).length()
            }
        }
    }
    /// i 是粘在金属 j 上的一小块脆东西，轻得挂不住
    fn brittle_on(&self, i: usize, j: usize) -> bool {
        let brk = |k: usize| self.pg.lib.get(self.parts[k].mat).brk;
        matches!(brk(i), Break::Shatter | Break::Crumble) && brk(j) == Break::Ductile && self.parts[i].mass < self.parts[j].mass * 0.15
    }
    /// 使劲推一件铁东西，粘在上面的零碎冰和石头松开掉下来
    pub fn shed(&mut self, part: usize) {
        for j in self.siblings(part).to_vec() {
            for (i, _) in self.parts[j].bonds.clone() {
                if self.brittle_on(i, j) {
                    self.unbond(i, j);
                }
            }
        }
    }
    /// 几百公斤的铁东西顶在碎冰、碎石上还在使劲，把它们压碎。只压比它轻得多、比它软的
    pub fn grind(&mut self, part: usize) {
        let (h, kg) = (self.parts[part].body, self.body_mass(part));
        let mine = self.siblings(part).to_vec();
        let hard = |s: &Sim, i: usize| s.pg.lib.get(s.parts[i].mat).hard;
        let iron = mine.iter().copied().filter(|i| self.pg.lib.get(self.parts[*i].mat).brk == Break::Ductile).max_by(|a, b| self.parts[*a].mass.total_cmp(&self.parts[*b].mass));
        let Some(iron) = iron.filter(|_| kg > 100.0) else { return };
        let (lo, hi) = mine.iter().map(|i| self.part_aabb(*i)).fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let bits = (0..self.parts.len()).filter(|i| {
            let p = &self.parts[*i];
            let m = self.pg.lib.get(p.mat);
            let (a, b) = self.part_aabb(*i);
            let meets = (a - hi).max(lo - b).max_element() < 0.02;
            p.alive && p.body != h && meets && p.level > 0 && p.mass < kg * 0.05 && matches!(m.brk, Break::Shatter | Break::Crumble) && m.phase == Phase::Solid && hard(self, *i) < hard(self, iron)
        });
        let bits: Vec<usize> = bits.collect();
        for i in bits {
            if mine.iter().any(|j| self.gap(*j, i) < 0.02) {
                self.damage(i, self.parts[i].hp0 * 1.2, self.pos(i));
            }
        }
    }
    pub(super) fn try_bond(&mut self, i: usize, j: usize, weld: f32, tol: f32) -> bool {
        let (a, b) = (self.part_aabb(i), self.part_aabb(j));
        if (a.0 - b.1).max(b.0 - a.1).max_element() > tol || self.gap(i, j) > tol {
            return false;
        }
        let l = self.lib();
        let (p, q) = (&self.parts[i], &self.parts[j]);
        let s = weld * l.get(p.mat).tough.min(l.get(q.mat).tough) * p.mass.min(q.mass).clamp(0.5, 30.0);
        self.parts[i].bonds.push((j, s));
        self.parts[j].bonds.push((i, s));
        true
    }
    pub(crate) fn unbond(&mut self, i: usize, j: usize) {
        self.parts[i].bonds.retain(|b| b.0 != j);
        self.parts[j].bonds.retain(|b| b.0 != i);
        let b = self.parts[i].body;
        self.dirty.insert(b);
    }

    /// 部件的坐标原点挪了 by，连在它上面的铰链和绳头还留在原处
    pub(crate) fn shift_ties(&mut self, i: usize, by: Vec3) {
        for j in &mut self.joints {
            if j.a == i {
                j.la -= by;
            }
            if j.b == i {
                j.lb -= by;
            }
        }
        let pins = self.softs.iter_mut().flat_map(|s| &mut s.pins);
        pins.filter(|p| p.part == Some(i)).for_each(|p| p.at -= by);
    }

    // ───────────── 断裂 ─────────────
    /// 能量超过韧性就碎；不足时累积损伤
    pub fn damage(&mut self, i: usize, e: f32, at: Vec3) {
        if !self.parts[i].alive || self.parts[i].mix.is_some() {
            return;
        }
        let p = &mut self.parts[i];
        // 烧焦、受热会变脆
        let weak = 1.0 - 0.7 * p.char;
        let m = self.pg.lib.get(p.mat);
        let weak = if m.brk == Break::Ductile { weak * temper(p.t, m.hard) } else { weak } * m.firm(p.t);
        let e = e / weak;
        let light = e < p.hp0 * 0.12;
        if light && e < 400.0 {
            return;
        }
        if !light {
            p.hp -= e;
        }
        let dead = p.hp <= 0.0;
        let snap: Vec<usize> = p.bonds.iter().filter(|b| b.1 < e).map(|b| b.0).collect();
        // 震动不会把枝叶全抖掉
        let snap: Vec<usize> = snap.into_iter().filter(|j| dead || !self.pg.lib.get(self.parts[*j].mat).soft).collect();
        let chop = self.chop.is_some();
        let p = &mut self.parts[i];
        // 抡锤子时没断的连接也会松动，同一处多砸几下总会断开
        let mut tired = vec![];
        for b in p.bonds.iter_mut().filter(|b| chop && b.1 >= e && b.1 < e * 6.0) {
            b.1 -= e * 0.4;
            tired.push(b.0);
        }
        for j in tired {
            if let Some(b) = self.parts[j].bonds.iter_mut().find(|b| b.0 == i) {
                b.1 -= e * 0.4;
            }
        }
        for j in snap {
            if self.parts[j].mix.is_none() {
                self.unbond(i, j);
            }
        }
        if dead {
            self.shatter(i, at);
        }
    }
    pub fn remove(&mut self, i: usize) {
        if !self.parts[i].alive {
            return;
        }
        self.strain.remove(&i);
        self.forget_spring(i);
        self.shocked.remove(&i);
        self.grown.remove(&i);
        let bonds = std::mem::take(&mut self.parts[i].bonds);
        let hole = self.pos(i);
        for (j, _) in bonds {
            self.parts[j].bonds.retain(|b| b.0 != i);
            // 容器壁破了，内容物流出
            if self.parts[j].mix.is_some() {
                self.leak(j, hole);
            }
        }
        if let Some(c) = self.parts[i].col.take() {
            let a = self.phys.colliders[c].compute_aabb();
            let t = self.settled();
            self.nav.touch(a.mins, a.maxs, t);
            self.phys.remove_collider(c);
            self.reweigh.push(self.parts[i].body);
        }
        self.dead.push_back((i, self.ticks));
        let p = &mut self.parts[i];
        p.alive = false;
        p.burning = false;
        let h = p.body;
        if let Some(b) = self.bodies.get_mut(&h) {
            b.parts.retain(|x| *x != i);
            b.size = 0.0;
        }
        self.dirty.insert(h);
    }
    pub fn fracture(&mut self, i: usize, at: Vec3) {
        self.fracture_at(i, at, false);
    }
    pub(crate) fn fracture_at(&mut self, i: usize, at: Vec3, thermal: bool) {
        if !self.parts[i].alive {
            return;
        }
        let pose = self.pose(i);
        let p = &self.parts[i];
        let m = self.pg.lib.get(p.mat).clone();
        let vol = p.vol * p.scale.powi(3);
        // 只数还在动的碎块：躺稳了的不费时间，也不该影响后来的东西碎成什么样
        let frag = |p: &&Part| p.alive && p.level > 0;
        let all = self.parts.iter().filter(frag).count();
        let live = self.parts.iter().filter(frag).filter(|p| self.phys.bodies.get(p.body).is_some_and(|b| !b.is_sleeping())).count();
        // 满地碎块时，挨撞的先只裂不碎，等安静些再说；玩家亲手砸的照碎
        if self.chop.is_none() && (thermal || vol >= 0.0008 && !m.soft) && (all > 450 || live > if p.level > 0 { 160 } else { 320 }) {
            self.parts[i].hp = self.parts[i].hp0 * 0.5;
            return;
        }
        // 粉末堆砸不没
        if m.phase == Phase::Powder {
            self.parts[i].hp = self.parts[i].hp0;
            return;
        }
        // 矿石敲成小块以后再敲就成了粉
        if let Some(to) = m.crush.filter(|_| !thermal && p.level > 0 && p.mass < 40.0) {
            let (kg, t, at) = (p.mass, p.t, pose.translation);
            self.fx.push(Fx::Break { p: at, mat: p.mat, size: vol.cbrt() });
            self.remove(i);
            return self.emit(to, kg, at, t);
        }
        // 铁的碎到头就不再碎，只是散开
        if self.chop.is_none() && m.brk == Break::Ductile && (vol < 0.0008 || p.level >= 3) {
            self.parts[i].hp = self.parts[i].hp0;
            for (j, _) in self.parts[i].bonds.clone() {
                if self.parts[j].mix.is_none() {
                    self.unbond(i, j);
                }
            }
            return;
        }
        // 木板压在底下会一直碎，碎过三回、比人头还小的才散成木屑，不会整块凭空没了。
        // 石头、砖和玻璃碎过三回再碎就成了灰：留着大块会把洞口和路堵死
        let dust = match m.brk {
            _ if self.chop.is_some() || p.level < 3 => 0.0008,
            Break::Splinter => 0.012,
            _ => f32::MAX,
        };
        self.fx.push(Fx::Break { p: pose.translation, mat: p.mat, size: vol.cbrt() });
        if !thermal && (vol < dust || m.soft) {
            if self.chop.is_some() && m.soft {
                self.twig(i);
            }
            let (mat, kg, t, ent) = (self.parts[i].mat, self.parts[i].mass, self.parts[i].t, self.parts[i].ent);
            self.remove(i);
            // 敲成了渣，落在旁边。不算回同一件东西里，不然封口的蜡怎么也敲不干净
            if !m.soft {
                self.litter(mat, kg, pose.translation, t, Some(ent));
            }
            return;
        }
        let most = if all > 450 { 2 } else if live > 120 { 3 } else if live > 60 { 4 } else { 9 };
        // 石头、陶热裂开是几大块，玻璃才炸得碎
        self.burst_at(i, at, if thermal && m.brk == Break::Crumble { most.min(4) } else { most }, thermal);
    }
    /// 裂成几块，最多 most 块，分量不变
    pub(crate) fn burst(&mut self, i: usize, at: Vec3, most: usize) {
        self.burst_at(i, at, most, false);
    }
    fn burst_at(&mut self, i: usize, at: Vec3, most: usize, thermal: bool) {
        let pose = self.pose(i);
        let p = &self.parts[i];
        let mut m = self.pg.lib.get(p.mat).clone();
        if m.brittle(p.t) > 0.5 && m.brk != Break::Shatter {
            self.happened.insert("snap_cold".into());
        }
        m.brk = m.brk_at(p.t);
        let (mat, he) = (p.mat, geom::half_extents(&p.geo, p.size * p.scale));
        let vol = p.vol * p.scale.powi(3);
        let hit = pose.inverse_transform_point(at).clamp(-he, he);
        let ax = he.max_position();
        let mid = he.max_element();
        let thick = (he.x + he.y + he.z - mid - he.min_element()).max(0.01);
        let mut seeds = vec![];
        let mut stretch = Vec3::ONE;
        // 用刃劈单独的一根木头：顺着木纹从头裂到尾
        let split = self.cleave && m.brk == Break::Splinter && m.absorb < 0.35 && thick > 0.035 && !p.bonds.iter().any(|b| !self.pg.lib.get(self.parts[b.0].mat).soft);
        if split {
            self.happened.insert("split".into());
        }
        let loaded = self.props(i);
        // 通电烧断的：从中间断，两头缩回去
        let fused = most == 0;
        let rng = &mut self.rng;
        if split {
            let (a, b) = ((ax + 1) % 3, (ax + 2) % 3);
            let (a, b) = if he[a] >= he[b] { (a, b) } else { (b, a) };
            let four = he[b] > 0.06;
            for (s, t) in [(-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)].into_iter().take(if four { 4 } else { 2 }) {
                let mut v = Vec3::ZERO;
                v[a] = he[a] * (s * 0.5 + rng.r(-0.1, 0.1));
                v[b] = if four { he[b] * (t * 0.5 + rng.r(-0.1, 0.1)) } else { 0.0 };
                seeds.push(v);
            }
        } else if m.brk == Break::Splinter && mid > thick * 3.0 {
            // 长木料：在受力处横向折断，断口略斜。撑着重东西的柱子被压着断，断口斜得多，上半截会滑下来
            let slip = if loaded { mid * 0.25 } else { 0.0 };
            let c = hit[ax].clamp(-mid * 0.6, mid * 0.6);
            for s in [-1.0, 1.0] {
                let mut v = rng.v() * he * 0.25;
                v[ax] = c + s * (mid * 0.2);
                v[(ax + 1) % 3] += s * slip;
                seeds.push(v);
            }
        } else if fused {
            for s in [-0.5, 0.5] {
                let mut v = Vec3::ZERO;
                v[ax] = he[ax] * s;
                seeds.push(v);
            }
        } else {
            let n = match m.brk {
                Break::Shatter => 7,
                Break::Crumble => 5,
                Break::Splinter => 4,
                Break::Ductile => 2,
            };
            // 场面上碎块已经很多时，碎得粗一点
            let n = n.min(most);
            for k in 0..n {
                let near = if k % 2 == 0 { hit * 0.7 } else { Vec3::ZERO };
                seeds.push((near + rng.v() * he * 0.9).clamp(-he * 0.95, he * 0.95));
            }
            if m.brk == Break::Splinter {
                stretch[ax] = 0.35;
            }
        }
        let hull = Hull::of(&p.geo, p.size * p.scale);
        // 化过的冰坑坑洼洼，按包住它的凸形来碎
        let hull = if p.lump.is_some() { hull.wrap() } else { hull };
        let cells = hull.shatter(&seeds, stretch);
        let p = &self.parts[i];
        let (ent, body, mass, t, wet, burning, ch, anchor, color, level, faded) =
            (p.ent, p.body, p.mass, p.t, p.wet, p.burning, p.char, p.anchor, p.color, p.level, p.faded);
        let (local, old) = (p.local, p.bonds.clone());
        let grain = self.magnet_axis(i).map_or(0, |k| k as u8 + 1);
        // 太小的碎屑不单独成块：分量算到别的块里，一点不少
        let keep = fused || thermal && vol < 0.0008;
        let cells: Vec<_> = cells.into_iter().map(|c| c.recenter()).map(|(h, c)| ((h.measure().0, h.bare()), h, c)).filter(|(m, ..)| m.0 >= vol * 0.02 && (keep || m.0 >= 0.00015)).collect();
        // 热裂只分开，不磨成粉
        if thermal && cells.len() < 2 {
            self.parts[i].hp *= 0.5;
            return;
        }
        let whole: f32 = cells.iter().map(|c| c.0.0).sum();
        let mut made = vec![];
        for ((v, area), h, c) in cells {
            let k = v / whole;
            let mut c = c;
            if fused {
                c[ax] += crate::world::chem::joule::GAPE * c[ax].signum();
            }
            let part = Part {
                alive: true,
                ent,
                body,
                col: None,
                geo: Geo::Hull(Arc::new(h)),
                size: Vec3::ONE,
                local: local * Pose::from_translation(c),
                mat,
                mass: mass * k,
                mass0: mass * k,
                vol: v,
                area,
                scale: 1.0,
                t,
                wet: wet * k,
                burning,
                char: ch,
                hp: 1.0,
                hp0: 1.0,
                bonds: vec![],
                anchor: false,
                mix: None,
                battery: false,
                lamp: false,
                power: 0.0,
                color,
                seed: self.rng.f(),
                level: level.saturating_add(1),
                age: 0.0,
                float: 0.0,
                lump: None,
                turns: 0.0,
                faded,
                grain,
            };
            let id = self.add_part(part);
            if thermal {
                self.shocked.insert(id, self.ticks);
            }
            self.parts[id].hp = self.toughness(id) * 1.5;
            self.parts[id].hp0 = self.parts[id].hp;
            if split {
                self.name_wood(id);
            }
            made.push(id);
        }
        // 原来的邻居接到最近的碎块上（内容物除外，容器破了就会洒）
        // 长木料折断后，残桩不再拉住旁边的板子
        let cut = m.brk == Break::Splinter && anchor;
        for (j, s) in old {
            if self.parts[j].mix.is_some() || cut && self.pos(j).y < pose.translation.y + mid * 0.9 {
                continue;
            }
            let near = made.iter().copied().map(|k| (self.gap(k, j), k)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, k)) = near {
                // 石头、冰的小碎块挂不住铁：比那块铁轻得多的，一碎就掉下来
                let slips = !tough(&m) && self.brittle_on(k, j);
                if d < 0.03 && !slips {
                    self.parts[k].bonds.push((j, s * 0.7));
                    self.parts[j].bonds.push((k, s * 0.7));
                }
            }
        }
        if anchor {
            // 着地的那一块仍然固定
            if let Some(k) = made.iter().copied().min_by(|a, b| {
                self.part_aabb(*a).0.y.total_cmp(&self.part_aabb(*b).0.y)
            }) {
                self.parts[k].anchor = true;
            }
        }
        for j in &mut self.joints {
            for (s, l) in [(&mut j.a, &mut j.la), (&mut j.b, &mut j.lb)] {
                if *s == i {
                    if let Some(k) = made.first() {
                        // 交给第一块，锚点换算到新坐标
                        let w = (local * Pose::IDENTITY).transform_point(*l);
                        *l = self.parts[*k].local.inverse_transform_point(w);
                        *s = *k;
                    }
                }
            }
        }
        self.remove(i);
    }
}
