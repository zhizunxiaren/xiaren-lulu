//! 离开期间的补算：一组部件收起来以后过去了这么久，火烧到哪、冰化了多少、湿东西干没干。
//! 不按步重算，而是在“着火”“烧完”这些时刻之间直接跨过去，所以离开再久也一样快。
//! 用的速率和 chem.rs 里每步的计算相同。
use super::*;
use crate::base::table::*;
use crate::content::geom::{self, Shape as Geo};
use crate::world::stream::scorch::Flame;

/// 部件烧到剩这么高的比例（长度）就没了，对应质量剩四分之一
const STUB: f32 = 0.63;
/// 比这还烫的才会烤着近旁的东西，和 chem.rs 里一样（度）
const RADIANT: f32 = 180.0;
const NEVER: f64 = f64::INFINITY;

/// 一个部件在离开期间的经历
struct Fate {
    i: usize,
    from: f64,
    span: (Vec3, Vec3),
    air: f32,
    /// 露天，淋得到雨
    open: bool,
    /// 盖严了，焖着烧
    shut: bool,
    /// 四面有几面砖石、土坡挡着，见 kiln.rs 的 hearth
    sides: usize,
    /// 要吸多少热才会着火（或爆炸、分解），一直吸着多少，最多吸过多少（kJ）
    need: f32,
    got: f32,
    most: f32,
    /// 还含多少水、烤掉了多少（自己晾干的不算）；自己晾干得多快（公斤每秒）；烤到比四周热 0、10……80 度要多少 kW，更热就开了
    wet: f32,
    baked: f32,
    base: f32,
    /// 湿着的时候热容多大（kJ/K），原来比四周热多少度，已经又吸了多少热（kJ）
    hold: f32,
    over: f32,
    warm: f32,
    toast: [f32; 9],
    seen: f64,
    /// 旁边的火给的热，和自己散掉的热（kW）
    gain: f32,
    lose: f32,
    /// 着火和熄灭的时刻；gone 表示是烧没的
    lit: f64,
    out: f64,
    gone: bool,
    spent: bool,
    /// 已经一步步算到底了，后面不用再管
    done: bool,
    /// 烧着时够得着谁、各占多少份额，现在给了谁多少（kW）
    near: Vec<(usize, f32)>,
    warms: Vec<(usize, f32)>,
}
impl Fate {
    /// 把吸的热算到这一刻
    fn soak_heat(&mut self, now: f64) {
        let mut dt = (now - self.seen).max(0.0) as f32;
        // 先把水烤干，才热得上去
        if self.wet > 0.0 {
            if self.gain > 0.0 {
                let (rate, lag) = self.drying();
                let lag = lag.min(dt);
                self.warm += self.gain * lag;
                dt -= lag;
                let t = (self.wet / rate).min(dt);
                self.wet -= rate * t;
                self.baked += (rate - self.base) * t;
                dt -= t;
            }
            self.seen = self.seen.max(now);
            if self.wet > 1e-4 {
                return;
            }
            self.wet = 0.0;
        }
        // 越热散得越快：到燃点以前按温度成比例散热，到了以后散得一样快
        if self.need.is_finite() && self.got < self.need {
            let first = self.reach_need().min(dt);
            let (rate, goal) = self.warming();
            self.got = goal + (self.got - goal) * (-rate * first).exp();
            dt -= first;
            if dt > 0.0 {
                self.got = self.need;
            }
        }
        self.got = (self.got + (self.gain - self.lose) * dt).max(0.0);
        self.most = self.most.max(self.got);
        self.seen = self.seen.max(now);
    }
    /// 照现在这样烤，每秒干掉多少公斤水：热到散掉的和水汽带走的正好抵上。还要几秒才热到那样
    fn drying(&self) -> (f32, f32) {
        let k = self.toast.partition_point(|q| *q < self.gain);
        let at = |k: usize| self.base * steaming(10.0 * k as f32);
        let rate = match k {
            0 => self.base,
            9 => at(8) + (self.gain - self.toast[8]) / 2257.0,
            _ => at(k - 1) + (at(k) - at(k - 1)) * (self.gain - self.toast[k - 1]) / (self.toast[k] - self.toast[k - 1]),
        };
        let over = match k {
            0 => 0.0,
            9 => 80.0,
            _ => 10.0 * (k as f32 - 1.0 + (self.gain - self.toast[k - 1]) / (self.toast[k] - self.toast[k - 1])),
        };
        let lag = (self.hold * (over - self.over) - self.warm).max(0.0) / self.gain.max(1e-6);
        (rate.max(self.base), lag)
    }
    /// 每秒向稳定状态靠近多少，稳定时存着多少热
    fn warming(&self) -> (f32, f32) {
        let rate = self.lose.max(1e-6) / self.need;
        (rate, self.gain / rate)
    }
    /// 照现在这样烤，还要几秒到燃点
    fn reach_need(&self) -> f32 {
        let (rate, goal) = self.warming();
        if goal <= self.need {
            return f32::INFINITY;
        }
        ((goal - self.got) / (goal - self.need)).ln().max(0.0) / rate
    }
    fn next(&self) -> f64 {
        if self.lit < NEVER || self.need.is_infinite() || self.gain <= self.lose || self.most >= self.need {
            return NEVER;
        }
        let dry = if self.wet > 0.0 {
            let (rate, lag) = self.drying();
            self.wet / rate + lag
        } else {
            0.0
        };
        self.seen + (dry + self.reach_need()) as f64
    }
}

