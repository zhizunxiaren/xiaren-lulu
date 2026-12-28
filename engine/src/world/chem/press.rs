//! 憋着的气：按气的量、温度和空着的地方算压力，壁撑不住就裂；有口子就往外喷，自己往反方向走。
//! 水蒸气、火药的烟、氢气都一样算，只看气有多轻、多热。能量都从气和里头东西的热里来，喷完就没劲了。
use super::*;
use crate::content::geom;
use crate::world::sim::jet::Jet;

/// 一个大气压（帕），通用气体常数（焦/千摩/度）
pub(crate) const ATM: f32 = 101_325.0;
/// 材料表里的气体密度是在多少度量的：平常气温；水蒸气这类由液体烧开来的，是刚烧开时
const ROOM: f32 = 291.0;
/// 装得再满也留着几成空
const SPARE: f32 = 0.02;
/// 壁是一块块拼起来的，拼缝只有材料本身几成结实
const SEAM: f32 = 0.15;
/// 临界温度（开）大约是沸点的几倍
const CRITICAL: f32 = 1.7;
/// 气流挤过口子时缩细一点，实际过得去的面积是几成
const NECK: f32 = 0.8;
/// 一次算多少小步
const FINE: usize = 24;
/// 装着自己会烧的粉、又开了口子：一层层往里烧，每秒多深（米）
const LAYER: f32 = 0.012;
/// 里头的东西离多近的才算围着它的壁（米）
const SNUG: f32 = 0.003;

