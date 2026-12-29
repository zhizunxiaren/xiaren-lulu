//! 世界模拟：把资产实例化成“部件 + 连接”，用 Rapier 算碰撞，自己处理断裂、承重和浮力。
//! 不依赖画面，可以直接在测试里运行。
pub(crate) mod aero;
mod assembly;
mod bury;
pub mod glue;
mod ground;
pub(crate) mod jet;
pub(crate) mod squeeze;
pub(crate) mod forces;
pub(crate) mod fracture;
mod wind;
pub use aero::Blow;
pub use fracture::temper;
pub use jet::{Jet, Vent};

use rapier3d::parry::query::{DefaultQueryDispatcher, QueryDispatcher};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rapier3d::prelude::*;

use crate::world::field::*;
use crate::world::lump::Lump;
use crate::world::stream::Seams;
use crate::world::terrain::Terrain;
use crate::content::geom::{self, Hull, Shape as Geo};
use crate::content::lang::{Built, Fill, JointKind, Program};
use crate::base::crew::{alone, team};
use crate::base::math::*;
use crate::base::meter::time;
use crate::base::table::*;
use crate::content::matter::*;

pub const DT: f32 = 1.0 / 60.0;
/// 物理引擎把一步分成几小步
pub(crate) const SUBSTEPS: usize = 4;
/// 碰撞体编号达到这个值就不是部件（地形、冰面、人物）
pub const NOT_PART: u128 = 1 << 100;
/// 游戏自己的活动角色用 AGENT + 序号做碰撞体编号，被撞时会记进 bumps
pub const AGENT: u128 = NOT_PART + 1;
pub const G_TERRAIN: u32 = 1;
pub const G_SOLID: u32 = 2;
const G_SOFT: u32 = 4;
/// 小碎屑：碰得到地面、大件和人，碎屑之间不互相碰
const G_CRUMB: u32 = 8;
/// 比这小的碎块（立方米）算碎屑，边长约 17 厘米
const CRUMB: f32 = 0.005;
pub const G_PLAYER: u32 = 16;

