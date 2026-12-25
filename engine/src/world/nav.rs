//! 寻路：直接在活的世界上找路。能站的地方由地形、冰面和物体的顶面现场探测，
//! 桥断了、水冻住了、墙塌了，下一次找路就会用上。大的搜索分摊到多帧。
use std::collections::BinaryHeap;

use rapier3d::parry::shape::Capsule;
use rapier3d::prelude::*;

use crate::world::field::*;
use crate::base::math::*;
use crate::world::sim::*;

const BLOCK: f32 = -1e6;
/// 一步能迈上去的高度
const STEP: f32 = 0.42;
/// 水深超过它就走不过去
const WADE: f32 = 0.55;
/// 记录变化的区块边长（格）
const M: usize = 8;
const NM: usize = N.div_ceil(M);

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub ok: bool,
    pub pts: Vec<Vec3>,
}
struct Node(f32, u32);
impl PartialEq for Node {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}
impl Eq for Node {}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}
/// 一次搜索先备好记多少格的地方。边找边扩的话，满了要全部搬一次家，那一步就慢
const ROOM: usize = 50000;
/// 一次可以分多帧完成的搜索
pub struct Search {
    from: u32,
    goal: Vec2,
    r: f32,
    open: BinaryHeap<Node>,
    seen: std::collections::HashMap<u32, (f32, u32)>,
    /// 找到以后一格一格的路，正在拉直；理到第几格，理好的拐点
    way: Vec<u32>,
    bend: usize,
    pts: Vec<Vec3>,
    /// 只问通不通，不要路线
    pub bare: bool,
    pub done: Option<Route>,
}
pub struct Nav {
    /// 和地表窗口对齐
    at: (i32, i32),
    /// 每格可站立的高度，BLOCK 表示不可走
    y: Vec<f32>,
    stamp: Vec<u32>,
    moved: Vec<u32>,
    /// 格子与右边、下边邻格之间有没有细的东西挡着
    wall: [Vec<(u32, bool)>; 2],
    /// 着火或滚烫，要绕开的格子
    hot: std::collections::HashSet<u32>,
    pub fires: Vec<Vec3>,
    /// 到现在一共实地探了多少次：格子能不能站、两格之间有没有东西挡着
    pub probes: usize,
    /// 窗口挪动以后，到这一刻为止探到的都不能留
    fresh: u32,
}
impl Nav {
    pub fn new() -> Nav {
        Nav { at: (0, 0), y: vec![BLOCK; N * N], stamp: vec![0; N * N], moved: vec![1; NM * NM], wall: [vec![(0, false); N * N], vec![(0, false); N * N]], hot: Default::default(), fires: vec![], probes: 0, fresh: 0 }
    }
    /// 窗口移动后，记下的格子全部作废。tick 以前探到的也不算：刚铺好的地面，碰撞查询要过几步才认得
    pub fn reset(&mut self, at: (i32, i32), tick: u32) {
        self.at = at;
        self.stamp.fill(0);
        self.moved.fill(tick);
        self.fresh = tick;
        self.wall.iter_mut().for_each(|w| w.fill((0, false)));
        self.hot.clear();
    }
    /// 这一带有东西动过，旧的探测结果作废
    pub fn touch(&mut self, a: Vec3, b: Vec3, tick: u32) {
        let f = |v: f32, o: i32| ((v / CELL - o as f32).clamp(0.0, (N - 1) as f32) as usize) / M;
        for z in f(a.z - 0.4, self.at.1)..=f(b.z + 0.4, self.at.1) {
            for x in f(a.x - 0.4, self.at.0)..=f(b.x + 0.4, self.at.0) {
                let m = &mut self.moved[z * NM + x];
                *m = tick.max(*m);
            }
        }
    }
}

