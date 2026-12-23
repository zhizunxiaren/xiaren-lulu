//! 世界模拟：把资产实例化成“部件 + 连接”，用 Rapier 算碰撞，自己处理断裂、承重和浮力。
//! 不依赖画面，可以直接在测试里运行。
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use rapier3d::prelude::*;

use crate::world::field::*;
use crate::world::terrain::Terrain;
use crate::content::geom::{self, Hull, Shape as Geo};
use crate::content::lang::{Built, Fill, JointKind, Program};
use crate::base::math::*;
use crate::content::matter::*;

pub const DT: f32 = 1.0 / 60.0;
/// 碰撞体编号达到这个值就不是部件（地形、冰面、人物）
pub const NOT_PART: u128 = 1 << 100;
/// 游戏自己的活动角色用 AGENT + 序号做碰撞体编号，被撞时会记进 bumps
pub const AGENT: u128 = NOT_PART + 1;
pub const G_TERRAIN: u32 = 1;
pub const G_SOLID: u32 = 2;
const G_SOFT: u32 = 4;
pub const G_PLAYER: u32 = 16;

/// 容器里的混合物
#[derive(Debug, Clone, Default)]
pub struct Mix {
    pub items: Vec<(MatId, f32)>,
    pub open: bool,
    pub r: f32,
    pub h: f32,
    /// 密封容器里憋着的气体 kg
    pub gas: f32,
}
impl Mix {
    pub fn mass(&self) -> f32 {
        self.items.iter().map(|i| i.1).sum()
    }
    pub fn add(&mut self, m: MatId, kg: f32) {
        match self.items.iter_mut().find(|i| i.0 == m) {
            Some(i) => i.1 += kg,
            None => self.items.push((m, kg)),
        }
    }
    pub fn volume(&self, lib: &Matter) -> f32 {
        self.items.iter().map(|(m, k)| k / lib.get(*m).density).sum()
    }
    pub fn level(&self, lib: &Matter) -> f32 {
        (self.volume(lib) / (std::f32::consts::PI * self.r * self.r * self.h)).clamp(0.0, 1.0)
    }
}

pub struct Part {
    pub alive: bool,
    pub ent: usize,
    pub body: RigidBodyHandle,
    pub col: Option<ColliderHandle>,
    pub geo: Geo,
    pub size: Vec3,
    /// 相对刚体的位姿
    pub local: Pose,
    pub mat: MatId,
    pub mass: f32,
    pub mass0: f32,
    pub vol: f32,
    pub area: f32,
    /// 当前几何缩放（烧蚀、融化后变小）
    pub scale: f32,
    pub t: f32,
    pub wet: f32,
    pub burning: bool,
    pub char: f32,
    pub hp: f32,
    pub hp0: f32,
    /// (邻接部件, 连接强度 J)
    pub bonds: Vec<(usize, f32)>,
    pub anchor: bool,
    pub mix: Option<Mix>,
    pub battery: bool,
    pub lamp: bool,
    /// 剩余通电时间（秒）
    pub power: f32,
    pub color: Option<[f32; 3]>,
    pub seed: f32,
    pub level: u8,
    pub age: f32,
    pub float: f32,
}
#[derive(Default)]
pub struct Ent {
    pub name: String,
    pub title: String,
    /// 摆出来时有哪些部件，来自哪条摆放，当时的位置和连接数
    pub(crate) parts: Vec<usize>,
    pub(crate) src: Option<u64>,
    pub(crate) was: Vec<(Vec3, usize)>,
    pub(crate) born: u64,
}
#[derive(Default)]
struct Body {
    parts: Vec<usize>,
    fixed: bool,
}
pub(crate) struct Joint {
    pub kind: JointKind,
    pub a: usize,
    pub b: usize,
    pub la: Vec3,
    pub lb: Vec3,
    /// 铰链轴在两个部件局部坐标里的方向
    pub xa: Vec3,
    pub xb: Vec3,
    pub ra: Quat,
    handle: Option<ImpulseJointHandle>,
    on: bool,
}
pub struct Cloud {
    pub p: Vec3,
    pub v: Vec3,
    pub r: f32,
    pub mat: MatId,
    pub kg: f32,
    pub t: f32,
    pub age: f32,
}
/// 给画面和声音用的一次性效果
#[derive(Debug, Clone)]
pub enum Fx {
    Hit { p: Vec3, mat: MatId, e: f32 },
    Break { p: Vec3, mat: MatId, size: f32 },
    Boom { p: Vec3, r: f32 },
    Steam { p: Vec3, kg: f32 },
    Spark { a: Vec3, b: Vec3 },
    Splash { p: Vec3, v: f32 },
    Thunder { a: Vec3, b: Vec3 },
    Bubble { p: Vec3, color: [f32; 3] },
}

pub struct Sim {
    pub sky: crate::world::weather::Weather,
    pub nav: crate::world::nav::Nav,
    /// 现在几点
    pub hour: f32,
    pub land: String,
    /// 四周是海；没有地形定义的场地是一块平地
    pub sea: bool,
    pub pg: Rc<Program>,
    pub phys: PhysicsWorld,
    pub parts: Vec<Part>,
    pub ents: Vec<Ent>,
    pub field: Field,
    pub stream: crate::world::stream::Stream,
    /// 这一带的气温和平常不一样
    pub(crate) cold_snap: bool,
    /// 玩家冻住过多少格水面
    pub(crate) frost: usize,
    /// 可以重复使用的部件编号，和它空出来的时间
    dead: std::collections::VecDeque<(usize, u64)>,
    pub clouds: Vec<Cloud>,
    /// 还没凑成一块的零碎产物：材料、位置、质量、温度
    pub(crate) crumbs: Vec<(MatId, Vec3, f32, f32)>,
    pub fx: Vec<Fx>,
    pub log: Vec<String>,
    /// 这一步里被东西砸到的角色：(序号, 撞击能量 J)，由游戏取走
    pub bumps: Vec<(usize, f32)>,
    pub happened: HashSet<String>,
    pub rng: Rng,
    pub time: f64,
    /// 玩家所在的位置：雷雨围着它，砍倒的树背着它倒
    pub focus: Vec3,
    /// 玩家手里的刚体：小心拿着，不会磕坏，碰到别的东西也轻
    pub held: Option<RigidBodyHandle>,
    bodies: HashMap<RigidBodyHandle, Body>,
    dirty: HashSet<RigidBodyHandle>,
    pub(crate) joints: Vec<Joint>,
    pub ticks: u64,
    /// 正在被锤子砸：断开的高东西顺着这个方向倒
    pub(crate) chop: Option<Vec3>,
    pub(crate) pending: Vec<(Vec3, f32)>,
}

pub fn groups(m: u32, f: u32) -> InteractionGroups {
    InteractionGroups::new(Group::from_bits_truncate(m), Group::from_bits_truncate(f), InteractionTestMode::And)
}