/// 容器里的混合物
#[derive(Debug, Clone, Default)]
pub struct Mix {
    pub items: Vec<(MatId, f32)>,
    pub open: bool,
    pub r: f32,
    pub h: f32,
    /// 密封容器里憋着的气体 kg，和各是哪种
    pub gas: f32,
    pub gases: Vec<(MatId, f32)>,
    /// 开着的口子
    pub vents: Vec<Vent>,
    /// 拼得不严实，热空气慢慢漏得掉。每轮看一眼壁就知道，不存档
    pub(crate) loose: bool,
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

#[derive(Clone)]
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
    /// 化过一点的冰：每一小格还剩多少。没化过的是空的
    pub lump: Option<Box<Lump>>,
    /// 线圈绕了几圈，0 不是线圈
    pub turns: f32,
    /// 永磁体烧过头，磁性丢了几成
    pub faded: f32,
    /// 从大磁铁上碎下来的，磁极仍朝原来那根轴：1 到 3。0 是照自己的外形
    pub grain: u8,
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
    /// 连续多少步几乎不动，和从中心到最远处大约多远
    slow: u16,
    /// 中心在哪一带徘徊，徘徊了多少步
    spot: Vec3,
    stay: u16,
    calm: bool,
    /// 这一步有绳子拽着它
    towed: bool,
    size: f32,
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
    pub pg: Arc<Program>,
    pub phys: PhysicsWorld,
    pub parts: Vec<Part>,
    pub ents: Vec<Ent>,
    pub field: Field,
    pub stream: crate::world::stream::Stream,
    /// 四周的隐形墙
    walls: Vec<ColliderHandle>,
    /// 这一带的气温和平常不一样
    pub(crate) cold_snap: bool,
    /// 玩家冻住过多少格水面
    pub(crate) frost: usize,
    /// 可以重复使用的部件编号，和它空出来的时间
    dead: std::collections::VecDeque<(usize, u64)>,
    /// 可以重复使用的物体编号，大的在前
    spare: Vec<usize>,
    pub clouds: Vec<Cloud>,
    /// 还没凑成一块的零碎产物：材料、位置、质量、温度
    pub(crate) crumbs: Vec<(MatId, Vec3, f32, f32)>,
    pub fx: Vec<Fx>,
    pub log: Vec<String>,
    /// 这一步里被东西砸到的角色：(序号, 撞击能量 J)，由游戏取走
    pub bumps: Vec<(usize, f32)>,
    /// 给画面和声音看的迹象
    pub signs: crate::world::signs::Signs,
    pub happened: HashSet<String>,
    pub rng: Rng,
    pub time: f64,
    /// 玩家所在的位置：雷雨围着它，砍倒的树背着它倒
    pub focus: Vec3,
    /// 玩家手里的刚体：小心拿着，不会磕坏，碰到别的东西也轻
    pub held: Option<RigidBodyHandle>,
    /// 刚放下的刚体，和哪一步放的
    let_go: Option<(RigidBodyHandle, u64)>,
    /// 这一步人踩在哪些东西上，压下去多大的冲量
    pub(crate) trod: Vec<(RigidBodyHandle, f32)>,
    /// 手里的东西正握着当工具用
    pub wielded: bool,
    /// 画面上把这个刚体摆在别处：手里挥着的工具跟着手走。只给画面用，不进存档
    pub show: Option<(RigidBodyHandle, Pose)>,
    bodies: Map<RigidBodyHandle, Body>,
    /// 这一步开始时，正在动的刚体各在哪；只给画面用，不进存档
    was: Map<RigidBodyHandle, Pose>,
    /// 上一步开始时在动的刚体往哪动、怎么转
    pace: Map<RigidBodyHandle, (Vec3, Vec3)>,
    /// 画面走到这一步的几成了：0 还在上一步，1 就是现在
    pub blend: f32,
    dirty: Set<RigidBodyHandle>,
    /// 换过、去掉过碰撞体的刚体。物理库加的分量当场就算，减的要等到下一步，算力之前得重新称一遍
    reweigh: Vec<RigidBodyHandle>,
    pub(crate) joints: Vec<Joint>,
    pub ticks: u64,
    /// 上一步有多少个碰撞形状
    settled: usize,
    /// 正在被锤子砸：断开的高东西顺着这个方向倒
    pub(crate) chop: Option<Vec3>,
    /// 这一下是用刃劈的：没连着别的木头顺着纹裂开
    pub(crate) cleave: bool,
    /// 沾在东西上、正在蚀的酸，见 chem/flow.rs
    pub(crate) smears: Vec<crate::world::chem::flow::Smear>,
    /// 正被大电流烧着的导体。每次供电重新算，不存档
    pub(crate) wires: HashSet<usize>,
    pub(super) magnets: super::magnet::Magnets,
    /// 化开的奶酪、蜡摊在地上，正一点点凝住：哪种、在哪一格，凝了几成
    pub(crate) setting: HashMap<(usize, i32, i32), f32>,
    /// 几样化在一起的格子，混匀了几成、有几样，见 chem/blend.rs
    pub(crate) folded: HashMap<(i32, i32), (f32, u8)>,
    /// 正被水浇着的部件，和最后浇着它是第几步。水盖着的面火烤不进去
    pub(crate) doused: HashMap<usize, u64>,
    pub(crate) pending: Vec<(Vec3, f32)>,
    /// 一片气烧过去，往外推一把，不会在地上炸出坑
    pub(crate) puffs: Vec<(Vec3, f32)>,
    /// 这一步已经碎了几件；多出来的排到后面几步，免得一下卡住
    cracks: usize,
    cracking: Vec<(usize, Vec3)>,
    /// 正在爆炸：结构当场散开，不等它慢慢倒
    blast: bool,
    /// 失去支撑、正在倒的结构：有哪些部件，从哪一步开始倒
    falling: Vec<(Vec<usize>, u64)>,
    /// 烧着的部件是不是盖严了，和哪一步看的
    pub(crate) shut: Map<usize, (bool, u64)>,
    /// 每种材料差多少度才裂，只在换材料表时算一次
    pub(crate) shock: Vec<f32>,
    /// 里外还没匀开的部件：上一次多少度，里外差多少度
    pub(crate) strain: Map<usize, (f32, f32)>,
    /// 热裂出的碎块还在接触原来的冷面或热面，最后接触是哪一步
    pub(crate) shocked: Map<usize, u64>,
    /// 正被压扁、松开还弹得回来的：各个方向剩几成。没压着的没有这一项
    pub(crate) squeeze: Map<usize, Vec3>,
    springs: squeeze::Springs,
    /// 热得胀大、冷得缩小了的：是原来的几倍。差得很少的不记
    pub(crate) grown: Map<usize, f32>,
    /// 哪儿有火、有熔岩，烘得热气往上走；隔一阵看一次，不存档
    plumes: Vec<crate::world::signs::Blaze>,
    /// 正往外喷的口子，隔几步重新算，不存档
    pub(crate) jets: Vec<Jet>,
    pub(crate) aura: crate::world::touch::Aura,
    /// 绳子和布，见 soft.rs
    pub(crate) softs: Vec<crate::world::soft::Soft>,
    pub(crate) soft_id: usize,
    /// 系在地上的绳子拉着的刚体
    pub(crate) ground_peg: Option<RigidBodyHandle>,
    /// 吊在绳头上的那个人：替他受力的一团重量，最后一次说还吊着是第几步，没有绳子的话这一步以后该多快
    pub(crate) hanger: Option<(RigidBodyHandle, u64, Vec3)>,
}