impl Sim {
    /// ids：部件和它收起来的时刻
    /// flames：这期间烧到它们跟前的草火
    pub(crate) fn lapse(&mut self, ids: Vec<(usize, f64)>, flames: &[Flame]) {
        let now = self.time;
        let ids: Vec<_> = ids.into_iter().filter(|x| now - x.1 > 1.0).collect();
        if ids.is_empty() {
            return;
        }
        let (fx, log) = (self.fx.len(), self.log.len());
        let mut all = self.fates(&ids);
        let lick = self.licks(&all, flames);
        if !lick.is_empty() || all.iter().any(|f| f.lit < NEVER) {
            self.play(&mut all, lick, now);
        }
        self.cook_off(&mut all, now);
        self.leave_ash(&all, now);
        let huddled = self.huddle(&all, now);
        // 锅和锅里的东西一块儿凉
        let mut pots: Set<usize> = Set::default();
        for f in all.iter().filter(|f| !f.done) {
            if !self.parts[f.i].alive || self.parts[f.i].mix.is_none() {
                continue;
            }
            let walls: Vec<&Fate> = all.iter().filter(|w| self.parts[w.i].alive && !self.parts[w.i].burning && self.parts[f.i].bonds.iter().any(|b| b.0 == w.i)).collect();
            self.settle_pot(f, &walls, now);
            pots.extend(walls.iter().map(|w| w.i).chain([f.i]));
        }
        for (f, huddled) in all.iter().zip(huddled) {
            if f.done {
                continue;
            }
            // 离开的工夫里该烂的也烂了、该酿的也酿了
            if self.parts[f.i].alive {
                self.season(f.i, (now - f.from) as f32);
                self.soak(f.i, (now - f.from) as f32);
            }
            if pots.contains(&f.i) {
                if self.parts[f.i].alive {
                    self.settle_water(f, now);
                }
                continue;
            }
            if self.parts[f.i].alive && !self.parts[f.i].burning {
                self.settle_heat(f, now, huddled);
            }
            if self.parts[f.i].alive {
                self.settle_water(f, now);
            }
        }
        self.rebuild();
        // 早就发生过的事，不再冒烟作响
        self.fx.truncate(fx);
        self.log.truncate(log);
    }
    /// 旁边的火引着了火药桶
    fn cook_off(&mut self, all: &mut [Fate], now: f64) {
        for k in 0..all.len() {
            let i = all[k].i;
            if !self.parts[i].alive || !self.touchy(i) {
                continue;
            }
            let own: Vec<usize> = (0..all.len()).filter(|j| all[*j].lit < now && self.parts[i].bonds.iter().any(|b| b.0 == all[*j].i)).collect();
            let walls = own.iter().map(|j| (all[*j].i, all[*j].lit)).collect();
            let bang = self.cook(i, walls, now);
            if !own.is_empty() {
                own.iter().for_each(|j| all[*j].done = true);
                all[k].done = true;
            }
            self.stream.bangs.extend(bang);
        }
    }
    fn local_air(&self, p: Vec3) -> f32 {
        self.field.cell(p.x, p.z).map_or_else(|| self.wild_spot(vec2(p.x, p.z)).air, |c| self.field.air[c])
    }
    fn fates(&self, ids: &[(usize, f64)]) -> Vec<Fate> {
        let lib = self.lib();
        let spans: Vec<_> = ids.iter().map(|x| self.part_aabb(x.0)).collect();
        // 刚放出来的东西还查不到射线，先看彼此有没有遮着
        let rained = self.sky.spells.iter().any(|s| ids.iter().any(|x| s.1 > x.1));
        let covered = |k: usize| {
            let (lo, hi) = spans[k];
            let c = (lo + hi) / 2.0;
            spans.iter().enumerate().any(|(j, s)| j != k && s.0.y >= hi.y - 0.02 && s.0.x < c.x && s.1.x > c.x && s.0.z < c.z && s.1.z > c.z)
        };
        // 和 kiln.rs 里看九个方向是一回事，只是这时还查不到射线：头顶有盖，四面有三面挡着
        let shut = |k: usize| {
            let (lo, hi) = spans[k];
            let c = (lo + hi) / 2.0;
            if !self.parts[ids[k].0].burning && !(glassy(lib.get(self.parts[ids[k].0].mat)) && self.parts[ids[k].0].t > 120.0) {
                return false;
            }
            // 玻璃上面盖满了沙土，见 anneal.rs
            let over = |p: &Vec3| (0..spans.len()).any(|j| j != k && spans[j].0.y < p.y + OVER && spans[j].1.y > p.y && spans[j].0.x < p.x && spans[j].1.x > p.x && spans[j].0.z < p.z && spans[j].1.z > p.z);
            if !self.parts[ids[k].0].burning && tops(spans[k]).iter().filter(|p| over(p)).count() >= COVERED {
                return true;
            }
            let wall = |j: usize| j != k && self.parts[ids[j].0].mix.is_none() && !self.airy(ids[j].0);
            let lid = (0..spans.len()).any(|j| wall(j) && spans[j].0.y >= c.y && spans[j].0.y < c.y + kiln::LID && spans[j].0.x < c.x && spans[j].1.x > c.x && spans[j].0.z < c.z && spans[j].1.z > c.z);
            let side = |d: Vec3| {
                let to = c + d * kiln::LID;
                self.ground(to.x, to.z) > c.y || (0..spans.len()).any(|j| wall(j) && spans[j].0.cmple(c.max(to)).all() && spans[j].1.cmpge(c.min(to)).all())
            };
            let gaps: Vec<Vec3> = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].into_iter().filter(|d| !side(*d)).collect();
            // 口子迎着风的闷不住
            let wind = self.field.wind_on(vec2(c.x, c.z));
            lid && gaps.len() <= 1 && !gaps.iter().any(|d| -(d.x * wind.x + d.z * wind.y) > kiln::GUST)
        };
        // 和 kiln.rs 里的 hearth 数的一样
        let sides = |k: usize| {
            let p = &self.parts[ids[k].0];
            if p.t < kiln::DULL || p.burning || p.mix.is_none() && lib.get(p.mat).brk != Break::Ductile {
                return 0;
            }
            let c = (spans[k].0 + spans[k].1) / 2.0;
            let wall = |j: usize| j != k && lib.get(self.parts[ids[j].0].mat).k < WALL && !self.airy(ids[j].0);
            let hit = |d: &Vec3| {
                let to = c + *d * kiln::LID;
                self.ground(to.x, to.z) > c.y || (0..spans.len()).any(|j| wall(j) && spans[j].0.cmple(c.max(to)).all() && spans[j].1.cmpge(c.min(to)).all())
            };
            [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].iter().filter(|d| hit(d)).count()
        };
        let make = |(k, &(i, from)): (usize, &(usize, f64))| {
            let p = &self.parts[i];
            let span = spans[k];
            let top = vec3((span.0.x + span.1.x) / 2.0, span.1.y + 0.03, (span.0.z + span.1.z) / 2.0);
            let air = self.local_air(top);
            let mut f = Fate {
                i, from, span, air, open: rained && !covered(k) && self.open_sky(top), shut: shut(k), sides: sides(k), need: f32::INFINITY, got: 0.0, most: 0.0, seen: from,
                gain: 0.0, lose: 0.0, lit: NEVER, out: NEVER, gone: false, spent: false, done: false, near: vec![], warms: vec![],
                wet: 0.0, baked: 0.0, base: 0.0, hold: 1.0, over: 0.0, warm: 0.0, toast: [0.0; 9],
            };
            if p.mix.is_some() {
                return f;
            }
            let rx = lib.solo.get(&p.mat).map(|r| &lib.reactions[*r]);
            // 紧挨着火时局部先着，和 ignite_near 一样
            let at = rx.map_or(300.0, |r| if r.air > 0.0 { r.at * 0.78 } else { r.at });
            f.lose = radiate(at, air).max(0.0) * p.area * p.scale * p.scale * SPEED * 0.5;
            if rx.is_some() {
                f.need = (self.capacity(i) * (at - p.t)).max(0.0) + 0.01;
                let area = p.area * p.scale * p.scale;
                (f.wet, f.base, f.hold, f.over) = (p.wet, DRY * area, self.capacity(i), p.t - air);
                f.toast = std::array::from_fn(|k| {
                    let over = 10.0 * k as f32;
                    radiate(air + over, air) * area * SPEED + f.base * (steaming(over) - 1.0) * 2257.0
                });
            }
            if p.burning {
                self.kindled(&mut f, from);
            } else if let Some(at) = self.ember(i) {
                // 没灭透的，过一会儿自己又着
                let again = from + ((at - p.t) / (at * GLOW)).max(0.0) as f64;
                if again < self.time {
                    self.kindled(&mut f, again);
                }
            }
            f
        };
        ids.iter().enumerate().map(make).collect()
    }
    /// 烧到长度剩几成就没了。断下来的木块烧得更干净，和 chem.rs 里一样
    fn stub(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        if p.level > 0 && !self.lib().get(p.mat).soft { 0.493 } else { STUB }
    }
    /// 烧起来每秒缩短多少（长度的比例）
    fn eating(&self, i: usize) -> f32 {
        let (p, lib) = (&self.parts[i], self.lib());
        let rate = lib.solo.get(&p.mat).map_or(0.0, |r| lib.reactions[*r].rate);
        let powder = if lib.get(p.mat).phase == Phase::Powder { 4.0 } else { 1.0 };
        rate * SPEED * p.area * powder * self.draught(i) / (3.0 * p.mass0)
    }
    /// 在 t 这一刻着火：什么时候熄
    fn kindled(&self, f: &mut Fate, t: f64) {
        let p = &self.parts[f.i];
        let s = (p.mass / p.mass0).cbrt();
        f.lit = t;
        f.out = t + ((s - self.stub(f.i)) / self.eating(f.i).max(1e-9)).max(0.0) as f64;
        f.gone = true;
        // 盖严了的木炭没有气，当时就灭了
        if f.shut && self.lib().get(p.mat).phase == Phase::Powder {
            (f.out, f.gone) = (t, false);
            return;
        }
        // 雨下一阵才浇得灭。远处的火隔一会儿算一次，早就烧着的要把上一次淋的雨也算上
        for r in self.sky.spells.iter().filter(|r| f.open && r.1 > t) {
            let soak = (30.0 / r.2.max(0.05)) as f64;
            let dead = if p.burning { (r.0 + soak).max(t + 5.0) } else { r.0.max(t) + soak };
            if dead < r.1 && dead < f.out {
                (f.out, f.gone) = (dead, false);
                break;
            }
        }
    }
    /// 火在这组部件之间怎么传：每次跳到下一个“着火”或“熄灭”的时刻
    fn play(&self, all: &mut [Fate], lick: Vec<(f64, usize, f32)>, now: f64) {
        let mut lick = lick.into_iter().peekable();
        for k in 0..all.len() {
            if all[k].lit < NEVER {
                self.surround(all, k);
                self.give(all, k, all[k].lit);
            }
        }
        loop {
            let when = |f: &Fate| f.next().min(if f.spent { NEVER } else { f.out });
            let next = (0..all.len()).map(|k| (k, when(&all[k]))).min_by(|a, b| a.1.total_cmp(&b.1));
            // 草火烧到跟前和烧完，也是这样的时刻
            if let Some((t, k, kw)) = lick.next_if(|l| l.0 < now && next.is_none_or(|n| l.0 <= n.1)) {
                all[k].soak_heat(t);
                all[k].gain = (all[k].gain + kw).max(0.0);
                continue;
            }
            let Some((k, t)) = next.filter(|x| x.1 < now) else { break };
            if all[k].lit < NEVER {
                // 熄了，不再给旁边热
                all[k].spent = true;
                self.take_back(all, k, t);
                continue;
            }
            all[k].soak_heat(t);
            all[k].most = all[k].most.max(all[k].need);
            let p = &self.parts[all[k].i];
            let burns = self.lib().solo.get(&p.mat).is_some_and(|r| self.lib().reactions[*r].air > 0.0);
            if burns && !self.under(self.pos(all[k].i)) {
                self.kindled(&mut all[k], t);
                self.surround(all, k);
                self.give(all, k, t);
                // 烧旺了就不再吸热，原先给它的热分给别人
                for o in 0..all.len() {
                    if all[o].warms.iter().any(|w| w.0 == k) {
                        self.give(all, o, t);
                    }
                }
            }
        }
        all.iter_mut().filter(|f| f.gain > 0.0 || f.got > 0.0).for_each(|f| f.soak_heat(now));
    }
    /// 每一格草火什么时候开始、什么时候停止烤哪个部件，各多少 kW；按时间排好
    fn licks(&self, all: &[Fate], flames: &[Flame]) -> Vec<(f64, usize, f32)> {
        let mut out = vec![];
        for (k, f) in all.iter().enumerate().filter(|(_, f)| f.need.is_finite() && f.lit == NEVER) {
            let kw = GRASS_FIRE * AREA * SPEED * (self.parts[f.i].area * 1.5).min(1.0);
            for g in flames.iter().filter(|g| g.end() > f.from && g.touches(f.span.0, f.span.1)) {
                out.push((g.from.max(f.from), k, kw));
                out.push((g.end(), k, -kw));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out
    }
    /// 着火的部件够得着谁，份额和 spread 一样
    fn surround(&self, all: &mut [Fate], k: usize) {
        let (i, a) = (all[k].i, all[k].span);
        let (r, up) = reach(self.parts[i].area);
        let r = r + GLARE.0 + self.lean().length();
        let (lo, hi) = (a.0 - vec3(r, 0.15, r), a.1 + vec3(r, up, r));
        let near = |f: &Fate| f.span.0.cmple(hi).all() && lo.cmple(f.span.1).all() && f.from < all[k].out;
        all[k].near = (0..all.len())
            .filter(|j| *j != k && near(&all[*j]))
            .map(|j| (j, self.warmth(i, a, all[j].i, all[j].span)))
            .map(|(j, w)| (j, w.0 + w.1))
            .filter(|x| x.1 > 0.0)
            .collect();
    }
    /// 从 t 起把热分给还没着的邻居；烧着烧着会变小，按平均算
    fn give(&self, all: &mut [Fate], k: usize, t: f64) {
        self.take_back(all, k, t);
        let p = &self.parts[all[k].i];
        let rx = &self.lib().reactions[self.lib().solo[&p.mat]];
        let share: Vec<_> = all[k].near.iter().filter(|x| all[x.0].lit == NEVER).copied().collect();
        let total = share.iter().map(|x| x.1).sum::<f32>() + p.area * 0.6;
        let power = rx.rate * p.area * SPEED * rx.heat * 0.45 * 0.8;
        for (j, w) in share {
            all[j].soak_heat(t);
            all[j].gain += power * w / total;
            all[k].warms.push((j, power * w / total));
        }
    }
    fn take_back(&self, all: &mut [Fate], k: usize, t: f64) {
        for (j, q) in std::mem::take(&mut all[k].warms) {
            all[j].soak_heat(t);
            all[j].gain = (all[j].gain - q).max(0.0);
        }
    }
    /// 按各自的经历改变部件，留下炭和灰
    fn leave_ash(&mut self, all: &[Fate], now: f64) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let mut heaps: Vec<(MatId, Vec3, f32, f64, bool)> = vec![];
        for f in all.iter().filter(|f| !f.done) {
            let i = f.i;
            let at = (f.span.0 + f.span.1) / 2.0;
            let Some(rx) = lib.solo.get(&self.parts[i].mat).map(|r| &lib.reactions[*r]) else { continue };
            if f.lit == NEVER {
                if f.most < f.need || rx.air > 0.0 {
                    continue;
                }
                if rx.blast {
                    let kg = self.parts[i].mass;
                    self.stream.bangs.push(Bang { at, e: kg * rx.heat, when: now });
                    self.remove(i);
                } else {
                    // 烤熟、煅烧：够热以后多出来的热都用在分解上
                    let x = ((f.most - f.need) / (-rx.heat).max(1.0)).min(self.parts[i].mass);
                    self.parts[i].mass -= x;
                    for (o, w) in rx.out.iter().filter(|o| lib.get(o.0).phase != Phase::Gas) {
                        self.emit(*o, x * w, at, f.air);
                    }
                    self.shrunk(i);
                }
                continue;
            }
            let s = (self.parts[i].mass / self.parts[i].mass0).cbrt() - self.eating(i) * (f.out.min(now) - f.lit) as f32;
            let stub = self.stub(i);
            let p = &mut self.parts[i];
            if f.gone && f.out <= now {
                let kg = p.mass0;
                for (o, w) in rx.out.iter().filter(|o| lib.get(o.0).phase != Phase::Gas) {
                    let coal = f.shut && lib.get(*o).phase == Phase::Powder && lib.solo.contains_key(o);
                    let w = &if coal { kiln::YIELD } else { *w };
                    match heaps.iter_mut().find(|h| h.0 == *o && vec2(h.1.x - at.x, h.1.z - at.z).length() < 0.45) {
                        Some(h) => (h.1.y, h.2, h.3) = (h.1.y.min(at.y), h.2 + kg * w, h.3.max(f.out)),
                        None => heaps.push((*o, at, kg * w, f.out, coal)),
                    }
                }
                if let Some(c) = self.field.cell(at.x, at.z) {
                    self.field.soot[c] = (self.field.soot[c] + 0.5).min(1.0);
                }
                self.remove(i);
                continue;
            }
            let m = p.mass0 * s.max(stub).powi(3);
            p.char = (p.char + (p.mass - m) / p.mass0 * 2.5).min(1.0);
            p.mass = m;
            p.burning = f.out > now;
            p.t = if p.burning { p.t.max(rx.flame * 0.85) } else { rx.at };
            p.wet = 0.0;
            self.resize(i);
        }
        for (m, at, kg, t, coal) in heaps {
            let mut kg = kg;
            let mut heat = self.local_air(at);
            // 刚烧出来的炭还红着，会接着烧
            if let Some(rx) = lib.solo.get(&m).map(|r| &lib.reactions[*r]).filter(|r| r.air > 0.0 && r.at < 500.0 && !coal) {
                let r = (kg / lib.get(m).density).cbrt();
                let area = geom::measure(&Geo::Cyl(0.25), vec3(r * 0.9, r * 0.45, r * 0.9)).1;
                let s = 1.0 - rx.rate * SPEED * area * 4.0 / (3.0 * kg) * (now - t) as f32;
                kg = if s < STUB { 0.0 } else { kg * s.powi(3) };
                heat = 600.0;
            }
            self.emit(m, kg, at, heat);
        }
    }
    /// 挨在一起的烫东西互相烤着，散得慢（chem.rs 里散掉的热六成给近旁）：连着的几件一起往前算，
    /// 旁边的凉了，烤着自己的热也就没了。返回各自最后多少度；不挨着别人的不在里面
    fn huddle(&self, all: &[Fate], now: f64) -> Vec<Option<(f32, f32)>> {
        let mut out = vec![None; all.len()];
        let hot = |f: &Fate| {
            let q = &self.parts[f.i];
            q.alive && !q.burning && !f.done && q.mix.is_none() && q.t > RADIANT
        };
        let set: Vec<usize> = (0..all.len()).filter(|k| hot(&all[*k])).collect();
        // 从 a 到 b 的热占 a 散掉的几成
        let give = |a: usize| {
            let (f, p) = (&all[set[a]], &self.parts[all[set[a]].i]);
            let (r, up) = reach(p.area);
            let r = r + GLARE.0 + self.lean().length();
            let (lo, hi) = (f.span.0 - vec3(r, 0.15, r), f.span.1 + vec3(r, up, r));
            let near = (0..set.len()).filter(|b| *b != a && all[set[*b]].span.0.cmple(hi).all() && lo.cmple(all[set[*b]].span.1).all());
            let w: Vec<(usize, f32)> = near.map(|b| (b, self.warmth(f.i, f.span, all[set[b]].i, all[set[b]].span))).map(|(b, w)| (b, w.0 + w.1)).filter(|x| x.1 > 0.0).collect();
            let total = w.iter().map(|x| x.1).sum::<f32>() + p.area * 0.6;
            w.into_iter().map(|(b, w)| (b, 0.6 * w / total)).collect::<Vec<_>>()
        };
        let gives: Vec<Vec<(usize, f32)>> = (0..set.len()).map(give).collect();
        let mut kin = vec![false; set.len()];
        for (a, g) in gives.iter().enumerate() {
            kin[a] |= !g.is_empty();
            g.iter().for_each(|x| kin[x.0] = true);
        }
        if !kin.contains(&true) {
            return out;
        }
        let start = |k: usize| if all[k].lit < NEVER { all[k].out } else { all[k].from };
        let caps: Vec<f32> = set.iter().map(|k| self.capacity(all[*k].i)).collect();
        let fades: Vec<Fade> = set.iter().map(|k| self.fade(&all[*k])).collect();
        let mut t: Vec<f32> = set.iter().map(|k| self.parts[all[*k].i].t).collect();
        let mut strain = vec![0.0; set.len()];
        let mut at = set.iter().map(|k| start(*k)).fold(NEVER, f64::min);
        let mut dt = 0.25;
        while at < now {
            let h = (dt as f64).min(now - at) as f32;
            let on = |a: usize| start(set[a]) <= at;
            let mut gain = vec![0.0; set.len()];
            let lose: Vec<f32> = (0..set.len()).map(|a| if on(a) { fades[a].kw(t[a]) } else { 0.0 }).collect();
            for (a, g) in gives.iter().enumerate().filter(|(a, _)| t[*a] > RADIANT) {
                g.iter().for_each(|(b, w)| gain[*b] += lose[a] * w);
            }
            for a in (0..set.len()).filter(|a| on(*a)) {
                // 按现在的快慢朝着平衡走，步子再大也不会过头
                let air = all[set[a]].air;
                let rate = (lose[a] / (t[a] - air).max(1.0) / caps[a]).max(1e-9);
                let goal = air + gain[a] / caps[a] / rate;
                let next = goal + (t[a] - goal) * (-rate * h).exp();
                strain[a] = self.cooled(all[set[a]].i, strain[a], t[a], next, h);
                t[a] = next;
            }
            at += h as f64;
            dt *= 1.06;
        }
        for (a, k) in set.iter().enumerate().filter(|(a, _)| kin[*a]) {
            out[*k] = Some((t[a], strain[a]));
        }
        out
    }
    /// 一件东西多热的时候散多少热，要看的都先看好
    fn fade(&self, f: &Fate) -> Fade {
        let p = &self.parts[f.i];
        let m = self.lib().get(p.mat).clone();
        // 散开的粉末表面积更大；玻璃盖着凉得慢；砖石围着散得少
        let area = p.area * p.scale * p.scale * if m.phase == Phase::Powder { 4.0 } else { 1.0 };
        let shelter = if glassy(&m) && (f.shut || self.buried(f.i)) { SHELTER } else { 1.0 };
        Fade { area: area * SPEED * shelter, sides: f.sides, air: f.air, m }
    }
    /// 锅里的东西和锅壁很快就一样热，再一起从锅壁散掉
    fn settle_pot(&mut self, f: &Fate, walls: &[&Fate], now: f64) {
        let r = self.parts[f.i].mix.as_ref().unwrap().r;
        let ids: Vec<usize> = walls.iter().map(|w| w.i).chain([f.i]).collect();
        let caps: Vec<f32> = ids.iter().map(|i| self.capacity(*i)).collect();
        let c: f32 = caps.iter().sum();
        let heat = ids.iter().zip(&caps).map(|(i, c)| self.parts[*i].t * c).sum::<f32>() + walls.iter().map(|w| w.got).sum::<f32>();
        let area = walls.iter().map(|w| self.parts[w.i].area * self.parts[w.i].scale.powi(2)).sum::<f32>() + 0.1 * r * r;
        let shelter = if glassy(self.lib().get(self.parts[f.i].mat)) && (f.shut || self.buried(f.i)) { SHELTER } else { 1.0 };
        let kiln = |t: f32| if t > kiln::DULL { 1.0 - f.sides as f32 * 0.2 } else { 1.0 };
        let (t, _) = cool(heat / c, f.air, (now - f.from) as f32, |t| radiate(t, f.air) * area * SPEED * shelter * kiln(t) / c, |_, _, _| {});
        ids.into_iter().for_each(|i| self.parts[i].t = t);
    }
    /// 没在烧的：冷热回到当地气温，冰块化掉
    fn settle_heat(&mut self, f: &Fate, now: f64, huddled: Option<(f32, f32)>) {
        let i = f.i;
        // 还闷着、没到复燃的时候：接着慢慢热
        if let (Some(at), true) = (self.ember(i), f.lit == NEVER) {
            let up = (at * GLOW * (now - f.from) as f32).min(at - self.parts[i].t).max(0.0);
            let lib = self.lib();
            let heat = lib.reactions[lib.solo[&self.parts[i].mat]].heat * 0.35;
            let x = self.capacity(i) * up / heat;
            let p = &mut self.parts[i];
            p.t += up;
            p.mass -= x.min(p.mass * 0.5);
            return;
        }
        // 还湿着、火还在旁边烤：保持现在的温度
        if f.wet > 0.0 && f.gain > 0.0 && f.lit == NEVER {
            self.parts[i].t = (f.air + f.over + f.warm / f.hold).min(100.0);
            return;
        }
        let start = if f.lit < NEVER { f.out } else { f.from };
        let left = (now - start) as f32;
        let fade = self.fade(f);
        let (m, c) = (&fade.m, self.capacity(i));
        let melts = m.melts;
        // 冰化着的时候温度不动，下面另算
        let still = |t: f32| melts.is_some() && t >= m.melt && f.air > m.melt;
        let mut s = huddled.map_or(0.0, |x| x.1);
        let alone = || cool(self.parts[i].t, f.air, left, |t| if still(t) { 0.0 } else { fade.kw(t) / c }, |a, b, dt| s = self.cooled(i, s, a, b, dt));
        let (mut t, left) = huddled.map_or_else(alone, |(t, _)| (t, 0.0));
        let shelter = if f.shut || self.buried(i) { SHELTER } else { 1.0 };
        if self.would_crack(i, f.air, shelter, s) {
            self.parts[i].t = if glassy(m) && melts.is_some() { f.air } else { t };
            return self.split_hot(i);
        }
        if let (Some(to), true) = (melts, t >= m.melt && f.air > m.melt) {
            t = m.melt;
            let p = &self.parts[i];
            // 边化边变小，露在外面的也越来越少
            let speed = -fade.kw(m.melt) / (3.0 * p.mass * m.latent);
            let at = |left: f32| p.mass * (1.0 - speed * left).max(0.0).powi(3);
            // 早先化出来的水已经渗走、蒸干，只留下最近的
            let (rest, late) = (at(left.max(0.0)), at((left - 60.0).max(0.0)));
            self.emit(to, late - rest, (f.span.0 + f.span.1) / 2.0, m.melt + 0.5);
            self.dwindle(i, rest);
        }
        if f.got > 0.0 {
            t = (t + f.got / c).min(t.max(600.0));
        }
        self.parts[i].t = t;
    }
    /// 淋过几场雨，中间和之后又干了多久
    fn settle_water(&mut self, f: &Fate, now: f64) {
        let pg = self.pg.clone();
        let (lo, hi) = f.span;
        // 泡在水里的那一截一直是湿的
        let pool = self.field.contact(lo, hi).filter(|c| c.0 > lo.y - 0.05 && self.field.main_liquid(c.1) == pg.lib.find("water"));
        let deep = pool.map_or(0.0, |c| ((c.0 - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.01, 1.0));
        let rains: Vec<_> = self.sky.spells.iter().filter(|r| f.open && r.1 > f.from).copied().collect();
        let p = &mut self.parts[f.i];
        p.wet = (p.wet - f.baked).max(0.0);
        if let (Some(x), Some(w)) = (&mut p.mix, pg.lib.find("water")) {
            if x.open {
                let room = (0.5 - x.level(&pg.lib)).max(0.0) * std::f32::consts::PI * x.r * x.r * x.h * pg.lib.get(w).density;
                let kg: f32 = rains.iter().map(|r| 0.05 * r.2 * (r.1 - r.0.max(f.from)) as f32).sum();
                if kg > 0.0 && room > 0.0 {
                    x.add(w, kg.min(room));
                }
            }
            return;
        }
        let area = p.area * p.scale * p.scale;
        let cap = crate::world::weather::rain_cap(pg.lib.get(p.mat).absorb, p.mass, p.area);
        let dry = if f.air > 0.0 { DRY * area } else { 0.0 };
        let mut t = f.from;
        for (a, b, r) in rains {
            p.wet = (p.wet - dry * (a - t).max(0.0) as f32).max(0.0);
            p.wet = (p.wet + r * p.area * 0.02 * (b - a.max(t)) as f32).min(cap.max(p.wet));
            t = b;
        }
        let soaked = (pg.lib.get(p.mat).absorb * p.mass).min(p.area * 1.2) * deep;
        p.wet = (p.wet - dry * (now - t).max(0.0) as f32).max(soaked);
    }
}
/// 一件东西敞着放怎么凉
struct Fade {
    m: Material,
    area: f32,
    sides: usize,
    air: f32,
}
impl Fade {
    /// t 度的时候散多少热（kW，吸热为负）
    fn kw(&self, t: f32) -> f32 {
        airing(&self.m, t, self.air) * self.area * if t > kiln::DULL { 1.0 - self.sides as f32 * 0.2 } else { 1.0 }
    }
}
/// 从 t 度起放 secs 秒，变成多少度，还剩几秒没用上。rate：这么热的时候每秒降几度
fn cool(mut t: f32, air: f32, mut secs: f32, rate: impl Fn(f32) -> f32, mut change: impl FnMut(f32, f32, f32)) -> (f32, f32) {
    for _ in 0..120 {
        if secs <= 0.0 || (t - air).abs() < 0.5 {
            break;
        }
        let first = rate(t);
        if first == 0.0 {
            break;
        }
        // 越烫散得越快，一大步跨过去要按半路上的温度算，不然凉过了头
        let dt = ((t - air) / first * 0.15).clamp(0.01, secs.max(0.01));
        secs -= dt;
        let half = rate(t - first * dt / 2.0);
        // 半路上就到了化的时候：先按原来的快慢走到那儿
        let was = t;
        t -= if half == 0.0 { first } else { half } * dt;
        change(was, t, dt);
    }
    (t, secs)
}
