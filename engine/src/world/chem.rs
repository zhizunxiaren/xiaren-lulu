//! 化学：传热、燃烧、相变、反应、气体和电。
//! 原则：质量和热量守恒；化学过程的时间整体加快 `SPEED` 倍，这是唯一的“游戏化”倍率。
mod air;
mod cast;
pub(crate) mod flow;
mod kiln;
mod haste;
mod lapse;
mod melt;
mod tools;
mod vessel;

use crate::world::field::*;
use melt::{icy, Spot};
use crate::base::math::*;
use crate::content::matter::*;
use crate::world::sim::*;

pub const SPEED: f32 = 8.0;
/// 草火烤旁边东西的火力（kW/平方米），和火苗的温度
pub(super) const GRASS_FIRE: f32 = 60.0;
pub(super) const GRASS_FLAME: f32 = 800.0;
/// 法杖的火对着冰和水烧时的火力（kW）。化一公斤冰、烧干一公斤水要多少热量是真实的，只是火很猛
const FLAME: f32 = 16000.0;

fn radiate(t: f32, air: f32) -> f32 {
    // 对流 + 辐射散热 kW/m²
    let k = |t: f32| (t + 273.0).max(0.0).powi(4);
    0.02 * (t - air) + 5.67e-11 * 0.9 * (k(t) - k(air))
}

/// 冰摆在暖和的空气里，吸热再快这么多倍：半吨的一块十几分钟化完，拳头大的一两分钟
const MILD: f32 = 20.0;
/// 在空气里每平方米散多少热（kW，吸热为负）
fn airing(m: &Material, t: f32, air: f32) -> f32 {
    radiate(t, air) * if icy(m) && air > t { MILD } else { 1.0 }
}

/// 降到着火点的几成以下才算灭透，不会自己复燃
const EMBER: f32 = 0.5;
/// 闷着的时候每秒自己热起来着火点的几成
const GLOW: f32 = 0.025;

/// 露天的湿东西自己变干：每平方米每秒蒸发多少公斤
const DRY: f32 = 0.001;