impl Sim {
    pub fn empty(pg: Rc<Program>) -> Sim {
        Sim::on(pg, "")
    }
    /// 只有地形、没有物体的世界
    pub fn on(pg: Rc<Program>, land: &str) -> Sim {
        let shape = pg.lands.iter().find(|l| l.name == land);
        let sea = shape.is_some();
        let terrain = Terrain::of(shape);
        let field = Field::new(&pg.lib, &terrain, (0, 0));
        let mut phys = PhysicsWorld::new();
        phys.gravity = vec3(0.0, -9.81, 0.0);
        phys.integration_parameters.dt = DT;
        let mut s = Sim {
            sky: crate::world::weather::Weather::new(sea),
            nav: crate::world::nav::Nav::new(),
            hour: 9.0,
            land: land.into(),
            sea,
            pg,
            phys,
            parts: vec![],
            ents: vec![],
            stream: crate::world::stream::Stream::new(terrain),
            field,
            cold_snap: false,
            frost: 0,
            dead: Default::default(),
            clouds: vec![],
            crumbs: vec![],
            fx: vec![],
            log: vec![],
            bumps: vec![],
            happened: HashSet::new(),
            rng: Rng::new(42),
            time: 0.0,
            focus: vec3(0.0, 1.0, 2.0),
            held: None,
            bodies: HashMap::new(),
            dirty: HashSet::new(),
            joints: vec![],
            ticks: 0,
            chop: None,
            pending: vec![],
        };
        s.recentre((0, 0));
        // 四周的隐形墙
        let bound = s.field.bound;
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0f32)] {
            let c = ColliderBuilder::cuboid(0.5 + z.abs() * bound, 60.0, 0.5 + x.abs() * bound)
                .translation(vec3(x, 0.0, z) * (bound - 0.5))
                .collision_groups(groups(G_TERRAIN, u32::MAX))
                .user_data(u128::MAX);
            s.phys.insert_collider(c, None);
        }
        s
    }
    pub fn world(pg: Rc<Program>, name: &str) -> Sim {
        let mut s = Sim::vacant(pg, name);
        s.arrive(s.focus);
        s
    }
    /// 物体都排好了，但一件还没放出来；接着用 arrive 指定从哪里开始
    pub fn vacant(pg: Rc<Program>, name: &str) -> Sim {
        let mut s = Sim::on(pg, name);
        s.furnish(name);
        s.stream_reset();
        s
    }
    pub fn spawn_asset(&mut self, name: &str, p: Vec3, yaw: f32) -> Result<usize, String> {
        let seed = self.rng.next();
        let b = self.pg.clone().build(name, seed).map_err(|e| e.to_string())?;
        Ok(self.spawn(name, &b, p, yaw))
    }
    pub fn lib(&self) -> &Matter {
        &self.pg.lib
    }

    /// 物体在地面上的摆放位姿。没有固定的东西顺着坡放，免得一角埋进土里被弹飞
    pub(crate) fn rest(&self, b: &Built, at: Vec2, yaw: f32, z: f32) -> Pose {
        let turn = Quat::from_rotation_y(yaw);
        // 海岛上水里的东西以海面为准：船浮着，桥墩插进水底
        let g = |p: Vec2| {
            let h = self.field.ground(p.x, p.y);
            if self.sea { h.max(0.0) } else { h }
        };
        let y = g(at) + z;
        let pose = Pose::from_parts(vec3(at.x, y, at.y), turn);
        if !self.sea || b.parts.iter().any(|p| p.anchor) {
            return pose;
        }
        let r = b.parts.iter().map(|p| vec2(p.pos.x, p.pos.z).length() + 0.2).fold(0.2, f32::max);
        let (dx, dz) = (g(at + Vec2::X * r) - g(at - Vec2::X * r), g(at + Vec2::Y * r) - g(at - Vec2::Y * r));
        let up = vec3(-dx, 2.0 * r, -dz).normalize();
        let rot = Quat::from_rotation_arc(Vec3::Y, up) * turn;
        // 周围一圈里高出坡面的地方决定要抬高多少
        let lift = (0..8)
            .map(|k| {
                let o = Vec2::from_angle(k as f32 * 0.785) * r;
                g(at + o) - g(at) - (dx * o.x + dz * o.y) / (2.0 * r)
            })
            .fold(0.0, f32::max);
        Pose::from_parts(vec3(at.x, y + lift + 0.01, at.y), rot)
    }
    pub fn spawn(&mut self, name: &str, b: &Built, at: Vec3, yaw: f32) -> usize {
        self.spawn_at(name, b, Pose::from_parts(at, Quat::from_rotation_y(yaw)))
    }
    pub(crate) fn spawn_at(&mut self, name: &str, b: &Built, root: Pose) -> usize {
        let pg = self.pg.clone();
        let ent = self.ents.len();
        self.ents.push(Ent {
            name: name.into(),
            title: pg.assets.get(name).map_or(name.to_string(), |a| a.title.clone()),
            ..Default::default()
        });
        let air = self.air(root.translation);
        let ngroups = b.parts.iter().map(|p| p.group).max().unwrap_or(0) + 1;
        let mut ids: Vec<Vec<usize>> = vec![vec![]; ngroups];
        for g in 0..ngroups {
            let specs: Vec<_> = b.parts.iter().filter(|p| p.group == g).collect();
            if specs.is_empty() {
                continue;
            }
            // 刚体原点放在这组部件的中心，数值更稳
            let c = specs.iter().map(|p| p.pos).sum::<Vec3>() / specs.len() as f32;
            let pose = root * Pose::from_translation(c);
            let fixed = specs.iter().any(|p| p.anchor);
            let body = self.new_body(pose, fixed);
            for s in specs {
                let geo: Geo = (s.prim, s.taper).into();
                let (vol, area) = geom::measure(&geo, s.size);
                let m = pg.lib.get(s.mat);
                let mut mass = vol * m.density;
                let mix = s.fill.as_ref().map(|f: &Fill| {
                    let mut x = Mix { open: f.open, r: s.size.x, h: s.size.y * 2.0, ..Default::default() };
                    f.items.iter().for_each(|(m, k)| x.add(*m, *k));
                    mass = x.mass().max(0.001);
                    x
                });
                let local = Pose::from_parts(s.pos - c, s.rot);
                let seed = self.rng.f();
                let id = self.add_part(Part {
                    alive: true,
                    ent,
                    body,
                    col: None,
                    geo,
                    size: s.size,
                    local,
                    mat: s.mat,
                    mass,
                    mass0: mass,
                    vol,
                    area,
                    scale: 1.0,
                    t: s.temp.unwrap_or(air),
                    wet: s.wet * (m.absorb * mass).min(area * 1.2),
                    burning: false,
                    char: 0.0,
                    hp: 1.0,
                    hp0: 1.0,
                    bonds: vec![],
                    anchor: s.anchor,
                    mix,
                    battery: s.battery,
                    lamp: s.lamp,
                    power: 0.0,
                    color: s.color,
                    seed,
                    level: 0,
                    age: 0.0,
                    float: 0.0,
                });
                // 焊得更牢的部件自身也更结实
                self.parts[id].hp = self.toughness(id) * s.weld.max(1.0);
                self.parts[id].hp0 = self.parts[id].hp;
                ids[g].push(id);
            }
            // 接触的部件自动连接
            let list = ids[g].clone();
            let weld: Vec<f32> = b.parts.iter().filter(|p| p.group == g).map(|p| p.weld).collect();
            for i in 0..list.len() {
                for j in 0..i {
                    self.try_bond(list[i], list[j], weld[i].min(weld[j]), 0.025);
                }
            }
            self.dirty.insert(body);
        }
        for j in &b.joints {
            let w = root.transform_point(j.at);
            let near = |s: &Sim, l: &[usize]| {
                l.iter()
                    .copied()
                    .filter(|i| s.parts[*i].mix.is_none())
                    .min_by(|a, b| s.surface_dist(*a, w).total_cmp(&s.surface_dist(*b, w)))
            };
            let (Some(a), Some(bb)) = (near(self, &ids[j.parent]), near(self, &ids[j.child])) else { continue };
            let (pa, pb) = (self.pose(a), self.pose(bb));
            let ax = match &j.kind {
                JointKind::Hinge { axis, .. } => root.rotation * *axis,
                _ => Vec3::Y,
            };
            self.joints.push(Joint {
                kind: j.kind.clone(),
                a,
                b: bb,
                la: pa.inverse_transform_point(w),
                lb: pb.inverse_transform_point(w),
                xa: pa.rotation.inverse() * ax,
                xb: pb.rotation.inverse() * ax,
                ra: pa.rotation.inverse() * pb.rotation,
                handle: None,
                on: false,
            });
        }
        self.ents[ent].parts = ids.concat();
        self.rebuild();
        ent
    }
    pub(crate) fn new_body(&mut self, pose: Pose, fixed: bool) -> RigidBodyHandle {
        let b = if fixed { RigidBodyBuilder::fixed() } else { RigidBodyBuilder::dynamic() };
        let h = self.phys.insert_body(b.pose(pose).linear_damping(0.05).angular_damping(0.25).ccd_enabled(!fixed));
        self.bodies.insert(h, Body { parts: vec![], fixed });
        h
    }
    /// 读档时把部件接回刚体
    pub(crate) fn adopt(&mut self, h: RigidBodyHandle, i: usize) {
        self.bodies.get_mut(&h).unwrap().parts.push(i);
        self.collider(i);
    }
    fn add_part(&mut self, p: Part) -> usize {
        let h = p.body;
        let id = self.slot(p);
        self.adopt(h, id);
        id
    }
    /// 放进部件表。毁掉一阵子的编号可以重新用，免得走得越远表越长
    pub(crate) fn slot(&mut self, p: Part) -> usize {
        if self.dead.front().is_some_and(|d| d.1 + 240 < self.ticks) {
            let (i, _) = self.dead.pop_front().unwrap();
            self.parts[i] = p;
            return i;
        }
        self.parts.push(p);
        self.parts.len() - 1
    }
    pub(crate) fn body_parts(&self) -> impl Iterator<Item = (&RigidBodyHandle, &Vec<usize>)> {
        self.bodies.iter().map(|(h, b)| (h, &b.parts))
    }
    pub(crate) fn parts_of(&self, h: RigidBodyHandle) -> &[usize] {
        self.bodies.get(&h).map_or(&[], |b| &b.parts)
    }
    /// 把整个刚体连同部件拿走，不留痕迹
    pub(crate) fn vanish(&mut self, hs: &[RigidBodyHandle]) {
        for h in hs {
            let Some(b) = self.bodies.remove(h) else { continue };
            self.touch_body(*h);
            for i in b.parts {
                let p = &mut self.parts[i];
                (p.alive, p.burning, p.col, p.mix) = (false, false, None, None);
                p.bonds.clear();
                self.dead.push_back((i, self.ticks));
            }
            self.phys.remove_body(*h);
        }
        self.joints.retain(|j| self.parts[j.a].alive && self.parts[j.b].alive);
    }
    fn toughness(&self, i: usize) -> f32 {
        let p = &self.parts[i];
        self.lib().get(p.mat).tough * p.mass.clamp(0.3, 40.0)
    }
    /// （重新）生成碰撞体
    pub(crate) fn collider(&mut self, i: usize) {
        if let Some(c) = self.parts[i].col.take() {
            self.phys.remove_collider(c);
        }
        let p = &self.parts[i];
        if p.mix.is_some() {
            return;
        }
        let m = self.pg.lib.get(p.mat);
        let s = p.size * p.scale;
        let hull = |h: &Hull| ColliderBuilder::convex_hull(&h.verts);
        let b = match &p.geo {
            Geo::Box => None,
            Geo::Cyl(t) if *t > 0.93 => Some(ColliderBuilder::cylinder(s.y, s.x)),
            Geo::Sph if (s.x - s.y).abs() + (s.x - s.z).abs() < 0.01 * s.x => Some(ColliderBuilder::ball(s.x)),
            g => hull(&Hull::of(g, s)),
        };
        let he = geom::half_extents(&p.geo, s).max(Vec3::splat(0.004));
        let b = b.unwrap_or_else(|| ColliderBuilder::cuboid(he.x, he.y, he.z));
        let g = if m.soft { groups(G_SOFT, G_TERRAIN) } else { groups(G_SOLID, G_TERRAIN | G_SOLID | G_PLAYER) };
        let b = b
            .position(p.local)
            .mass(p.mass.max(0.01))
            .friction(m.friction)
            .restitution(m.bounce)
            .collision_groups(g)
            .user_data(i as u128);
        let h = self.phys.insert_collider(b, Some(p.body));
        self.parts[i].col = Some(h);
    }
    pub fn pose(&self, i: usize) -> Pose {
        let p = &self.parts[i];
        self.phys.bodies.get(p.body).map_or(p.local, |b| *b.position() * p.local)
    }
    pub fn pos(&self, i: usize) -> Vec3 {
        self.pose(i).translation
    }
    pub fn part_aabb(&self, i: usize) -> (Vec3, Vec3) {
        let (p, q) = (self.pose(i), &self.parts[i]);
        aabb(p.translation, p.rotation, geom::half_extents(&q.geo, q.size * q.scale))
    }
    /// 换手里拿的东西。拿着的时候不和人相撞，免得长木板在人堆里卡住
    pub fn hold(&mut self, h: Option<RigidBodyHandle>) {
        if self.held == h {
            return;
        }
        for (b, on) in [(self.held, true), (h, false)] {
            let Some(b) = b.and_then(|b| self.bodies.get(&b)) else { continue };
            for i in &b.parts {
                let p = &self.parts[*i];
                if self.pg.lib.get(p.mat).soft {
                    continue;
                }
                if let Some(c) = p.col.and_then(|c| self.phys.colliders.get_mut(c)) {
                    c.set_collision_groups(groups(G_SOLID, G_TERRAIN | G_SOLID | if on { G_PLAYER } else { 0 }));
                }
            }
        }
        self.held = h;
    }
    pub fn is_fixed(&self, i: usize) -> bool {
        self.bodies.get(&self.parts[i].body).is_none_or(|b| b.fixed)
    }
    pub fn siblings(&self, i: usize) -> &[usize] {
        self.bodies.get(&self.parts[i].body).map_or(&[], |b| &b.parts)
    }
    pub fn body_mass(&self, i: usize) -> f32 {
        self.siblings(i).iter().map(|p| self.parts[*p].mass).sum()
    }
    fn surface_dist(&self, i: usize, w: Vec3) -> f32 {
        let p = &self.parts[i];
        let l = self.pose(i).inverse_transform_point(w).abs() - geom::half_extents(&p.geo, p.size * p.scale);
        l.max(Vec3::ZERO).length() + l.max_element().min(0.0) * 0.01
    }
    /// 两个部件表面的距离
    pub fn gap(&self, i: usize, j: usize) -> f32 {
        let c = |i: usize| self.parts[i].col.and_then(|c| self.phys.colliders.get(c));
        match (c(i), c(j)) {
            (Some(a), Some(b)) => {
                let (pa, pb) = (self.pose(i), self.pose(j));
                rapier3d::parry::query::distance(&pa, a.shape(), &pb, b.shape()).map_or(9.0, |d| d.distance)
            }
            // 容器内容物没有碰撞体，用外接盒估算
            _ => {
                let (a, b) = (self.part_aabb(i), self.part_aabb(j));
                (a.0 - b.1).max(b.0 - a.1).max(Vec3::ZERO).length()
            }
        }
    }
    fn try_bond(&mut self, i: usize, j: usize, weld: f32, tol: f32) -> bool {
        let (a, b) = (self.part_aabb(i), self.part_aabb(j));
        if (a.0 - b.1).max(b.0 - a.1).max_element() > tol || self.gap(i, j) > tol {
            return false;
        }
        let l = self.lib();
        let (p, q) = (&self.parts[i], &self.parts[j]);
        let s = weld * l.get(p.mat).tough.min(l.get(q.mat).tough) * p.mass.min(q.mass).clamp(0.5, 30.0);
        self.parts[i].bonds.push((j, s));
        self.parts[j].bonds.push((i, s));
        true
    }
    pub(crate) fn unbond(&mut self, i: usize, j: usize) {
        self.parts[i].bonds.retain(|b| b.0 != j);
        self.parts[j].bonds.retain(|b| b.0 != i);
        let b = self.parts[i].body;
        self.dirty.insert(b);
    }
    /// 部件是否带动一个电动铰链
    pub fn has_motor(&self, i: usize) -> bool {
        self.joints.iter().any(|j| j.handle.is_some() && matches!(j.kind, JointKind::Hinge { powered: Some(_), .. }) && (j.a == i || j.b == i))
    }
    pub fn event(&mut self, name: &str) {
        self.happened.insert(name.into());
    }

    // ───────────── 断裂 ─────────────
    /// 能量超过韧性就碎；不足时累积损伤
    pub fn damage(&mut self, i: usize, e: f32, at: Vec3) {
        if !self.parts[i].alive || self.parts[i].mix.is_some() {
            return;
        }
        let p = &mut self.parts[i];
        // 烧焦、受热会变脆
        let weak = 1.0 - 0.7 * p.char;
        // 金属烧红以后变软
        let weak = if self.pg.lib.get(p.mat).brk == Break::Ductile { weak * (1.0 - 0.85 * ((p.t - 500.0) / 400.0).clamp(0.0, 1.0)) } else { weak };
        let e = e / weak;
        let light = e < p.hp0 * 0.12;
        if light && e < 400.0 {
            return;
        }
        if !light {
            p.hp -= e;
        }
        let dead = p.hp <= 0.0;
        let snap: Vec<usize> = p.bonds.iter().filter(|b| b.1 < e).map(|b| b.0).collect();
        // 震动不会把枝叶全抖掉
        let snap: Vec<usize> = snap.into_iter().filter(|j| dead || !self.pg.lib.get(self.parts[*j].mat).soft).collect();
        let chop = self.chop.is_some();
        let p = &mut self.parts[i];
        // 抡锤子时没断的连接也会松动，同一处多砸几下总会断开
        let mut tired = vec![];
        for b in p.bonds.iter_mut().filter(|b| chop && b.1 >= e && b.1 < e * 6.0) {
            b.1 -= e * 0.4;
            tired.push(b.0);
        }
        for j in tired {
            if let Some(b) = self.parts[j].bonds.iter_mut().find(|b| b.0 == i) {
                b.1 -= e * 0.4;
            }
        }
        for j in snap {
            if self.parts[j].mix.is_none() {
                self.unbond(i, j);
            }
        }
        if dead {
            self.fracture(i, at);
        }
    }
    pub fn remove(&mut self, i: usize) {
        if !self.parts[i].alive {
            return;
        }
        let bonds = std::mem::take(&mut self.parts[i].bonds);
        for (j, _) in bonds {
            self.parts[j].bonds.retain(|b| b.0 != i);
            // 容器壁破了，内容物流出
            if self.parts[j].mix.is_some() {
                self.pending_spill(j);
            }
        }
        if let Some(c) = self.parts[i].col.take() {
            let a = self.phys.colliders[c].compute_aabb();
            self.nav.touch(a.mins, a.maxs, self.ticks as u32 + 2);
            self.phys.remove_collider(c);
        }
        self.dead.push_back((i, self.ticks));
        let p = &mut self.parts[i];
        p.alive = false;
        p.burning = false;
        let h = p.body;
        if let Some(b) = self.bodies.get_mut(&h) {
            b.parts.retain(|x| *x != i);
        }
        self.dirty.insert(h);
    }
    pub fn fracture(&mut self, i: usize, at: Vec3) {
        let pose = self.pose(i);
        let p = &self.parts[i];
        let m = self.pg.lib.get(p.mat).clone();
        let (mat, he) = (p.mat, geom::half_extents(&p.geo, p.size * p.scale));
        let vol = p.vol * p.scale.powi(3);
        self.fx.push(Fx::Break { p: pose.translation, mat, size: vol.cbrt() });
        let live = self.parts.iter().filter(|p| p.alive && p.level > 0).count();
        if vol < 0.0008 || p.level >= 3 || live > 450 || m.soft || m.phase == Phase::Powder {
            return self.remove(i);
        }
        let hit = pose.inverse_transform_point(at).clamp(-he, he);
        let ax = he.max_position();
        let mid = he.max_element();
        let thick = (he.x + he.y + he.z - mid - he.min_element()).max(0.01);
        let mut seeds = vec![];
        let mut stretch = Vec3::ONE;
        let rng = &mut self.rng;
        if m.brk == Break::Splinter && mid > thick * 3.0 {
            // 长木料：在受力处横向折断，断口略斜
            let c = hit[ax].clamp(-mid * 0.6, mid * 0.6);
            for s in [-1.0, 1.0] {
                let mut v = rng.v() * he * 0.25;
                v[ax] = c + s * (mid * 0.2);
                seeds.push(v);
            }
        } else {
            let n = match m.brk {
                Break::Shatter => 7,
                Break::Crumble => 5,
                Break::Splinter => 4,
                Break::Ductile => 2,
            };
            for k in 0..n {
                let near = if k % 2 == 0 { hit * 0.7 } else { Vec3::ZERO };
                seeds.push((near + rng.v() * he * 0.9).clamp(-he * 0.95, he * 0.95));
            }
            if m.brk == Break::Splinter {
                stretch[ax] = 0.35;
            }
        }
        let hull = Hull::of(&p.geo, p.size * p.scale);
        let cells = hull.voronoi(&seeds, stretch);
        let p = &self.parts[i];
        let (ent, body, mass, t, wet, burning, ch, anchor, color, level) =
            (p.ent, p.body, p.mass, p.t, p.wet, p.burning, p.char, p.anchor, p.color, p.level);
        let (local, old) = (p.local, p.bonds.clone());
        let mut made = vec![];
        for c in cells {
            let (h, c) = c.recenter();
            let (v, _, area) = h.measure();
            if v < vol * 0.02 || v < 0.00015 {
                continue;
            }
            let k = v / vol;
            let part = Part {
                alive: true,
                ent,
                body,
                col: None,
                geo: Geo::Hull(Arc::new(h)),
                size: Vec3::ONE,
                local: local * Pose::from_translation(c),
                mat,
                mass: mass * k,
                mass0: mass * k,
                vol: v,
                area,
                scale: 1.0,
                t,
                wet: wet * k,
                burning,
                char: ch,
                hp: 1.0,
                hp0: 1.0,
                bonds: vec![],
                anchor: false,
                mix: None,
                battery: false,
                lamp: false,
                power: 0.0,
                color,
                seed: self.rng.f(),
                level: level + 1,
                age: 0.0,
                float: 0.0,
            };
            let id = self.add_part(part);
            self.parts[id].hp = self.toughness(id) * 1.5;
            self.parts[id].hp0 = self.parts[id].hp;
            made.push(id);
        }
        // 原来的邻居接到最近的碎块上（内容物除外，容器破了就会洒）
        // 长木料折断后，残桩不再拉住旁边的板子
        let cut = m.brk == Break::Splinter && anchor;
        for (j, s) in old {
            if self.parts[j].mix.is_some() || cut && self.pos(j).y < pose.translation.y + mid * 0.9 {
                continue;
            }
            let near = made.iter().copied().map(|k| (self.gap(k, j), k)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, k)) = near {
                if d < 0.03 {
                    self.parts[k].bonds.push((j, s * 0.7));
                    self.parts[j].bonds.push((k, s * 0.7));
                }
            }
        }
        if anchor {
            // 着地的那一块仍然固定
            if let Some(k) = made.iter().copied().min_by(|a, b| {
                self.part_aabb(*a).0.y.total_cmp(&self.part_aabb(*b).0.y)
            }) {
                self.parts[k].anchor = true;
            }
        }
        for j in &mut self.joints {
            for (s, l) in [(&mut j.a, &mut j.la), (&mut j.b, &mut j.lb)] {
                if *s == i {
                    if let Some(k) = made.first() {
                        // 交给第一块，锚点换算到新坐标
                        let w = (local * Pose::IDENTITY).transform_point(*l);
                        *l = self.parts[*k].local.inverse_transform_point(w);
                        *s = *k;
                    }
                }
            }
        }
        self.remove(i);
    }
    /// 连接改变后，按连通性重新划分刚体；失去支撑的结构会倒下
    pub fn rebuild(&mut self) {
        for _ in 0..8 {
            let list: Vec<_> = {
                let mut v: Vec<_> = self.dirty.drain().collect();
                v.sort_by_key(|h| h.into_raw_parts());
                v
            };
            if list.is_empty() {
                break;
            }
            for h in list {
                self.rebuild_body(h);
            }
        }
        for k in 0..self.joints.len() {
            self.update_joint(k);
        }
        self.joints.retain(|j| self.parts[j.a].alive && self.parts[j.b].alive);
    }
    fn rebuild_body(&mut self, h: RigidBodyHandle) {
        let Some(b) = self.bodies.get(&h) else { return };
        let (parts, was_fixed) = (b.parts.clone(), b.fixed);
        if parts.is_empty() {
            self.bodies.remove(&h);
            self.wake_near_body(h);
            self.touch_body(h);
            self.phys.remove_body(h);
            return;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        let mut comps: Vec<Vec<usize>> = vec![];
        for s in &parts {
            if !seen.insert(*s) {
                continue;
            }
            let (mut c, mut k) = (vec![*s], 0);
            while k < c.len() {
                for (j, _) in &self.parts[c[k]].bonds {
                    if seen.insert(*j) {
                        c.push(*j);
                    }
                }
                k += 1;
            }
            comps.push(c);
        }
        comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let info: Vec<bool> = comps.iter().map(|c| self.supported(c)).collect();
        if comps.len() == 1 && info[0] == was_fixed {
            return;
        }
        self.wake_near_body(h);
        self.touch_body(h);
        let src = self.phys.bodies.get(h).unwrap();
        let (pose, lin, ang, com) = (*src.position(), src.linvel(), src.angvel(), src.center_of_mass());
        let mut reused = false;
        for (n, (c, fixed)) in comps.into_iter().zip(info).enumerate() {
            if !fixed {
                c.iter().for_each(|i| self.parts[*i].anchor = false);
                if was_fixed && c.len() >= 10 {
                    self.event("collapse");
                    // 失稳的瞬间，一部分榫卯被扯断，结构散架而不是整体平移
                    for i in &c {
                        for (j, _) in self.parts[*i].bonds.clone() {
                            if j < *i && self.parts[j].mix.is_none() && self.rng.f() < 0.85 {
                                self.unbond(*i, j);
                            }
                        }
                    }
                }
            }
            if n == 0 && fixed == was_fixed {
                self.bodies.get_mut(&h).unwrap().parts = c;
                reused = true;
                continue;
            }
            let nh = self.new_body(pose, fixed);
            let mc = c.iter().map(|i| (self.pos(*i) * self.parts[*i].mass, self.parts[*i].mass));
            let (sp, sm) = mc.fold((Vec3::ZERO, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            if !fixed && !was_fixed {
                let v = lin + ang.cross(sp / sm.max(1e-6) - com);
                self.phys.bodies[nh].set_linvel(v, true);
                self.phys.bodies[nh].set_angvel(ang, true);
            }
            let soft = |s: &Sim, i: usize| s.pg.lib.get(s.parts[i].mat).soft;
            let trunk = !fixed && c.iter().any(|i| !soft(self, *i));
            for i in &c {
                self.parts[*i].body = nh;
                self.collider(*i);
                // 倒下的树由树干着地，枝叶会被压塌，不撑着它
                if trunk && soft(self, *i) {
                    if let Some(k) = self.parts[*i].col.and_then(|k| self.phys.colliders.get_mut(k)) {
                        k.set_collision_groups(groups(G_SOFT, 0));
                    }
                }
            }
            if let (Some(d), true) = (self.chop, was_fixed && !fixed) {
                let (lo, hi) = c.iter().map(|i| self.part_aabb(*i)).fold((f32::MAX, f32::MIN), |a, b| (a.0.min(b.0.y), a.1.max(b.1.y)));
                if hi - lo > 2.5 {
                    let w = Vec3::Y.cross(vec3(d.x, 0.0, d.z).normalize_or_zero()) * 0.8;
                    let up = sp.y / sm.max(1e-6) - lo;
                    self.phys.bodies[nh].set_angvel(w, true);
                    let b = &mut self.phys.bodies[nh];
                    b.set_linvel(w.cross(Vec3::Y * up), true);
                    // 枝叶兜风，倒得沉稳，落地不弹
                    b.set_angular_damping(1.0);
                    b.set_linear_damping(0.35);
                    for i in &c {
                        if let Some(k) = self.parts[*i].col.and_then(|k| self.phys.colliders.get_mut(k)) {
                            k.set_restitution(0.0);
                            k.set_restitution_combine_rule(CoefficientCombineRule::Min);
                        }
                    }
                }
            }
            if !fixed && was_fixed && c.len() >= 10 {
                self.dirty.insert(nh);
            }
            self.bodies.get_mut(&nh).unwrap().parts = c;
        }
        if !reused {
            self.bodies.remove(&h);
            self.phys.remove_body(h);
        }
    }
    /// 承重判断：重心必须落在着地支点围成的范围里
    fn supported(&self, c: &[usize]) -> bool {
        let mut pts: Vec<Vec2> = vec![];
        for i in c.iter().filter(|i| self.parts[**i].anchor) {
            let (a, b) = self.part_aabb(*i);
            let e = 0.06;
            for (x, z) in [(a.x - e, a.z - e), (b.x + e, a.z - e), (a.x - e, b.z + e), (b.x + e, b.z + e)] {
                pts.push(vec2(x, z));
            }
        }
        if pts.is_empty() {
            return false;
        }
        let (s, m) = c.iter().fold((Vec3::ZERO, 0.0), |a, i| {
            let p = &self.parts[*i];
            (a.0 + self.pos(*i) * p.mass, a.1 + p.mass)
        });
        let g = vec2(s.x, s.z) / m.max(1e-6);
        // 凸包内判定：不存在把重心和所有支点分开的方向
        (0..48).all(|k| {
            let a = std::f32::consts::TAU * k as f32 / 48.0;
            let d = vec2(a.cos(), a.sin());
            pts.iter().any(|p| (*p - g).dot(d) >= 0.0)
        })
    }
    /// 通知寻路这一带变了
    fn touch_body(&mut self, h: RigidBodyHandle) {
        let t = self.ticks as u32 + 2;
        let Some(b) = self.phys.bodies.get(h) else { return };
        for c in b.colliders() {
            let a = self.phys.colliders[*c].compute_aabb();
            self.nav.touch(a.mins, a.maxs, t);
        }
    }
    fn wake_near_body(&mut self, h: RigidBodyHandle) {
        let Some(b) = self.phys.bodies.get(h) else { return };
        let mut bb: Option<rapier3d::parry::bounding_volume::Aabb> = None;
        for c in b.colliders() {
            let a = self.phys.colliders[*c].compute_aabb();
            use rapier3d::parry::bounding_volume::BoundingVolume;
            bb = Some(bb.map_or(a, |x| x.merged(&a)));
        }
        if let Some(a) = bb {
            self.wake_box(a.mins - Vec3::splat(0.1), a.maxs + Vec3::splat(0.1));
        }
    }
    pub(crate) fn wake_box(&mut self, a: Vec3, b: Vec3) {
        for i in self.near(a, b) {
            let h = self.parts[i].body;
            if let Some(b) = self.phys.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }
    fn update_joint(&mut self, k: usize) {
        let j = &self.joints[k];
        let (a, b) = (&self.parts[j.a], &self.parts[j.b]);
        let valid = j.handle.and_then(|h| self.phys.impulse_joints.get(h));
        let powered = matches!(j.kind, JointKind::Hinge { powered: Some(_), .. })
            && [j.a, j.b].iter().any(|i| self.siblings(*i).iter().any(|p| self.parts[*p].power > 0.0));
        if a.alive
            && b.alive
            && a.body != b.body
            && valid.is_some_and(|v| v.body1() == a.body && v.body2() == b.body)
            && powered == j.on
        {
            return;
        }
        if let Some(h) = j.handle {
            self.phys.remove_impulse_joint(h);
        }
        let j = &self.joints[k];
        if !a_alive(&self.parts, j) || self.parts[j.a].body == self.parts[j.b].body {
            self.joints[k].handle = None;
            return;
        }
        let (a, b) = (&self.parts[j.a], &self.parts[j.b]);
        let (p1, p2) = (a.local.transform_point(j.la), b.local.transform_point(j.lb));
        let data: GenericJoint = match &j.kind {
            JointKind::Ball => SphericalJointBuilder::new().local_anchor1(p1).local_anchor2(p2).into(),
            JointKind::Hinge { min, max, powered: tgt, .. } => {
                // 两个局部坐标系：x 轴沿铰链轴，并在初始姿态下重合，这样角度 0 就是摆放时的角度
                let (x1, x2) = (a.local.rotation * j.xa, b.local.rotation * j.xb);
                let q1 = Quat::from_rotation_arc(Vec3::X, x1);
                let rel = a.local.rotation * j.ra * b.local.rotation.inverse();
                let q2 = rel.inverse() * q1;
                debug_assert!((q2 * Vec3::X - x2).length() < 0.05);
                let mut r: GenericJoint = RevoluteJointBuilder::new(Vec3::X).limits([*min, *max]).into();
                r.local_frame1 = Pose::from_parts(p1, q1);
                r.local_frame2 = Pose::from_parts(p2, q2);
                if let (true, Some(t)) = (powered, tgt) {
                    r.set_motor_position(JointAxis::AngX, *t, 30.0, 12.0);
                } else {
                    r.set_motor_velocity(JointAxis::AngX, 0.0, 0.4);
                }
                r
            }
        };
        let mut data = data;
        data.contacts_enabled = false;
        let h = self.phys.insert_impulse_joint(self.parts[j.a].body, self.parts[j.b].body, data);
        self.joints[k].handle = Some(h);
        self.joints[k].on = powered;
        if powered {
            self.event("powered");
        }
    }

    // ───────────── 查询 ─────────────
    /// 与区域相交的部件（含没有碰撞体的内容物所在刚体）
    pub fn near(&self, a: Vec3, b: Vec3) -> Vec<usize> {
        let bb = rapier3d::parry::bounding_volume::Aabb::new(a, b);
        let mut v: Vec<usize> = self
            .phys
            .intersect_aabb_conservative(bb, QueryFilter::default())
            .filter(|(_, c)| c.user_data < NOT_PART)
            .map(|(_, c)| c.user_data as usize)
            .filter(|i| {
                let (p, q) = self.part_aabb(*i);
                self.parts[*i].alive && p.cmple(b).all() && a.cmple(q).all()
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// 射线命中：部件或地面
    pub fn ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<(Option<usize>, Vec3, Vec3)> {
        let (h, i) = self.phys.cast_ray_and_get_normal(&Ray::new(o, d), max, true, QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER)))?;
        let u = self.phys.colliders[h].user_data;
        Some(((u < NOT_PART).then_some(u as usize), o + d * i.time_of_impact, i.normal))
    }

    /// 视线先碰到的是不是树干、柱子这类细东西
    pub fn slim(&self, o: Vec3, d: Vec3, max: f32) -> bool {
        let q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER));
        self.phys.cast_ray_and_get_normal(&Ray::new(o, d), max, true, q).is_some_and(|(h, _)| {
            let c = &self.phys.colliders[h];
            let e = c.compute_aabb().extents();
            c.user_data < NOT_PART && e.x.max(e.z) < 0.9
        })
    }

    // ───────────── 步进 ─────────────
    pub fn step(&mut self) {
        self.time += DT as f64;
        self.ticks += 1;
        self.follow();
        self.buoyancy();
        self.phys.step();
        // 刚摆好的世界先让物体落稳，不算撞击
        if self.ticks > 40 {
            self.impacts();
        }
        if self.ticks % 4 == 0 {
            self.chemistry(DT * 4.0);
            self.sync_ice();
            self.weather(DT * 4.0);
        }
        self.explode_pending();
        self.rebuild();
        if self.ticks % 60 == 0 {
            self.cleanup();
        }
    }
    pub fn run(&mut self, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            self.step();
        }
    }
    fn impacts(&mut self) {
        let mut hits = vec![];
        let mut bumps = vec![];
        for c in self.phys.contact_pairs() {
            let j = c.total_impulse_magnitude();
            if j < 2.0 {
                continue;
            }
            let id = |h: ColliderHandle| {
                self.phys.colliders.get(h).filter(|c| c.user_data < NOT_PART).map(|c| c.user_data as usize)
            };
            let (a, b) = (id(c.collider1), id(c.collider2));
            let inv = |i: Option<usize>| match i {
                Some(i) if !self.is_fixed(i) => 1.0 / self.phys.bodies[self.parts[i].body].mass().max(0.01),
                _ => 0.0,
            };
            let w = inv(a) + inv(b);
            if w <= 0.0 {
                continue;
            }
            // 冲量折算成撞击能量；静置的重力冲量对应的能量极小
            let e = j * j * w * 0.5;
            if e < 1.5 {
                continue;
            }
            let i = a.or(b).unwrap();
            for h in [c.collider1, c.collider2] {
                let u = self.phys.colliders.get(h).map_or(0, |c| c.user_data);
                if u >= AGENT && u < u128::MAX {
                    bumps.push(((u - AGENT) as usize, e));
                }
            }
            let at = c
                .find_deepest_contact()
                .and_then(|(_, p)| {
                    self.phys.colliders.get(c.collider1).map(|k| k.position().transform_point(p.local_p1))
                })
                .unwrap_or(self.pos(i));
            hits.push((a, b, e, at));
        }
        self.bumps.extend(bumps);
        for (a, b, e, at) in hits {
            let careful = [a, b].iter().flatten().any(|i| Some(self.parts[*i].body) == self.held);
            // 手里的东西顶着墙推，不能一直积累伤害
            let e = if careful { (e * 0.12).min(100.0) } else { e };
            let safe = |s: &Sim, i: usize| {
                let e = &s.ents[s.parts[i].ent];
                Some(s.parts[i].body) == s.held || e.src.is_some() && s.ticks < e.born + 40
            };
            if let Some(i) = a.or(b) {
                if e > 4.0 {
                    let mat = self.parts[i].mat;
                    self.fx.push(Fx::Hit { p: at, mat, e });
                }
            }
            // 软的一方吸收更多能量
            let tough = |s: &Sim, i: Option<usize>| i.map_or(60.0, |i| s.lib().get(s.parts[i].mat).tough);
            let (ta, tb) = (tough(self, a), tough(self, b));
            if let Some(i) = a.filter(|i| !safe(self, *i)) {
                self.damage(i, e * tb / (ta + tb), at);
            }
            if let Some(i) = b.filter(|i| !safe(self, *i)) {
                self.damage(i, e * ta / (ta + tb), at);
            }
        }
    }
    fn buoyancy(&mut self) {
        let lib = &self.pg.lib;
        let mut splash = vec![];
        for (h, b) in &self.bodies {
            if b.fixed {
                continue;
            }
            let Some(rb) = self.phys.bodies.get_mut(*h) else { continue };
            if rb.is_sleeping() && self.ticks % 30 != 0 {
                continue;
            }
            rb.reset_forces(false);
            rb.reset_torques(false);
            let (pose, com) = (*rb.position(), rb.center_of_mass());
            let mut any = false;
            for i in &b.parts {
                let p = &mut self.parts[*i];
                let w = pose * p.local;
                let he = geom::half_extents(&p.geo, p.size * p.scale);
                // 长条分成几段各算各的，这样斜插进水里的木头会自己放平
                let a = (0..3).max_by(|a, b| he[*a].total_cmp(&he[*b])).unwrap();
                let n = if he[a] > 0.6 && he[a] > 1.5 * (he.x + he.y + he.z - he[a]) { 5 } else { 1 };
                let mut seg = he;
                seg[a] /= n as f32;
                let mut wet = 0.0;
                for k in 0..n {
                    let c = w.translation + w.rotation * (Vec3::AXES[a] * seg[a] * (2 * k + 1 - n) as f32);
                    let Some((lv, cell)) = self.field.level(c.x, c.z) else { continue };
                    let (lo, hi) = aabb(c, w.rotation, seg);
                    let f = ((lv - lo.y) / (hi.y - lo.y).max(1e-3)).clamp(0.0, 1.0);
                    if f <= 0.0 || self.field.depth(cell) < 0.1 || self.field.ice[cell] > ICE_HOLD && c.y > lv {
                        continue;
                    }
                    let rho = self.field.main_liquid(cell).map_or(1000.0, |m| lib.get(m).density);
                    let part = 1.0 / n as f32;
                    let mut v = p.vol * p.scale.powi(3) * f * part;
                    if lib.get(p.mat).soft {
                        // 叶丛里大半是空隙
                        v = v.min(p.mass * part * f / 600.0);
                    }
                    let vel = rb.linvel() + rb.angvel().cross(c - com);
                    if p.float == 0.0 && vel.y < -1.5 {
                        splash.push(Fx::Splash { p: vec3(c.x, lv, c.z), v: -vel.y * (p.mass * part).sqrt() });
                    }
                    let m = rho * v;
                    // 阻力按排开的水量取，避免轻物抖动
                    let drag = vel * -(m * 1.6 + p.mass * 0.6 * f * part) - vel * vel.length() * p.area * f * part * 60.0;
                    let cap = p.mass * part * vel.length() / DT * 0.35;
                    let drag = drag.clamp_length_max(cap.max(1e-4));
                    rb.add_force_at_point(vec3(0.0, m * 9.81, 0.0) + drag, c, true);
                    wet += f * part;
                }
                p.float = wet;
                if wet <= 0.0 {
                    continue;
                }
                any = true;
            }
            if any {
                let av = rb.angvel() * 0.985;
                rb.set_angvel(av, false);
                let mass = rb.mass();
                let sub: f32 = b.parts.iter().map(|i| self.parts[*i].float * self.parts[*i].mass).sum();
                if sub / mass.max(0.01) < 0.97 && sub > 0.0 && rb.linvel().length() < 0.8 && mass > 1.0 {
                    let p0 = b.parts[0];
                    self.parts[p0].age += DT;
                    if self.parts[p0].age > 0.8 {
                        self.happened.insert("float".into());
                    }
                }
            }
        }
        self.fx.extend(splash);
    }
    fn cleanup(&mut self) {
        // 掉出世界的、静止的细小碎屑
        let dead: Vec<usize> = (0..self.parts.len())
            .filter(|i| {
                let p = &self.parts[*i];
                p.alive && (self.pos(*i).y < -20.0 || !self.pos(*i).is_finite())
            })
            .collect();
        dead.into_iter().for_each(|i| self.remove(i));
        // 被压进地里的东西抬回地面
        let mut sunk: Vec<_> = self.bodies.iter().filter(|b| !b.1.fixed).filter_map(|(h, _)| {
            let p = self.phys.bodies.get(*h)?.translation();
            let g = self.field.cell(p.x, p.z).map(|_| self.field.ground(p.x, p.z))?;
            (p.y < g - 0.9).then_some((*h, vec3(p.x, g + 0.3, p.z)))
        }).collect();
        sunk.sort_by_key(|x| x.0.into_raw_parts());
        for (h, p) in sunk {
            let b = &mut self.phys.bodies[h];
            b.set_translation(p, true);
            b.set_linvel(Vec3::ZERO, true);
        }
        self.rebuild();
    }
    /// 部件质量变化后更新几何大小
    pub(crate) fn resize(&mut self, i: usize) {
        let p = &mut self.parts[i];
        let k = (p.mass / p.mass0).clamp(0.0, 8.0).cbrt();
        if (k - p.scale).abs() > 0.05 {
            p.scale = k;
            let b = p.body;
            self.collider(i);
            if let Some(b) = self.phys.bodies.get_mut(b) {
                b.wake_up(true);
            }
        }
    }
    /// 生成一块独立的材料（粉末为锥形小堆）
    pub fn spawn_loose(&mut self, mat: MatId, kg: f32, at: Vec3, vel: Vec3, t: f32) -> usize {
        let m = self.pg.lib.get(mat);
        let v = kg / m.density;
        let (geo, size) = if m.phase == Phase::Powder {
            let r = (v / 1.0).cbrt();
            (Geo::Cyl(0.25), vec3(r * 0.9, r * 0.45, r * 0.9))
        } else {
            let r = v.cbrt() / 2.0;
            (Geo::Box, vec3(r * 1.2, r * 0.8, r))
        };
        let (vol, area) = geom::measure(&geo, size);
        let seed = self.rng.f();
        let ent = self.ents.len();
        self.ents.push(Ent { name: m.name.clone(), title: m.title.clone(), ..Default::default() });
        let mut pose = Pose::from_translation(at);
        if m.phase != Phase::Powder {
            pose.rotation = Quat::from_rotation_y(seed * 6.28);
        }
        let body = self.new_body(pose, false);
        self.phys.bodies[body].set_linvel(vel, true);
        let id = self.add_part(Part {
            alive: true,
            ent,
            body,
            col: None,
            geo,
            size,
            local: Pose::IDENTITY,
            mat,
            mass: kg,
            mass0: kg,
            vol,
            area,
            scale: 1.0,
            t,
            wet: 0.0,
            burning: false,
            char: 0.0,
            hp: 1.0,
            hp0: 1.0,
            bonds: vec![],
            anchor: false,
            mix: None,
            battery: false,
            lamp: false,
            power: 0.0,
            color: None,
            seed,
            level: 1,
            age: 0.0,
            float: 0.0,
        });
        self.parts[id].hp = self.toughness(id);
        self.parts[id].hp0 = self.parts[id].hp;
        id
    }
    // ───────────── 爆炸 ─────────────
    fn explode_pending(&mut self) {
        for (p, e) in std::mem::take(&mut self.pending) {
            self.explode(p, e);
        }
    }
    /// e 为真实放热（kJ）；作用半径按立方根压缩到适合游戏的尺度
    pub fn explode(&mut self, at: Vec3, e: f32) {
        let k = (e / 1000.0).max(0.02).cbrt();
        let r = 2.2 * k;
        self.fx.push(Fx::Boom { p: at, r });
        self.event("boom");
        let list = self.near(at - Vec3::splat(r), at + Vec3::splat(r));
        let force = |s: &Sim, i: usize| {
            let d = (s.pos(i) - at).length();
            let f = (1.0 - d / r).max(0.0);
            f * f * (s.parts[i].area * 0.4).min(1.5)
        };
        for i in &list {
            let f = force(self, *i);
            self.heat_part(*i, f * 900.0);
            self.damage(*i, f * 5200.0 * k / 4.0, at);
        }
        self.rebuild();
        for i in self.near(at - Vec3::splat(r), at + Vec3::splat(r)) {
            if self.is_fixed(i) {
                continue;
            }
            let f = force(self, i);
            let d = (self.pos(i) - at).normalize_or(Vec3::Y);
            let j = (d + Vec3::Y * 0.45) * f * 230.0 * k;
            let p = self.pos(i);
            let b = &mut self.phys.bodies[self.parts[i].body];
            b.apply_impulse_at_point(j, p, true);
            let v = b.linvel().clamp_length_max(24.0);
            b.set_linvel(v, true);
            let w = b.angvel().clamp_length_max(12.0);
            b.set_angvel(w, true);
        }
        // 贴着地面炸会留下坑
        let depth = r - (at.y - self.field.ground(at.x, at.z)).max(0.0) * 1.5;
        if depth > 0.8 {
            self.reshape(at, depth * 0.55, -depth * 0.16);
        }
        for i in self.field.around(vec2(at.x, at.z), r) {
            self.field.wake(i);
            let q = self.field.pos(i);
            let d = vec3(q.x, self.field.h[i], q.y).distance(at) / r;
            if d < 0.7 {
                self.field.soot[i] = self.field.soot[i].max(1.0 - d);
                self.field.grass[i] *= d;
                self.field.ice[i] = 0.0;
                self.field.t[i] += 120.0 * (0.7 - d);
            }
            if d < 0.9 && self.rng.f() < 0.10 {
                self.field.ignite(i);
            }
        }
    }
}
impl Joint {
    pub fn blank() -> Joint {
        Joint {
            kind: JointKind::Ball,
            a: 0,
            b: 0,
            la: Vec3::ZERO,
            lb: Vec3::ZERO,
            xa: Vec3::Y,
            xb: Vec3::Y,
            ra: Quat::IDENTITY,
            handle: None,
            on: false,
        }
    }
    pub fn copy(&self) -> Joint {
        Joint { kind: self.kind.clone(), handle: None, ..*self }
    }
}
fn a_alive(p: &[Part], j: &Joint) -> bool {
    p[j.a].alive && p[j.b].alive
}
