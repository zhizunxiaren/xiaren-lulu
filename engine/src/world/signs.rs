//! 给画面和声音看的迹象：哪里在冒汽、什么撞了什么、什么在地上拖着滚着、火有多旺、脚下踩着什么。
//! 都从模拟里真实的量来，不影响模拟，也不进存档。水流在 field.flow。
use crate::base::math::*;
use crate::content::geom;
use crate::content::matter::{MatId, Phase};
use crate::world::chem::GRASS_FIRE;
use crate::world::field::*;
use crate::world::sim::*;
use std::collections::BTreeMap;

/// 一处水汽：每秒冒多少公斤，平滑过
#[derive(Clone, Copy, Debug)]
pub struct Vapour {
    /// 同一处一直是同一个编号
    pub id: u32,
    pub at: Vec3,
    pub rate: f32,
    /// 这一轮新冒的，还没算进 rate
    fresh: f32,
}
/// 撞了一下
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub at: Vec3,
    /// 哪两个部件；None 是地面或人
    pub parts: [Option<usize>; 2],
    pub mats: [Option<MatId>; 2],
    /// 对着撞的速度（米每秒）、两边合起来相当于多重（公斤）、放掉多少动能（J）
    pub speed: f32,
    pub kg: f32,
    pub e: f32,
}
/// 正在拖着、滚着。每一步重新列
#[derive(Clone, Copy, Debug)]
pub struct Rub {
    /// 同样两件东西一直是同一个编号
    pub id: u64,
    pub at: Vec3,
    pub parts: [Option<usize>; 2],
    pub mats: [Option<MatId>; 2],
    /// 接触的地方蹭得多快；滚着的时候这个很小，看 roll：整件东西走得多快（米每秒）
    pub slide: f32,
    pub roll: f32,
    /// 压得多重（N）
    pub load: f32,
}
impl Rub {
    pub(crate) fn pair(a: Option<usize>, b: Option<usize>) -> u64 {
        let n = |i: Option<usize>| i.map_or(0, |i| i as u64 + 1);
        n(a.min(b)) << 32 | n(a.max(b))
    }
}
/// 一堆火：中心、大概半径（米）、多少千瓦（真实的功率，没有加快）
#[derive(Clone, Copy, Debug)]
pub struct Blaze {
    /// 四米见方的一块地算一处，这是它的编号
    pub id: (i32, i32),
    pub at: Vec3,
    pub r: f32,
    pub kw: f32,
}
/// 一处落水：水落在 at，每秒多少公斤，从多高掉下来（米）
#[derive(Clone, Copy, Debug)]
pub struct Fall {
    /// 四米见方的一块地算一处，这是它的编号
    pub id: (i32, i32),
    pub at: Vec3,
    pub rate: f32,
    pub drop: f32,
}
/// 脚下踩着什么
#[derive(Clone, Copy, Debug, Default)]
pub struct Sole {
    /// 踩在部件上时是它的材料；踩在地上是 None
    pub part: Option<usize>,
    pub mat: Option<MatId>,
    /// 有多湿 0..1，水没过脚多深（米），多厚的草 0..1，冻着的水面，雪地、沙漠、火山灰、沼泽各占几成
    pub wet: f32,
    pub water: f32,
    pub grass: f32,
    pub ice: bool,
    /// 踩着的东西底下空着多高（米），桥板、船板才有；实的是 0
    pub gap: f32,
    pub zone: [f32; 4],
}
#[derive(Default)]
pub struct Signs {
    pub vapours: Vec<Vapour>,
    count: u32,
    /// 还没取走的撞击，画面和声音每帧用 take_strikes 取
    strikes: Vec<Strike>,
    pub rubs: Vec<Rub>,
}
/// 一米以内的汽算一处；多久跟上变化（秒）；比这还少就不列（公斤每秒）
const NEAR: f32 = 1.0;
const LAG: f32 = 0.4;
const FAINT: f32 = 2e-4;
/// 没人取的时候最多攒这么多下，先丢轻的
const MOST: usize = 64;
/// 火和落水多大一块地并成一处（米）；一格到下一格落差超过多少算掉下去，不算流下去（米）
const BLOCK: f32 = 4.0;
const STEEP: f32 = 0.4;

