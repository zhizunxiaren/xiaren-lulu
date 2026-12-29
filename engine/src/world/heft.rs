//! 手里这件东西当工具用是什么样：多重、多长、头多硬、有没有刃，以及拿它打下去的效果。
//! 只看形状和材料，不看它叫什么。
use crate::base::math::*;
use crate::content::geom::{half_extents, Hull};
use crate::content::matter::{Break, Phase};
use crate::world::sim::fracture::temper;
use crate::world::sim::*;
use rapier3d::prelude::Pose;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heft {
    /// 总重（公斤）
    pub kg: f32,
    /// 从握的地方到头有多长（米）。没有柄、攥在手里的是 0
    pub reach: f32,
    /// 头有多硬 0..1，就是材料的 hard：木头 0.3，石头 0.6，铁 1
    pub hard: f32,
    /// 有没有刃 0..1：圆的、方的是 0，薄片和尖棱接近 1
    pub edge: f32,
}
impl Heft {
    /// 玩家随身的旧锤。锤头磨圆了，木头、冰、砖和软石头都行，敲不动铜和铁矿石：那要自己做更好的
    pub const HAMMER: Heft = Heft { kg: 3.0, reach: 0.8, hard: 0.45, edge: 0.0 };
    /// 抡一下头上有多少能量 J。轻的没分量，太重的抡不动，柄越长头越快
    pub fn blow(&self) -> f32 {
        let weight = 2.0 * self.kg / (self.kg + 3.0) * (20.0 / self.kg.max(20.0));
        1300.0 * weight * (0.4 + self.reach.min(1.6)) / 1.2
    }
}
/// 打了一下的结果
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Struck {
    /// 打进去的能量 J
    pub e: f32,
    /// 使上了几成劲，0..1。很小说明头太软，敲不动它
    pub bite: f32,
    /// 手里的头自己碎了
    pub broke: bool,
}
/// 能一把握住的粗细（半径，米），和细长到几倍才算柄
const FIST: f32 = 0.05;
const SLIM: f32 = 3.0;
/// 韧性（J/kg，材料表的 tough）低于这个就算脆
const FIRM: f32 = 15.0;
/// 地面当多韧的东西算
const GROUND: f32 = 60.0;

