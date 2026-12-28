//! 工具对世界的作用：火、水、寒气、电、锤子，以及“这是什么”的说明。
use super::*;
use crate::world::magnet::response;

/// 闷着火的，寒气每秒只降得下着火点的几成
const SOAK: f32 = 0.18;
/// 一公斤水从凉的到烧成汽带走多少热（千焦）
const BOIL: f32 = 2600.0;
/// 水往里渗多快：每平方米每秒多少公斤
const SEEP: f32 = 2.5;
/// 闷着的地方比开水热多少度
const HEART: f32 = 600.0;
/// 木头这样密实的只有外面一层在闷（米），干草和布松，里外一起闷
const CRUST: f32 = 0.015;
/// 压灭明火只要浇凉最外面薄薄一层：占平时换热那一层的几成
const FILM: f32 = 0.3;
/// 水柱挪开以后，面上那层水还挡得住火多少步
const SHEET: u64 = 20;
/// 水枪一秒出多少公斤水、水冲出来多快（米每秒）：全打在东西上，推力是两样相乘
const HOSE: f32 = 14.0;
const JET: f32 = 60.0 / HOSE;

impl Sim {

    // ───────────── 玩家手段 ─────────────
    /// 火：向命中处输入热量，最高 1300 ℃
    pub fn tool_fire(&mut self, at: Vec3, dt: f32) {
        let r = 0.45;
        self.soft_fire(at, dt);
        for i in self.reached(at, r) {
            if self.parts[i].t < 1300.0 {
                let a = self.parts[i].area.min(0.8);
                // 面上当场化走的，火一直对着冷的一面，给得进去的热多；别的要靠自己往里传
                let shed = self.lib().get(self.parts[i].mat).sheds();
                let kw = 5000.0 * a * (1.0 - shed) + FLAME * shed;
                self.heat_at(i, kw * dt, Spot::Near(at, 0.16));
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
                // 不管是水、油还是化开的蜡，都是同一团火摊在这一片上；铁水、玻璃液比火苗还烫，剩下的是地上的渣
                let wet = |f: &Field, i: usize| f.depth(i) > 0.0 && !f.molten(i) && f.main_liquid(i).is_some_and(|m| pg.lib.get(m).freeze < 400.0);
                if wet(&self.field, c) {
                    // 对着冰面、水面和地上的一摊烧：火舌贴着铺开。冰先化，水再烧热、烧开，薄的一会儿就干
                    let mut round = self.field.around(vec2(at.x, at.z), 0.8);
                    // 挨着冰的水一直停在冰点，热先拿去化冰
                    if round.iter().any(|i| self.field.ice[*i] > 0.0) {
                        round.retain(|i| self.field.ice[*i] > 0.0);
                    }
                    let q = FLAME * dt / round.len() as f32;
                    let mut steam = (vec2(at.x, at.z), 0.0);
                    for i in round {
                        if !wet(&self.field, i) {
                            continue;
                        }
                        // 越接近火苗的温度，热越给不进去
                        let kg = self.field.heat(&pg.lib, i, q * ((1300.0 - self.field.t[i]) / 1200.0).clamp(0.0, 1.0));
                        steam.1 += kg;
                        if kg > 0.0 && self.rng.f() < 0.3 {
                            steam.0 = self.field.pos(i);
                        }
                    }
                    if steam.1 > 0.0 {
                        self.signs.vent(at, steam.1);
                        self.fx.push(Fx::Steam { p: vec3(steam.0.x, at.y, steam.0.y), kg: steam.1 });
                    }
                } else if self.field.t[c] < 1300.0 {
                    // 干了还是湿的，再烤一会儿才干透
                    self.field.damp[c] = (self.field.damp[c] - 0.5 * dt).max(0.0);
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
    /// 这会儿正浇着水
    pub(super) fn drenched(&self, i: usize) -> bool {
        !self.doused.is_empty() && self.doused.get(&i).is_some_and(|t| self.ticks <= t + SHEET)
    }
    /// 烧着或闷着、还没湿透：返回着火点
    fn heart(&self, i: usize) -> Option<f32> {
        let p = &self.parts[i];
        let rx = &self.lib().reactions[*self.lib().solo.get(&p.mat)?];
        let hot = rx.air > 0.0 && !rx.blast && p.char > 0.03 && p.t > rx.at * EMBER;
        (hot && p.wet <= 0.02 * p.mass).then_some(rx.at)
    }
    /// 水浇在烧着的东西上：先压灭表面的明火，再往里渗，全烧成汽，把闷着的热带出来。
    /// 里头有多少热，就要多少水；没浇透就停手，过一会儿又着。返回用掉几公斤水
    fn souse(&mut self, i: usize, at: f32, kg: f32) -> f32 {
        let c = self.capacity(i) * FILM;
        let m = self.lib().get(self.parts[i].mat);
        let p = &self.parts[i];
        // 松的东西火一着就钻进里头，密实的一层层往里烧
        let (thick, share) = if m.airy() || m.phase == Phase::Powder {
            (p.mass, (p.char + 0.25).min(1.0))
        } else {
            (p.mass.min(p.area * p.scale * p.scale * CRUST * m.density), p.char.max(0.1))
        };
        let core = thick * share * m.cp * HEART;
        let low = at * EMBER;
        // 表面从火苗的温度降到着火点以下，剩下的水才进得去
        let skin = ((p.t - at).max(0.0) * c / BOIL).min(kg);
        let t = p.t - skin * BOIL / c;
        let deep = ((t - low).max(0.0) / (at - low) * core / BOIL).min(kg - skin);
        let used = skin + deep;
        let p = &mut self.parts[i];
        p.t = t - deep * BOIL * (at - low) / core;
        p.burning = false;
        let p = self.pos(i);
        self.signs.vent(p, used);
        self.fx.push(Fx::Steam { p, kg: used });
        used
    }
    pub fn tool_water(&mut self, at: Vec3, dir: Vec3, dt: f32) {
        self.soft_water(at, dir, dt);
        let now = self.ticks;
        self.doused.retain(|_, t| now <= *t + SHEET);
        let pg = self.pg.clone();
        let Some(w) = pg.lib.find("water") else { return };
        let (mut kg, mut warm) = (HOSE * dt, AMBIENT);
        for i in self.contents_at(at) {
            self.parts[i].mix.as_mut().unwrap().add(w, kg);
            kg = 0.0;
        }
        let r = 0.45;
        for i in self.reached(at, r) {
            let m = pg.lib.get(self.parts[i].mat);
            if self.parts[i].mix.is_some() {
                continue;
            }
            // 粉末松散，水一泼就渗到底
            let loose = if m.phase == Phase::Powder { 8.0 } else { 1.0 };
            if let Some(at) = self.heart(i) {
                self.doused.insert(i, self.ticks);
                let used = self.souse(i, at, kg.min(SEEP * dt * self.parts[i].area.min(1.0) * loose));
                kg -= used;
                continue;
            }
            let p = &mut self.parts[i];
            let cap = (m.absorb * p.mass).min(p.area * 1.2 * loose).max(0.0);
            p.wet = (p.wet + SEEP * dt * p.area.min(1.0) * loose).min(cap.max(p.wet));
            p.burning = false;
            // 浇在冰上：水凉下来，冰化掉一层
            if icy(m) && p.t <= m.melt && kg > 0.0 && warm > m.melt {
                let drop = (warm - m.melt) * 0.8;
                warm -= drop;
                self.heat_at(i, kg * 4.18 * drop, Spot::Near(at, 0.25));
                if !self.parts[i].alive {
                    continue;
                }
            }
            let p = &mut self.parts[i];
            // 冲水先激冷表面，再带走热量
            if p.t > 60.0 {
                self.contact_shock(i, 40.0);
                if !self.parts[i].alive {
                    continue;
                }
                let c = self.capacity(i);
                let q = ((self.parts[i].t - 40.0) * c * 0.5).min(3200.0 * dt);
                self.heat_part(i, -q);
                let at = self.pos(i);
                self.signs.vent(at, q / 2600.0);
                self.fx.push(Fx::Steam { p: at, kg: q / 2600.0 });
                if !self.parts[i].alive {
                    continue;
                }
            }
            if self.lib().pair.contains_key(&(self.parts[i].mat, w)) {
                // 会和水反应的材料：水留在它脚下
                let at = self.pos(i);
                self.field.add_liquid(&pg.lib, at, w, kg * 0.5, AMBIENT);
            }
            if !self.is_fixed(i) {
                let at = self.pos(i);
                let b = &mut self.phys.bodies[self.parts[i].body];
                // 轻的碎渣跟着水走，不会比水还快
                let most = (JET - b.velocity_at_point(at).dot(dir)).max(0.0) / dir.dot(response(b, at, dir)).max(1e-9);
                b.apply_impulse_at_point(dir * (JET * HOSE * dt).min(most), at, true);
            }
        }
        if kg > 0.0 {
            // 浇在熔岩上，嘶的一声全成了汽
            if self.field.cell(at.x, at.z).is_some_and(|c| self.field.molten(c) && self.field.t[c] > 120.0) {
                self.signs.vent(at, kg);
                self.fx.push(Fx::Steam { p: at, kg });
                self.event("lava_quench");
            }
            self.field.add_liquid(&pg.lib, at, w, kg, warm);
        }
        for (x, z) in [(0.0, 0.0), (0.5, 0.0), (-0.5, 0.0), (0.0, 0.5), (0.0, -0.5f32)] {
            if let Some(c) = self.field.cell(at.x + x, at.z + z) {
                self.field.wet(c, 4.0 * dt);
            }
        }
    }
    pub fn tool_cold(&mut self, at: Vec3, dt: f32) {
        self.soft_cold(at, dt);
        let pg = self.pg.clone();
        let r = 0.6;
        for i in self.reached(at, r) {
            if self.parts[i].t > -60.0 {
                let a = self.parts[i].area.min(1.0);
                // 冷雾裹住火苗，断了气也带走热：比正在烧出来的热大得多，几秒压灭一处。
                // 明火没了以后，里头的热要一点点透出来，还得再喷几秒才灭透
                let q = if self.parts[i].burning { 6000.0 * a } else { 2200.0 * a };
                let q = self.ember(i).map_or(q, |at| q.min(self.capacity(i) * at * SOAK));
                self.contact_shock(i, -60.0);
                self.heat_part(i, -q * dt);
                let at = self.lib().solo.get(&self.parts[i].mat).map_or(300.0, |r| self.lib().reactions[*r].at);
                self.parts[i].burning &= self.parts[i].t > at;
            }
        }
        for i in self.contents_at(at) {
            if self.parts[i].t > -60.0 {
                self.heat_part(i, -4000.0 * dt);
            }
        }
        for i in self.field.around(vec2(at.x, at.z), 1.5) {
            let d = self.field.pos(i).distance(vec2(at.x, at.z));
            // 水面冻厚了就不再往下降温，寒气都花在结冰上
            let floor = if self.field.ice[i] > 0.0 { self.field.frost_at(i) - 15.0 } else { -40.0 };
            if d < 1.5 && self.field.t[i] > floor {
                self.field.fire[i] = 0.0;
                // 寒气对水面的功率特别大，几秒内就能冻出承重冰层
                self.field.heat(&pg.lib, i, -9000.0 * (1.2 - d / 1.5) * dt);
            }
        }
    }
    /// 电火花落在部件上：干的火药当场就炸，绳子、布和干草着火，木头只烫一下
    fn spark(&mut self, i: usize, at: Vec3) {
        self.heat_at(i, 900.0 * self.parts[i].area.min(1.0), Spot::Near(at, 0.12));
        let dry = self.parts[i].wet <= 0.02 * self.parts[i].mass;
        match self.lib().solo.get(&self.parts[i].mat).copied().filter(|r| self.lib().reactions[*r].blast) {
            Some(r) if dry && self.parts[i].mix.is_none() => self.blow(i, r),
            _ => self.ignite_part(i),
        }
    }
    pub fn tool_zap(&mut self, from: Vec3, at: Vec3, hit: Option<usize>) {
        self.fx.push(Fx::Spark { a: from, b: at });
        self.jolt(from, at, 30.0);
        self.soft_spark(at);
        if let Some(i) = hit {
            self.spark(i, at);
            self.damage(i, 120.0, at);
            if self.parts[i].alive && self.conductive(i) {
                self.electrify(&[i], 1.5);
            }
        } else {
            let near = self.near(at - Vec3::splat(0.4), at + Vec3::splat(0.4));
            let c: Vec<usize> = near.into_iter().filter(|i| self.conductive(*i)).collect();
            if !c.is_empty() {
                self.electrify(&c, 1.5);
            }
            self.zap_water(at);
            if let Some(c) = self.field.cell(at.x, at.z) {
                self.field.ignite(c);
                // 油面上落一点火星就着
                let (f, lib) = (&self.field, self.lib());
                let hot = f.kinds.iter().zip(&f.liq).filter(|(_, l)| l.at(c) > 0.0004).filter_map(|(m, _)| lib.burns(*m)).map(|r| r.at + 50.0).reduce(f32::max);
                if let Some(t) = hot {
                    self.field.wake(c);
                    self.field.t[c] = self.field.t[c].max(t);
                }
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
    /// 用随身的旧锤砸
    pub fn tool_hit(&mut self, i: usize, at: Vec3, dir: Vec3) -> crate::world::heft::Struck {
        self.wield(&crate::world::heft::Heft::HAMMER, i, at, dir)
    }
    /// 砸开一小片冰面，返回有没有冰
    pub fn crack(&mut self, at: Vec3, r: f32) -> bool {
        let mut hit = false;
        for i in self.field.around(vec2(at.x, at.z), r) {
            hit |= self.field.chip(i);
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