pub fn groups(m: u32, f: u32) -> InteractionGroups {
    InteractionGroups::new(Group::from_bits_truncate(m), Group::from_bits_truncate(f), InteractionTestMode::And)
}

/// 醒着的刚体到了这么多，才值得几个核一起算
const CROWD: usize = 64;
/// 两样东西碰在一起有多涩：一般取平均；只要有一边是冰这样滑的，就按滑的算
pub(crate) fn slick(friction: f32) -> CoefficientCombineRule {
    if friction < 0.2 { CoefficientCombineRule::Min } else { CoefficientCombineRule::Average }
}
impl Sim {
    pub fn empty(pg: Arc<Program>) -> Sim {
        Sim::on(pg, "")
    }
    /// 只有地形、没有物体的世界
    pub fn on(pg: Arc<Program>, land: &str) -> Sim {
        let shape = pg.lands.iter().find(|l| l.name == land);
        let sea = shape.is_some();
        let seed = pg.seed;
        let terrain = Terrain::of(shape);
        let field = Field::new(&pg.lib, &terrain, (0, 0));
        let mut phys = PhysicsWorld::new();
        phys.narrow_phase = NarrowPhase::with_query_dispatcher(ground::Rubble.chain(DefaultQueryDispatcher));
        phys.gravity = vec3(0.0, -9.81, 0.0);
        phys.integration_parameters.dt = DT;
        // 合并接触面会让斜坡上的碎块一直轻轻摇，睡不着
        phys.integration_parameters.contact_clustering = false;
        phys.integration_parameters.num_solver_iterations = SUBSTEPS;
        let mut s = Sim {
            sky: crate::world::weather::Weather::new(sea),
            nav: crate::world::nav::Nav::new(),
            hour: 9.0,
            land: land.into(),
            sea,
            shock: pg.lib.mats.iter().map(Material::shock).collect(),
            magnets: super::magnet::Magnets::new(&pg.lib),
            pg,
            phys,
            parts: vec![],
            ents: vec![],
            stream: crate::world::stream::Stream::new(terrain),
            field,
            walls: vec![],
            cold_snap: false,
            frost: 0,
            dead: Default::default(),
            spare: vec![],
            clouds: vec![],
            crumbs: vec![],
            fx: vec![],
            log: vec![],
            bumps: vec![],
            signs: Default::default(),
            happened: HashSet::new(),
            rng: Rng::new(seed),
            time: 0.0,
            focus: vec3(0.0, 1.0, 2.0),
            held: None,
            let_go: None,
            trod: vec![],
            wielded: false,
            show: None,
            was: Map::default(),
            pace: Map::default(),
            blend: 1.0,
            bodies: Map::default(),
            dirty: Set::default(),
            reweigh: vec![],
            joints: vec![],
            ticks: 0,
            settled: 0,
            chop: None,
            cleave: false,
            smears: vec![],
            wires: HashSet::new(),
            setting: HashMap::default(),
            folded: HashMap::default(),
            doused: HashMap::default(),
            pending: vec![],
            puffs: vec![],
            cracks: 0,
            cracking: vec![],
            blast: false,
            falling: vec![],
            shut: Map::default(),
            strain: Map::default(),
            shocked: Map::default(),
            squeeze: Map::default(),
            springs: Default::default(),
            grown: Map::default(),
            plumes: vec![],
            jets: vec![],
            aura: Default::default(),
            softs: vec![],
            soft_id: 1,
            ground_peg: None,
            hanger: None,
        };
        s.recentre((0, 0));
        s.fence();
        s
    }
    /// 按场地的大小立起四周的隐形墙
    pub(crate) fn fence(&mut self) {
        for h in std::mem::take(&mut self.walls) {
            self.phys.remove_collider(h);
        }
        let bound = self.field.bound;
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0f32)] {
            let c = ColliderBuilder::cuboid(0.5 + z.abs() * bound, 60.0, 0.5 + x.abs() * bound)
                .translation(vec3(x, 0.0, z) * (bound - 0.5))
                .collision_groups(groups(G_TERRAIN, u32::MAX))
                .user_data(u128::MAX);
            self.walls.push(self.phys.insert_collider(c, None));
        }
    }
    pub fn world(pg: Arc<Program>, name: &str) -> Sim {
        let mut s = Sim::vacant(pg, name);
        s.arrive(s.focus);
        s
    }
    /// 物体都排好了，但一件还没放出来；接着用 arrive 指定从哪里开始
    pub fn vacant(pg: Arc<Program>, name: &str) -> Sim {
        let mut s = Sim::on(pg, name);
        s.furnish(name, &Default::default());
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
            let h = self.ground(p.x, p.y);
            if self.sea { h.max(0.0) } else { h }
        };
        let y = g(at) + z;
        let pose = Pose::from_parts(vec3(at.x, y, at.y), turn);
        // 抬高了放的是搁在别的东西上，按平的放
        if !self.sea || z > 0.3 || b.parts.iter().any(|p| p.anchor) {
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
    /// 登记一件新东西，返回它的编号
    pub(crate) fn enlist(&mut self, e: Ent) -> usize {
        if let Some(k) = self.spare.pop() {
            self.ents[k] = e;
            return k;
        }
        self.ents.push(e);
        self.ents.len() - 1
    }
    /// 部件都没了、也收走了的物体，编号留给后来的。走一路收一路放一路，不这样名单会一直变长
    pub(crate) fn retire(&mut self) {
        let mut used = vec![false; self.ents.len()];
        self.parts.iter().filter(|p| p.alive).for_each(|p| used[p.ent] = true);
        self.softs.iter().filter_map(|s| s.ent).for_each(|e| used[e] = true);
        // 摆放来的，部件烧光了也要记得它来过
        self.ents.iter().enumerate().filter(|e| e.1.src.is_some()).for_each(|(k, _)| used[k] = true);
        self.spare = (0..used.len()).rev().filter(|k| !used[*k]).collect();
        for k in &self.spare {
            self.ents[*k] = Ent::default();
        }
    }
    pub fn spawn(&mut self, name: &str, b: &Built, at: Vec3, yaw: f32) -> usize {
        self.spawn_at(name, b, Pose::from_parts(at, Quat::from_rotation_y(yaw)))
    }
    pub(crate) fn spawn_at(&mut self, name: &str, b: &Built, root: Pose) -> usize {
        let pg = self.pg.clone();
        let ent = self.enlist(Ent {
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
                let (geo, size) = s.geo();
                let (vol, area) = s.measure();
                let m = pg.lib.get(s.mat);
                let mut mass = vol * m.density;
                let mix = s.fill.as_ref().map(|f: &Fill| {
                    let mut x = Mix { open: f.open, r: s.size.x, h: s.size.y * 2.0, ..Default::default() };
                    f.items.iter().for_each(|(m, k)| x.add(*m, *k));
                    let turn = s.rot.inverse();
                    x.vents = f.vents.iter().map(|v| Vent { at: turn * (v.0 - s.pos), aim: turn * v.1, r: v.2 }).collect();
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
                    size,
                    local,
                    mat: s.mat,
                    mass,
                    mass0: mass,
                    vol,
                    area,
                    scale: 1.0,
                    // 冰一摆出来就是冻着的，暖和的地方再慢慢化
                    t: s.temp.unwrap_or(if m.melts.is_some() { air.min(m.melt - 2.0) } else { air }),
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
                    lump: None,
                    turns: s.turns,
                    faded: 0.0,
                    grain: 0,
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
        self.spawn_softs(ent, b, root);
        time("·重建", || self.rebuild());
        ent
    }
    pub(crate) fn new_body(&mut self, pose: Pose, fixed: bool) -> RigidBodyHandle {
        let b = if fixed { RigidBodyBuilder::fixed() } else { RigidBodyBuilder::dynamic() };
        let h = self.phys.insert_body(b.pose(pose).linear_damping(0.05).angular_damping(0.25).ccd_enabled(!fixed));
        self.bodies.insert(h, Body { fixed, ..Default::default() });
        h
    }
    /// 读档时把部件接回刚体
    pub(crate) fn adopt(&mut self, h: RigidBodyHandle, i: usize) {
        let b = self.bodies.get_mut(&h).unwrap();
        b.parts.push(i);
        b.size = 0.0;
        self.collider(i);
    }
    pub(crate) fn add_part(&mut self, p: Part) -> usize {
        let h = p.body;
        let id = self.slot(p);
        self.adopt(h, id);
        id
    }
    /// 放进部件表。毁掉一阵子的编号可以重新用，免得走得越远表越长
    pub(crate) fn slot(&mut self, p: Part) -> usize {
        if self.dead.front().is_some_and(|d| d.1 + 240 < self.ticks) {
            let (i, _) = self.dead.pop_front().unwrap();
            self.squeeze.remove(&i);
            self.grown.remove(&i);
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
                self.forget_spring(i);
                self.strain.remove(&i);
                self.shocked.remove(&i);
                self.grown.remove(&i);
                let p = &mut self.parts[i];
                (p.alive, p.burning, p.col, p.mix) = (false, false, None, None);
                p.bonds.clear();
                self.dead.push_back((i, self.ticks));
            }
            self.phys.remove_body(*h);
        }
        self.softs.retain(|s| s.pins.iter().all(|p| p.part.is_none_or(|i| self.parts[i].alive)));
        self.joints.retain(|j| self.parts[j.a].alive && self.parts[j.b].alive);
    }
    fn collision_shape(&self, i: usize, crumb: bool) -> ColliderBuilder {
        let p = &self.parts[i];
        let s = self.girth(i);
        let hull = |h: &Hull| ColliderBuilder::convex_hull(&h.verts);
        let worn = p.lump.as_ref().filter(|_| !crumb).and_then(|l| l.solid());
        let b = match &p.geo {
            _ if worn.is_some() => worn.map(ColliderBuilder::new),
            Geo::Box => None,
            // 碎屑看不清棱角，用盒子碰撞，便宜得多
            _ if crumb => None,
            Geo::Cyl(t) if squeeze::uneven(s) => hull(&squeeze::oval(*t, s)),
            Geo::Cyl(t) if *t > 0.93 => Some(ColliderBuilder::cylinder(s.y, s.x)),
            Geo::Sph if (s.x - s.y).abs() + (s.x - s.z).abs() < 0.01 * s.x => Some(ColliderBuilder::ball(s.x)),
            Geo::Hull(h) if !h.cells.is_empty() => {
                // 不是凸的：几块凸的拼起来，洞是真的洞
                let one = |c: &Hull| SharedShape::convex_hull(&c.scaled(s).verts).map(|c| (Pose::IDENTITY, c));
                let v: Vec<_> = h.cells.iter().filter_map(one).collect();
                (!v.is_empty()).then(|| ColliderBuilder::new(SharedShape::compound(v)))
            }
            g => hull(&Hull::of(g, s)),
        };
        let he = geom::half_extents(&p.geo, s).max(Vec3::splat(0.004));
        b.unwrap_or_else(|| ColliderBuilder::cuboid(he.x, he.y, he.z))
    }
    /// （重新）生成碰撞体
    pub(crate) fn collider(&mut self, i: usize) {
        if let Some(c) = self.parts[i].col.take() {
            self.phys.remove_collider(c);
            self.reweigh.push(self.parts[i].body);
        }
        let p = &self.parts[i];
        if p.mix.is_some() {
            return;
        }
        let m = self.pg.lib.get(p.mat);
        let crumb = p.level > 0 && p.vol * p.scale.powi(3) < CRUMB;
        let b = self.collision_shape(i, crumb);
        let g = if m.soft {
            groups(G_SOFT, G_TERRAIN)
        } else if crumb {
            groups(G_CRUMB, G_TERRAIN | G_SOLID | G_PLAYER)
        } else {
            groups(G_SOLID, G_TERRAIN | G_SOLID | G_CRUMB | G_PLAYER)
        };
        let b = b
            .position(p.local)
            .mass(p.mass.max(0.01))
            .friction(m.friction)
            .friction_combine_rule(slick(m.friction))
            .collision_groups(g)
            .user_data(i as u128);
        let b = self.springs.contact(b, i, p, m, self.squeeze.get(&i));
        let h = self.phys.insert_collider(b, Some(p.body));
        self.magnets.placed(i, m);
        self.parts[i].col = Some(h);
    }
    pub fn pose(&self, i: usize) -> Pose {
        let p = &self.parts[i];
        self.phys.bodies.get(p.body).map_or(p.local, |b| *b.position() * p.local)
    }
    /// 画在哪：上一步和这一步之间，按 `blend` 取。算东西要用 `pose`
    pub fn seen(&self, i: usize) -> Pose {
        let p = &self.parts[i];
        let Some(b) = self.phys.bodies.get(p.body) else { return p.local };
        if let Some((_, at)) = self.show.filter(|s| s.0 == p.body) {
            return at * p.local;
        }
        let (to, was) = (b.position(), self.was.get(&p.body).filter(|_| self.blend < 1.0));
        match was {
            // 一步挪了一米多的是被搬过去的，不从半路划过去
            Some(w) if w.translation.distance(to.translation) < 1.2 => {
                let mid = Pose::from_parts(w.translation.lerp(to.translation, self.blend), w.rotation.slerp(to.rotation, self.blend));
                mid * p.local
            }
            _ => *to * p.local,
        }
    }
    /// 这一步开始时这个刚体在哪、多快。没在动的没有
    pub(crate) fn sped(&self, h: RigidBodyHandle) -> Option<(Pose, Vec3)> {
        self.was.get(&h).copied().zip(self.pace.get(&h).map(|p| p.0))
    }
    pub fn pos(&self, i: usize) -> Vec3 {
        self.pose(i).translation
    }
    /// 现在多大：烧化剩下的大小，加上压扁、胀缩
    pub fn girth(&self, i: usize) -> Vec3 {
        let p = &self.parts[i];
        let s = p.size * p.scale;
        // 多半没有这两样，别让四舍五入动到原来的数
        let s = self.squeeze.get(&i).map_or(s, |k| s * *k);
        self.grown.get(&i).map_or(s, |k| s * *k)
    }
    pub fn part_aabb(&self, i: usize) -> (Vec3, Vec3) {
        let (p, q) = (self.pose(i), &self.parts[i]);
        aabb(p.translation, p.rotation, geom::half_extents(&q.geo, self.girth(i)))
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
                    let own = c.collision_groups().memberships.bits();
                    let most = G_TERRAIN | G_SOLID | if own == G_CRUMB { 0 } else { G_CRUMB };
                    c.set_collision_groups(groups(own, most | if on { G_PLAYER } else { 0 }));
                }
            }
        }
        for b in [self.held, h].into_iter().flatten() {
            // 刚拿起或放下的不一定在动，它占的地方要重新认路
            self.touch_body(b);
        }
        if let Some(b) = self.held.filter(|b| Some(*b) != h) {
            self.let_go = Some((b, self.ticks));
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
    /// 部件是否带动一个电动铰链
    pub fn has_motor(&self, i: usize) -> bool {
        self.joints.iter().any(|j| j.handle.is_some() && matches!(j.kind, JointKind::Hinge { powered: Some(_), .. }) && (j.a == i || j.b == i))
    }
    /// 一件东西的编号会让后来的东西接着用，加上它是第几件摆出来的，就不会认错
    pub fn born(&self, ent: usize) -> u64 {
        self.ents[ent].born
    }
    pub fn event(&mut self, name: &str) {
        self.happened.insert(name.into());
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
    /// 同 near，但一件件看过去：刚放出来的东西，碰撞查询里还没有
    pub(crate) fn close(&self, a: Vec3, b: Vec3) -> Vec<usize> {
        let hit = |i: &usize| {
            let (p, q) = self.part_aabb(*i);
            p.cmple(b).all() && a.cmple(q).all()
        };
        (0..self.parts.len()).filter(|i| self.parts[*i].alive).filter(hit).collect()
    }
    /// 射线命中：部件或地面
    pub fn ray(&self, o: Vec3, d: Vec3, max: f32) -> Option<(Option<usize>, Vec3, Vec3)> {
        self.ray_past(None, o, d, max)
    }
    /// 同上，但看穿 skip 这件东西：手里拿着的不挡准星
    pub fn ray_past(&self, skip: Option<RigidBodyHandle>, o: Vec3, d: Vec3, max: f32) -> Option<(Option<usize>, Vec3, Vec3)> {
        let mut q = QueryFilter::default().groups(groups(u32::MAX, !G_PLAYER));
        q.exclude_rigid_body = skip;
        let (h, i) = self.phys.cast_ray_and_get_normal(&Ray::new(o, d), max, true, q)?;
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
    fn weigh(&mut self) {
        let mut v = std::mem::take(&mut self.reweigh);
        v.sort_unstable_by_key(|h| h.into_raw_parts());
        v.dedup();
        for h in v.drain(..) {
            if let Some(b) = self.phys.bodies.get_mut(h) {
                b.recompute_mass_properties_from_colliders(&self.phys.colliders);
            }
        }
        self.reweigh = v;
    }
    pub fn step(&mut self) {
        self.time += DT as f64;
        self.ticks += 1;
        self.was.clear();
        self.was.extend(self.phys.active_bodies().map(|(h, b)| (h, *b.position())));
        self.pace.clear();
        self.pace.extend(self.phys.active_bodies().map(|(h, b)| (h, (b.linvel(), b.angvel()))));
        time("·挪窗口", || self.follow());
        time("·旧裂", || self.crack_on());
        self.weigh();
        time("·浮力", || self.buoyancy());
        time("·风", || self.aerodynamics());
        self.thrust();
        self.hanger_drag();
        time("·磁", || self.magnetism());
        // 刚读档、刚走进新地方时，新摆下的东西要一次找齐碰着谁，醒着的少也算得久
        let new = self.phys.colliders.len().abs_diff(self.settled) > 4 * CROWD;
        self.settled = self.phys.colliders.len();
        let few = !new && self.phys.active_bodies().take(CROWD).count() < CROWD;
        self.phys.set_thread_pool(Some(alone().filter(|_| few).unwrap_or_else(team)));
        self.sync_bounce();
        time("·物理", || self.phys.step_with_events(&Seams(&self.parts, &self.pg.lib), &()));
        time("·磁贴", || self.magnetic_contact());
        time("·绳布", || self.sway());
        time("·静下来", || self.calm());
        time("·断裂", || self.tear());
        // 刚摆好的世界先让物体落稳，不算撞击
        if self.ticks > 40 {
            time("·撞击", || self.impacts());
        }
        time("·化学", || self.chemistry(DT * 4.0));
        match self.ticks % 4 {
            0 => time("·冰", || self.sync_ice()),
            1 => self.weather(DT * 4.0),
            _ => {}
        }
        self.explode_pending();
        time("·重建", || self.rebuild());
        if self.ticks % 60 == 0 {
            self.cleanup();
        }
    }
    pub fn run(&mut self, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            self.step();
        }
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
        // 大件被压进地里，抬回地面；小件每步都查，见 calm
        let mut sunk: Vec<_> = self.bodies.iter().filter(|b| !b.1.fixed).filter_map(|(h, _)| {
            // 刚体的原点可能离碎块很远，要看重心
            // 填土埋住的本来就该在底下：抬上来也还算埋着，会悬在半空碰不到
            let b = self.phys.bodies.get(*h).filter(|b| b.is_enabled())?;
            let p = b.center_of_mass();
            let g = self.field.cell(p.x, p.z).map(|_| self.field.ground(p.x, p.z))?;
            (p.y < g - 0.9).then_some((*h, b.translation() + Vec3::Y * (g + 0.3 - p.y)))
        }).collect();
        sunk.sort_by_key(|x| x.0.into_raw_parts());
        for (h, p) in sunk {
            let b = &mut self.phys.bodies[h];
            b.set_translation(p, true);
            b.set_linvel(Vec3::ZERO, true);
        }
        time("·重建", || self.rebuild());
    }
    /// 部件质量变化后更新几何大小
    pub(crate) fn resize(&mut self, i: usize) {
        let p = &mut self.parts[i];
        let k = (p.mass / p.mass0).clamp(0.0, 8.0).cbrt();
        if p.lump.is_none() && (k - p.scale).abs() > 0.05 {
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
        let seed = self.rng.f();
        let turn = if m.phase == Phase::Powder { 0.0 } else { seed * 6.28 };
        self.piece(mat, geo, size, Pose::from_parts(at, Quat::from_rotation_y(turn)), kg, vel, t, seed, 1)
    }
    /// 放一块指定形状的东西。size 是半长宽高
    pub fn spawn_piece(&mut self, mat: MatId, geo: Geo, size: Vec3, pose: Pose, kg: f32, vel: Vec3, t: f32) -> usize {
        let seed = self.rng.f();
        self.piece(mat, geo, size, pose, kg, vel, t, seed, 0)
    }
    #[allow(clippy::too_many_arguments)]
    fn piece(&mut self, mat: MatId, geo: Geo, size: Vec3, pose: Pose, kg: f32, vel: Vec3, t: f32, seed: f32, level: u8) -> usize {
        let m = self.pg.lib.get(mat);
        let (vol, area) = geom::measure(&geo, size);
        let ent = self.enlist(Ent { name: m.name.clone(), title: m.title.clone(), ..Default::default() });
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
            level,
            age: 0.0,
            float: 0.0,
            lump: None,
            turns: 0.0,
            faded: 0.0,
            grain: 0,
        });
        self.parts[id].hp = self.toughness(id);
        self.parts[id].hp0 = self.parts[id].hp;
        id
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
// 世界可以在后台建好再交给画面，编译器在这里检查它能不能跨线程
const _: () = {
    const fn movable<T: Send>() {}
    movable::<Sim>();
    movable::<Arc<Program>>();
};
