//! 化学：传热、燃烧、相变、反应、气体和电。
//! 原则：质量和热量守恒；化学过程的时间整体加快 `SPEED` 倍，这是唯一的“游戏化”倍率。
mod air;
mod blend;
mod anneal;
mod seep;
mod season;
mod cast;
mod dust;
pub(crate) mod flow;
mod fuse;
mod kiln;
mod haste;
pub(crate) mod joule;
mod lapse;
mod melt;
mod pools;
pub(crate) mod press;
mod swell;
mod tools;
mod vessel;

pub(crate) use fuse::Bang;
use crate::world::field::*;
use anneal::{glassy, BROKEN, tops, COVERED, LOOSE, OVER, SHELTER};
use melt::{icy, Spot};
use crate::base::math::*;
use crate::content::matter::*;
use crate::world::sim::*;

/// 烧得再猛，沸腾的液体每平方米湿着的壁上一秒（化学钟）最多吃进这么多热（千焦）。水理想情形下约一兆瓦，锅壁不匀，算一半
const BOILING: f32 = 500.0;
/// 水浅到几米，就盖不满一片底了
const PUDDLE: f32 = 0.01;
pub const SPEED: f32 = 8.0;
/// 草火烤旁边东西的火力（kW/平方米），和火苗的温度
pub(crate) const GRASS_FIRE: f32 = 60.0;
pub(super) const GRASS_FLAME: f32 = 800.0;
/// 比这还热的铁和玻璃，挨着就焊在一起
const WELD: f32 = 1000.0;
/// 多烫的东西挨着干草丛就着，草有多高（米）
const GRASS_AT: f32 = 350.0;
const GRASS_TALL: f32 = 0.12;
/// 法杖的火对着冰和水烧时的火力（kW）。化一公斤冰、烧干一公斤水要多少热量是真实的，只是火很猛
const FLAME: f32 = 16000.0;

pub(crate) fn radiate(t: f32, air: f32) -> f32 {
    // 对流 + 辐射散热 kW/m²
    let k = |t: f32| (t + 273.0).max(0.0).powi(4);
    0.02 * (t - air) + 5.67e-11 * 0.9 * (k(t) - k(air))
}

/// 冰摆在暖和的空气里，吸热再快这么多倍：半吨的一块十几分钟化完，拳头大的一两分钟
const MILD: f32 = 20.0;
/// 在空气里每平方米散多少热（kW，吸热为负）
fn airing(m: &Material, t: f32, air: f32) -> f32 {
    radiate(t, air) * if m.melts.is_some() && m.melt < air { MILD } else { 1.0 }
}

/// 有骨架的东西：烧到这么多分之一就全黑了；烧到几成就整个烧白
const SCORCH: f32 = 8.0;
const WHITEN: f32 = 0.45;
/// 降到着火点的几成以下才算灭透，不会自己复燃
const EMBER: f32 = 0.5;
/// 闷着的时候每秒自己热起来着火点的几成
const GLOW: f32 = 0.025;

/// 露天的湿东西自己变干：每平方米每秒蒸发多少公斤
const DRY: f32 = 0.001;
/// 比四周热多少度，干得快几倍：每热十二度快一倍
fn steaming(over: f32) -> f32 {
    (over / 12.0).exp2().clamp(1.0, 128.0)
}

/// 火焰够得着多远：四周和上方（米）
fn reach(area: f32) -> (f32, f32) {
    (0.25 + 0.3 * area.sqrt().min(1.5), 0.5 + 0.9 * area.sqrt().min(1.5))
}
/// 火苗够不着的地方，火光还能烤到多远（米），和贴着火苗时比分到几成
const GLARE: (f32, f32) = (1.6, 0.16);
/// 火苗顺着风斜过去：每米每秒的风斜多少米，最多斜多少
const LEAN: (f32, f32) = (0.25, 1.2);
/// 每米每秒的风让炭火烧快几成
const FAN: f32 = 0.2;
/// 导热比这还慢的（砖、陶）算炉墙；火苗至少这么热
const WALL: f32 = 1.0;
const DULL_RED: f32 = 900.0;
/// 火光隔几轮算一次，一次给足
const TURNS: u64 = 4;

