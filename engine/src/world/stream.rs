//! 分区加载：物理世界只有玩家周围一圈。窗口跟着玩家走，离开的区块收起来，新来的区块放出来。
//! 没被动过的东西直接丢掉，回来时照原样重摆；动过的连同温度、裂缝、位置一起收好。
//! 收好时记下时刻，放出来时按过去的时间补算；只有会蔓延的草火一直在算（blaze.rs）。
//!
//! - 地表：13×13 个区块（208 米见方）实时计算
//! - 物体：离中心 5 个区块以内是真的；树和石头 3 个区块以内是真的，再远只画出来
mod blaze;
mod crater;
pub mod pocket;
pub mod renew;
pub(crate) mod scorch;

use std::collections::BTreeMap;
use std::sync::Arc;

use rapier3d::parry::utils::Array2;
use rapier3d::prelude::*;
use rayon::prelude::*;

use crate::base::crew::together;
use crate::base::math::*;
use crate::base::table::*;
use crate::content::geom::Shape as Geo;
use crate::content::lang::{Built, Dice, Placement, Prim};
use crate::world::field::*;
use crate::world::sim::*;
use crate::world::store;
use crate::world::terrain::{tile_of, Plant, Terrain, Tid, FORMS};

/// 地面由三角形拼成，冰面由长条拼成，拼缝会被当成一堵墙或一道坎，滑过去的东西就卡在缝上。
/// 地面上的接触一律用那块三角形自己的朝向；冰面条的侧面不挡已经在冰上的东西
pub(crate) struct Seams<'a>(pub &'a [Part], pub &'a crate::content::matter::Matter);
impl PhysicsHooks for Seams<'_> {
    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        let ModifiableContacts::Rigid(m) = &mut c.contacts else { return };
        let mut bounce = false;
        for (h, tri, sign) in [(c.collider1, m.manifold.subshape1, 1.0), (c.collider2, m.manifold.subshape2, -1.0)] {
            let Some(k) = c.colliders.get(h).filter(|k| k.active_hooks().contains(ActiveHooks::MODIFY_SOLVER_CONTACTS)) else { continue };
            if k.user_data < NOT_PART {
                bounce = true;
                continue;
            }
            if let Some(b) = k.shape().as_cuboid() {
                // 贴着上沿的才算接缝，从水里撞上冰边的照样挡住
                let top = k.translation().y + b.half_extents.y;
                if m.normal.y.abs() < 0.95 {
                    m.solver_contacts.retain(|s| s.anchor1.y < top - 0.03);
                }
                continue;
            }
            // 很薄的一边擦着地面时，碰撞库偶尔会多算出一个不在那件东西身上的点，陷进地里老深，不能当真
            let other = if h == c.collider1 { c.collider2 } else { c.collider1 };
            let deep = m.solver_contacts.iter().any(|s| s.dist < -0.02);
            if let Some(o) = c.colliders.get(other).filter(|_| deep).map(|o| o.compute_aabb().loosened(0.01)) {
                m.solver_contacts.retain(|s| o.contains_local_point(if sign > 0.0 { s.anchor2 } else { s.anchor1 }));
            }
            let Some(n) = k.shape().as_heightfield().and_then(|f| f.triangle_at_id(tri)).and_then(|t| t.normal()) else { continue };
            let n = n * n.y.signum() * sign;
            if n.dot(*m.normal) < 0.995 {
                *m.normal = n;
                for s in m.solver_contacts.iter_mut() {
                    s.dist = (s.anchor2 - s.anchor1).dot(n);
                }
            }
        }
        if bounce {
            let body = |h: Option<RigidBodyHandle>| h.and_then(|h| c.bodies.get(h));
            let slow = m.solver_contacts.iter().all(|k| {
                let v = |h| body(h).map_or(Vec3::ZERO, |b| b.velocity_at_point(k.anchor1));
                (v(c.rigid_body1) - v(c.rigid_body2)).dot(*m.normal).abs() < squeeze::GENTLE
            });
            *m.restitution = if slow { 0.0 } else { self.rebound(c.colliders[c.collider1].user_data, c.colliders[c.collider2].user_data) };
        }
    }
}

/// 真实物体、真实草木离中心最多几个区块
const NEAR: i32 = 5;
const GREEN: i32 = 3;
/// 远一点的林子一步最多种几棵
const SOW: usize = 4;
/// 树干离摆着的东西至少这么远（米）
const ROOM: f32 = 0.6;
const HALF_TILES: i32 = TILES as i32 / 2;

/// 只画不算的东西
#[derive(Clone, Copy, Debug, Default)]
pub struct Ghost {
    pub pos: Vec3,
    pub rot: Quat,
    pub size: Vec3,
    /// 0 盒 1 圆柱 2 球
    pub kind: u8,
    pub taper: f32,
    pub color: [f32; 3],
    pub look: u32,
    pub char: f32,
    pub soft: bool,
}
/// 收起来的一组物体
#[derive(Clone, Default)]
pub(crate) struct Nap {
    pub blob: Vec<u8>,
    pub ghosts: Vec<Ghost>,
    /// 收起来的时刻（世界时间，秒），当时有没有在烧
    pub at: f64,
    pub hot: bool,
    /// 收起来时正在塌：已经塌了多少步，再加一；没在塌是 0
    pub fall: u32,
}
/// 一种长相的植物：怎么造，近看和远看怎么画
struct Form {
    built: Built,
    near: Vec<Ghost>,
    far: Vec<Ghost>,
}
/// 动过的摆放、收起来的物体、变过的地表
pub(crate) type Snapshot = (Set<u64>, Vec<(Tid, Nap)>, Vec<(Tid, f64, Arc<Patch>)>);
pub struct Stream {
    /// 每个新建的世界都不同，画面据此决定要不要全部重画
    pub uid: u32,
    pub terrain: Arc<Terrain>,
    /// 只有地形，不放任何物体
    pub(crate) bare: bool,