/// 火焰够得着多远：四周和上方（米）
fn reach(area: f32) -> (f32, f32) {
    (0.25 + 0.3 * area.sqrt().min(1.5), 0.5 + 0.9 * area.sqrt().min(1.5))
}
/// 燃着的部件（外接盒 a）分给旁边部件（外接盒 b）的份额：上方最多，侧面次之
fn warmth(a: (Vec3, Vec3), area: f32, b: (Vec3, Vec3), other: f32) -> f32 {
    let side = (b.0 - a.1).max(a.0 - b.1).max(Vec3::ZERO);
    let d = vec3(side.x, 0.0, side.z).length() / reach(area).0;
    (1.0 - d).max(0.0) * if b.1.y > a.1.y { 1.0 } else { 0.45 } * other.min(area * 1.5)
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
        self.heat_all(i, q, Spot::All);
    }
    fn heat_all(&mut self, i: usize, q: f32, spot: Spot) {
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
        if m.melts.is_some() && !is_mix && t > m.melt {
            let x = (t - m.melt) * c / m.latent;
            t = m.melt;
            self.melt(i, x, spot);
        }
        self.parts[i].t = t.clamp(-120.0, 3000.0);
    }
    /// 烧透了断下来的木块四面透风，比整块的木料烧得快
    fn draught(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        if p.level > 0 && p.char > 0.95 && !self.lib().get(p.mat).soft { 4.0 } else { 1.0 }
    }
    /// 一堆火药整个炸开
    fn blow(&mut self, i: usize, r: usize) {
        let (at, kg) = (self.pos(i), self.parts[i].mass);
        self.react_event(r, at);
        self.pending.push((at, kg * self.pg.lib.reactions[r].heat));
        self.remove(i);
    }
    /// 烧得滚烫的玻璃突然受冷会炸裂。平时淋雨、泼水碰不到这么大的温差
    fn quench(&mut self, i: usize) {
        let p = &self.parts[i];
        if p.t > 250.0 && p.level == 0 && p.mix.is_none() && self.lib().get(p.mat).brk == Break::Shatter {
            let at = self.pos(i);
            self.fracture(i, at);
        }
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
    /// 每步都叫，四步算完一轮（dt 是一轮的时间）：每步算四分之一的部件，外加一件全局的事。
    /// 一轮里每样只算一次，次序不变；着大火时不会全挤在同一步
    pub(crate) fn chemistry(&mut self, dt: f32) {
        let ct = dt * SPEED;
        let turn = self.ticks as usize % 4;
        match turn {
            0 => {
                self.touch_liquids(ct);
                self.cling(dt);
                self.contacts(ct);
            }
            1 => {
                self.gases(dt);
                self.soft_chemistry(dt);
            }
            2 => {
                let pg = self.pg.clone();
                let mut rng = self.rng.clone();
                self.field.step(&pg.lib, dt, &mut rng);
                self.rng = rng;
            }
            _ => self.field_reacts(ct),
        }
        // 这一轮里新生成的排在最后，轮到了就算
        for i in (turn..self.parts.len()).step_by(4) {
            if !self.parts[i].alive {
                continue;
            }
            self.parts[i].power = (self.parts[i].power - dt).max(0.0);
            let p = &mut self.parts[i];
            if p.wet > 0.0 && p.t > 0.0 {
                p.wet = (p.wet - DRY * p.area * p.scale * p.scale * dt).max(0.0);
            }
            if self.parts[i].mix.is_some() {
                self.vessel(i, dt, ct);
            } else {
                self.thermal(i, ct);
            }
            self.note_warm(i);
        }
        if turn == 3 {
            self.turn_warm();
        }
        if self.ticks % 16 == 0 {
            let src: Vec<usize> =
                (0..self.parts.len()).filter(|i| self.parts[*i].alive && self.parts[*i].battery).collect();
            if !src.is_empty() {
                self.electrify(&src, 0.6);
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
            self.mingle(a, b, ct);
        }
    }
    /// 两个部件的材料互相反应。返回有没有在反应
    fn mingle(&mut self, a: usize, b: usize, ct: f32) -> bool {
        let pg = self.pg.clone();
        let Some(&r) = pg.lib.pair.get(&(self.parts[a].mat, self.parts[b].mat)) else { return false };
        let rx = &pg.lib.reactions[r];
        if self.parts[a].t.max(self.parts[b].t) < rx.at {
            return false;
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
        true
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
        let (on_a, on_b) = (self.beside(b, a), self.beside(a, b));
        self.heat_at(a, -q, on_a);
        self.heat_at(b, q, on_b);
    }
    pub fn ignite_part(&mut self, i: usize) {
        self.ignite_near(i, 0.0)
    }
    /// 紧挨着比燃点热得多的东西时，局部先着火，整体不必都到燃点
    pub(crate) fn ignite_near(&mut self, i: usize, source: f32) {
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
        // 盖严了的木炭没有气，烫着也不着
        if self.lib().get(p.mat).phase == Phase::Powder && self.smothered(i) {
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
        let q = (airing(lib.get(self.parts[i].mat), self.parts[i].t, air) * area * ct).abs().min(dt0.abs() * c * 0.3) * dt0.signum();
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
                self.blow(i, r);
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
            if self.ember(i).is_some() && !self.under(at) && self.oxygen(at) && !self.smothered(i) {
                self.glow(i, r, q.max(0.0), ct);
            }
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
        if self.smothered(i) {
            return self.char_slowly(i, r, area, ct);
        }
        let p = &self.parts[i];
        let x = (rx.rate * area * ct * self.draught(i)).min(p.mass);
        let heat = x * rx.heat;
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        p.mass -= x;
        p.char = (p.char + x / p.mass0 * 2.5).min(1.0);
        p.t = (p.t + heat * 0.35 / c).min(rx.flame);
        // 固体残渣最后一次性留下
        let stub = p.mass < p.mass0 * 0.25;
        // 大块木料烧透了先断开、掉下来，断块接着烧到剩一点；不会整块凭空没了
        let snap = stub && p.level == 0 && p.vol > 0.025 && !lib.get(p.mat).soft;
        let gone = p.mass < p.mass0 * if p.level > 0 && !lib.get(p.mat).soft { 0.12 } else { 0.25 };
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
            if snap {
                self.burst(i, at, 3);
            } else {
                self.remove(i);
            }
        } else {
            self.resize(i);
        }
    }
    /// 明火压灭了，里头还闷着：烧焦过、没湿透、还比着火点的一半热。返回着火点。
    /// 画面上还在冒烟的条件和这里一样（view 里），改的话两边一起改
    pub(crate) fn ember(&self, i: usize) -> Option<f32> {
        let p = &self.parts[i];
        let rx = &self.lib().reactions[*self.lib().solo.get(&p.mat)?];
        let still = p.alive && !p.burning && p.mix.is_none() && rx.air > 0.0 && !rx.blast && p.char > 0.03 && p.wet <= 0.02 * p.mass;
        (still && p.t > rx.at * EMBER).then_some(rx.at)
    }
    /// 闷着的炭火自己慢慢热起来，热到着火点又会着。lost 是这一轮散掉的热，也要靠烧补上
    fn glow(&mut self, i: usize, r: usize, lost: f32, ct: f32) {
        let pg = self.pg.clone();
        let rx = &pg.lib.reactions[r];
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        let x = ((lost + c * rx.at * GLOW * ct / SPEED) / (rx.heat * 0.35)).min(p.mass * 0.01);
        p.mass -= x;
        p.char = (p.char + x / p.mass0 * 2.5).min(1.0);
        p.t += x * rx.heat * 0.35 / c;
    }
    /// 火焰把热量分给周围：上方最多，侧面次之；没有邻居时大部分散到空气里
    fn spread(&mut self, i: usize, budget: f32) {
        let (lo, hi) = self.part_aabb(i);
        let area = self.parts[i].area;
        let (r, up) = reach(area);
        let near = self.near(lo - vec3(r, 0.15, r), hi + vec3(r, up, r));
        let mut w = vec![];
        for j in near {
            if j == i || self.parts[j].burning && self.parts[j].t > 700.0 {
                continue;
            }
            w.push((j, warmth((lo, hi), area, self.part_aabb(j), self.parts[j].area)));
        }
        let total: f32 = w.iter().map(|x| x.1).sum::<f32>() + area * 0.6;
        for (j, k) in w {
            let q = budget * k / total;
            let near = self.beside(i, j);
            self.heat_at(j, q, near);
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
        // 隔两轮点一次；四步是一轮，见 chemistry
        if self.ticks / 4 % 3 == 0 {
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
}