impl Sim {
    /// 刚添上、拆掉的东西记到哪一刻：碰撞查询要等下一步才跟上，那之前探到的都不算
    pub(crate) fn settled(&self) -> u32 {
        self.ticks as u32 + 4
    }
    fn tick32(&self) -> u32 {
        self.ticks as u32 + 2
    }
    /// 记录移动中的物体和火
    pub fn nav_watch(&mut self) {
        let t = self.tick32();
        let mut boxes = vec![];
        for (_, b) in self.phys.active_bodies() {
            if b.linvel().length() + b.angvel().length() < 0.03 {
                continue;
            }
            for c in b.colliders() {
                let a = self.phys.colliders[*c].compute_aabb();
                boxes.push((a.mins, a.maxs));
            }
        }
        for (a, b) in boxes {
            self.nav.touch(a, b, t);
        }
        self.nav.hot.clear();
        self.nav.fires.clear();
        for i in 0..self.parts.len() {
            let p = &self.parts[i];
            if p.alive && (p.burning || p.t > 250.0) && p.mix.is_none() {
                let q = self.pos(i);
                if self.nav.fires.iter().all(|f| f.distance(q) > 0.8) {
                    self.nav.fires.push(q);
                }
            }
        }
        let fires: Vec<Vec3> = self
            .field
            .live()
            .into_iter()
            .filter(|i| self.field.fire[*i] > 0.0)
            .map(|i| vec3(self.field.pos(i).x, self.field.h[i], self.field.pos(i).y))
            .collect();
        for f in fires {
            if self.nav.fires.iter().all(|g| g.distance(f) > 0.8) {
                self.nav.fires.push(f);
            }
        }
        for f in &self.nav.fires {
            for i in self.field.around(vec2(f.x, f.z), 1.1) {
                self.nav.hot.insert(i as u32);
            }
        }
    }
    /// 某格能不能站人，站在多高
    pub fn stand(&mut self, i: usize) -> Option<f32> {
        let m = i / N / M * NM + i % N / M;
        if self.nav.stamp[i] <= self.nav.moved[m] {
            let y = self.probe(i);
            self.nav.y[i] = y.unwrap_or(BLOCK);
            // 第一步之前碰撞查询还没建好，那时的结果不留
            self.nav.stamp[i] = if self.ticks == 0 { 0 } else { self.tick32() + 1 };
            self.nav.probes += 1;
        }
        (self.nav.y[i] > BLOCK).then_some(self.nav.y[i])
    }
    /// 认路时算数的东西。人手里抱着的不算：既不能当桥，也不挡路
    fn footing(&self, with: u32) -> QueryFilter<'static> {
        QueryFilter { exclude_rigid_body: self.held, ..QueryFilter::default().groups(groups(u32::MAX, with)) }
    }
    fn probe(&self, i: usize) -> Option<f32> {
        let p = self.field.pos(i);
        let y = self.probe_at(i, p);
        // 水边的木板和树干可能比格子窄，往旁边再看几处
        if y.is_none() && self.field.h[i] < 1.4 {
            return [vec2(0.2, 0.0), vec2(-0.2, 0.0), vec2(0.0, 0.2), vec2(0.0, -0.2)].into_iter().find_map(|o| self.probe_at(i, p + o));
        }
        y
    }
    fn probe_at(&self, i: usize, p: Vec2) -> Option<f32> {
        if p.x.abs().max(p.y.abs()) > self.field.bound - 1.5 {
            return None;
        }
        let (g, d) = (self.field.h[i], self.field.depth(i));
        // 以铺好的冰面（或者熔岩上的壳）为准。冰厚在界线上来回时，看厚度会和冰面对不上，记下来的就一直是错的
        let ice = self.stream.iced.contains(&self.field.global(i));
        if self.field.molten(i) && !ice && !self.field.baked(i) {
            return None;
        }
        let level = g + d;
        let f = self.footing(G_TERRAIN | G_SOLID);
        let top = g.max(level) + 2.05;
        // 开阔的深水不用探测
        let floor = if ice { level } else { g };
        let (h, hit) = self.phys.cast_ray_and_get_normal(&Ray::new(vec3(p.x, top, p.y), Vec3::NEG_Y), top - floor + 0.5, true, f)?;
        if hit.time_of_impact < 0.05 {
            return None;
        }
        let y = top - hit.time_of_impact;
        if !ice && y < level - WADE {
            return None;
        }
        let c = &self.phys.colliders[h];
        if c.user_data < NOT_PART {
            // 晃动中的东西不能当路
            let b = &self.phys.bodies[self.parts[c.user_data as usize].body];
            // 矮的碎石可以跨过去，高的要有平顶才行
            if hit.normal.y < if y - floor < STEP { 0.2 } else { 0.75 } || b.is_dynamic() && b.linvel().length() > 0.5 {
                return None;
            }
        } else if hit.normal.y < 0.62 {
            return None;
        }
        let pose = Pose::from_translation(vec3(p.x, y + 1.0, p.y));
        let body = Capsule::new_y(0.40, 0.20);
        let f = self.footing(G_SOLID);
        let free = self.phys.intersect_shape(pose, &body, f).next().is_none();
        free.then_some(y)
    }
    /// 两个上下左右相邻的格子之间能不能走过去；栅栏比格子细，要在中间再探一次
    fn open(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (a.min(b), a.max(b));
        let (Some(ya), Some(yb)) = (self.stand(a), self.stand(b)) else { return false };
        if (ya - yb).abs() > STEP {
            return false;
        }
        let k = (b - a != 1) as usize;
        let block = |i: usize| i / N / M * NM + i % N / M;
        let moved = self.nav.moved[block(a)].max(self.nav.moved[block(b)]);
        if self.nav.wall[k][a].0 <= moved {
            let p = (self.field.pos(a) + self.field.pos(b)) * 0.5;
            let pose = Pose::from_translation(vec3(p.x, ya.max(yb) + 1.0, p.y));
            let f = self.footing(G_SOLID);
            self.nav.probes += 1;
            let shut = self.phys.intersect_shape(pose, &Capsule::new_y(0.40, 0.20), f).next().is_some();
            self.nav.wall[k][a] = (if self.ticks == 0 { 0 } else { self.tick32() + 1 }, shut);
        }
        !self.nav.wall[k][a].1
    }
    /// 相邻格子（含斜向）之间能不能走
    fn link(&mut self, a: usize, b: usize) -> bool {
        let (xa, za, xb, zb) = (a % N, a / N, b % N, b / N);
        if a == b {
            return true;
        }
        if xa == xb || za == zb {
            return self.open(a, b);
        }
        // 斜着走时两侧都要通，免得擦墙角
        let (c, d) = (za * N + xb, zb * N + xa);
        self.open(a, c) && self.open(c, b) && self.open(a, d) && self.open(d, b)
    }
    pub fn seek(&mut self, from: Vec3, goal: Vec2, r: f32) -> Search {
        let mut s = Search { from: u32::MAX, goal, r, open: BinaryHeap::new(), seen: std::collections::HashMap::with_capacity(ROOM), way: vec![], bend: 0, pts: vec![], bare: false, done: None };
        // 起点附近找一个能站的格子
        let a = vec2(from.x, from.z);
        let mut near = self.field.around(a, 1.8);
        near.sort_by(|x, y| self.field.pos(*x).distance(a).total_cmp(&self.field.pos(*y).distance(a)));
        let start = near.into_iter().find(|i| self.stand(*i).is_some_and(|y| (y - from.y).abs() < 1.2));
        match start {
            Some(i) => {
                let g = self.field.global(i);
                s.from = g;
                s.seen.insert(g, (0.0, g));
                s.open.push(Node(self.field.pos(i).distance(goal), g));
            }
            None => s.done = Some(Route::default()),
        }
        s
    }
    /// 推进搜索。展开一个格子、实地探一次各算一份工，做满 work 份就留到下一步。
    /// 窗口刚挪动的几步里探到的都留不住，同一格要探上百遍，这几步先不找
    pub fn advance(&mut self, s: &mut Search, work: usize) {
        if self.ticks > 0 && self.tick32() < self.nav.fresh {
            return;
        }
        self.search(s, work);
    }
    fn search(&mut self, s: &mut Search, work: usize) {
        let start = self.nav.probes;
        let mut spent = 0;
        for n in 0.. {
            if s.done.is_some() || spent + n + (self.nav.probes - start) >= work {
                return;
            }
            if !s.way.is_empty() {
                let was = self.nav.probes;
                spent += self.straighten(s) - (self.nav.probes - was);
                continue;
            }
            let Some(Node(f, id)) = s.open.pop() else {
                s.done = Some(Route::default());
                return;
            };
            let (g, _) = s.seen[&id];
            // 搜索途中窗口可能挪走了
            let Some(i) = self.field.local(id) else { continue };
            let p = self.field.pos(i);
            if f > g + p.distance(s.goal) * 1.001 + 0.01 {
                continue;
            }
            if p.distance(s.goal) <= s.r {
                // 理路线也要实地探，探得太多就留到下一步接着理：探过的都记着，不会白探
                let most = self.nav.probes.saturating_add(work.max(100));
                match self.trace(s, id, most) {
                    Some(way) if way.is_empty() => s.done = Some(Route::default()),
                    Some(_) if s.bare => s.done = Some(Route { ok: true, pts: vec![] }),
                    Some(way) => s.way = way,
                    None => {
                        s.open.push(Node(f, id));
                        return;
                    }
                }
                continue;
            }
            let Some(y) = self.stand(i) else { continue };
            let (x, z) = (i % N, i / N);
            for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                if nx < 1 || nz < 1 || nx >= N as i32 - 1 || nz >= N as i32 - 1 {
                    continue;
                }
                let j = nz as usize * N + nx as usize;
                let Some(yj) = self.stand(j) else { continue };
                if (yj - y).abs() > STEP || !self.link(i, j) {
                    continue;
                }
                let l = CELL * if dx != 0 && dz != 0 { 1.414 } else { 1.0 };
                let mut c = l * (1.0 + 0.5 * self.field.grass[j]) + (yj - y).abs() * 1.5 + self.field.depth(j).min(1.0) * 1.0;
                if self.nav.hot.contains(&(j as u32)) {
                    c += 25.0;
                }
                let ng = g + c;
                let to = self.field.global(j);
                if s.seen.get(&to).is_none_or(|o| ng < o.0 - 1e-4) {
                    s.seen.insert(to, (ng, id));
                    s.open.push(Node(ng + self.field.pos(j).distance(s.goal), to));
                }
            }
        }
    }
    /// 从终点倒着理出一格一格的路。总共探到 most 次还没理完就是 None，走不通是空的
    fn trace(&mut self, s: &Search, mut i: u32, most: usize) -> Option<Vec<u32>> {
        let mut way = vec![i];
        while i != s.from {
            i = s.seen[&i].1;
            way.push(i);
        }
        way.reverse();
        // 找了好几步才找到，途中冰可能化了、板可能掉了，走不通就不算
        for w in way.windows(2) {
            let (Some(a), Some(b)) = (self.field.local(w[0]), self.field.local(w[1])) else { return Some(vec![]) };
            if !matches!((self.stand(a), self.stand(b)), (Some(a), Some(b)) if (a - b).abs() <= STEP) {
                return Some(vec![]);
            }
            if self.nav.probes >= most {
                return None;
            }
        }
        Some(way)
    }
    /// 拉直：能直接走到的中间点都去掉。一次理一个拐点，返回花了多少工
    fn straighten(&mut self, s: &mut Search) -> usize {
        let start = self.nav.probes;
        let mut looked = 0;
        let (way, k) = (&s.way, s.bend);
        let mut j = (k + 14).min(way.len() - 1);
        while j > k + 1 {
            let (a, b) = (self.field.local(way[k]), self.field.local(way[j]));
            looked += 1 + (j - k) / 2;
            if a.zip(b).is_some_and(|(a, b)| self.clear_walk(a, b)) {
                break;
            }
            j -= 1;
        }
        let last = j + 1 >= way.len();
        match self.field.local(way[j]).and_then(|c| Some((c, self.stand(c)?))) {
            Some((c, y)) => {
                let p = self.field.pos(c);
                s.pts.push(vec3(p.x, y, p.y));
                s.bend = j;
                if last {
                    s.done = Some(Route { ok: true, pts: std::mem::take(&mut s.pts) });
                }
            }
            // 理到一半路断了
            None => s.done = Some(Route::default()),
        }
        looked + self.nav.probes - start
    }
    fn clear_walk(&mut self, a: usize, b: usize) -> bool {
        let (p, q) = (self.field.pos(a), self.field.pos(b));
        let n = (p.distance(q) / 0.25).ceil() as usize;
        let side = (q - p).perp().normalize_or_zero() * 0.22;
        for o in [side, -side] {
            let mut last = None;
            for k in 0..=n {
                let r = p.lerp(q, k as f32 / n.max(1) as f32) + o;
                let Some(c) = self.field.cell(r.x, r.y) else { return false };
                if self.stand(c).is_none() || self.nav.hot.contains(&(c as u32)) || last.is_some_and(|l| !self.link(l, c)) {
                    return false;
                }
                last = Some(c);
            }
        }
        true
    }
    /// 这一格现在是否烫脚
    pub fn too_hot(&self, p: Vec3) -> bool {
        self.field.cell(p.x, p.z).is_some_and(|c| self.nav.hot.contains(&(c as u32)))
    }
    /// 一次找完（测试用）
    pub fn path(&mut self, from: Vec3, goal: Vec2, r: f32) -> Route {
        let mut s = self.seek(from, goal, r);
        self.search(&mut s, usize::MAX);
        s.done.unwrap()
    }
}