    forms: Vec<(String, Vec<Form>)>,
    placed: Vec<(u64, Placement)>,
    /// 摆放时用的随机数，内容更新时接着用
    dice: Dice,
    plan: Map<Tid, Vec<usize>>,
    /// 摆了东西的地方（俯视的矩形），不长树，免得树从屋顶穿出来
    built_up: Map<Tid, Vec<(Vec2, Vec2)>>,
    centre: Option<Tid>,
    live: Set<Tid>,
    green: Set<Tid>,
    /// 等着放出来的区块；true 表示草木
    queue: Vec<(Tid, bool)>,
    /// 排队的区块里，这些是因为换了内容要重新摆的
    mend: Set<Tid>,
    /// 摆放编号对应现在的哪个物体
    src: Map<u64, usize>,
    /// 动过的摆放，不再照原样重摆
    pub(crate) gone: Set<u64>,
    pub(crate) asleep: Map<Tid, Vec<Nap>>,
    pub(crate) patches: Map<Tid, Arc<Patch>>,
    /// 变过的地表是什么时候离开的
    since: Map<Tid, f64>,
    /// 没加载的地方正在烧的草
    blazes: BTreeMap<Tid, blaze::Blaze>,
    /// 远处烧着的草，还没算对旁边东西的影响
    flames: BTreeMap<Tid, Vec<scorch::Flame>>,
    /// 离开期间炸过、还没算对周围影响的
    pub(crate) bangs: Vec<crate::world::chem::Bang>,
    /// 换地方时路上花掉、还没算进去的时间（秒）
    late: f32,
    grounds: Map<Tid, ColliderHandle>,
    pub(crate) dug: Set<Tid>,
    ice: Map<Tid, Vec<ColliderHandle>>,
    pub(super) iced: Set<u32>,
    thaw: Set<Tid>,
    /// 换下来的旧冰面，等新的铺稳了再撤
    old_ice: Vec<ColliderHandle>,
    /// 每个区块的画面版本，变了就要重画远处的样子
    pub rev: Map<Tid, u32>,
    pub revs: u32,
    /// 地表变过、需要更新远景的区块
    pub faded: Vec<Tid>,
}
fn plant_id(c: Tid, k: usize) -> u64 {
    1 << 63 | ((c.0 + 4096) as u64) << 32 | ((c.1 + 4096) as u64) << 8 | k as u64
}
fn place_id(p: &Placement, used: &mut Set<u64>) -> u64 {
    let b = p.asset.bytes().chain(p.pos[0].to_le_bytes()).chain(p.pos[1].to_le_bytes()).chain(p.z.to_le_bytes());
    let mut h = b.fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) >> 1;
    while !used.insert(h) {
        h += 1;
    }
    h
}
fn ring(a: Tid, b: Tid) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

