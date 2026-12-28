//! 产物和液体：落地、堆积、倒出、溅开，以及物体泡在液体里会怎样。
use super::*;

/// 泼上去的酸要多少秒才蚀完
const CLING: f32 = 7.0;
/// 比这还慢的（生锈）泼一下看不出来，也不冒泡
pub(super) const SLOW: f32 = 1e-3;
/// 慢反应攒多少回算一次
const HEAP: u64 = 30;
/// 每平方米锈掉多少公斤，颜色就大半变了；多少公斤，就明显脆了
const COAT: f32 = 0.01;
const BITTEN: f32 = 0.25;
/// 沾在部件上、还没反应完的液体
pub(crate) struct Smear {
    pub(super) part: usize,
    with: MatId,
    /// 反应编号，还剩多少公斤反应物，每秒反应多少
    r: usize,
    left: f32,
    rate: f32,
    at: Vec3,
}

impl Sim {
    /// 把反应产物放回世界：气体成云，液体落到地表，固体成块
    pub fn emit(&mut self, m: MatId, kg: f32, at: Vec3, t: f32) {
        if kg <= 0.0 {
            return;
        }
        let phase = self.lib().get(m).phase;
        match phase {
            Phase::Gas => {
                if self.steamy(m) {
                    self.signs.vent(at, kg);
                }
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
            _ => self.litter(m, kg, at, t, None),
        }
    }
    /// 固体落在地上：并进近旁的小堆，没有就攒够了再落成一块。but 这件东西的碎块不算小堆
    pub(crate) fn litter(&mut self, m: MatId, kg: f32, at: Vec3, t: f32, but: Option<usize>) {
        if self.pile_up(m, kg, at, t, but) {
            return;
        }
        if kg > 0.25 {
            let v = self.rng.v() * 0.4;
            self.spawn_loose(m, kg, at + Vec3::Y * 0.05, v, t);
        } else if self.lib().find("ash") == Some(m) {
            if let Some(c) = self.field.cell(at.x, at.z) {
                self.field.soot[c] = (self.field.soot[c] + kg * 0.4).min(1.0);
            }
        } else {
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
    }
    /// 整个变没了的小东西，落在四周还没攒成一块的 m 就这么多了，也归成一块
    pub(super) fn sweep_up(&mut self, m: MatId, at: Vec3) {
        while let Some(k) = self.crumbs.iter().position(|c| c.0 == m && c.1.distance(at) < 0.6 && c.2 > 0.01) {
            let (m, p, kg, t) = self.crumbs.swap_remove(k);
            self.spawn_loose(m, kg, p + Vec3::Y * 0.05, Vec3::ZERO, t);
        }
    }
    /// 表面锈掉 kg 公斤：颜色渐渐变成锈色，也渐渐变脆，最脆剩四成
    pub(super) fn tarnish(&mut self, i: usize, rust: MatId, kg: f32) {
        let whole = self.toughness(i);
        let (to, own) = (self.lib().get(rust).color, self.lib().get(self.parts[i].mat).color);
        let p = &mut self.parts[i];
        let deep = kg / p.area.max(1e-4);
        let k = 1.0 - (-deep / COAT).exp();
        let was = p.color.unwrap_or(own);
        p.color = Some(std::array::from_fn(|c| was[c] + (to[c] - was[c]) * k));
        if p.hp0 > whole * 0.4 {
            let weak = (-deep / BITTEN).exp();
            p.hp *= weak;
            p.hp0 *= weak;
        }
    }
    /// 掉在地上、还没攒成一块的渣：是什么，多少公斤
    pub fn grit(&self) -> impl Iterator<Item = (MatId, f32)> + '_ {
        self.crumbs.iter().map(|c| (c.0, c.2))
    }
    /// 溶液干掉以后剩下的东西落成堆
    pub(crate) fn strew(&mut self, all: bool) {
        for (at, m, kg) in self.field.residue(all) {
            let t = self.air(at);
            self.emit(m, kg, at, t);
        }
    }
    /// 生成物并入近旁同种材料的小堆
    pub(crate) fn pile_up(&mut self, m: MatId, kg: f32, at: Vec3, t: f32, but: Option<usize>) -> bool {
        // 烧得通红的产物流到一起，凝成一块
        let e = Vec3::splat(if t > WELD { 0.9 } else { 0.45 });
        let j = self.near(at - e, at + e).into_iter().find(|j| {
            let p = &self.parts[*j];
            p.mat == m && Some(p.ent) != but && p.mix.is_none() && p.mass < 40.0 && self.siblings(*j).len() == 1 && !self.is_fixed(*j)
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
    /// 容器壁在 hole 处破了：内容物从破口淌到外面，留在原处又会被锅收回去
    pub(crate) fn leak(&mut self, i: usize, hole: Vec3) {
        self.whoosh(i, hole);
        let p = self.pos(i);
        let side = (hole - p) * vec3(1.0, 0.0, 1.0);
        let d = side.length();
        let out = self.parts[i].mix.as_ref().filter(|x| x.open && d > x.r * 0.5).map_or(Vec3::ZERO, |x| side / d * (x.r + 0.35));
        self.spill_at(i, p + out);
    }
    /// 容器破裂或倾倒：内容物全部流出
    pub fn spill(&mut self, i: usize) {
        self.spill_at(i, self.pos(i));
    }
    fn spill_at(&mut self, i: usize, p: Vec3) {
        let Some(mut x) = self.parts[i].mix.take() else { return };
        let t = self.parts[i].t;
        let open = x.open;
        if open && !x.items.is_empty() {
            // 敞口容器倒空后还能继续用
            let empty = Mix { items: vec![], ..x.clone() };
            self.parts[i].mix = Some(empty);
        }
        // 凝成块的顺着锅口滑到地上，不卡在锅里，也不摔下来
        let mouth = self.pose(i).rotation * Vec3::Y * (x.h * 0.5 + 0.15);
        for (m, mut k) in std::mem::take(&mut x.items) {
            let p = if open && glassy(self.lib().get(m)) {
                let q = p + mouth;
                let half = (k / self.lib().get(m).density).cbrt() * 0.4;
                q.with_y(q.y.min(self.ground(q.x, q.z) + half + 0.01))
            } else {
                p
            };
            if self.lib().get(m).phase == Phase::Liquid {
                k -= self.splash(m, k * 0.7, p, t);
            }
            if !open {
                k -= self.burst_dust(m, k, p, t);
            }
            let r = self.rng.v() * vec3(0.3, 0.0, 0.3);
            // 粉末分成几堆，火药遇火才好连锁
            let n = if self.lib().get(m).phase == Phase::Powder && k > 8.0 { 3 } else { 1 };
            // 锅里裂了的玻璃，倒出来是碎的
            let n = if self.broken(i) && glassy(self.lib().get(m)) { n.max((k / 3.0).ceil() as usize) } else { n };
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
            .filter(|(j, r)| self.parts[*j].mix.is_none() && pg.lib.reactions[*r].rate >= SLOW && self.parts[*j].t.max(t) >= pg.lib.reactions[*r].at)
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
            used += x * (1.0 - ka);
            // 酸沾在上面慢慢蚀；放热猛的（水泼钠）当场就反应
            if rx.heat < 1000.0 {
                self.smears.push(Smear { part: *j, with: m, r: *r, left: x, rate: x / CLING, at: self.pos(*j) });
            } else {
                self.gnaw(*j, *r, x);
            }
        }
        used
    }
    /// 部件 j 和沾着的液体反应掉 x 公斤
    fn gnaw(&mut self, j: usize, r: usize, x: f32) {
        let pg = self.pg.clone();
        let rx = &pg.lib.reactions[r];
        let ka = rx.input.iter().find(|v| v.0 == self.parts[j].mat).unwrap().1;
        self.parts[j].mass -= x * ka;
        self.unburnt(j, x * ka);
        let q = self.pos(j);
        let tn = (self.parts[j].t + x * rx.heat / self.capacity(j)).min(rx.flame.max(self.parts[j].t));
        self.parts[j].t = tn;
        for (o, w) in &rx.out {
            self.emit(*o, x * w, q, tn);
        }
        self.react_event(r, q);
        self.shrunk(j);
    }
    /// 沾着的酸过了 dt 秒
    pub(super) fn cling(&mut self, dt: f32) {
        for mut s in std::mem::take(&mut self.smears) {
            let lib = &self.pg.lib;
            let ka = lib.reactions[s.r].input.iter().find(|v| v.0 != s.with).map_or(0.5, |v| v.1);
            let p = &self.parts[s.part];
            if !p.alive || p.mass < 1e-4 {
                // 蚀没了、断了或收走了，剩下的酸流到地上
                self.emit(s.with, s.left * (1.0 - ka), s.at, AMBIENT);
                continue;
            }
            let x = (s.rate * dt).min(s.left).min(p.mass / ka);
            s.at = self.pos(s.part);
            s.left -= x;
            self.gnaw(s.part, s.r, x);
            if s.left > 1e-5 {
                self.smears.push(s);
            }
        }
    }
    /// 存档前把沾着的一次算完，免得酸凭空没了
    pub(crate) fn settle_smears(&mut self) {
        self.cling(CLING * 2.0);
        self.cling(CLING * 2.0);
    }
    /// 部件与地表液体：浸湿、换热、材料反应
    pub(super) fn touch_liquids(&mut self, ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        for i in 0..self.parts.len() {
            if !self.parts[i].alive {
                continue;
            }
            let c = self.pos(i);
            let (lo, hi) = self.part_aabb(i);
            let Some((lv, cell)) = self.field.contact(lo, hi) else { continue };
            if lo.y > lv + 0.05 || self.field.holds(cell) && c.y > lv {
                continue;
            }
            let deep = ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.01, 1.0);
            let f = deep.max(0.15);
            let liquid = self.field.main_liquid(cell);
            if self.parts[i].mix.is_some() {
                continue;
            }
            let m = lib.get(self.parts[i].mat);
            if liquid.is_some_and(|l| lib.aqueous(l)) {
                let p = &mut self.parts[i];
                // 通着孔的（海绵、钢丝绒）灌得透，别的只湿得了面上一层
                let cap = (m.absorb * p.mass).min(if m.open() { f32::MAX } else { p.area * 1.2 });
                // 细孔自己会把水往上吸，没泡着的地方也湿
                let deep = if m.open() { 1.0 } else { deep };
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
                // 水在冰边上流来流去，换热比静水快
                let thaws = m.melts.is_some() && m.melt < tl.max(AMBIENT);
                let stir = if thaws { 4.0 } else { 1.0 };
                let q = ((tp - tl).abs() * a * 1.2 * stir * ct).min((tp - tl).abs() * cp * 0.5) * (tp - tl).signum();
                self.heat_at(i, -q, Spot::Under(lv));
                if tl < 100.0 && tp > tl {
                    self.contact_shock(i, tl);
                }
                // 冰块把周围的水一起冷下来，不只冻住脚下那一格
                let round = if thaws && q < 0.0 { self.field.around(vec2(c.x, c.z), 2.5) } else { vec![] };
                let round: Vec<_> = round.into_iter().filter(|k| self.field.depth(*k) > 0.05).collect();
                let s = if round.is_empty() {
                    self.field.heat(lib, cell, q)
                } else {
                    round.iter().map(|k| self.field.heat(lib, *k, q / round.len() as f32)).sum()
                };
                self.signs.vent(vec3(c.x, lv, c.z), s);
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
                // 生锈这样慢的攒一会儿再算，不然一次的量小到秤上看不出来
                let ct = match (rx.rate < SLOW, (self.ticks / 4 + i as u64) % HEAP) {
                    (false, _) => ct,
                    (true, 0) => ct * HEAP as f32,
                    _ => continue,
                };
                let ka = rx.input.iter().find(|x| x.0 == self.parts[i].mat).unwrap().1;
                let kb = 1.0 - ka;
                let have = self.field.liq[k][cell] * AREA * lib.get(lm).density;
                // 粉末会把液体吸进去，整堆一起反应
                let powder = lib.get(self.parts[i].mat).phase == Phase::Powder;
                let want = rx.rate * self.parts[i].area * if powder { 3.0 } else { f } * ct;
                // 只剩一小撮的一次用完，不然会当碎屑丢掉
                let last = powder && self.parts[i].mass - want * ka < self.parts[i].mass0 * 0.06;
                let x = if last { f32::MAX } else { want }.min(self.parts[i].mass / ka).min(have / kb);
                if x <= 0.0 {
                    continue;
                }
                self.parts[i].mass -= x * ka;
                self.field.liq[k][cell] -= x * kb / lib.get(lm).density / AREA;
                self.field.wake(cell);
                let t = (self.parts[i].t + x * rx.heat / self.capacity(i)).min(rx.flame.max(self.parts[i].t));
                self.parts[i].t = t;
                let at = vec3(c.x, lv + 0.1, c.z);
                // 溶液往旁边清一些的水里散开，不会全闷在这一格
                let clear = |f: &Field| {
                    let v = f.around(vec2(c.x, c.z), 1.2).into_iter().filter(|j| f.depth(*j) > 0.02 && !f.holds(*j));
                    v.max_by(|a, b| f.liq[k][*a].total_cmp(&f.liq[k][*b])).unwrap_or(cell)
                };
                for (o, w) in &rx.out {
                    if lib.get(*o).base == Some(lm) {
                        let to = clear(&self.field);
                        self.field.blend(lib, to, *o, x * w, t);
                    } else {
                        self.emit(*o, x * w, at, t);
                    }
                }
                if rx.rate >= SLOW {
                    self.react_event(r, at);
                } else {
                    self.happened.insert(rx.name.clone());
                    self.tarnish(i, rx.out[0].0, x * ka);
                }
                self.shrunk(i);
            }
        }
    }
}