impl Sim {
    fn half(&self, i: usize) -> Vec3 {
        let p = &self.parts[i];
        half_extents(&p.geo, p.size * p.scale)
    }
    /// 细长的条：两个方向都细，另一个方向长得多
    fn is_bar(&self, i: usize) -> bool {
        let mut v = self.half(i).to_array();
        v.sort_by(f32::total_cmp);
        v[1] <= FIST && v[2] >= v[1] * 5.0
    }
    /// 手里这件东西的柄：最长的那根细长条，长边是第几个轴
    fn haft(&self, ids: &[usize]) -> Option<(usize, usize)> {
        let v = ids.iter().filter_map(|i| {
            let he = self.half(*i);
            let k = he.max_position();
            let thick = he[(k + 1) % 3].max(he[(k + 2) % 3]);
            (thick <= FIST && he[k] >= thick * SLIM && he[k] > 0.1).then_some((*i, k, he[k]))
        });
        v.max_by(|a, b| a.2.total_cmp(&b.2).then(b.0.cmp(&a.0))).map(|v| (v.0, v.1))
    }
    /// 柄是哪个部件、从握的一端指向头的方向（部件自己的坐标）、半长
    pub fn handle(&self, i: usize) -> Option<(usize, Vec3, f32)> {
        if !self.parts.get(i).is_some_and(|p| p.alive) {
            return None;
        }
        let ids: Vec<usize> = self.siblings(i).iter().copied().filter(|j| self.parts[*j].mix.is_none()).collect();
        let (h, k) = self.haft(&ids)?;
        let at = self.pose(h).inverse_transform_point(self.pos(self.head(i).0))[k];
        Some((h, Vec3::AXES[k] * if at < 0.0 { -1.0 } else { 1.0 }, self.half(h)[k]))
    }
    /// 这件东西的柄握在 at（+Y 指向头，-Z 是砸下去的方向）时，整个刚体该在哪。没有柄就是 None
    pub fn hilt(&self, i: usize, at: Vec3, rot: Quat) -> Option<Pose> {
        let (h, to, half) = self.handle(i)?;
        let head = self.pose(h).inverse_transform_point(self.pos(self.head(i).0));
        // 头偏向柄的哪一边，那一边就朝前
        let front = head - to * head.dot(to);
        let front = if front.length() > 0.01 { front.normalize() } else { to.any_orthonormal_vector() };
        let own = Quat::from_mat3(&Mat3::from_cols(to.cross(-front), to, -front)).normalize();
        let turn = rot * own.inverse();
        // 握在离末端一拳多的地方
        let fist = to * (0.2f32.min(half * 0.6) - half);
        Some(Pose::from_parts(at - turn * fist, turn) * self.parts[h].local.inverse())
    }
    /// 哪个部件是打人打东西的那个头，和 `Heft`
    fn head(&self, i: usize) -> (usize, Heft) {
        let ids: Vec<usize> = self.siblings(i).iter().copied().filter(|j| self.parts[*j].mix.is_none()).collect();
        let kg = self.body_mass(i);
        let lib = self.lib();
        let heavy = |v: &mut dyn Iterator<Item = usize>| v.max_by(|a, b| self.parts[*a].mass.total_cmp(&self.parts[*b].mass).then(b.cmp(a)));
        let haft = self.haft(&ids);
        let head = heavy(&mut ids.iter().copied().filter(|j| haft.is_none_or(|h| h.0 != *j))).or(haft.map(|h| h.0)).unwrap_or(i);
        let reach = haft.map_or(0.0, |(h, k)| {
            let half = self.half(h)[k];
            if head == h {
                return half * 1.8;
            }
            // 握在离头远的那一端，留出一拳
            let at = self.pose(h).inverse_transform_point(self.pos(head))[k];
            (at.abs() + half - 0.1).max(0.0)
        });
        let hard = lib.get(self.parts[head].mat).hard_at(self.parts[head].t);
        (head, Heft { kg, reach, hard, edge: self.keen(head) * (hard * 2.0).min(1.0) })
    }
    /// 部件 i 所在的这件东西当工具有多重、多长、头多硬、有没有刃
    pub fn heft(&self, i: usize) -> Heft {
        if self.parts.get(i).is_some_and(|p| p.alive) { self.head(i).1 } else { Heft::default() }
    }
    /// 形状有多锋利：薄片，或者有一条够长的尖棱
    fn keen(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        let he = self.half(i);
        let mut v = he.to_array();
        v.sort_by(f32::total_cmp);
        let thin = if v[1] > v[0] * 3.0 { ((0.03 - v[0] * 2.0) / 0.02).clamp(0.0, 1.0) } else { 0.0 };
        if !matches!(p.geo, crate::content::geom::Shape::Hull(_)) || p.lump.is_some() {
            return thin;
        }
        let h = Hull::of(&p.geo, p.size * p.scale);
        let face: Vec<Vec3> = h.faces.iter().map(|f| h.normal(f).normalize_or_zero()).collect();
        // 挖过的形状，同一个角上有好几个顶点：按位置认；凹进去的棱不是刃
        let mut at = std::collections::HashMap::new();
        let id: Vec<u16> = h.verts.iter().enumerate().map(|(i, p)| *at.entry(p.to_array().map(f32::to_bits)).or_insert(i as u16)).collect();
        let h = Hull { faces: h.faces.iter().map(|f| f.iter().map(|i| id[*i as usize]).collect()).collect(), ..h };
        let heart: Vec<Vec3> = h.faces.iter().map(|f| f.iter().map(|i| h.verts[*i as usize]).sum::<Vec3>() / f.len() as f32).collect();
        let hollow = |a: usize, b: usize| !h.smooth.is_empty() && face[a].dot(heart[b] - heart[a]) > 1e-6;
        let mut sides: Vec<(u16, u16, usize)> = h.faces.iter().enumerate().flat_map(|(n, f)| (0..f.len()).map(move |k| (f[k].min(f[(k + 1) % f.len()]), f[k].max(f[(k + 1) % f.len()]), n))).collect();
        sides.sort_unstable();
        let keen = sides.windows(2).filter(|w| (w[0].0, w[0].1) == (w[1].0, w[1].1)).filter(|w| !hollow(w[0].2, w[1].2)).filter(|w| h.verts[w[0].0 as usize].distance(h.verts[w[0].1 as usize]) > v[1] * 0.5);
        // 两个面的夹角：立方体是 90 度，30 度以下就很锋利
        let sharp = keen.map(|w| 180.0 - face[w[0].2].dot(face[w[1].2]).clamp(-1.0, 1.0).acos().to_degrees()).fold(180.0, f32::min);
        thin.max(((90.0 - sharp) / 60.0).clamp(0.0, 1.0))
    }
    /// 硬度 hard 的东西碰上 i，使上几成劲 0..1。敲、撞、摔、砸都用这一条，只看材料表和形状：
    /// 比它软得多就使不上劲；一样硬或更硬就全使上。粉末、草和布谁都打得动
    pub(crate) fn bite(&self, hard: f32, i: usize) -> f32 {
        let (p, m) = (&self.parts[i], self.lib().get(self.parts[i].mat));
        // 烧红的铁软了，旧锤也打得动，趁热打铁就是这个道理
        let red = if m.brk == Break::Ductile && p.t > 400.0 { temper(p.t, m.hard) } else { 1.0 };
        // 玻璃、冰虽硬却脆，木头也磕得裂
        let frail = (m.tough / FIRM).min(1.0);
        let x = ((hard / (m.hard_at(p.t) * red * frail).max(0.02) - 0.6) / 0.4).clamp(0.0, 1.0);
        let x = x * x * (3.0 - 2.0 * x);
        // 细长的金属条是砸弯砸断的，不靠对方有多硬
        if m.brk == Break::Ductile && self.is_bar(i) { x.max(0.6 * (hard / 0.45).min(1.0)) } else { x }
    }
    /// a 和 b 撞上，撞击的能量各自吃进几成。None 是地面：有土有石，跟谁都互相吃得动。
    /// 韧的变形小，能量多半归脆的那边；对方比自己软得多，就只是弹开，自己不伤
    pub(crate) fn clash(&self, a: Option<usize>, b: Option<usize>) -> (f32, f32) {
        let m = |i: Option<usize>| i.map(|i| self.lib().get(self.parts[i].mat));
        let tough = |i| m(i).map_or(GROUND, |m| m.tough);
        let on = |i: Option<usize>, by: Option<usize>| {
            if i.is_some_and(|i| self.dents(i)) {
                return 0.0;
            }
            let bite = i.zip(m(by)).map_or(1.0, |(i, by)| self.bite(by.hard, i));
            bite * tough(by) / (tough(i) + tough(by))
        };
        (on(a, b), on(b, a))
    }
    /// 软的韧的撞一下、敲一下只是扁了
    fn dents(&self, i: usize) -> bool {
        self.lib().get(self.parts[i].mat).dents(self.parts[i].t)
    }
    /// 散放着的金属挨锤子是扁了弯了；冻脆的、烧红的、细长条和连在别的东西上的才砸得断
    fn bends(&self, i: usize) -> bool {
        let (p, m) = (&self.parts[i], self.lib().get(self.parts[i].mat));
        let bar = self.is_bar(i) && p.mass >= 0.3;
        m.brk == Break::Ductile && m.made.metal >= 0.5 && p.bonds.is_empty() && !bar && temper(p.t, m.hard) >= 0.5 && p.t < 400.0
    }
    /// 拿着 with 这件东西打 i 的 at 处。软的头敲不动硬的东西，还会把自己磕碎；有刃的劈木头、割草格外快
    pub fn strike(&mut self, with: usize, i: usize, at: Vec3, dir: Vec3) -> Struck {
        if !self.parts[with].alive || !self.parts[i].alive || self.parts[with].body == self.parts[i].body {
            return Struck::default();
        }
        let (head, h) = self.head(with);
        let to = self.lib().get(self.parts[i].mat).hard_at(self.parts[i].t);
        let mut out = self.wield(&h, i, at, dir);
        let own = self.lib().get(self.parts[head].mat);
        // 硬碰硬，软的那一边吃亏；韧的只卷不碎
        let back = h.blow() * 0.05 * (to - h.hard).max(0.0);
        if back > 0.0 && matches!(own.brk, Break::Crumble | Break::Shatter) && own.phase == Phase::Solid {
            self.damage(head, back, at);
            out.broke = !self.parts[head].alive;
            self.rebuild();
        }
        out
    }
    /// 用已知轻重长短的工具打一下
    pub fn wield(&mut self, h: &Heft, i: usize, at: Vec3, dir: Vec3) -> Struck {
        if !self.parts[i].alive {
            return Struck::default();
        }
        let mat = self.parts[i].mat;
        let m = self.lib().get(mat);
        // 刃还是割得开的
        let flat = h.edge < 0.3 && (self.dents(i) || self.bends(i));
        let bite = self.bite(h.hard, i);
        let cut = match m.brk {
            Break::Splinter => 1.0 + 1.5 * h.edge,
            // 铁条比木头和砖难砸得多，力道加倍才不至于砸半天
            Break::Ductile => 2.0,
            _ => 1.0,
        };
        let raw = h.blow();
        // 扁了弯了的，劲都用在变形上，不伤筋骨
        let hit = raw * bite * cut;
        let e = if flat { 0.0 } else { hit };
        self.fx.push(Fx::Hit { p: at, mat, e: raw * 0.46 });
        if !self.is_fixed(i) {
            let push = (self.body_mass(i) * 2.5).min(raw * 0.1);
            self.phys.bodies[self.parts[i].body].apply_impulse_at_point(dir * push, at, true);
        }
        self.chop = Some(self.pos(i) - self.focus);
        self.cleave = h.edge > 0.4;
        self.damage(i, e, at);
        self.dent(i, dir, hit);
        self.rebuild();
        (self.chop, self.cleave) = (None, false);
        Struck { e, bite, broke: false }
    }
}