impl Stream {
    pub(crate) fn new(terrain: Arc<Terrain>) -> Stream {
        static IDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        Stream {
            uid: IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            terrain,
            bare: true,

            forms: vec![],
            placed: vec![],
            dice: Dice::new(),
            plan: Map::default(),
            built_up: Map::default(),
            centre: None,
            live: Set::default(),
            green: Set::default(),
            queue: vec![],
            mend: Set::default(),
            src: Map::default(),
            gone: Set::default(),
            asleep: Map::default(),
            patches: Map::default(),
            since: Map::default(),
            blazes: BTreeMap::new(),
            flames: BTreeMap::new(),
            bangs: vec![],
            late: 0.0,
            grounds: Map::default(),
            dug: Set::default(),
            ice: Map::default(),
            iced: Set::default(),
            old_ice: vec![],
            thaw: Set::default(),
            rev: Map::default(),
            revs: 0,
            faded: vec![],
        }
    }
    fn mark(&mut self, c: Tid) {
        *self.rev.entry(c).or_insert(0) += 1;
        self.revs += 1;
    }
    /// 这里的草木都种上了。排着队的可能只种了一半
    fn grown(&self, t: &Tid) -> bool {
        self.green.contains(t) && !self.queue.contains(&(*t, true))
    }
    /// 世界上某处的原样被改过之后留下的记录
    /// 这棵草木长在摆着的东西里了
    fn crowded(&self, t: Tid, p: &Plant) -> bool {
        let q = vec2(p.at.x, p.at.z);
        self.built_up.get(&t).is_some_and(|v| v.iter().any(|(lo, hi)| q.cmpgt(*lo).all() && q.cmplt(*hi).all()))
    }
    fn patched(&self, p: Vec3) -> Option<&Vec<f32>> {
        let c = tile_of(p.x, p.z);
        let k = |v: f32, c: i32| (v / CELL - (c * T as i32) as f32) as usize;
        let k = (k(p.z, c.1) * T + k(p.x, c.0)) as u16;
        let v = self.patches.get(&c)?;
        v.binary_search_by_key(&k, |x| x.0).ok().map(|i| &v[i].1)
    }
}
impl Sim {
    /// 当地气温
    pub fn air(&self, p: Vec3) -> f32 {
        self.field.cell(p.x, p.z).map_or(AMBIENT, |c| self.field.air[c])
    }
    /// 地面高度，世界上任何地方都能问
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        if self.field.cell(x, z).is_some() {
            return self.field.ground(x, z);
        }
        match self.stream.patched(vec3(x, 0.0, z)) {
            Some(v) => v[0],
            None => self.stream.terrain.at(x, z).h,
        }
    }
    /// 脚下这片土地的原样
    pub fn terrain(&self) -> Arc<Terrain> {
        self.stream.terrain.clone()
    }
    /// 这里原本的地形和地貌
    pub fn wild_spot(&self, p: Vec2) -> crate::world::terrain::Spot {
        self.stream.terrain.at(p.x, p.y)
    }
    /// 不深的地方，地面有多高；只看地形，不管上面放了什么
    pub fn wade(&self, p: Vec2) -> Option<f32> {
        let h = self.ground(p.x, p.y);
        let deep = match self.field.cell(p.x, p.y) {
            Some(c) => if self.field.holds(c) { 0.0 } else if self.field.molten(c) { f32::MAX } else { self.field.depth(c) },
            None => {
                let s = self.stream.terrain.at(p.x, p.y);
                if s.pool > 0.0 && self.stream.terrain.hot(s.kind) { f32::MAX } else if s.zone[0] > 0.5 { 0.0 } else { (s.h + s.water.max(s.pool) - h).max(-h) }
            }
        };
        (deep < 0.45 && p.x.abs().max(p.y.abs()) < self.field.bound - 3.0).then_some(h)
    }
    /// 动物能不能踩这里：近处连同摆着的东西一起看，远处只看地形
    pub fn pace(&mut self, p: Vec2) -> Option<f32> {
        match self.field.cell(p.x, p.y) {
            Some(c) if self.awake_at(p) => self.stand(c),
            _ => self.wade(p),
        }
    }
    /// 这里的物体现在是不是真的在算
    pub fn awake_at(&self, p: Vec2) -> bool {
        self.stream.live.contains(&tile_of(p.x, p.y))
    }
    /// 把内容里的场景排进各个区块，并准备好会自然生长的植物
    pub(crate) fn furnish(&mut self, name: &str, dice: &Dice) {
        let pg = self.pg.clone();
        let mut used = Set::default();
        let (all, dice) = pg.scene_like(name, dice).unwrap_or_default();
        self.stream.dice = dice;
        for p in all {
            let c = tile_of(p.pos[0], p.pos[1]);
            let root = Pose::from_parts(vec3(p.pos[0], 0.0, p.pos[1]), Quat::from_rotation_y(p.yaw));
            for g in self.ghosts_of(&p.built, root) {
                let (lo, hi) = aabb(g.pos, g.rot, g.size);
                let (lo, hi) = (vec2(lo.x, lo.z) - ROOM, vec2(hi.x, hi.z) + ROOM);
                let (a, b) = (tile_of(lo.x, lo.y), tile_of(hi.x, hi.y));
                for t in (a.0..=b.0).flat_map(|x| (a.1..=b.1).map(move |z| (x, z))) {
                    self.stream.built_up.entry(t).or_default().push((lo, hi));
                }
            }
            self.stream.plan.entry(c).or_default().push(self.stream.placed.len());
            self.stream.placed.push((place_id(&p, &mut used), p));
        }
        let grow = self.stream.terrain.land.as_ref().map_or(vec![], |l| l.grow.clone());
        for (k, g) in grow.iter().enumerate() {
            let forms = (0..FORMS).filter_map(|f| {
                let built = pg.build(&g.asset, 1 + (k * 31 + f * 7) as u32).ok()?;
                let near = self.ghosts_of(&built, Pose::IDENTITY);
                let far = simple(&near);
                Some(Form { built, near, far })
            });
            let forms: Vec<Form> = forms.collect();
            self.stream.forms.push((g.asset.clone(), forms));
        }
        self.stream.bare = false;
    }
    fn ghosts_of(&self, b: &Built, root: Pose) -> Vec<Ghost> {
        let lib = self.lib();
        b.parts
            .iter()
            .filter(|p| p.fill.is_none())
            .map(|p| {
                let at = root * Pose::from_parts(p.pos, p.rot);
                let m = lib.get(p.mat);
                Ghost {
                    pos: at.translation,
                    rot: at.rotation,
                    size: p.size,
                    kind: match p.prim {
                        Prim::Box => 0,
                        Prim::Cyl => 1,
                        Prim::Sph => 2,
                    },
                    taper: p.taper,
                    color: p.color.unwrap_or(m.color),
                    look: m.look as u32,
                    char: 0.0,
                    soft: m.soft,
                }
            })
            .chain(b.softs.iter().filter(|s| s.step > 0.0).map(|s| crate::world::soft::far_sheet(s, root, lib)))
            .collect()
    }
    /// 一个区块里只画不算的东西。far 时用最简单的样子
    pub fn ghosts(&self, c: Tid, far: bool, out: &mut Vec<Ghost>) {
        let s = &self.stream;
        if s.bare {
            return;
        }
        if !s.grown(&c) {
            for (k, p) in s.terrain.plants(c).iter().enumerate() {
                let id = plant_id(c, k);
                if s.gone.contains(&id) || s.src.contains_key(&id) || s.crowded(c, p) {
                    continue;
                }
                let Some(f) = s.forms.get(p.kind as usize).and_then(|f| f.1.get(p.form as usize)) else { continue };
                let burnt = self.scorched(p.at);
                let q = Quat::from_rotation_y(p.yaw);
                for g in if far { &f.far } else { &f.near } {
                    if burnt && g.soft {
                        continue;
                    }
                    out.push(Ghost { pos: p.at + q * g.pos, rot: q * g.rot, char: if burnt { 0.9 } else { 0.0 }, ..*g });
                }
            }
        }
        if s.live.contains(&c) && !s.queue.contains(&(c, false)) {
            return;
        }
        for (id, p) in s.plan.get(&c).into_iter().flatten().map(|i| &s.placed[*i]) {
            if !s.gone.contains(id) && !s.src.contains_key(id) {
                let y = s.terrain.at(p.pos[0], p.pos[1]).h.max(if self.sea { 0.0 } else { -99.0 }) + p.z;
                out.extend(self.ghosts_of(&p.built, Pose::from_parts(vec3(p.pos[0], y, p.pos[1]), Quat::from_rotation_y(p.yaw))));
            }
        }
        for n in s.asleep.get(&c).into_iter().flatten() {
            out.extend(n.ghosts.iter().copied());
        }
    }
    /// 这一带烧过
    fn scorched(&self, p: Vec3) -> bool {
        match self.field.cell(p.x, p.z) {
            Some(i) => self.field.soot[i] > 0.5 || self.field.fire[i] > 0.0,
            None => self.stream.patched(p).is_some_and(|v| v[6] > 0.5 || v[5] > 0.0),
        }
    }

    // ───────────── 窗口移动 ─────────────
    /// 每步开始时调用：必要时移动窗口，再放出一小批物体
    pub(crate) fn follow(&mut self) {
        let f = self.focus;
        let c = tile_of(f.x, f.z);
        let slack = TILE / 2.0;
        let within = |v: f32, c: i32| (-slack..TILE + slack).contains(&(v - c as f32 * TILE));
        // 只挪出了界的那个方向，两个方向都出了界就分两步：斜着一次挪要换掉两条边，那一帧要忙一倍
        let to = match self.stream.centre {
            Some(o) if ring(o, c) <= 1 => match (within(f.x, o.0), within(f.z, o.1)) {
                (true, true) => o,
                (true, false) => (o.0, c.1),
                _ => (c.0, o.1),
            },
            _ => c,
        };
        let stay = self.stream.centre == Some(to);
        if !stay {
            self.recentre(to);
        }
        if !self.stream.queue.is_empty() {
            // 平时一步只放一个区块；脚边的立刻放。挪窗口已经够忙了，那一步只放脚边的
            let q = &mut self.stream.queue;
            q.sort_by_key(|(t, green)| (ring(*t, c), *green));
            let n = q.iter().take_while(|(t, _)| ring(*t, c) <= 1).count().max(stay as usize);
            let first = q.first().filter(|(t, green)| *green && ring(*t, c) > 1).copied();
            if let Some((t, _)) = first.filter(|_| n > 0) {
                // 一片林子上百个部件，分几步种，种完才出队
                if self.grow(t, SOW) {
                    self.stream.queue.remove(0);
                }
            } else {
                for (t, green) in self.stream.queue.drain(..n).collect::<Vec<_>>() {
                    self.wake_tile(t, green);
                }
            }
        } else if self.ticks % 60 == 30 {
            self.scorch_when_ready();
            self.smoulder();
            self.sweep();
        }
        if self.ticks % 15 == 0 {
            self.creep(0.25, self.time);
        }
        if !self.stream.dug.is_empty() {
            self.resurface();
        }
    }
    /// 物体清单刚准备好：下次移动窗口时重新排队
    pub(crate) fn stream_reset(&mut self) {
        self.stream.centre = None;
    }
    /// 立刻把玩家周围全部准备好（开局、读档、传送）
    pub fn arrive(&mut self, focus: Vec3) {
        self.focus = focus;
        self.recentre(tile_of(focus.x, focus.z));
        let c = self.stream.centre.unwrap();
        let mut q = std::mem::take(&mut self.stream.queue);
        q.sort_by_key(|(t, green)| (ring(*t, c), *green, *t));
        for (t, green) in q {
            self.wake_tile(t, green);
        }
        self.resurface();
    }
    /// 花 secs 秒去另一个地方：出发地收起来以后时间才往前走，两头都不会漏算
    pub fn journey(&mut self, focus: Vec3, secs: f32) {
        self.stream.late = secs.max(0.0);
        self.arrive(focus);
    }
    fn elapse(&mut self) {
        let secs = std::mem::take(&mut self.stream.late);
        let from = self.time;
        self.time += secs as f64;
        (0..(secs * 4.0) as usize).for_each(|k| self.creep(0.25, from + k as f64 * 0.25));
    }
    pub(crate) fn recentre(&mut self, c: Tid) {
        let first = self.stream.centre.is_none();
        if self.stream.centre == Some(c) {
            self.elapse();
            return;
        }
        self.stream.centre = Some(c);
        self.retire();
        let corner = (c.0 - HALF_TILES, c.1 - HALF_TILES);
        self.strew(true);
        // 先收起要离开的东西，那时脚下的地还在
        self.stream.live.retain(|t| ring(*t, c) <= NEAR);
        self.stream.green.retain(|t| ring(*t, c) <= GREEN);
        self.stream.queue.retain(|(t, green)| ring(*t, c) <= if *green { GREEN } else { NEAR });
        self.stream.mend.retain(|t| ring(*t, c) <= NEAR);
        let going = |i: &usize| {
            let (q, p) = (&self.parts[*i], self.pos(*i));
            q.alive && Some(q.body) != self.held && !self.stream.live.contains(&tile_of(p.x, p.z))
        };
        // 要赶着算完的只有容器、烧红的粉末、沾着的浆；都没有就不用一件件问在哪
        let busy = !self.pending.is_empty() || !self.smears.is_empty();
        let urgent = |i: &usize| busy || self.parts[*i].alive && (self.parts[*i].mix.is_some() || self.parts[*i].t > 500.0);
        self.hasten((0..self.parts.len()).filter(urgent).filter(going).collect());
        self.sweep();
        let terrain = self.stream.terrain.clone();
        let old: Vec<Tid> = if first && self.stream.grounds.is_empty() { vec![] } else { self.field.tiles().collect() };
        let stays = |t: &Tid| ring(*t, c) <= HALF_TILES;
        let leaving: Vec<&Tid> = old.iter().filter(|t| !stays(t)).collect();
        let changed: Vec<Patch> = leaving.iter().map(|t| self.field.patch(&terrain, **t)).collect();
        for (t, p) in leaving.into_iter().zip(changed) {
            let had = self.stream.patches.remove(t).is_some();
            if !p.is_empty() {
                self.kindle(*t, &p);
                self.stream.since.insert(*t, self.time);
                self.stream.patches.insert(*t, Arc::new(p));
                self.stream.faded.push(*t);
            } else if had {
                self.stream.faded.push(*t);
            }
            self.stream.mark(*t);
            for h in self.stream.ice.remove(t).into_iter().flatten() {
                self.phys.remove_collider(h);
            }
        }
        self.stream.iced.retain(|g| {
            let t = ((((g & 0xffff) as i32) - 4096).div_euclid(T as i32), (((g >> 16) as i32) - 4096).div_euclid(T as i32));
            ring(t, c) <= HALF_TILES
        });
        self.field.shift(corner);
        // 窗口已经移走，离开的地方归远处管，这时才让时间过去
        let new: Vec<Tid> = self.field.tiles().filter(|t| !old.contains(t)).collect();
        self.elapse();
        self.seat(&terrain, &new);
        for t in new {
            if self.field.crusty(t) {
                for i in self.field.cells(t).filter(|i| self.field.holds(*i)) {
                    self.stream.iced.insert(self.field.global(i));
                    self.stream.thaw.insert(t);
                }
            }
        }
        self.cold_snap = self.field.air.chunks(64).any(|c| c.iter().fold(false, |o, a| o | ((a - AMBIENT).abs() > 1.0)));
        let now = self.settled();
        self.nav.reset(self.field.at, now);
        // 地面碰撞体要用到右边和下边的邻居，所以最外一排没有
        let solid = |t: Tid| t.0 >= corner.0 && t.1 >= corner.1 && t.0 < corner.0 + TILES as i32 - 1 && t.1 < corner.1 + TILES as i32 - 1;
        let drop: Vec<Tid> = self.stream.grounds.keys().copied().filter(|t| !solid(*t)).collect();
        for t in drop {
            let h = self.stream.grounds.remove(&t).unwrap();
            self.phys.remove_collider(h);
        }
        for t in self.field.tiles().filter(|t| solid(*t)).collect::<Vec<_>>() {
            if !self.stream.grounds.contains_key(&t) {
                self.lay(t);
            }
        }
        self.freeze_over();
        if !self.stream.bare {
            for t in self.field.tiles().collect::<Vec<_>>() {
                if ring(t, c) <= NEAR && self.stream.live.insert(t) {
                    self.stream.queue.push((t, false));
                }
                if ring(t, c) <= GREEN && !self.stream.green.contains(&t) && !self.stream.queue.contains(&(t, true)) {
                    self.stream.queue.push((t, true));
                }
            }
        }
        self.scorch();
        let r = HALF_TILES + 2;
        terrain.ask((-r..=r).flat_map(|z| (-r..=r).map(move |x| (c.0 + x, c.1 + z))).filter(|t| ring(*t, c) > HALF_TILES));
    }
    /// 把这些区块的地表放进窗口，离开期间的变化一次补上。
    /// 全放好了再补：补的时候要看隔壁那格的水往哪流，隔壁还没放进来，看到的就是别处的旧数
    fn seat(&mut self, terrain: &Terrain, list: &[Tid]) {
        for t in list {
            self.embers(*t);
            self.stream.blazes.remove(t);
            self.field.load(terrain, *t, self.stream.patches.get(t).map(|p| &**p));
        }
        let pg = self.pg.clone();
        for t in list {
            let secs = self.stream.since.remove(t).map_or(0.0, |at| (self.time - at) as f32);
            if secs > 1.0 {
                self.field.lapse(&pg.lib, *t, secs);
            }
        }
    }
    /// 一个区块的地面碰撞体
    fn lay(&mut self, t: Tid) {
        let o = self.field.corner();
        let a = ((t.1 - o.1) as usize * N + (t.0 - o.0) as usize) * T;
        let hs = Array2::new(T + 1, T + 1, (0..=T).flat_map(|x| (0..=T).map(move |z| (x, z))).map(|(x, z)| self.field.h[a + z * N + x]).collect());
        let at = vec3((t.0 as f32 + 0.5) * TILE, 0.0, (t.1 as f32 + 0.5) * TILE);
        let c = ColliderBuilder::heightfield(hs, vec3(TILE, 1.0, TILE))
            .translation(at)
            .friction(0.8)
            .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            .collision_groups(groups(G_TERRAIN, u32::MAX))
            .user_data(u128::MAX);
        let h = self.phys.insert_collider(c, None);
        if let Some(old) = self.stream.grounds.insert(t, h) {
            self.phys.remove_collider(old);
        }
    }
    /// 地形被挖过、炸过之后更新碰撞体
    fn resurface(&mut self) {
        let dug = std::mem::take(&mut self.stream.dug);
        let mut all = Set::default();
        for t in dug {
            // 边上的点和左边、上边的邻居共用
            all.extend([t, (t.0 - 1, t.1), (t.0, t.1 - 1), (t.0 - 1, t.1 - 1)]);
        }
        let mut all: Vec<Tid> = all.into_iter().filter(|t| self.stream.grounds.contains_key(t)).collect();
        all.sort_unstable();
        all.into_iter().for_each(|t| self.lay(t));
    }
    /// 改变地面高度：dh 为中心处的变化（米，挖为负），返回挖走的体积（立方米）
    pub fn reshape(&mut self, at: Vec3, r: f32, dh: f32) -> f32 {
        let terrain = self.stream.terrain.clone();
        let mut vol = 0.0;
        for i in self.field.around(vec2(at.x, at.z), r) {
            let p = self.field.pos(i);
            let k = 1.0 - (p.distance(vec2(at.x, at.z)) / r).powi(2);
            let raw = terrain.at(p.x, p.y).h;
            // 一处最多挖下去、堆上来几米，免得挖穿世界
            let to = (self.field.h[i] + dh * k).clamp(raw - 4.0, raw + 3.0);
            vol += (self.field.h[i] - to) * AREA;
            self.field.smother(i, to - self.field.h[i]);
            self.field.h[i] = to;
            if dh < 0.0 {
                self.field.grass[i] *= 1.0 - k.min(1.0);
            }
            self.field.wake(i);
            self.stream.dug.insert(tile_of(p.x, p.y));
        }
        let (a, b) = (at - Vec3::splat(r + 0.5), at + Vec3::splat(r + 0.5));
        let t = self.settled();
        self.nav.touch(a, b, t);
        self.bury(a, b);
        if dh < 0.0 {
            self.undermine(a, b);
        }
        self.wake_box(a - Vec3::Y, b + Vec3::Y * 2.0);
        vol
    }

    // ───────────── 冰面 ─────────────
    /// 冻住的水面生成可以站立的碰撞体，相邻的格子并成长条
    pub(crate) fn sync_ice(&mut self) {
        let mut born = 0;
        let mut other: std::collections::BTreeMap<crate::content::matter::MatId, u32> = Default::default();
        for i in self.field.live() {
            let (hold, g) = (self.field.holds(i), self.field.global(i));
            // 多半的格子没有冰，不用去问是哪种液体
            if let Some(m) = (hold && self.field.ice[i] > 0.0).then(|| self.field.main_liquid(i)).flatten() {
                *other.entry(m).or_default() += 1;
            }
            if hold == self.stream.iced.contains(&g) {
                continue;
            }
            let q = self.field.pos(i);
            self.stream.thaw.insert(tile_of(q.x, q.y));
            if hold {
                self.stream.iced.insert(g);
                born += 1;
            } else {
                self.stream.iced.remove(&g);
                let y = self.field.h[i];
                self.wake_box(vec3(q.x - 0.5, y - 2.0, q.y - 0.5), vec3(q.x + 0.5, y + 6.0, q.y + 0.5));
            }
        }
        self.frost += born;
        if born > 0 && self.frost >= 6 {
            self.event("freeze");
        }
        // 别的液体也冻出了站得住人的一片：freeze_milk
        for (m, _) in other.into_iter().filter(|x| born > 0 && x.1 >= 3) {
            let name = format!("freeze_{}", self.lib().get(m).name);
            self.event(&name);
        }
        self.freeze_over();
    }
    fn freeze_over(&mut self) {
        for h in std::mem::take(&mut self.stream.old_ice) {
            self.phys.remove_collider(h);
        }
        let mut list: Vec<Tid> = self.stream.thaw.drain().collect();
        list.sort_unstable();
        for t in list {
            // 新铺的要过一步才踩得着、探得到；旧的留到下一回再撤，中间就不会有一瞬间没有冰
            let old = self.stream.ice.remove(&t);
            self.stream.old_ice.extend(old.into_iter().flatten());
            if !self.field.has(t) {
                continue;
            }
            let cells: Vec<usize> = self.field.cells(t).collect();
            let top = |i: usize| self.field.h[i] + self.field.depth(i);
            let mut made = vec![];
            for row in cells.chunks(T) {
                let mut k = 0;
                while k < T {
                    let a = k;
                    while k < T && self.field.holds(row[k]) && self.field.molten(row[k]) == self.field.molten(row[a]) && (top(row[k]) - top(row[a])).abs() < 0.01 {
                        k += 1;
                    }
                    if k == a {
                        k += 1;
                        continue;
                    }
                    let (p, q) = (self.field.pos(row[a]), self.field.pos(row[k - 1]));
                    let c = ColliderBuilder::cuboid((k - a) as f32 * CELL / 2.0, 0.05, CELL / 2.0)
                        .translation(vec3((p.x + q.x) / 2.0, top(row[a]) - 0.05, p.y))
                        .friction(if self.field.molten(row[a]) { 0.8 } else { 0.06 })
                        .friction_combine_rule(CoefficientCombineRule::Min)
                        .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
                        .collision_groups(groups(G_TERRAIN, u32::MAX))
                        .user_data(u128::MAX);
                    made.push(c);
                }
            }
            let made = made.into_iter().map(|c| self.phys.insert_collider(c, None)).collect();
            self.stream.ice.insert(t, made);
            // 整片冰面都是重铺的，没变的格子也要等铺好了再认
            let (p, q) = (self.field.pos(cells[0]), self.field.pos(cells[cells.len() - 1]));
            let when = self.settled();
            self.nav.touch(vec3(p.x, 0.0, p.y), vec3(q.x, 0.0, q.y), when);
        }
    }

    // ───────────── 收起和放出 ─────────────
    fn wake_tile(&mut self, t: Tid, green: bool) {
        if green {
            self.grow(t, usize::MAX);
            return;
        }
        let mend = self.stream.mend.remove(&t);
        for i in self.stream.plan.get(&t).cloned().unwrap_or_default() {
            let id = self.stream.placed[i].0;
            if !self.stream.gone.contains(&id) && !self.stream.src.contains_key(&id) {
                if mend {
                    self.reset(i);
                } else {
                    self.raise(i);
                }
            }
        }
        let kept = self.stream.asleep.contains_key(&t);
        self.rouse(&[t], vec![], vec![]);
        if kept {
            // 填土埋住的东西，回来时还埋着
            let a = vec3(t.0 as f32, 0.0, t.1 as f32) * TILE;
            self.bury(a, a + vec3(TILE, 0.0, TILE));
        }
        self.stream.mark(t);
        self.rebuild();
    }
    /// 种上一个区块里的草木，这次最多 most 棵。返回种完了没有
    fn grow(&mut self, t: Tid, most: usize) -> bool {
        self.stream.green.insert(t);
        let terrain = self.stream.terrain.clone();
        let (mut n, mut done) = (0, true);
        for (k, p) in terrain.plants(t).iter().enumerate() {
            let id = plant_id(t, k);
            if self.stream.gone.contains(&id) || self.stream.src.contains_key(&id) || self.stream.crowded(t, p) {
                continue;
            }
            if n == most {
                done = false;
                break;
            }
            let burnt = self.scorched(p.at);
            n += self.plant(id, p, burnt).is_some() as usize;
        }
        self.stream.mark(t);
        self.rebuild();
        done
    }
    /// 照摆放放出一件还没动过的东西
    fn raise(&mut self, k: usize) -> usize {
        let (id, p) = self.stream.placed[k].clone();
        let at = self.rest(&p.built, vec2(p.pos[0], p.pos[1]), p.yaw, p.z);
        let e = self.spawn_at(&p.asset, &p.built, at);
        self.settle(e, id);
        e
    }
    /// 放出这些区块里收着的东西，补上离开期间的燃烧、融化和变干。
    /// flames 是这期间烧到它们的草火，raised 是为此刚放出来的摆放
    fn rouse(&mut self, seeds: &[Tid], raised: Vec<usize>, flames: Vec<scorch::Flame>) {
        let list = self.thaw_out(seeds, raised, &flames);
        let blown = !self.stream.bangs.is_empty();
        self.detonate(&flames);
        if blown || list.iter().chain(seeds).any(|c| !self.stream.live.contains(c)) {
            self.sweep();
        }
    }
    /// 放出来、补算，还没收回去。返回动过哪些区块
    fn thaw_out(&mut self, seeds: &[Tid], raised: Vec<usize>, flames: &[scorch::Flame]) -> Vec<Tid> {
        // 火会烧过区块的边界，附近有火就连周围一圈一起算，算完不该醒的再收回去
        let mut ring: Vec<Tid> = seeds.iter().flat_map(|t| scorch::nine(*t)).filter(|c| self.stream.asleep.contains_key(c)).collect();
        ring.sort_by_key(|t| (t.1, t.0));
        ring.dedup();
        let lit = ring.iter().flat_map(|c| &self.stream.asleep[c]).filter(|n| n.hot).map(|n| n.at);
        let hot = lit.chain(flames.iter().map(|f| f.from)).min_by(f64::total_cmp);
        let list = if hot.is_some() { ring } else { seeds.to_vec() };
        let mut ids = vec![];
        let mut raised = raised;
        if hot.is_some() {
            raised.extend(self.beside_fire(&list));
        }
        for c in &list {
            for n in self.stream.asleep.remove(c).unwrap_or_default() {
                let first = self.soft_id;
                let made = store::thaw(self, n.blob);
                for id in first..self.soft_id {
                    self.soft_lapse(id, (self.time - n.at) as f32);
                }
                if n.fall > 0 {
                    self.fall_on(made.clone(), n.fall - 1);
                }
                ids.extend(made.into_iter().map(|i| (i, n.at)));
            }
            if !seeds.contains(c) {
                self.stream.mark(*c);
            }
        }
        if let Some(at) = hot {
            // 旁边没动过的东西也可能被引着
            let still = list.iter().flat_map(|c| self.stream.plan.get(c)).flatten().filter_map(|k| self.stream.src.get(&self.stream.placed[*k].0));
            let mut still: Vec<usize> = still.copied().chain(raised).collect();
            still.sort_unstable();
            still.dedup();
            for e in still {
                ids.extend(self.ents[e].parts.iter().filter(|i| self.parts[**i].alive).map(|i| (*i, at)));
            }
        }
        self.lapse(ids, flames);
        list
    }
    /// 收起来的火旁边，还没动过、没放出来的摆放也摆上，免得火从它们身边烧过去却没事
    fn beside_fire(&mut self, list: &[Tid]) -> Vec<usize> {
        const REACH: f32 = 3.0;
        let fires: Vec<Vec3> = list.iter().flat_map(|c| &self.stream.asleep[c]).filter(|n| n.hot).flat_map(|n| n.ghosts.iter().map(|g| g.pos)).collect();
        let mut out = vec![];
        for t in list.iter().flat_map(|t| scorch::nine(*t)).collect::<std::collections::BTreeSet<_>>() {
            for k in self.stream.plan.get(&t).cloned().unwrap_or_default() {
                let (id, p) = &self.stream.placed[k];
                let at = vec2(p.pos[0], p.pos[1]);
                let close = |f: &Vec3| vec2(f.x, f.z).distance(at) < REACH + p.built.parts.iter().map(|q| vec2(q.pos.x, q.pos.z).length() + q.size.length() / 2.0).fold(0.0, f32::max);
                if !self.stream.gone.contains(id) && !self.stream.src.contains_key(id) && fires.iter().any(close) {
                    out.push(self.raise(k));
                }
            }
        }
        out
    }
    /// 收着的东西里还在烧的，隔一阵算一次，从远处看也会慢慢烧没
    fn smoulder(&mut self) {
        let old = self.time - 15.0;
        let t = self.stream.asleep.iter().filter(|(_, v)| v.iter().any(|n| n.hot && n.at < old)).map(|x| *x.0).min();
        if let Some(t) = t {
            self.rouse(&[t], vec![], vec![]);
            self.stream.mark(t);
        }
    }
    /// 放出一株自然生长的东西。burnt 时只剩焦黑的树干
    fn plant(&mut self, id: u64, p: &Plant, burnt: bool) -> Option<usize> {
        if self.stream.gone.contains(&id) || self.stream.src.contains_key(&id) {
            return None;
        }
        let f = self.stream.forms.get(p.kind as usize)?;
        let (name, Some(built)) = (f.0.clone(), f.1.get(p.form as usize).map(|f| f.built.clone())) else { return None };
        let y = self.ground(p.at.x, p.at.z);
        let e = self.spawn_at(&name, &built, Pose::from_parts(vec3(p.at.x, y, p.at.z), Quat::from_rotation_y(p.yaw)));
        self.settle(e, id);
        if burnt {
            // 火从远处烧过来过：只剩焦黑的树干
            for i in self.ents[e].parts.clone() {
                if self.pg.lib.get(self.parts[i].mat).soft {
                    self.remove(i);
                } else {
                    self.parts[i].char = 0.9;
                }
            }
        }
        Some(e)
    }
    /// 记住这件东西是照哪条摆放来的，刚摆好时是什么样
    fn settle(&mut self, e: usize, id: u64) {
        self.stream.src.insert(id, e);
        let parts = self.ents[e].parts.clone();
        self.ents[e].src = Some(id);
        self.ents[e].was = parts.iter().map(|i| (self.pos(*i), self.parts[*i].bonds.len())).collect();
        // 刚摆出来时会轻轻落稳，这一下不算磕碰
        self.ents[e].born = self.ticks;
    }
    /// 带绳子的东西摆好后要垂一会儿才稳：头几秒里记的样子跟着它走
    pub(crate) fn sag(&mut self, e: usize) {
        let x = &self.ents[e];
        if x.src.is_none() || self.ticks > x.born + 240 {
            return;
        }
        for k in 0..x.was.len().min(x.parts.len()) {
            let at = self.pos(self.ents[e].parts[k]);
            let was = &mut self.ents[e].was[k].0;
            if at.distance(*was) < 0.5 {
                *was = at;
            }
        }
    }
    /// 和刚摆好时一样，没有必要记住
    fn pristine(&self, e: usize) -> bool {
        let x = &self.ents[e];
        // 吊着的东西被风吹着晃，不算动过。绷在自己架子上的（风筝）不晃，挪了就是挪了
        let slack = if self.softs.iter().any(|s| s.ent == Some(e) && s.frame.is_none()) { 0.25 } else { 0.06 };
        x.src.is_some()
            && self.untouched_softs(e)
            && x.parts.iter().zip(&x.was).all(|(i, (at, bonds))| {
                let p = &self.parts[*i];
                p.alive
                    && p.ent == e
                    && !self.squashed(*i)
                    && !p.burning
                    && p.char < 0.01
                    && p.hp >= p.hp0 * 0.999
                    && p.bonds.len() == *bonds
                    && (p.mass - p.mass0).abs() < p.mass0 * 0.01
                    && p.mix.as_ref().is_none_or(|m| m.items.len() <= 1 && (m.mass().max(0.001) - p.mass0).abs() < 0.5)
                    && p.power <= 0.0
                    && p.faded == 0.0
                    && self.pos(*i).distance(*at) < slack
            })
    }
    fn home(&self, id: u64) -> Tid {
        if id >> 63 == 1 {
            return ((id >> 32 & 0x7fffffff) as i32 - 4096, (id >> 8 & 0xffffff) as i32 - 4096);
        }
        self.stream.placed.iter().find(|p| p.0 == id).map_or((0, 0), |p| tile_of(p.1.pos[0], p.1.pos[1]))
    }
    /// 把跑到加载范围外的东西收起来
    fn sweep(&mut self) {
        let mut off: Vec<(u64, usize, Tid)> = self.stream.src.iter().map(|(id, e)| (*id, *e, self.home(*id))).collect();
        off.sort_unstable();
        let (mut hs, mut left) = (vec![], Set::default());
        for (id, e, t) in off {
            let near = if id >> 63 == 1 { self.stream.green.contains(&t) } else { self.stream.live.contains(&t) };
            if near {
                continue;
            }
            if self.pristine(e) {
                hs.extend(self.ents[e].parts.iter().map(|i| self.parts[*i].body));
                left.insert(e);
                self.stream.src.remove(&id);
                self.ents[e].src = None;
                self.stream.mark(t);
            } else if !self.stream.live.contains(&t) {
                self.stream.src.remove(&id);
                self.stream.gone.insert(id);
                self.ents[e].src = None;
            }
        }
        // 走出一片林子要收几十棵树，攒在一起收：每收一批都要把关节和绳子过一遍
        if !left.is_empty() {
            hs.dedup();
            self.vanish(&hs);
            self.softs.retain(|s| s.ent.is_none_or(|e| !left.contains(&e)));
        }
        // 没拴着部件的绳和布自己一份
        let owners: Set<usize> = self.softs.iter().filter_map(|s| s.ent).collect();
        for id in self.loose_softs(&owners.into_iter().filter(|e| self.pristine(*e)).collect()) {
            let k = self.softs.iter().position(|s| s.id == id).unwrap();
            let p = self.softs[k].pts[0];
            let t = tile_of(p.x, p.z);
            if !self.stream.live.contains(&t) && !self.stream.bare {
                let nap = self.nap(&[], Some(k));
                self.softs.remove(k);
                self.stream.asleep.entry(t).or_default().push(nap);
                self.stream.mark(t);
            }
        }
        // 剩下的按现在的位置决定去留
        let held = self.held;
        let away: Set<RigidBodyHandle> = self
            .body_parts()
            .filter(|(h, ps)| Some(**h) != held && !ps.is_empty())
            .filter(|(h, _)| self.phys.bodies.get(**h).is_some_and(|b| !self.stream.live.contains(&tile_of(b.translation().x, b.translation().z))))
            .filter(|(_, ps)| !ps.iter().any(|i| self.pristine(self.parts[*i].ent)))
            .map(|(h, _)| *h)
            .collect();
        if away.is_empty() || self.stream.bare {
            return;
        }
        for (t, ids) in self.bundles(&away) {
            let nap = self.nap(&ids, None);
            let mut hs: Vec<RigidBodyHandle> = ids.iter().map(|i| self.parts[*i].body).collect();
            hs.sort_by_key(|h| h.into_raw_parts());
            hs.dedup();
            for i in &ids {
                if let Some(id) = self.ents[self.parts[*i].ent].src.take() {
                    self.stream.src.remove(&id);
                    self.stream.gone.insert(id);
                }
            }
            self.vanish(&hs);
            self.stream.asleep.entry(t).or_default().push(nap);
            self.stream.mark(t);
        }
    }
    fn nap(&mut self, ids: &[usize], loose: Option<usize>) -> Nap {
        let softs: Vec<usize> = self.softs_on(ids).into_iter().chain(loose).collect();
        let sheets = softs.iter().filter_map(|k| self.softs[*k].ghost(self.lib()));
        let ghosts = ids.iter().filter_map(|i| self.ghost(*i)).chain(sheets).collect();
        let hot = ids.iter().any(|i| self.parts[*i].burning || self.ember(*i).is_some());
        let fall = self.fallen(ids).map_or(0, |n| n + 1);
        Nap { blob: store::freeze(self, ids, loose), ghosts, at: self.time, hot, fall }
    }
    fn ghost(&self, i: usize) -> Option<Ghost> {
        let (p, at) = (&self.parts[i], self.pose(i));
        if p.mix.is_some() {
            return None;
        }
        let m = self.lib().get(p.mat);
        let (kind, taper, size) = match &p.geo {
            Geo::Box => (0, 2.0, p.size),
            Geo::Cyl(t) => (1, *t, p.size),
            Geo::Sph => (2, 3.0, p.size),
            g => (0, 2.0, crate::content::geom::half_extents(g, p.size) * 0.8),
        };
        Some(Ghost { pos: at.translation, rot: at.rotation, size: size * p.scale, kind, taper, color: p.color.unwrap_or(m.color), look: m.look as u32, char: p.char, soft: m.soft })
    }
    /// 用铰链连着的刚体算一组，按所在区块分好
    fn bundles(&self, set: &Set<RigidBodyHandle>) -> Vec<(Tid, Vec<usize>)> {
        let mut left: Vec<RigidBodyHandle> = set.iter().copied().collect();
        left.sort_by_key(|h| h.into_raw_parts());
        let mut seen = Set::default();
        let mut out = vec![];
        for h in left {
            if !seen.insert(h) {
                continue;
            }
            let (mut q, mut k) = (vec![h], 0);
            while k < q.len() {
                for j in &self.joints {
                    let (a, b) = (self.parts[j.a].body, self.parts[j.b].body);
                    for (x, y) in [(a, b), (b, a)] {
                        if x == q[k] && Some(y) != self.held && seen.insert(y) {
                            q.push(y);
                        }
                    }
                }
                for s in &self.softs {
                    let on: Vec<RigidBodyHandle> = s.pins.iter().filter_map(|p| p.part).map(|i| self.parts[i].body).collect();
                    if on.contains(&q[k]) {
                        q.extend(on.into_iter().filter(|h| Some(*h) != self.held && seen.insert(*h)));
                    }
                }
                k += 1;
            }
            let at = self.phys.bodies[h].translation();
            let ids: Vec<usize> = q.iter().flat_map(|h| self.parts_of(*h).to_vec()).collect();
            if !ids.is_empty() {
                out.push((tile_of(at.x, at.z), ids));
            }
        }
        out
    }
    /// 变过的地表，窗口里外都算
    fn patches(&self) -> Map<Tid, Arc<Patch>> {
        let mut patches = self.stream.patches.clone();
        // 每块动过哪里各算各的，几个核一起
        let (field, terrain) = (&self.field, &self.stream.terrain);
        let near: Vec<Tid> = field.tiles().collect();
        let now: Vec<Patch> = together(|| near.par_iter().map(|t| field.patch(terrain, *t)).collect());
        for (t, p) in near.into_iter().zip(now) {
            if p.is_empty() {
                patches.remove(&t);
            } else {
                patches.insert(t, Arc::new(p));
            }
        }
        patches
    }
    /// 这个世界和原样差了多少：几处摆放动过、几格地表变过。没人碰的地方应该几乎是 0
    pub fn touched(&self) -> (usize, usize) {
        let moved = self.stream.src.values().filter(|e| !self.pristine(**e)).count();
        (self.stream.gone.len() + moved, self.patches().values().map(|p| p.len()).sum())
    }
    /// 存档用：现在的世界里所有动过的东西，不影响正在运行的世界
    pub(crate) fn snapshot(&mut self) -> Snapshot {
        self.strew(true);
        self.scorch();
        let mut gone = self.stream.gone.clone();
        let mut fresh = Set::default();
        for (id, e) in &self.stream.src {
            if self.pristine(*e) {
                fresh.insert(*e);
            } else {
                gone.insert(*id);
            }
        }
        let set = self.body_parts().filter(|(_, ps)| !ps.is_empty() && !ps.iter().any(|i| fresh.contains(&self.parts[*i].ent))).map(|x| *x.0).collect();
        let mut naps: Vec<_> = self.bundles(&set).into_iter().map(|(t, ids)| (t, self.nap(&ids, None))).collect();
        for id in self.loose_softs(&fresh) {
            let k = self.softs.iter().position(|s| s.id == id).unwrap();
            let p = self.softs[k].pts[0];
            naps.push((tile_of(p.x, p.z), self.nap(&[], Some(k))));
        }
        naps.extend(self.stream.asleep.iter().flat_map(|(t, v)| v.iter().map(|n| (*t, n.clone()))));
        for t in self.stream.blazes.keys().copied().collect::<Vec<_>>() {
            self.embers(t);
        }
        let patches = self.patches();
        // 窗口里的是现在的样子，窗口外的是离开时的样子
        let at = |t: &Tid| self.stream.since.get(t).copied().unwrap_or(self.time);
        let mut patches: Vec<_> = patches.into_iter().map(|(t, p)| (t, at(&t), p)).collect();
        patches.sort_by_key(|p| p.0);
        naps.sort_by(|a, b| a.0.cmp(&b.0));
        (gone, naps, patches)
    }
    pub(crate) fn restore(&mut self, gone: Set<u64>, naps: Vec<(Tid, Nap)>, patches: Vec<(Tid, f64, Arc<Patch>)>) {
        self.stream.gone = gone;
        for (t, nap) in naps {
            self.stream.asleep.entry(t).or_default().push(nap);
            self.stream.mark(t);
        }
        self.stream.faded = patches.iter().map(|p| p.0).collect();
        for (t, at, p) in patches {
            self.kindle(t, &p);
            self.stream.since.insert(t, at);
            self.stream.patches.insert(t, p);
        }
        // 已经摆进窗口的地表重来一遍
        let terrain = self.stream.terrain.clone();
        let list: Vec<Tid> = self.field.tiles().filter(|t| self.stream.patches.contains_key(t)).collect();
        self.seat(&terrain, &list);
        for t in list {
            self.stream.dug.insert(t);
            self.stream.thaw.insert(t);
            for i in self.field.cells(t).collect::<Vec<_>>() {
                let g = self.field.global(i);
                if self.field.holds(i) {
                    self.stream.iced.insert(g);
                } else {
                    self.stream.iced.remove(&g);
                }
            }
        }
        self.freeze_over();
        self.field.id += 1;
    }
    /// 旧存档里小岛上的东西都是现成的，内容里的摆放不再重复
    pub(crate) fn claim(&mut self, r: f32) {
        for (id, p) in &self.stream.placed {
            if p.pos[0].abs().max(p.pos[1].abs()) < r {
                self.stream.gone.insert(*id);
            }
        }
    }
    /// 区块地表的平均样子，远景用：地面、水面、草和焦土
    pub fn faded(&self, t: Tid) -> Vec<(usize, usize, [f32; 4])> {
        let base = self.stream.terrain.tile(t);
        let mut h = base.h.clone();
        let mut soot = vec![0.0; T * T];
        let mut lv: Vec<f32> = (0..T * T).map(|k| (base.h[k], base.water[k].max(base.pool[k]))).map(|(h, d)| if d > 0.0 { h + d } else { h - 0.5 }).collect();
        let mut grass = base.grass.clone();
        for (k, v) in self.stream.patches.get(&t).into_iter().flat_map(|p| p.iter()) {
            let k = *k as usize;
            let d: f32 = v[7..].iter().sum();
            (h[k], grass[k], soot[k], lv[k]) = (v[0], v[3], v[6], if d > 0.05 { v[0] + d } else { v[0] - 0.5 });
        }
        (0..16).map(|i| (i % 4, i / 4)).map(|(x, z)| {
            let k = z * 8 * T + x * 8;
            // 远处的熔岩：焦痕多出一档，见 terrain.rs 的 far_of
            if base.pool[k] > 0.0 && self.stream.terrain.hot(base.kind[k]) {
                return (x, z, [base.h[k] + base.pool[k], base.h[k] + base.pool[k] - 0.5, 0.0, 9.0 / 8.0]);
            }
            (x, z, [h[k], lv[k], grass[k], soot[k]])
        }).collect()
    }
}
/// 远看的样子：树冠并成一个，树干并成一个
fn simple(g: &[Ghost]) -> Vec<Ghost> {
    let mut out = vec![];
    for soft in [true, false] {
        let v: Vec<&Ghost> = g.iter().filter(|x| x.soft == soft).collect();
        let Some(first) = v.first() else { continue };
        let span = |x: &Ghost| aabb(x.pos, x.rot, x.size);
        let (lo, hi) = v.iter().map(|x| span(x)).fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (mid, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        let r = if soft { half.x.max(half.z) } else { first.size.x };
        // 灌木和小石头远了看不见
        if half.max_element() < 0.6 {
            continue;
        }
        out.push(Ghost {
            pos: if soft { mid } else { vec3(first.pos.x, mid.y, first.pos.z) },
            rot: Quat::IDENTITY,
            size: vec3(r, half.y, r) * if first.kind == 2 && soft { 0.88 } else { 1.0 },
            taper: if soft && first.kind == 1 { 0.08 } else { first.taper },
            ..**first
        });
    }
    out
}
