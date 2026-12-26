//! 从世界里取材料：顺着木纹劈开、割草、把草搓成绳。
//! 东西的分量从哪来就从哪少，没有凭空变出来的。
use crate::base::math::*;
use crate::content::geom::Shape as Geo;
use crate::content::matter::{MatId, Phase};
use crate::world::field::AREA;
use crate::world::sim::*;
use rapier3d::prelude::Pose;

/// 每平方米的密草割下来多重（公斤）
const SWARD: f32 = 0.35;
/// 至少这么多草才搓得出一段绳子（公斤）
const LEAST: f32 = 0.2;

impl Sim {
    /// 割掉 at 四周 0.8 米的草，得到一小捆干草。草太稀、着着火或在水里割不到
    pub fn mow(&mut self, at: Vec3) -> Option<usize> {
        let straw = self.lib().hay()?;
        let mut kg = 0.0;
        for i in self.field.around(vec2(at.x, at.z), 0.8) {
            let f = &mut self.field;
            if f.grass[i] > 0.3 && f.fire[i] <= 0.0 && f.depth(i) < 0.05 && (f.h[i] - at.y).abs() < 0.6 {
                kg += (f.grass[i] - 0.1) * SWARD * AREA;
                f.grass[i] = 0.1;
                f.wake(i);
            }
        }
        if kg < 0.05 {
            return None;
        }
        let v = kg / self.lib().get(straw).density;
        // 一捆，长是粗的四倍
        let r = (v / (std::f32::consts::TAU * 4.0)).cbrt();
        let up = vec3(at.x, self.ground(at.x, at.z) + r + 0.02, at.z);
        let lie = Pose::from_parts(up, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let air = self.air(up);
        let i = self.spawn_piece(straw, Geo::Cyl(1.0), vec3(r, r * 4.0, r), lie, kg, Vec3::ZERO, air);
        self.event("mow");
        Some(i)
    }
    /// 把部件 i 所在的那件东西搓成一卷绳子，分量不变。抽得出丝、散的或者细长的都行：
    /// 干草、芦苇、棉花、羊毛、布条。搓出来结不结实、怕不怕火，看原料。返回绳子
    pub fn twist(&mut self, i: usize) -> Result<usize, &'static str> {
        if !self.parts.get(i).is_some_and(|p| p.alive) {
            return Err("已经没有了");
        }
        let ids = self.stems(i).ok_or("要用干草、芦苇这样细长柔软的来搓")?;
        // 掺着几种料子的，按最多的那种
        let most = ids.iter().copied().max_by(|a, b| self.parts[*a].mass.total_cmp(&self.parts[*b].mass).then(b.cmp(a))).unwrap();
        let rope = self.lib().cord(self.parts[most].mat).ok_or("搓不成绳子")?;
        if ids.iter().any(|i| self.parts[*i].burning) {
            return Err("还在烧");
        }
        if ids.iter().map(|i| self.parts[*i].mass).sum::<f32>() < LEAST {
            return Err("太少了，再割一些");
        }
        self.event("twist");
        Ok(self.remake(&ids, rope, Geo::Cyl(1.0), 0.35))
    }
    /// 把部件 i 所在的那一丛芦苇割倒切成段，堆在原地，分量不变。不是芦苇、或者烧着，返回空
    pub fn chop_reed(&mut self, i: usize) -> Option<usize> {
        let ids = self.stems(i).filter(|v| v.iter().all(|i| self.lib().get(self.parts[*i].mat).soft && !self.parts[*i].burning))?;
        let reed = self.lib().chopped(self.parts[i].mat)?;
        let c = self.remake(&ids, reed, Geo::Cyl(0.5), 0.6);
        self.parts[c].ent = self.ents.len();
        self.ents.push(Ent { name: "reed_pile".into(), title: "芦苇段堆".into(), ..Default::default() });
        self.event("mow");
        Some(c)
    }
    /// 部件 i 所在的那件东西搓不搓得成绳：是的话返回要一起搓的那些部件。
    /// 散的一把（干草、棉花）怎么都行；一丛长在地上的要有细长的杆子，芦苇行，树叶不行；织紧的要是细长的一条
    pub fn stems(&self, i: usize) -> Option<Vec<usize>> {
        let lib = self.lib();
        let mat = |i: usize| lib.get(self.parts[i].mat);
        if !self.parts[i].alive || self.parts[i].mix.is_some() || !mat(i).strands() {
            return None;
        }
        // 一丛芦苇是一起割的，几根杆子不一定连着
        let e = self.parts[i].ent;
        let ids: Vec<usize> = if !mat(i).soft { self.siblings(i).to_vec() } else { self.ents[e].parts.iter().copied().chain([i]).filter(|j| self.parts[*j].alive && self.parts[*j].ent == e).collect() };
        let ids = { let mut v = ids; v.sort_unstable(); v.dedup(); v };
        let kg: f32 = ids.iter().map(|i| self.parts[*i].mass).sum();
        let stem = |i: usize| {
            let p = &self.parts[i];
            let mut v = crate::content::geom::half_extents(&p.geo, p.size * p.scale).to_array();
            v.sort_by(f32::total_cmp);
            v[2] > v[1] * 6.0
        };
        let all = |f: &dyn Fn(usize) -> bool| ids.iter().all(|i| f(*i));
        let grass = all(&|i| mat(i).loose());
        let reed = all(&|i| mat(i).soft && mat(i).strands()) && ids.iter().any(|i| stem(*i)) && kg < 10.0;
        let strip = all(&|i| mat(i).strands() && !mat(i).soft && stem(i) && lib.cord(self.parts[i].mat).is_some()) && kg < 10.0;
        (grass || reed || strip).then_some(ids)
    }
    /// 把这几件换成一件别的东西，放在原地：分量、水分和冷热都不变。flat 是高和粗的比
    fn remake(&mut self, ids: &[usize], mat: MatId, geo: Geo, flat: f32) -> usize {
        let kg: f32 = ids.iter().map(|i| self.parts[*i].mass).sum();
        let (lo, hi) = ids.iter().map(|i| self.part_aabb(*i)).fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (wet, t) = ids.iter().fold((0.0, 0.0), |a, i| (a.0 + self.parts[*i].wet, a.1 + self.parts[*i].t * self.parts[*i].mass / kg));
        let r = (kg / self.lib().get(mat).density / (std::f32::consts::TAU * flat)).cbrt();
        let mid = (lo + hi) / 2.0;
        let at = mid.with_y(self.ground(mid.x, mid.z).max(lo.y) + r * flat + 0.01);
        ids.iter().for_each(|i| self.remove(*i));
        self.rebuild();
        let c = self.spawn_piece(mat, geo, vec3(r, r * flat, r), Pose::from_translation(at), kg, Vec3::ZERO, t);
        self.parts[c].wet = wet;
        c
    }
    /// 系着、缠着的这根绳子用掉了多少公斤
    pub fn cord_kg(&self, id: usize) -> f32 {
        let Some(s) = self.softs.iter().find(|s| s.id == id) else { return 0.0 };
        s.heft(self.lib().get(s.mat).density) * s.gaps.len() as f32
    }
    /// 从一卷绳子上剪下 kg 公斤用掉。不够就不剪，返回 false
    pub fn spend(&mut self, i: usize, kg: f32) -> bool {
        let pg = self.pg.clone();
        let Some(p) = self.parts.get_mut(i).filter(|p| p.alive && p.mass >= kg && pg.lib.is_cord(p.mat)) else { return false };
        p.wet *= 1.0 - kg / p.mass;
        p.mass -= kg;
        if p.mass < 0.02 {
            self.remove(i);
            self.rebuild();
        } else {
            self.resize(i);
        }
        true
    }
    /// 砍碎的枝叶里掉下一根能用的树枝，分量是从枝叶里来的
    pub(crate) fn twig(&mut self, i: usize) {
        let p = &self.parts[i];
        let lib = self.lib();
        if p.vol <= 0.2 || lib.get(p.mat).phase != Phase::Solid {
            return;
        }
        // 这棵树的树干是什么木头，树枝就是什么木头；没有树干的灌木，按最像的木料
        let trunk = self.ents[p.ent].parts.iter().map(|j| self.parts[*j].mat).find(|m| lib.get(*m).timber());
        let leaf = lib.get(p.mat);
        let Some(wood) = trunk.or_else(|| lib.kin(&leaf.made, 600.0, |m| m.timber())) else { return };
        let kg = (p.mass * 0.2).min(0.9);
        let (l, t) = (0.55, p.t);
        let r = (kg / self.lib().get(wood).density / (std::f32::consts::TAU * l)).sqrt();
        if p.burning || r < 0.012 {
            return;
        }
        let turn = Quat::from_rotation_y(p.seed * 6.28) * Quat::from_rotation_z(1.3);
        let at = Pose::from_parts(self.pos(i), turn);
        let i = self.spawn_piece(wood, Geo::Cyl(0.7), vec3(r, l, r), at, kg, Vec3::ZERO, t);
        self.name_wood(i);
    }
    /// 单独的一块木头按样子起名：握得住的长条是木棍，粗的是木柴
    pub(crate) fn name_wood(&mut self, i: usize) {
        let p = &self.parts[i];
        let mut v = crate::content::geom::half_extents(&p.geo, p.size * p.scale).to_array();
        v.sort_by(f32::total_cmp);
        let stick = v[1] < 0.05 && v[2] > 0.25;
        let (name, title) = if stick { ("stick", "木棍") } else { ("billet", "木柴") };
        self.parts[i].ent = self.enlist(Ent { name: name.into(), title: title.into(), ..Default::default() });
    }
}