/// 一股气的脾气：每公斤的气体常数（焦/公斤/度）和绝热指数
#[derive(Clone, Copy, Debug)]
pub struct Puff {
    pub r: f32,
    pub k: f32,
}
impl Puff {
    /// 里头是 p 帕、t 开，往外喷到一个大气压时有多快（米/秒）
    pub fn speed(self, p: f32, t: f32) -> f32 {
        let e = (self.k - 1.0) / self.k;
        (2.0 / e * self.r * t * (1.0 - (ATM / p.max(ATM)).powf(e))).max(0.0).sqrt()
    }
    /// 每平方米的口子每秒漏多少公斤。压差够大时口上的气流到了声速，再大也只跟着压力走
    pub fn flow(self, p: f32, t: f32) -> f32 {
        let (k, out) = (self.k, ATM / p.max(ATM));
        let x = out.max((2.0 / (k + 1.0)).powf(k / (k - 1.0)));
        p * (2.0 * k / (k - 1.0) / (self.r * t) * (x.powf(2.0 / k) - x.powf((k + 1.0) / k)).max(0.0)).sqrt()
    }
    /// v 立方米、p 帕的气一下子胀到一个大气压，放出多少焦
    pub fn work(self, p: f32, v: f32) -> f32 {
        let e = (self.k - 1.0) / self.k;
        p * v / (self.k - 1.0) * (1.0 - (ATM / p.max(ATM)).powf(e))
    }
}
/// 一种液体怎么烧成气
#[derive(Clone, Copy)]
struct Still {
    m: MatId,
    gas: MatId,
    /// 这种气每公斤的气体常数
    r: f32,
    boil: f32,
    latent: f32,
    leave: f32,
    leaves: Option<MatId>,
    /// 这种气凝成的液体平常几度烧开，和压力涨起来它跟着涨多少
    pure: f32,
    steep: f32,
}
impl Still {
    /// p 帕下几度烧开：蒸汽压随温度涨多快，只看每公斤要多少热、蒸汽有多轻（克拉珀龙方程）。
    /// 临界点以上就没有液体了。溶着东西的照样比纯的高那几度
    fn at(&self, p: f32) -> f32 {
        let t = self.pure + 273.0;
        self.boil + 1.0 / (1.0 / t - self.steep * (p.max(ATM) / ATM).ln()).max(1.0 / (t * CRITICAL)) - t
    }
}
/// 容器里的气此刻怎么样
#[derive(Clone, Copy, Debug)]
pub struct Head {
    /// 压力（帕，一个大气压是没憋着）、空着多大（立方米）、多少度（开）
    pub p: f32,
    pub room: f32,
    pub t: f32,
    pub puff: Puff,
}
impl Matter {
    /// 每公斤这种气的气体常数
    fn airy_r(&self, m: MatId) -> f32 {
        let t = self.dew(m).map_or(ROOM, |d| (d.1 + 273.0).max(ROOM));
        ATM / (self.get(m).density * t)
    }
    /// 液体 m 在 p 帕下几度烧开
    pub fn boils_at(&self, m: MatId, p: f32) -> f32 {
        self.still(m).map_or(self.get(m).boil, |s| s.at(p))
    }
    /// 液体 m 烧成气的脾气。不是烧成气的没有
    fn still(&self, m: MatId) -> Option<Still> {
        let l = self.get(m);
        let gas = l.boils.filter(|g| self.get(*g).phase == Phase::Gas)?;
        let r = self.airy_r(gas);
        // 走掉就变不回来的（热分解冒的气）不跟着压力走
        let (pure, steep) = self.dew(gas).map_or((0.0, 0.0), |d| (d.1, r / (d.2 * 1000.0)));
        Some(Still { m, gas, r, boil: l.boil, latent: l.latent_boil, leave: l.leave, leaves: l.leaves, pure, steep })
    }
    /// 这种气凉到多少度以下变回哪种液体
    fn dew(&self, m: MatId) -> Option<(MatId, f32, f32)> {
        let all = (0..self.mats.len() as u16).map(MatId).filter(|x| self.get(*x).boils == Some(m) && self.get(*x).leaves.is_none());
        all.map(|x| (x, self.get(x).boil, self.get(x).latent_boil)).min_by(|a, b| a.1.total_cmp(&b.1))
    }
    fn puff(&self, gases: &[(MatId, f32)]) -> Puff {
        let sum = gases.iter().map(|g| g.1).sum::<f32>();
        if sum < 1e-9 {
            return Puff { r: 287.0, k: 1.4 };
        }
        let mean = |f: &dyn Fn(MatId) -> f32| gases.iter().map(|g| f(g.0) * g.1).sum::<f32>() / sum;
        let (r, cp) = (mean(&|m| self.airy_r(m)), mean(&|m| self.get(m).cp * 1000.0));
        Puff { r, k: (cp / (cp - r).max(1.0)).clamp(1.05, 1.67) }
    }
}
impl Mix {
    /// 憋住的气。t 是里头多少度
    pub(crate) fn head(&self, lib: &Matter, t: f32) -> Head {
        let all = std::f32::consts::PI * self.r * self.r * self.h;
        let room = (all - self.volume(lib)).max(all * SPARE);
        let (t, puff) = ((t + 273.0).max(50.0), lib.puff(&self.gases));
        // 原来就有一个大气压的空气，也跟着变热；开着口子的、木头拼的，胀出来的早跑掉了
        Head { p: self.air(t) + self.gas * puff.r * t / room, room, t, puff }
    }
    /// 里头原有的空气，t 开时多大压力
    fn air(&self, t: f32) -> f32 {
        if self.vents.is_empty() && !self.loose { ATM * t / ROOM } else { ATM }
    }
    /// 压着液体、不让它变成气 g 的有多大压力：空气，加上已经冒出来的这种气。more 是又添了几公斤，
    /// r 是这种气的气体常数。别的气不拦着它
    fn over(&self, g: MatId, r: f32, t: f32, room: f32, more: f32) -> f32 {
        let t = (t + 273.0).max(50.0);
        let kg = self.gases.iter().filter(|x| x.0 == g).map(|x| x.1).sum::<f32>() + more;
        self.air(t) + kg.max(0.0) * r * t / room
    }
    /// 里头的液体最先几度烧开：闷得越紧越难开
    pub(super) fn boils_at(&self, lib: &Matter, t: f32) -> f32 {
        let room = self.head(lib, t).room;
        self.items.iter().filter(|q| q.1 > 0.0).filter_map(|q| lib.still(q.0)).map(|s| s.at(self.over(s.gas, s.r, t, room, 0.0))).fold(f32::INFINITY, f32::min)
    }
    /// 闷着烧开：冒出来的气够多，剩下的液体正好停在那时的沸点上。冒得越多压力越大，后头的越难冒。返回变成多少度
    fn boil(&mut self, all: &[Still], mut t: f32, room: f32, c: f32) -> f32 {
        for s in all {
            let kg = self.items.iter().find(|q| q.0 == s.m).map_or(0.0, |q| q.1);
            let most = ((t - s.boil) * c / s.latent).min(kg);
            if most <= 0.0 {
                continue;
            }
            let n = halve(most, |n| {
                let t = t - n * s.latent / c;
                t > s.at(self.over(s.gas, s.r, t, room, n * (1.0 - s.leave)))
            });
            if n <= 0.0 {
                continue;
            }
            t -= n * s.latent / c;
            self.add(s.m, -n);
            // 溶液烧开了走的是水，溶着的留在锅里
            let kept = if s.leaves.is_some() { s.leave } else { 0.0 };
            if let Some(l) = s.leaves.filter(|_| kept > 0.0) {
                self.add(l, n * kept);
            }
            self.hold_gas(s.gas, n * (1.0 - kept));
        }
        t
    }
    pub(crate) fn hold_gas(&mut self, m: MatId, kg: f32) {
        match self.gases.iter_mut().find(|g| g.0 == m) {
            Some(g) => g.1 += kg,
            None => self.gases.push((m, kg)),
        }
        self.gas += kg;
    }
    /// 放走 kg 公斤，各样按比例
    fn let_out(&mut self, kg: f32) -> Vec<(MatId, f32)> {
        let k = (kg / self.gas.max(1e-9)).min(1.0);
        let out = self.gases.iter().map(|g| (g.0, g.1 * k)).collect();
        self.gases.iter_mut().for_each(|g| g.1 *= 1.0 - k);
        self.gases.retain(|g| g.1 > 1e-7);
        self.gas = self.gases.iter().map(|g| g.1).sum();
        out
    }
}
/// 零到 most 之间，still 从真变假的那一点
fn halve(most: f32, still: impl Fn(f32) -> bool) -> f32 {
    if still(most) {
        return most;
    }
    let (mut a, mut b) = (0.0, most);
    for _ in 0..20 {
        let mid = (a + b) / 2.0;
        if still(mid) { a = mid } else { b = mid }
    }
    a
}
impl Sim {
    /// 0.23 以前的存档只记了憋着几公斤气，没记是什么气，也不管压力多大。按里头的东西认出是哪种；
    /// 照现在的算法壁撑不住的那一份退回去还是液体，免得一读档就炸
    pub(crate) fn recall_gas(&mut self, i: usize) {
        let pg = self.pg.clone();
        let (lib, t) = (&pg.lib, self.parts[i].t);
        let walls = self.walls(i);
        let loose = self.gappy(&walls);
        if let Some(x) = &mut self.parts[i].mix {
            x.loose = loose;
        }
        let Some(mut x) = self.parts[i].mix.clone().filter(|x| !x.open && x.gas > 0.0 && x.gases.is_empty()) else { return };
        let boils = |hot: bool| {
            let all = x.items.iter().filter(|q| q.1 > 0.0 && (!hot || t > lib.get(q.0).boil - 2.0));
            all.filter_map(|q| Some((lib.get(q.0).boils?, q.1))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|q| q.0)
        };
        let made = || {
            let has = |m: MatId| x.items.iter().any(|q| q.0 == m && q.1 > 0.0);
            let going = lib.mixed(x.items.iter().map(|q| q.0)).into_iter().map(|r| &lib.reactions[r]);
            let mut going = going.filter(|r| !r.blast && r.air == 0.0 && t >= r.at && r.input.iter().all(|q| has(q.0)));
            going.find_map(|r| r.out.iter().map(|q| q.0).find(|m| lib.get(*m).phase == Phase::Gas))
        };
        let water = || lib.find("water").and_then(|w| lib.get(w).boils);
        let Some(gas) = boils(true).or_else(made).or_else(|| boils(false)).or_else(water) else { return };
        x.gases = vec![(gas, x.gas)];
        let most = ATM + self.stoutest(&walls, x.r).map_or(f32::MAX, |w| w.1 * 0.9);
        let none = Mix { gas: 0.0, ..x.clone() }.head(lib, t);
        let h = x.head(lib, t);
        let over = ((h.p - most.max(none.p)) * h.room / (h.puff.r * h.t)).clamp(0.0, x.gas);
        if over > 0.0 {
            x.let_out(over);
            if let Some((to, ..)) = lib.dew(gas) {
                x.add(to, over);
            }
        }
        self.parts[i].mix = Some(x);
    }
    /// 木头拼的容器，缝里漏气
    pub(super) fn gappy(&self, walls: &[usize]) -> bool {
        walls.iter().any(|j| self.lib().get(self.parts[*j].mat).brk == Break::Splinter)
    }
    /// 真正围着容器 i 里那些东西的壁。连着它的还有架子、提梁、垫在底下的柴，那些断了、烧了都不漏气
    pub fn walls(&self, i: usize) -> Vec<usize> {
        let all = || self.parts[i].bonds.iter().map(|b| b.0);
        let Some(x) = &self.parts[i].mix else { return all().collect() };
        let pose = self.pose(i);
        let near = |j: &usize| {
            let p = &self.parts[*j];
            let to = pose.inverse() * self.pose(*j);
            let turn = Mat3::from_quat(to.rotation);
            let he = geom::half_extents(&p.geo, p.size * p.scale);
            let he = turn.x_axis.abs() * he.x + turn.y_axis.abs() * he.y + turn.z_axis.abs() * he.z;
            let gap = (to.translation.abs() - he).max(Vec3::ZERO);
            gap.y - x.h / 2.0 < SNUG && vec2(gap.x, gap.z).length() - x.r < SNUG
        };
        let some: Vec<usize> = all().filter(near).collect();
        if some.is_empty() { all().collect() } else { some }
    }
    /// j 是哪几个容器的壁
    pub(super) fn walled(&self, j: usize) -> Vec<usize> {
        self.parts[j].bonds.iter().map(|b| b.0).filter(|i| self.parts[*i].mix.is_some() && self.walls(*i).contains(&j)).collect()
    }
    /// 容器 i 里憋着的气此刻怎么样
    pub fn cooped(&self, i: usize) -> Option<Head> {
        self.parts[i].mix.as_ref().filter(|x| !x.open && self.parts[i].alive).map(|x| x.head(self.lib(), self.parts[i].t))
    }
    /// 容器 i 里憋着多大的气（帕，没憋着是一个大气压），和壁最多撑得住多大。不是容器、敞着口的返回 None
    pub fn pressure(&self, i: usize) -> Option<(f32, f32)> {
        let r = self.parts[i].mix.as_ref()?.r;
        Some((self.cooped(i)?.p, ATM + self.stoutest(&self.walls(i), r).map_or(f32::MAX, |w| w.1)))
    }
    /// 壁上最撑不住的一块，和它撑得住比外面大多少帕。筒越粗、壁越薄越撑不住；烫软了、烧焦了、砸过的更差
    pub(super) fn stoutest(&self, walls: &[usize], r: f32) -> Option<(usize, f32)> {
        let hold = |j: usize| {
            let p = &self.parts[j];
            let m = self.lib().get(p.mat);
            // 脆的先裂后弯：绷着的能量到了打碎它要的那么多就裂
            let (yields, stiff) = (m.yields_at(p.t) * 1e6, m.stiff_at(p.t) * 1e6);
            let crack = (2.0 * m.tough * m.density * stiff).sqrt();
            let pull = if m.brk == Break::Ductile { yields } else { yields.min(crack) };
            let thick = 2.0 * geom::half_extents(&p.geo, p.size * p.scale).min_element();
            pull * SEAM * thick / r.max(0.01) * (1.0 - 0.9 * p.char) * (p.hp / p.hp0.max(1e-3)).clamp(0.05, 1.0)
        };
        walls.iter().map(|j| (*j, hold(*j))).min_by(|a, b| a.1.total_cmp(&b.1))
    }
    /// 开了口子、里头又装着自己会炸的粉：气有处可去，只从面上一层层烧，不会一下子全着。返回这一轮最多烧多少公斤
    pub(super) fn layer(&self, x: &Mix, dt: f32) -> Option<f32> {
        let rho = x.mass() / x.volume(self.lib()).max(1e-6);
        (!x.open && !x.vents.is_empty()).then_some(std::f32::consts::PI * x.r * x.r * LAYER * rho * dt)
    }
    /// 憋着的气过了 dt 秒：凉了的变回水，烫的接着冒，有口子的往外喷。t 是里头的温度，返回变成多少度
    pub(super) fn vent(&mut self, i: usize, x: &mut Mix, mut t: f32, dt: f32) -> f32 {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let heat = |x: &Mix| (x.items.iter().chain(&x.gases).map(|(m, k)| k * lib.get(*m).cp).sum::<f32>()).max(0.05);
        for k in 0..x.gases.len() {
            let (m, kg) = x.gases[k];
            let Some((to, _, latent)) = lib.dew(m) else { continue };
            let Some(s) = lib.still(to) else { continue };
            let (room, c) = (x.head(lib, t).room, heat(x));
            let short = |n: f32| s.at(x.over(m, s.r, t + n * latent / c, room, -n)) - t - n * latent / c;
            if short(0.0) < 0.5 {
                continue;
            }
            // 凝一点就热一点、松一点，凝到正好在沸点上为止
            let n = halve(kg, |n| short(n) > 0.0);
            x.gases[k].1 -= n;
            x.gas -= n;
            x.add(to, n);
            t += n * latent / heat(x);
        }
        x.gases.retain(|g| g.1 > 1e-7);
        self.jets.retain(|j| j.part != i);
        let stills: Vec<Still> = x.items.iter().filter(|q| q.1 > 0.0 && t > lib.get(q.0).boil).filter_map(|q| lib.still(q.0)).collect();
        t = x.boil(&stills, t, x.head(lib, t).room, heat(x));
        if x.vents.is_empty() || x.gas < 1e-6 {
            return t;
        }
        let pose = self.pose(i);
        let vents = x.vents.clone();
        let step = dt / FINE as f32;
        let mut push = vec![0.0f32; vents.len()];
        let mut lost: Vec<(usize, Vec<(MatId, f32)>, f32)> = vec![];
        for _ in 0..FINE {
            // 一边喷，压力一松，烫着的水又接着冒
            t = x.boil(&stills, t, x.head(lib, t).room, heat(x));
            for (n, v) in vents.iter().enumerate() {
                let h = x.head(lib, t);
                if h.p <= ATM * 1.001 || x.gas < 1e-6 {
                    break;
                }
                // 口上走掉的混着原来的空气；空气不另外记，只算气的那一份
                let own = 1.0 - ATM / h.p;
                let kg = (h.puff.flow(h.p, h.t) * std::f32::consts::PI * v.r * v.r * NECK * own * step).min(x.gas);
                let fast = h.puff.speed(h.p, h.t);
                push[n] += kg * fast;
                // 喷出去的动能从剩下的热里扣，不够热就喷不了这么快
                t -= (kg * fast * fast * 0.5e-3 / heat(x)).min((t + 200.0).max(0.0) * 0.5);
                lost.push((n, x.let_out(kg), fast));
            }
        }
        for (n, v) in vents.iter().enumerate().filter(|(n, _)| push[*n] > 0.0) {
            let (at, dir) = (pose.transform_point(v.at), pose.rotation * v.aim);
            let fast = lost.iter().filter(|l| l.0 == n).map(|l| l.2).fold(0.0, f32::max);
            self.jets.push(Jet { part: i, vent: *v, force: push[n] / dt, fast, left: dt });
            if push[n] / dt > 5.0 {
                self.event("jet");
            }
            let mut out: Vec<(MatId, f32)> = vec![];
            for (m, k) in lost.iter().filter(|l| l.0 == n).flat_map(|l| &l.1) {
                match out.iter_mut().find(|o| o.0 == *m) {
                    Some(o) => o.1 += k,
                    None => out.push((*m, *k)),
                }
            }
            for (m, k) in out {
                self.emit(m, k, at + dir * 0.4, t.max(20.0));
            }
        }
        t
    }
    /// 壁破了一块：憋着的气从那儿一下子冲出去，剩下的往反方向跳。返回放出多少焦
    pub(super) fn whoosh(&mut self, i: usize, hole: Vec3) -> f32 {
        let pg = self.pg.clone();
        let (t, pose) = (self.parts[i].t, self.pose(i));
        let Some(x) = self.parts[i].mix.as_mut().filter(|x| !x.open && x.gas > 1e-5) else { return 0.0 };
        let h = x.head(&pg.lib, t);
        let kg = x.gas;
        x.let_out(kg);
        let e = h.puff.work(h.p, h.room);
        // 越喷越慢，平均下来的速度由放出的能量定
        let push = (2.0 * e * kg).sqrt();
        let dir = (hole - pose.translation).normalize_or(pose.rotation * Vec3::Y);
        if let Some(b) = self.phys.bodies.get_mut(self.parts[i].body).filter(|b| b.is_dynamic()) {
            let most = b.mass() * 20.0;
            b.apply_impulse_at_point(-dir * push.min(most), hole, true);
        }
        e
    }
}