impl Sim {
    /// 参与换热的热容 kJ/K：热量只来得及进入表层，金属则整体升温
    fn capacity(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let lib = self.lib();
        if let Some(x) = &p.mix {
            return x.items.iter().map(|(m, k)| k * lib.get(*m).cp).sum::<f32>().max(0.05);
        }
        let m = lib.get(p.mat);
        let skin = if m.phase == Phase::Solid && m.conducts || icy(m) {
            // 金属传热快；化得开的一层层化，里头也得一起烤热
            0.3
        } else if m.airy() {
            0.004
        } else {
            0.015
        };
        let kg = p.mass.min(p.area * p.scale * p.scale * skin * m.density).max(0.02);
        kg * m.cp + p.wet * 4.18
    }
    /// 火苗被风吹得往哪边斜多少米
    fn lean(&self) -> Vec2 {
        (self.field.wind * LEAN.0).clamp_length_max(LEAN.1)
    }
    /// 横平竖直摆着，外接盒就是它自己
    fn square(&self, i: usize) -> bool {
        let m = Mat3::from_quat(self.pose(i).rotation);
        [m.x_axis, m.y_axis, m.z_axis].iter().all(|a| a.abs().max_element() > 0.995)
    }
    /// 两块最近的地方，水平隔着多远；没有碰撞体的（锅里的东西）算不隔
    fn spaced(&self, i: usize, j: usize) -> f32 {
        use rapier3d::parry::query::{closest_points, ClosestPoints::WithinMargin};
        let c = |i: usize| self.parts[i].col.and_then(|c| self.phys.colliders.get(c));
        let (Some(a), Some(b)) = (c(i), c(j)) else { return 0.0 };
        match closest_points(&self.pose(i), a.shape(), &self.pose(j), b.shape(), 9.0) {
            Ok(WithinMargin(p, q)) => vec2(p.x - q.x, p.z - q.z).length(),
            _ => 0.0,
        }
    }
    /// 工具对准 at，管得到四周 r 米：斜着摆的按真的表面算，外接盒扫到的不算
    fn reached(&self, at: Vec3, r: f32) -> Vec<usize> {
        let mut v = self.near(at - Vec3::splat(r), at + Vec3::splat(r));
        v.retain(|i| {
            let col = self.parts[*i].col.and_then(|c| self.phys.colliders.get(c));
            self.square(*i) || col.is_none_or(|c| c.shape().distance_to_point(&self.pose(*i), at, true) < r * 1.2)
        });
        v
    }
    /// 燃着的 i（外接盒 a）分给旁边的 j（外接盒 b）的份额：火苗燎到的，和火光烤到的。
    /// 上方最多，侧面次之；远近按两块的表面算，和怎么摆无关
    fn warmth(&self, i: usize, a: (Vec3, Vec3), j: usize, b: (Vec3, Vec3)) -> (f32, f32) {
        let area = self.parts[i].area;
        let r = reach(area).0;
        let off = (b.0 - a.1).max(a.0 - b.1).max(Vec3::ZERO);
        let mut d = vec2(off.x, off.z).length();
        let lean = self.lean();
        if d < r + GLARE.0 + lean.length() && !(self.square(i) && self.square(j)) {
            d = d.max(self.spaced(i, j));
        }
        // 顺风的一侧等于离火近些，逆风的一侧等于远些；挨着的照样挨着
        let to = b.0 + b.1 - a.0 - a.1;
        let to = vec2(to.x, to.z).normalize_or_zero();
        let lean = lean.dot(to);
        d = if lean > 0.0 { (d - lean).max(0.0) } else { d * (1.0 - lean / r) };
        let k = if b.1.y > a.1.y { 1.0 } else { 0.45 } * self.parts[j].area.min(area * 1.5);
        ((1.0 - d / r).max(0.0) * k, (1.0 - d / (r + GLARE.0)).max(0.0).powi(2) * GLARE.1 * k)
    }
    /// 湿东西慢慢变干；热的干得快，水汽带走热
    fn dry_off(&mut self, i: usize, dt: f32) {
        let p = &self.parts[i];
        if p.wet <= 0.0 || p.t <= 0.0 {
            return;
        }
        let over = if p.t > AMBIENT + 1.0 { p.t - self.air(self.pos(i)).max(AMBIENT) } else { 0.0 };
        let k = steaming(over);
        let area = p.area * p.scale * p.scale;
        let base = DRY * area * dt;
        // 只剩薄薄一点潮气时，没几处还在冒汽
        let film = (p.wet / (0.1 * area).max(1e-6)).min(1.0);
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        let more = (base * (k - 1.0) * film).min(over.max(0.0) * c * 0.3 / 2257.0);
        let x = (base + more).min(p.wet);
        p.wet -= x;
        p.t -= (x - base).max(0.0) * 2257.0 / c;
        let (done, wood) = (p.wet <= 1e-4 && p.mass > 0.5, p.mat);
        if k > 2.0 {
            let at = self.pos(i);
            self.signs.vent(at, x);
        }
        if k > 8.0 && (self.ticks / 4 + i as u64) % 10 == 0 {
            let at = self.pos(i);
            self.fx.push(Fx::Steam { p: at, kg: x * 10.0 });
        }
        if done {
            self.parts[i].wet = 0.0;
            if k > 2.0 && self.lib().get(wood).timber() {
                self.event("dried");
            }
        }
    }
    /// 给部件加热 q（kJ，可为负）。先蒸发水分，再熔化，剩余的才升温
    pub fn heat_part(&mut self, i: usize, q: f32) {
        self.heat_all(i, q, Spot::All, 0.0);
    }
    fn heat_all(&mut self, i: usize, q: f32, spot: Spot, dt: f32) {
        if !self.parts[i].alive || q == 0.0 {
            return;
        }
        let c = self.capacity(i);
        let m = self.pg.lib.get(self.parts[i].mat).clone();
        let is_mix = self.parts[i].mix.is_some();
        let p = &mut self.parts[i];
        let was = p.t;
        let mut t = was + q / c;
        if p.wet > 0.0 && t > 100.0 {
            let x = ((t - 100.0) * c / 2257.0).min(p.wet);
            p.wet -= x;
            t -= x * 2257.0 / c;
            let dry = p.wet <= 1e-4 && p.mass > 0.5;
            let at = self.pos(i);
            self.signs.vent(at, x);
            if self.rng.f() < 0.3 {
                self.fx.push(Fx::Steam { p: at, kg: x });
            }
            if dry {
                self.parts[i].wet = 0.0;
                if self.lib().get(self.parts[i].mat).timber() {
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
        // 先看退没退磁，裂出来的碎块才跟着没了磁性
        if m.magnet > 0.0 {
            self.demagnetize(i);
        }
        if !is_mix && self.parts[i].alive {
            self.anneal(i, was, dt);
            self.swell(i);
        }
    }
    /// 烧透了断下来的木块四面透风，比整块的木料烧得快
    fn draught(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let m = self.lib().get(p.mat);
        let split = if p.level > 0 && p.char > 0.95 && !m.soft { 4.0 } else { 1.0 };
        // 炭火迎着风烧得旺
        let split = split * if self.in_oxygen(self.pos(i)) { 3.0 } else { 1.0 };
        split * if m.phase == Phase::Powder { 1.0 + FAN * self.field.wind.length() } else { 1.0 }
    }
    /// 一堆火药整个炸开
    fn blow(&mut self, i: usize, r: usize) {
        let (at, kg) = (self.pos(i), self.parts[i].mass);
        self.react_event(r, at);
        self.pending.push((at, kg * self.pg.lib.reactions[r].heat));
        self.remove(i);
    }
    /// 烧着的东西有 kg 公斤不是烧掉的，是化走、蚀走的：起头的分量跟着减，烧完留多少灰只按真烧掉的算
    fn unburnt(&mut self, i: usize, kg: f32) {
        // 还没烧过的不急，着起来那一刻再从头算
        if self.parts[i].char > 0.0 && kg > 0.0 {
            self.rebase(i, kg);
        }
    }
    /// 起头的分量减去 kg（负的是添上），大小不变
    fn rebase(&mut self, i: usize, kg: f32) {
        let p = &mut self.parts[i];
        let k = (1.0 - kg / p.mass0).max(0.02);
        p.mass0 *= k;
        if p.lump.is_none() {
            p.size *= k.cbrt();
            p.vol *= k;
            p.area *= k.powf(2.0 / 3.0);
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
    /// 从 i 上取走最多 kg 公斤，剩得太少就整个没了。返回取走几公斤
    pub fn take_off(&mut self, i: usize, kg: f32) -> f32 {
        let got = kg.min(self.parts[i].mass);
        self.parts[i].mass -= got;
        self.shrunk(i);
        got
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
                let pg = self.pg.clone();
                self.field.catch_up(&pg.lib, dt, true);
                self.contacts(ct);
            }
            1 => {
                self.gases(dt);
                self.soft_chemistry(dt);
                let pg = self.pg.clone();
                self.field.catch_up(&pg.lib, dt, false);
            }
            2 => {
                self.field.begin(dt);
            }
            _ => {
                self.field.react = Chore::new(self.field.live());
                self.signs.settle(dt);
            }
        }
        // 水流、草火和地面上的反应：平时各在一步里算完，水和火铺开一大片时分在四步
        let pg = self.pg.clone();
        let mut rng = self.rng.clone();
        self.field.share(&pg.lib, dt, &mut rng);
        self.rng = rng;
        if turn == 2 {
            self.strew(false);
        }
        self.field_reacts(ct);
        // 这一轮里新生成的排在最后，轮到了就算
        for i in (turn..self.parts.len()).step_by(4) {
            if !self.parts[i].alive {
                continue;
            }
            self.parts[i].power = (self.parts[i].power - dt).max(0.0);
            self.dry_off(i, dt);
            if self.pg.lib.get(self.parts[i].mat).seeps.is_some() {
                self.seep(i, dt);
            }
            if self.parts[i].mix.is_some() {
                self.vessel(i, dt, ct);
            } else {
                if !self.clouds.is_empty() && self.pg.lib.airs.contains(&self.parts[i].mat) {
                    self.rob_gas(i, ct);
                }
                if self.parts[i].alive {
                    self.thermal(i, ct);
                }
            }
            self.note_warm(i);
            self.dust_step(i);
        }
        self.seasons();
        if turn == 3 {
            self.turn_warm();
        }
        if self.ticks % 16 == 0 {
            let src: Vec<usize> =
                (0..self.parts.len()).filter(|i| self.parts[*i].alive && self.parts[*i].battery).collect();
            if !src.is_empty() {
                self.electrify(&src, 0.6);
            } else {
                self.magnets.disconnect();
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
                if (p.t - q.t).abs() > 3.0 || p.body != q.body && p.t.min(q.t) > 25.0 && icy(lib.get(p.mat)) && icy(lib.get(q.mat)) || lib.pair.contains_key(&(p.mat, q.mat)) {
                    pairs.push((a, b));
                }
            }
        }
        // 烧起来的粉末会互相散进去，被产物隔开一点也接着反应；凉着就能反应的，要倒在一堆
        for a in 0..self.parts.len() {
            let p = &self.parts[a];
            if !p.alive || p.t < 500.0 && !lib.eager.contains(&p.mat) || p.mix.is_some() || lib.get(p.mat).phase != Phase::Powder {
                continue;
            }
            let (m, c) = (p.mat, self.pos(a));
            let e = Vec3::splat(if p.t < 500.0 { 0.08 } else { 0.35 });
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
            if self.parts[a].alive && self.parts[b].alive {
                self.mingle(a, b, ct);
            }
            if self.parts[a].alive && self.parts[b].alive {
                self.cleave_to(a, b);
            }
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
        // 电流正烧着的导体，温度记的是中间那一段，两头贴着铜板凉一些，不拿它拉低中间
        let metal = |i: usize| self.lib().get(self.parts[i].mat).conducts;
        if (self.wires.contains(&a) || self.wires.contains(&b)) && metal(a) && metal(b) {
            return;
        }
        let d = self.parts[a].t - self.parts[b].t;
        if d.abs() < 1.0 {
            return;
        }
        let lib = self.lib();
        let (ma, mb) = (lib.get(self.parts[a].mat), lib.get(self.parts[b].mat));
        let k = 2.0 * ma.k * mb.k / (ma.k + mb.k).max(1e-3);
        // 沙粒之间是空的，盖在玻璃上吸热慢
        let k = if glassy(ma) && mb.phase == Phase::Powder || glassy(mb) && ma.phase == Phase::Powder { k * LOOSE } else { k };
        let area = self.parts[a].area.min(self.parts[b].area) * 0.25;
        let (ca, cb) = (self.capacity(a), self.capacity(b));
        let eq = d * ca * cb / (ca + cb);
        let q = (k * area * d * ct).abs().min(eq.abs() * 0.4) * d.signum();
        let q = if q > 0.0 { q.min(self.film(b)) } else { -((-q).min(self.film(a))) };
        let skin = self.parts[b].t + eq / cb;
        let solid = ma.phase == Phase::Solid && mb.phase == Phase::Solid;
        let (on_a, on_b) = (self.beside(b, a), self.beside(a, b));
        self.heat_at(a, -q, on_a);
        self.heat_at(b, q, on_b);
        if solid && q != 0.0 {
            self.contact_shock(if d > 0.0 { b } else { a }, skin);
        }
    }
    /// 闷着的容器 i 里的液体还吃得进多少热。没开的随便给；开了以后壁上隔着一层汽，一轮里
    /// 再热也只递得进这么多，多的留在壁上
    fn film(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let Some(x) = p.mix.as_ref().filter(|x| !x.open) else { return f32::INFINITY };
        let lib = self.lib();
        // 离烧开还远，不用细算
        if x.items.iter().all(|q| p.t < lib.get(q.0).boil - 60.0) {
            return ((x.items.iter().map(|q| lib.get(q.0).boil).fold(f32::INFINITY, f32::min) - p.t) * self.capacity(i)).max(0.0);
        }
        let boil = x.boils_at(lib, p.t);
        // 只有湿着的那片壁算数；快烧干了，底上也只剩几洼
        let deep = x.volume(lib) / (std::f32::consts::PI * x.r * x.r);
        let area = std::f32::consts::PI * x.r * (x.r * (deep / PUDDLE).min(1.0) + 2.0 * deep.min(x.h));
        ((boil - p.t) * self.capacity(i) + BOILING * area * 4.0 * DT * SPEED).max(0.0)
    }
    pub fn ignite_part(&mut self, i: usize) {
        self.ignite_near(i, 0.0)
    }
    /// 紧挨着比燃点热得多的东西时，局部先着火，整体不必都到燃点
    pub(crate) fn ignite_near(&mut self, i: usize, source: f32) {
        if self.parts[i].burning || !self.parts[i].alive || self.parts[i].mix.is_some() || self.drenched(i) || self.dust_off(i) {
            return;
        }
        let p = &self.parts[i];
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
            self.settled_heat(i);
            return;
        }
        let air = self.air(self.pos(i));
        let hot = (self.parts[i].t - air).abs() > 1.0;
        if !hot && !self.parts[i].burning {
            self.settled_heat(i);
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
        let glass = glassy(lib.get(self.parts[i].mat));
        // 玻璃盖着凉得慢，不会裂
        let q = if glass && q > 0.0 && self.parts[i].t > 120.0 { q * self.shelter(i) } else { q };
        let q = if q > 0.0 { q * self.hearth(i) } else { q };
        self.heat_all(i, -q, Spot::All, ct / SPEED);
        if self.parts[i].alive && self.parts[i].t > GRASS_AT && !self.parts[i].burning && self.ticks / 4 % 8 == i as u64 % 8 {
            self.char_grass(i);
        }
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
                if !self.parts[i].alive {
                    rx.out.iter().filter(|o| lib.get(o.0).phase == Phase::Solid).for_each(|o| self.sweep_up(o.0, at));
                }
            }
            return;
        }
        if !self.parts[i].burning {
            if self.ember(i).is_some() && self.in_oxygen(at) {
                // 带火星的木条伸进氧气里，又着起来
                self.parts[i].t = rx.at + 20.0;
                self.happened.insert("relit".into());
            }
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
        if p.char <= 0.0 && p.mass < p.mass0 * 0.999 {
            // 着火以前化掉、蚀掉的不算烧掉的
            self.rebase(i, p.mass0 - p.mass);
        }
        let p = &self.parts[i];
        let x = (rx.rate * area * ct * self.draught(i)).min(p.mass);
        let heat = x * rx.heat;
        let c = self.capacity(i);
        let p = &mut self.parts[i];
        // 有机质烧掉，骨架还立着：先焦黑，外面一层烧透了，原地变白
        // 越烧越重的（铝）留下的是另一样东西，烧完才落下来
        let frame = rx.out.iter().find(|o| lib.get(o.0).phase == Phase::Solid && o.1 < 1.0).copied();
        let kept = frame.map_or(0.0, |o| o.1);
        p.mass -= x * (1.0 - kept);
        p.char = (p.char + x / p.mass0 * if frame.is_some() { SCORCH } else { 2.5 }).min(1.0);
        p.t = (p.t + heat * 0.35 / c).min(rx.flame);
        if let Some((bone, left)) = frame {
            if p.mass <= p.mass0 * (1.0 - (1.0 - left) * WHITEN) {
                (p.mat, p.mass, p.burning, p.char) = (bone, p.mass0 * left, false, 0.0);
                p.mass0 = p.mass;
                // 白骨架不再一层层化，用不着记哪一格化了多少
                p.lump = None;
                let hp = self.toughness(i);
                (self.parts[i].hp, self.parts[i].hp0) = (hp, hp);
                self.collider(i);
            }
            return self.spread(i, heat * 0.45);
        }
        // 固体残渣最后一次性留下
        let stub = p.mass < p.mass0 * 0.25;
        // 大块木料烧透了先断开、掉下来，断块接着烧到剩一点；不会整块凭空没了
        let snap = stub && p.level == 0 && p.vol > 0.025 && !lib.get(p.mat).soft;
        let gone = p.mass < p.mass0 * if p.level > 0 && !lib.get(p.mat).soft { 0.12 } else { 0.25 };
        self.spread(i, heat * 0.45);
        if gone {
            // 剩下的那点要么断成块接着烧，要么这就烧光，灰一起算
            let burnt = self.parts[i].mass0 - if snap { self.parts[i].mass } else { 0.0 };
            for (o, w) in &rx.out {
                if lib.get(*o).phase != Phase::Gas && *o != self.parts[i].mat {
                    self.emit(*o, burnt * w, at, self.parts[i].t * 0.6);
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
    pub fn ember(&self, i: usize) -> Option<f32> {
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
    /// 滚烫的东西贴着草，从头到尾挨着的草都点着
    fn char_grass(&mut self, i: usize) {
        let p = &self.parts[i];
        let he = crate::content::geom::half_extents(&p.geo, p.size * p.scale);
        let ax = he.max_position();
        let pose = self.pose(i);
        let n = (he[ax] / 0.25).ceil().min(8.0) as i32;
        for k in -n..=n {
            let mut v = Vec3::ZERO;
            v[ax] = he[ax] * k as f32 / n.max(1) as f32;
            let q = pose.transform_point(v);
            if let Some(c) = self.field.cell(q.x, q.z).filter(|c| q.y - he.min_element() - self.field.h[*c] < GRASS_TALL) {
                self.field.ignite(c);
            }
        }
    }
    /// 火焰把热量分给周围：上方最多，侧面次之；没有邻居时大部分散到空气里
    fn spread(&mut self, i: usize, budget: f32) {
        let (lo, hi) = self.part_aabb(i);
        let area = self.parts[i].area;
        let (r, up) = reach(area);
        // 火光隔几轮算一次，免得大火里人人都查一大圈
        let glare = (self.ticks / 4 + i as u64) % TURNS == 0;
        let r = if glare { r + GLARE.0 } else { r } + self.lean().length();
        let near = self.near(lo - vec3(r, 0.15, r), hi + vec3(r, up, r));
        let hot = self.parts[i].t.max(DULL_RED);
        let mut w = vec![];
        for j in near {
            if j == i || self.drenched(j) || self.parts[j].burning && self.parts[j].t > 700.0 {
                continue;
            }
            let (lick, shine) = self.warmth(i, (lo, hi), j, self.part_aabb(j));
            let k = lick + if glare { shine * TURNS as f32 } else { 0.0 };
            // 砖石传热慢，烤透了就把热还给炉膛，越热吸得越少
            let m = self.lib().get(self.parts[j].mat);
            let wall = m.k < WALL && !self.lib().solo.contains_key(&self.parts[j].mat) && self.parts[j].mix.is_none();
            let k = if wall { k * (1.0 - self.parts[j].t / hot).clamp(0.0, 1.0) } else { k };
            if k > 0.0 {
                w.push((j, k));
            }
        }
        let total: f32 = w.iter().map(|x| x.1).sum::<f32>() + area * 0.6;
        for (j, k) in w {
            let q = budget * k / total;
            let near = self.beside(i, j);
            self.heat_at(j, q, near);
            // 容器壁受热，也让内容物受热
            for v in self.pots_on(j) {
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
