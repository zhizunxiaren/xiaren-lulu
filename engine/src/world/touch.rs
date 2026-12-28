//! 一个人站在世界里，身上会受到什么：冷热、火、水、电、烟。引擎只如实说，人怎么反应由游戏决定。
use rapier3d::prelude::{Collider, ColliderHandle, Pose, QueryFilter, Ray, RigidBodyHandle};

use crate::base::math::*;
use crate::content::geom;
use crate::content::matter::{MatId, Phase};
use crate::world::field::*;
use crate::world::sim::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    /// 身边空气的温度 ℃
    pub air: f32,
    /// 火和热的东西传到身上的热量 kW/m²。站在营火一米外大约 2，手伸进火里超过 20
    pub heat: f32,
    /// 火焰直接挨着身体
    pub flame: bool,
    /// 液体没过脚底多深（米），是哪一种，多烫
    pub depth: f32,
    pub liquid: Option<MatId>,
    pub liquid_t: f32,
    /// 淋到身上的雨，0..1
    pub rain: f32,
    /// 这一步身体里走过的电 J。电池发麻 0.2，手里放的电留在铁和水里 1.5，电光直接打中 30，雷 500
    pub shock: f32,
    /// 呛人的烟和毒气有多浓，0..1
    pub smoke: f32,
    /// 这一步被飞来的、掉下来的东西砸中多重 J。拳头大的石头扔过来几十，一箱东西掉头上几百
    pub hit: f32,
    /// 这一步爆炸的气浪打在身上多重 J。墙后面小得多
    pub blast: f32,
    /// 被砸、被气浪掀的，人该得到多快的速度（米/秒）
    pub push: Vec3,
}
/// 身边值得留意的热东西：化学每轮记一遍，问的人多时不用各自去找
pub(crate) struct Warm {
    /// 所在的 `TILE` 米见方
    tile: (i32, i32),
    part: usize,
    lo: Vec3,
    hi: Vec3,
    /// 表面放热 kW/m²，和放热的面积 m²
    flux: f32,
    area: f32,
    fire: bool,
    /// 每秒冒多少立方米毒气，不往上走，围着它漫开
    reek: f32,
    /// 缺氧闷着烧冒出来的，敞着就散了，只有头上有顶才积得起来
    murk: f32,
}
impl Warm {
    /// 绳子、布上的一个火苗
    pub(crate) fn flame(lo: Vec3, hi: Vec3, flux: f32, area: f32) -> Warm {
        Warm { tile: tile((lo + hi) / 2.0), part: usize::MAX, lo, hi, flux, area, fire: true, reek: 0.0, murk: 0.0 }
    }
}
/// 一次通电：哪些部件、哪几格液体，到什么时候，碰到的人每步受多少 J
struct Live {
    parts: Vec<usize>,
    cells: Vec<(i32, i32)>,
    lo: Vec3,
    hi: Vec3,
    until: f64,
    jolt: f32,
    battery: bool,
    /// 电直接打在水面上：落点，越远越弱
    from: Option<Vec3>,
}
/// 人站在旁边会感觉到的东西。都能从世界的状态重新得出，不进存档
#[derive(Default)]
pub(crate) struct Aura {
    warm: Vec<Warm>,
    next: Vec<Warm>,
    live: Vec<Live>,
    /// 电光从哪打到哪，多少 J，算在哪一步
    jolts: Vec<(Vec3, Vec3, f32, u64)>,
    /// 谁（身体中间）这一步被砸了多少 J，往哪推，算在哪一步
    knocks: Vec<(Vec3, f32, Vec3, u64)>,
    /// 爆炸：在哪，多远，多猛，算在哪一步
    blasts: Vec<(Vec3, f32, f32, u64)>,
}
/// 热和烟管多远（米）
const TILE: f32 = 4.0;
/// 电打在水面上传多远（米）
const SPREAD: f32 = 6.0;
/// 每秒冒出这么多立方米的毒气，站在跟前就满了
const REEK: f32 = 1.0;
/// 缺氧闷着烧的，一公斤弄坏多少立方米空气（多半是一氧化碳）；没有明火、只剩暗火的烧得慢多少
const MURK: f32 = 75.0;
const EMBER: f32 = 0.1;
/// 从身体中轴到皮肤
const GIRTH: f32 = 0.28;