fn block(p: Vec3) -> (i32, i32) {
    ((p.x / BLOCK).floor() as i32, (p.z / BLOCK).floor() as i32)
}
fn flat(p: Vec3) -> Vec2 {
    vec2(p.x, p.z)
}
fn corner(p: Vec3) -> Vec2 {
    (flat(p) / BLOCK).floor() * BLOCK
}

impl Signs {
    pub(crate) fn vent(&mut self, at: Vec3, kg: f32) {
        if kg <= 0.0 {
            return;
        }
        match self.vapours.iter_mut().find(|v| v.at.distance_squared(at) < NEAR * NEAR) {
            Some(v) => {
                // 冒着汽的东西拿着走，这一处也跟着走
                v.at += (at - v.at) * 0.3;
                v.fresh += kg;
            }
            None => {
                self.count += 1;
                self.vapours.push(Vapour { id: self.count, at, rate: 0.0, fresh: kg });
            }
        }
    }
    /// 过了 dt 秒，把新冒的折成每秒多少
    pub(crate) fn settle(&mut self, dt: f32) {
        let k = 1.0 - (-dt / LAG).exp();
        for v in &mut self.vapours {
            v.rate += (v.fresh / dt - v.rate) * k;
            v.fresh = 0.0;
        }
        self.vapours.retain(|v| v.rate > FAINT);
    }
    pub(crate) fn strike(&mut self, s: Strike) {
        if self.strikes.len() >= MOST {
            let k = (0..MOST).min_by(|a, b| self.strikes[*a].e.total_cmp(&self.strikes[*b].e)).unwrap();
            if self.strikes[k].e >= s.e {
                return;
            }
            self.strikes.swap_remove(k);
        }
        self.strikes.push(s);
    }
    /// 上次取过以后的撞击。只能有一处来取，一帧取一次
    pub fn take_strikes(&mut self) -> Vec<Strike> {
        std::mem::take(&mut self.strikes)
    }
}
impl Sim {
    /// 这件东西表面有多湿：0 干的，1 挂满了水
    pub fn wetness(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        (p.wet / (p.area * p.scale * p.scale * 0.5).max(0.05)).min(1.0)
    }
    /// 水没过它几成 0..1
    pub fn sunk(&self, i: usize) -> f32 {
        let (lo, hi) = self.part_aabb(i);
        self.field.contact(lo, hi).map_or(0.0, |(lv, _)| ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.0, 1.0))
    }
    /// 比四周热的东西每平方米往外放多少热（kW，和真实世界一样，没有加快）
    pub fn simmer(&self, i: usize) -> f32 {
        crate::world::chem::radiate(self.parts[i].t, self.air(self.pos(i))).max(0.0)
    }
    /// 正在烧的火，按四米见方的地块并成一处一处
    pub fn blazes(&self) -> Vec<Blaze> {
        // 中心、各处离原点多远的平方、自己有多大，都按火力加权
        let mut heaps: BTreeMap<(i32, i32), (Vec3, f32, f32)> = Default::default();
        let mut add = |p: Vec3, size: f32, kw: f32| {
            let h = heaps.entry(block(p)).or_default();
            *h = (h.0 + p * kw, h.1 + (flat(p) - corner(p)).length_squared() * kw + size * kw, h.2 + kw);
        };
        let lib = self.lib();
        for (i, p) in self.parts.iter().enumerate().filter(|(_, p)| p.alive && p.burning) {
            if let Some(r) = lib.solo.get(&p.mat).map(|r| &lib.reactions[*r]) {
                let area = p.area * p.scale * p.scale;
                add(self.pos(i), area / 12.0, r.rate * area * r.heat);
            }
        }
        for i in self.field.live().into_iter().filter(|i| self.field.fire[*i] > 0.0) {
            let q = self.field.pos(i);
            add(vec3(q.x, self.field.h[i], q.y), AREA / 6.0, GRASS_FIRE * AREA * self.field.fire[i]);
        }
        let one = |(id, (p, far, kw)): (_, (Vec3, f32, f32))| {
            let at = p / kw;
            Blaze { id, at, r: (2.0 * (far / kw - (flat(at) - corner(at)).length_squared()).max(0.0)).sqrt(), kw }
        };
        heaps.into_iter().filter(|h| h.1.2 > 0.0).map(one).collect()
    }
    /// 水从高处掉下来的地方，按四米见方的地块并成一处一处
    pub fn falls(&self) -> Vec<Fall> {
        let f = &self.field;
        // 落点、每秒放掉的功、最高最低
        let mut heaps: BTreeMap<(i32, i32), (Vec3, f32, f32, f32)> = Default::default();
        for i in f.live().into_iter().filter(|i| f.flow[*i] != Vec2::ZERO) {
            let (x, z, d) = (i % N, i / N, f.depth(i));
            if d <= 0.005 || x == 0 || z == 0 || x == N - 1 || z == N - 1 {
                continue;
            }
            let rho = f.main_liquid(i).map_or(1000.0, |m| self.lib().get(m).density);
            let v = f.flow[i];
            for (v, j) in [(v.x, if v.x > 0.0 { i + 1 } else { i - 1 }), (v.y, if v.y > 0.0 { i + N } else { i - N })] {
                let foot = f.h[j] + f.depth(j);
                let (drop, kg) = (f.h[i] - foot, v.abs() * d * CELL * rho);
                if drop > STEEP && kg > 0.01 {
                    let q = f.pos(j);
                    let p = vec3(q.x, foot, q.y);
                    let h = heaps.entry(block(p)).or_insert((Vec3::ZERO, 0.0, f32::MIN, f32::MAX));
                    *h = (h.0 + p * kg * drop, h.1 + kg * drop, h.2.max(f.h[i]), h.3.min(foot));
                }
            }
        }
        // 一道水连掉几格，每格都是同样的水：用功除以总高，不会重复算
        let one = |(id, (p, work, hi, lo)): (_, (Vec3, f32, f32, f32))| Fall { id, at: vec3(p.x / work, lo, p.z / work), rate: work / (hi - lo), drop: hi - lo };
        heaps.into_iter().map(one).collect()
    }
    /// 脚底在 feet 的人踩着什么
    pub fn sole(&self, feet: Vec3) -> Sole {
        let hit = self.ray_past(self.held, feet + Vec3::Y * 0.3, Vec3::NEG_Y, 0.7).and_then(|h| h.0);
        let mut s = Sole::default();
        if let Some(c) = self.field.cell(feet.x, feet.z) {
            let f = &self.field;
            let top = f.h[c] + f.depth(c);
            s.ice = f.holds(c) && (feet.y - top).abs() < 0.3;
            s.water = if s.ice { 0.0 } else { (top - feet.y).clamp(0.0, f.depth(c)) };
            s.zone = std::array::from_fn(|k| ((f.zone[c] >> (8 * k)) & 255) as f32 / 255.0);
            if hit.is_none() && !s.ice {
                (s.wet, s.grass) = (f.damp[c].max(f.soak), f.grass[c]);
            }
        }
        if let Some(i) = hit {
            (s.part, s.mat, s.wet) = (Some(i), Some(self.parts[i].mat), self.wetness(i));
            let (p, pose) = (&self.parts[i], self.pose(i));
            // 竖着穿过它有多厚
            let (he, d) = (geom::half_extents(&p.geo, p.size * p.scale), (pose.rotation.inverse() * Vec3::Y).abs());
            let thick = 2.0 * (he / d.max(Vec3::splat(1e-3))).min_element();
            let far = self.ray_past(Some(p.body), feet + Vec3::Y * 0.05, Vec3::NEG_Y, 4.0).map_or(4.0, |h| feet.y - h.1.y);
            s.gap = if far - thick > 0.1 { far - thick } else { 0.0 };
        }
        s
    }
    /// 是不是水汽
    pub(crate) fn steamy(&self, m: MatId) -> bool {
        self.lib().get(m).phase == Phase::Gas && self.lib().find("steam") == Some(m)
    }
}