fn tile(p: Vec3) -> (i32, i32) {
    ((p.x / TILE).floor() as i32, (p.z / TILE).floor() as i32)
}
fn cell(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).round() as i32, (z / CELL).round() as i32)
}
/// 站着的人（脚底 a，身高 h）离一个外接盒水平多远，盒顶比脚底高多少，盒底比头顶高多少
fn apart(a: Vec3, h: f32, lo: Vec3, hi: Vec3) -> (f32, f32) {
    let side = vec2((lo.x - a.x).max(a.x - hi.x).max(0.0), (lo.z - a.z).max(a.z - hi.z).max(0.0)).length();
    ((side - GIRTH).max(0.0), (lo.y - a.y - h).max(a.y - hi.y).max(0.0))
}
/// 端着锅的时候，锅上的热有几成烤到人
const HANDLE: f32 = 0.2;

impl Sim {
    /// 化学算到这个部件时，记下它有多热
    pub(crate) fn note_warm(&mut self, i: usize) {
        let p = &self.parts[i];
        if !p.alive || p.mix.is_some() || !p.burning && p.t < 60.0 {
            return;
        }
        // 火苗不论木头里面多热都烤人；别的按自己的温度放热
        let glow = 0.02 * (p.t - 20.0) + 5.1e-11 * ((p.t + 273.0).powi(4) - 7.4e9);
        let flux = if p.burning { glow.max(45.0) } else { glow };
        let (area, fire, (lo, hi)) = (p.area * p.scale * p.scale, p.burning, self.part_aabb(i));
        let shut = fire && self.smothered(i);
        let (lib, mat) = (self.lib(), self.parts[i].mat);
        let speed = lib.burns(mat).map_or(0.0, |r| r.rate) * area;
        let reek = if fire { speed * lib.foul(mat) } else { 0.0 };
        let murk = if shut {
            speed * MURK
        } else if self.ember(i).is_some() {
            speed * MURK * EMBER
        } else {
            0.0
        };
        self.aura.next.push(Warm { tile: tile((lo + hi) / 2.0), part: i, lo, hi, flux, area, fire, reek, murk });
    }
    pub(crate) fn warm_extra(&mut self, w: Warm) {
        self.aura.next.push(w);
    }
    /// 一片地方里的热东西：外接盒、放热、面积、是不是火
    pub(crate) fn warm_in(&self, lo: Vec3, hi: Vec3) -> Vec<(Vec3, Vec3, f32, f32, bool)> {
        if self.aura.warm.is_empty() {
            return vec![];
        }
        let (a, b, v) = (tile(lo - 1.0), tile(hi + 1.0), &self.aura.warm);
        let mut out = vec![];
        for x in a.0..=b.0 {
            let row = &v[v.partition_point(|w| w.tile < (x, a.1))..v.partition_point(|w| w.tile < (x, b.1 + 1))];
            // 绳和布自己的火苗另算，不在这里重复
            let hit = row.iter().filter(|w| w.part != usize::MAX && w.lo.cmplt(hi).all() && w.hi.cmpgt(lo).all());
            out.extend(hit.map(|w| (w.lo, w.hi, w.flux, w.area, w.fire)));
        }
        out
    }
    /// 一轮算完，换上新的一份
    pub(crate) fn turn_warm(&mut self) {
        self.aura.warm = std::mem::take(&mut self.aura.next);
        self.aura.warm.sort_unstable_by_key(|w| (w.tile, w.part));
    }
    /// 记下一次通电
    pub(crate) fn note_live(&mut self, mut parts: Vec<usize>, cells: Vec<usize>, secs: f32, battery: bool) {
        let mut cells: Vec<_> = cells.into_iter().map(|c| self.field.pos(c)).map(|p| cell(p.x, p.y)).collect();
        cells.sort_unstable();
        parts.sort_unstable();
        let edge = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let (lo, hi) = parts.iter().map(|i| self.part_aabb(*i)).fold(edge, |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (now, jolt) = (self.time, if battery { 0.2 } else { 1.5 });
        self.aura.live.retain(|l| l.until > now && !(battery && l.battery));
        self.aura.live.push(Live { parts, cells, lo, hi, until: now + secs as f64, jolt, battery, from: None });
    }
    /// 电打在水面上：落点四周相连的水带一下电，越远越弱
    pub(crate) fn zap_water(&mut self, at: Vec3) {
        let Some(c) = self.field.cell(at.x, at.z).filter(|c| self.wet_cell(*c) && at.y < self.field.h[*c] + self.field.depth(*c) + 0.4) else { return };
        let mut cells = vec![c];
        let mut k = 0;
        while k < cells.len() {
            let c = cells[k];
            k += 1;
            for n in [c.wrapping_sub(1), c + 1, c.wrapping_sub(N), c + N] {
                if n < N * N && self.field.pos(n).distance(vec2(at.x, at.z)) < SPREAD && self.wet_cell(n) && !cells.contains(&n) {
                    cells.push(n);
                }
            }
        }
        self.note_live(vec![], cells, 0.4, false);
        if let Some(l) = self.aura.live.last_mut() {
            (l.from, l.jolt) = (Some(at), 3.0);
        }
    }
    /// 一道电光从 a 打到 b。算在下一步，每个人正好受一次
    pub(crate) fn jolt(&mut self, a: Vec3, b: Vec3, joules: f32) {
        let at = self.ticks + 1;
        self.aura.jolts.retain(|j| j.3 >= at);
        self.aura.jolts.push((a, b, joules, at));
    }

    pub(crate) fn knock(&mut self, at: Vec3, e: f32, push: Vec3) {
        let now = self.ticks;
        self.aura.knocks.retain(|k| k.3 == now);
        self.aura.knocks.push((at, e, push, now));
    }
    pub(crate) fn note_blast(&mut self, at: Vec3, r: f32, k: f32) {
        let now = self.ticks;
        self.aura.blasts.retain(|b| b.3 == now);
        self.aura.blasts.push((at, r, k, now));
    }
    fn force_at(&self, feet: Vec3, tall: f32, t: &mut Touch) {
        let now = self.ticks;
        for (at, e, push, _) in self.aura.knocks.iter().filter(|k| k.3 == now) {
            if at.y > feet.y && at.y < feet.y + tall && vec2(at.x - feet.x, at.z - feet.z).length() < 0.2 {
                t.hit += e;
                t.push += *push;
            }
        }
        // 玩家没有碰撞体，东西会穿过去：这一步刚进到身体里的也算砸中
        let (lo, hi) = (feet - vec3(GIRTH, 0.0, GIRTH), feet + vec3(GIRTH, tall, GIRTH));
        let mut seen: Vec<RigidBodyHandle> = vec![];
        for i in self.near(lo, hi) {
            let p = &self.parts[i];
            let Some((was, v)) = self.sped(p.body).filter(|_| Some(p.body) != self.held && !seen.contains(&p.body) && p.mix.is_none() && !self.lib().get(p.mat).soft) else { continue };
            let at = self.pos(i);
            let to = (vec3(feet.x, at.y.max(feet.y + 0.3).min(feet.y + (tall - 0.3).max(0.3)), feet.z) - at).normalize_or_zero();
            let v = v.dot(to);
            if v < 1.0 || !self.overlaps(i, self.pose(i), feet, tall) || self.overlaps(i, was * p.local, feet, tall) {
                continue;
            }
            seen.push(p.body);
            let kg = self.body_mass(i);
            t.hit += 0.5 * v * v * kg * forces::BODY / (kg + forces::BODY);
            t.push += to * (v * kg / (kg + forces::BODY));
        }
        for (at, r, k, _) in self.aura.blasts.iter().filter(|b| b.3 == now) {
            let mid = feet + Vec3::Y * tall * 0.5;
            let near = vec3(feet.x, at.y.clamp(feet.y, feet.y + tall), feet.z);
            let f = (1.0 - near.distance(*at) / r).max(0.0).powi(2);
            // 隔着墙和土坡只剩两成
            let f = if f > 0.0 && !self.shines(*at + Vec3::Y * 0.2, usize::MAX, mid) { f * 0.2 } else { f };
            t.blast += f * k * 6000.0;
            t.push += ((mid - *at).normalize_or(Vec3::Y) + Vec3::Y * 0.45) * f * k * 2.4;
        }
        t.push = t.push.clamp_length_max(14.0);
    }
    /// 部件摆在 pose 时，和站着的人有没有重叠
    fn overlaps(&self, i: usize, pose: Pose, feet: Vec3, tall: f32) -> bool {
        let p = &self.parts[i];
        let (he, back) = (geom::half_extents(&p.geo, p.size * p.scale), pose.inverse());
        (0..=8).any(|k| {
            let q = back.transform_point(feet + Vec3::Y * (GIRTH + (tall - 2.0 * GIRTH) * k as f32 / 8.0));
            (q.abs() - he).max(Vec3::ZERO).length() < GIRTH - 0.03
        })
    }
    /// 从高处落到 feet，落地时每秒 v 米：身上受多重 J。落进水里、草垛和枝叶上轻得多
    pub fn landing(&self, feet: Vec3, v: f32) -> f32 {
        let e = 0.5 * forces::BODY * v * v;
        let deep = self.field.cell(feet.x, feet.z).filter(|c| !self.field.holds(*c)).map_or(0.0, |c| (self.field.h[c] + self.field.depth(c) - feet.y).clamp(0.0, self.field.depth(c)));
        let q = Vec3::new(0.25, 0.35, 0.25);
        let lib = self.lib();
        let cushion = self.near(feet - q, feet + q.with_y(0.1)).into_iter().map(|i| lib.get(self.parts[i].mat)).any(|m| m.soft || m.density < 300.0 && m.phase == Phase::Solid);
        e * (1.0 - deep / 1.5).clamp(0.05, 1.0) * if cushion { 0.25 } else { 1.0 }
    }

    /// feet：脚底；tall：身高
    pub fn touch(&self, feet: Vec3, tall: f32) -> Touch {
        let mut t = Touch { air: self.air(feet), ..Default::default() };
        self.warmth_at(feet, tall, &mut t);
        self.shock_at(feet, tall, &mut t);
        self.force_at(feet, tall, &mut t);
        let Some(c) = self.field.cell(feet.x, feet.z) else { return t };
        let f = &self.field;
        let top = f.h[c] + f.depth(c);
        // 踩在熔岩的硬壳上，脚没进去
        if top > feet.y && !(f.molten(c) && f.holds(c)) {
            (t.depth, t.liquid, t.liquid_t) = ((top - feet.y).min(f.depth(c)), f.main_liquid(c), f.t[c]);
        }
        let low = |c: usize| feet.y < f.h[c] + f.depth(c) + 0.5;
        if f.fire[c] > 0.05 && low(c) {
            (t.flame, t.heat) = (true, t.heat + 25.0 * f.fire[c].min(1.0));
        }
        // 四周一步远的草火、油火和铁水
        // 地上烧着的一摊里有塑料、橡胶化出来的
        let pools: Vec<(usize, f32)> = f.kinds.iter().enumerate().map(|(k, m)| (k, self.lib().foul(*m) * self.lib().burns(*m).map_or(0.0, |r| r.rate) * CELL * CELL)).filter(|p| p.1 > 0.0).collect();
        for (x, z) in [(1.0, 0.0), (0.7, 0.7), (0.0, 1.0), (-0.7, 0.7), (-1.0, 0.0), (-0.7, -0.7), (0.0, -1.0), (0.7, -0.7)] {
            let Some(c) = f.cell(feet.x + x * 0.9, feet.z + z * 0.9).filter(|c| low(*c)) else { continue };
            if (f.fire[c] > 0.05 || f.t[c] > 200.0) && !self.shines(vec3(feet.x + x * 0.9, f.h[c] + f.depth(c) + 0.3, feet.z + z * 0.9), usize::MAX, feet + Vec3::Y * tall * 0.45) {
                continue;
            }
            if f.fire[c] > 0.05 {
                t.heat += 1.5 * f.fire[c].min(1.0);
                t.smoke += 0.03 * f.fire[c].min(1.0);
                t.smoke += pools.iter().filter(|p| f.liq[p.0][c] > 4e-4).map(|p| (p.1 / REEK).min(1.0) * 0.4).sum::<f32>();
            } else if f.t[c] > 200.0 {
                // 熔岩结了黑壳，烤人就差多了
                t.heat += f.t[c] * 0.004 * f.glare(c);
            }
        }
        if f.rain > 0.05 && self.open_sky(feet + Vec3::Y * (tall + 0.1)) {
            t.rain = f.rain.min(1.0);
        }
        t.heat = t.heat.min(200.0);
        t.smoke = t.smoke.min(1.0);
        t
    }
    fn warmth_at(&self, feet: Vec3, tall: f32, t: &mut Touch) {
        let (head, wind) = (feet + Vec3::Y * tall * 0.92, self.field.wind_on(vec2(feet.x, feet.z)));
        let (x, z) = tile(feet);
        // 近旁烧着多大一片，屋里会积多少烟
        let (mut burning, mut foul) = (0.0, 0.0);
        // 端着的锅有把手隔着，伸直了手臂端，烤到身上的只剩一小半；抱着一块烧红的铁就没有这回事
        let pan = self.held.filter(|b| self.parts.iter().any(|p| p.alive && p.body == *b && p.mix.as_ref().is_some_and(|x| x.open)));
        // 传到身上的热，一件一件记：多少，从哪来，是哪个部件
        let mut rays: Vec<(f32, Vec3, usize)> = vec![];
        for x in x - 1..=x + 1 {
            let v = &self.aura.warm;
            let row = &v[v.partition_point(|w| w.tile < (x, z - 1))..v.partition_point(|w| w.tile < (x, z + 2))];
            for w in row {
                let (side, over) = apart(feet, tall, w.lo, w.hi);
                let d = side.hypot(over);
                if d > TILE {
                    continue;
                }
                // 越远，看见的火越小；只有朝着人的那一面算数
                let face = w.area * 0.33;
                let heat = w.flux * face / (12.6 * d * d + face.max(0.1));
                if pan.is_some_and(|b| self.parts[w.part].body == b) {
                    t.heat += heat * HANDLE;
                    continue;
                }
                if d < 0.05 {
                    t.heat += heat;
                } else {
                    rays.push((heat, vec3((w.lo.x + w.hi.x) / 2.0, w.hi.y - (w.hi.y - w.lo.y).min(0.4) / 2.0, (w.lo.z + w.hi.z) / 2.0), w.part));
                }
                foul += w.reek + w.murk;
                if !w.fire {
                    continue;
                }
                burning += w.area;
                t.smoke += (w.reek / REEK).min(1.0) * (1.2 * (1.0 - d / 3.0)).max(0.0);
                // 火苗往上窜
                let up = 0.2 + 0.5 * w.area.sqrt().min(1.2);
                t.flame |= side < 0.1 && over < if feet.y > w.hi.y { up } else { 0.05 };
                // 烟柱往上走，越高越散，顺着风偏
                let rise = head.y - w.hi.y;
                if rise > 0.0 && rise < 6.0 {
                    let c = (w.lo + w.hi) / 2.0;
                    let off = vec2(head.x - c.x, head.z - c.z).distance(wind * rise * 0.35);
                    let wide = 0.35 + 0.5 * w.area.sqrt().min(1.5) + rise * 0.3;
                    t.smoke += w.area.sqrt().min(1.0) * 0.8 * (1.0 - off / wide).max(0.0) / (1.0 + rise * 0.3);
                }
            }
        }
        t.heat += self.unshaded(feet, tall, rays);
        // 头上有顶，烟散不出去
        if burning > 0.2 && !self.open_sky(head + Vec3::Y * 0.1) {
            t.smoke += (burning * 0.15).min(0.6);
        }
        if foul > 0.0 && !self.open_sky(head + Vec3::Y * 0.1) {
            t.smoke += (foul / REEK * 1.5).min(0.6);
        }
        if self.clouds.is_empty() {
            return;
        }
        let lib = self.lib();
        for c in &self.clouds {
            // 人在一团着了的气里
            if c.t > 500.0 && c.p.distance(feet.with_y(c.p.y.clamp(feet.y, head.y))) < c.r && self.slow_gas(c.mat).is_some() {
                t.heat += c.t * 0.02;
                t.flame = true;
            }
            let full = lib.get(c.mat).chokes;
            if full.is_infinite() {
                continue;
            }
            let d = head.distance(c.p);
            if d < c.r {
                t.smoke += c.kg / (4.2 * c.r.powi(3)) / full * (1.5 * (1.0 - d / c.r)).min(1.0);
            }
        }
    }
    /// 去掉被墙、石头和土坡挡住的热。只看最烫的几件，其余的照同样的比例算
    fn unshaded(&self, feet: Vec3, tall: f32, mut rays: Vec<(f32, Vec3, usize)>) -> f32 {
        let all: f32 = rays.iter().map(|r| r.0).sum();
        // 本来就不觉得热，不用去看
        if all < 0.3 {
            return all;
        }
        rays.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)));
        rays.truncate(5);
        let (mut asked, mut seen) = (0.0, 0.0);
        for (heat, at, part) in rays {
            asked += heat;
            for k in [0.45, 0.9] {
                if self.shines(at, part, feet + Vec3::Y * tall * k) {
                    seen += heat / 2.0;
                }
            }
        }
        all * seen / asked
    }
    /// 从 at 发出的热照不照得到 to。烧着的东西自己也在放热，不算挡
    fn shines(&self, at: Vec3, part: usize, to: Vec3) -> bool {
        let far = at.distance(to);
        let dim = |_: ColliderHandle, c: &Collider| {
            let u = c.user_data;
            // 地面、土坡，或者一个没在烧的部件；人和动物挡不住多少
            u == u128::MAX || u < NOT_PART && u as usize != part && !self.parts[u as usize].burning && self.parts[u as usize].mix.is_none()
        };
        let q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER)).predicate(&dim);
        far < 0.01 || self.phys.cast_ray(&Ray::new(to, (at - to) / far), far - 0.05, true, q).is_none()
    }
    fn shock_at(&self, feet: Vec3, tall: f32, t: &mut Touch) {
        for (a, b, joules, _) in self.aura.jolts.iter().filter(|j| j.3 == self.ticks) {
            // 离落点多远；放电的人自己不算
            let axis = |p: Vec3| p.distance(vec3(feet.x, p.y.clamp(feet.y, feet.y + tall), feet.z));
            let (d, reach) = (axis(*b), if *joules > 100.0 { 5.0 } else { 0.6 });
            if d < reach && axis(*a) > 0.9 {
                t.shock += joules * (1.0 - d / reach).max(0.0).sqrt();
            }
        }
        for l in self.aura.live.iter().filter(|l| l.until > self.time) {
            let wading = || {
                let c = self.field.cell(feet.x, feet.z)?;
                let p = self.field.pos(c);
                (feet.y < self.field.h[c] + self.field.depth(c) - 0.01).then(|| l.cells.binary_search(&cell(p.x, p.y)).is_ok())
            };
            let (side, over) = apart(feet, tall, l.lo - Vec3::splat(0.5), l.hi + Vec3::splat(0.5));
            if !l.cells.is_empty() && wading() == Some(true) || side + over <= 0.0 && l.parts.iter().any(|i| self.presses(*i, feet, tall)) {
                let near = l.from.map_or(1.0, |p| (1.0 - vec2(p.x - feet.x, p.z - feet.z).length() / SPREAD).max(0.0));
                t.shock = t.shock.max(l.jolt * near * if l.battery { self.bank(l, feet) } else { 1.0 });
            }
        }
    }
    /// 近旁连着几只电池，电就有几倍大。一只电池四块极板，只是发麻；连上三四只就能把人电僵
    fn bank(&self, l: &Live, feet: Vec3) -> f32 {
        let n = l.parts.iter().filter(|i| self.parts[**i].alive && self.parts[**i].battery && self.pos(**i).distance(feet) < 8.0).count();
        (n as f32 / 4.0).max(1.0)
    }
    /// 手里攥着这个部件会触多大的电
    pub fn live_hand(&self, i: usize, feet: Vec3) -> f32 {
        if self.parts[i].power <= 0.0 || !self.conductive(i) {
            return 0.0;
        }
        let on = self.aura.live.iter().filter(|l| l.until > self.time && l.parts.binary_search(&i).is_ok());
        on.map(|l| l.jolt * if l.battery { self.bank(l, feet) } else { 1.0 }).fold(0.0, f32::max)
    }
    /// 这个部件是不是挨着身体
    fn presses(&self, i: usize, feet: Vec3, tall: f32) -> bool {
        let p = &self.parts[i];
        if !p.alive || p.power <= 0.0 {
            return false;
        }
        let (lo, hi) = self.part_aabb(i);
        let (side, over) = apart(feet, tall, lo, hi);
        if side > 0.06 || over > 0.06 {
            return false;
        }
        let (pose, he) = (self.pose(i), geom::half_extents(&p.geo, p.size * p.scale));
        (0..=6).any(|k| {
            let y = feet.y + tall * k as f32 / 6.0;
            let q = pose.inverse_transform_point(vec3(feet.x, y, feet.z));
            let gap = (q.abs() - he).max(Vec3::ZERO).length();
            // 脚底和头顶是平的，腰身有粗细
            gap < if k == 0 || k == 6 { 0.08 } else { GIRTH + 0.06 }
        })
    }
}
