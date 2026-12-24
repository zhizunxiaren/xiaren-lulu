//! 远景：活动窗口以外的地面、水面、树林和建筑。只画不算，离得越远越粗。
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use crate::base::crew::together;
use rayon::prelude::*;
use wgpu::BufferUsages as U;

use crate::base::math::*;
use crate::view::render::{cut, Inst};
use crate::world::sim::Sim;
use crate::world::stream::Ghost;
use crate::world::terrain::{FAR_N, FAR_STEP, TILE};

/// 树林按 64 米一块存放，绕着镜头循环使用 16×16 个位置
const SIDE: i32 = 16;
const BLOCK: f32 = TILE * 4.0;
const CAP: usize = 900;
/// 地面网格每块 16×16 格，外加一圈下垂的裙边遮住接缝
const Q: u32 = 19;
const MAX_NODES: usize = 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Node {
    x: f32,
    z: f32,
    step: f32,
    pad: f32,
}
#[derive(Clone, Default)]
struct Wood {
    key: Option<(i32, i32, bool, u32)>,
    ranges: [Range<u32>; 3],
    lo: f32,
    hi: f32,
}
pub(super) struct Vista {
    pub far: wgpu::Buffer,
    nodes: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
    grove: wgpu::Buffer,
    woods: Vec<Wood>,
    /// 正在画哪个世界，远景更新读到哪条
    world: u32,
    cursor: usize,
    /// 每点的高度范围太细，视锥裁剪用整块的最高点
    tops: Vec<f32>,
}
/// 一块树林：在缓冲里的位置，和包住它的球
#[derive(Clone)]
pub(super) struct Grove {
    pub at: [Range<u32>; 3],
    pub mid: Vec3,
    pub r: f32,
}
pub(super) type Seen = Vec<Grove>;

/// 一块树林里要画的东西：按形状排好，每种形状到哪为止，最低最高在哪
struct Lot {
    inst: Vec<Inst>,
    ends: [u32; 3],
    lo: f32,
    hi: f32,
}
type Key = (i32, i32, bool, u32);
fn grow(sim: &Sim, key: Key) -> Lot {
    let mut g: Vec<Ghost> = vec![];
    for k in 0..16 {
        sim.ghosts((key.0 * 4 + k % 4, key.1 * 4 + k / 4), key.2, &mut g);
    }
    g.truncate(CAP);
    g.sort_by_key(|g| g.kind);
    let ends = [0, 1, 2].map(|k| g.iter().filter(|g| g.kind <= k).count() as u32);
    let (lo, hi) = g.iter().fold((f32::MAX, f32::MIN), |q, g| (q.0.min(g.pos.y), q.1.max(g.pos.y)));
    let inst: Vec<Inst> = g
        .iter()
        .map(|g| {
            let seed = (g.pos.x * 0.37 + g.pos.z * 0.71).rem_euclid(1.0);
            Inst {
                pt: [g.pos.x, g.pos.y, g.pos.z, [2.0, g.taper, 3.0][g.kind as usize]],
                q: g.rot.to_array(),
                sl: [g.size.x, g.size.y, g.size.z, g.look as f32],
                ct: [g.color[0], g.color[1], g.color[2], 18.0],
                st: [0.0, g.char, seed, 0.0],
            }
        })
        .collect();
    Lot { inst, ends, lo, hi }
}

impl Vista {
    pub fn new(dev: &wgpu::Device, queue: &wgpu::Queue) -> Vista {
        let buf = |n: usize, u: U| {
            dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: n as u64, usage: u | U::COPY_DST, mapped_at_creation: false })
        };
        let mut idx: Vec<u32> = vec![];
        for z in 0..Q - 1 {
            for x in 0..Q - 1 {
                let a = z * Q + x;
                idx.extend([a, a + Q, a + 1, a + 1, a + Q, a + Q + 1]);
            }
        }
        let index = buf(idx.len() * 4, U::INDEX);
        queue.write_buffer(&index, 0, bytemuck::cast_slice(&idx));
        Vista {
            far: buf(FAR_N * FAR_N * 16, U::STORAGE),
            nodes: buf(MAX_NODES * 16, U::VERTEX),
            index,
            count: 0,
            grove: buf((SIDE * SIDE) as usize * CAP * 80, U::VERTEX),
            woods: vec![Wood::default(); (SIDE * SIDE) as usize],
            world: 0,
            cursor: 0,
            tops: vec![],
        }
    }
    /// 准备这一帧要画的地块和树林；另外给出附近会投影子的树林，不管看不看得见。sees 判断一个球在不在画面里
    pub fn prepare(&mut self, queue: &wgpu::Queue, sim: &Sim, eye: Vec3, sees: &dyn Fn(Vec3, f32) -> bool) -> (Seen, Seen) {
        self.count = 0;
        if !sim.sea {
            return (vec![], vec![]);
        }
        let fresh = self.world != sim.stream.uid;
        if fresh {
            self.world = sim.stream.uid;
            self.cursor = 0;
            self.woods.fill(Wood::default());
            let w = sim.stream.terrain.wide();
            let k = FAR_N / 16;
            let far: &[u8] = bytemuck::cast_slice(&w.far);
            let piece = far.len() / 64;
            let mut to = queue.write_buffer_with(&self.far, 0, (far.len() as u64).try_into().unwrap()).expect("显存写不进去");
            let to = cut(&mut to, piece);
            // 数据有好几兆，几个核一起抄
            together(|| to.into_par_iter().zip(far.par_chunks(piece)).for_each(|(mut to, from)| to.copy_from_slice(from)));
            self.tops = together(|| (0..k * k)
                .into_par_iter()
                .map(|b| {
                    let row = |z: usize| &w.far[(b / k * 16 + z) * FAR_N + b % k * 16..][..16];
                    (0..16).flat_map(row).map(|f| f[0]).fold(0.0, f32::max)
                })
                .collect());
        }
        self.repaint(queue, sim);
        // ── 地块：近处细、远处粗 ──
        let mut nodes: Vec<Node> = vec![];
        let mut stack = vec![(-4096.0f32, -4096.0f32, 8192.0f32)];
        while let Some((x, z, s)) = stack.pop() {
            let near = vec2(eye.x.clamp(x, x + s), eye.z.clamp(z, z + s)).distance(vec2(eye.x, eye.z));
            let top = self.top(x, z, s);
            let r = vec3(s / 2.0, top / 2.0 + 4.0, s / 2.0).length();
            if !sees(vec3(x + s / 2.0, top / 2.0, z + s / 2.0), r) {
                continue;
            }
            // 世界以外只有海，不用再分
            let out = x >= 1024.0 || z >= 1024.0 || x + s <= -1024.0 || z + s <= -1024.0;
            if s > BLOCK && near < s * 1.3 && !(out && s <= 1024.0) {
                let h = s / 2.0;
                stack.extend([(x, z, h), (x + h, z, h), (x, z + h, h), (x + h, z + h, h)]);
            } else if nodes.len() < MAX_NODES {
                nodes.push(Node { x, z, step: s / 16.0, pad: 0.0 });
            }
        }
        self.count = nodes.len() as u32;
        if !nodes.is_empty() {
            queue.write_buffer(&self.nodes, 0, bytemuck::cast_slice(&nodes));
        }
        // ── 树林 ──
        let c = ((eye.x / BLOCK).floor() as i32, (eye.z / BLOCK).floor() as i32);
        let mut order: Vec<(i32, i32)> =
            (0..SIDE * SIDE).map(|k| (c.0 + k % SIDE - SIDE / 2, c.1 + k / SIDE - SIDE / 2)).collect();
        order.sort_by_key(|b| (b.0 - c.0).pow(2) + (b.1 - c.1).pow(2));
        let mut budget = 5;
        let (mut out, mut near) = (vec![], vec![]);
        let slot_of = |b: (i32, i32)| (b.1.rem_euclid(SIDE) * SIDE + b.0.rem_euclid(SIDE)) as usize;
        let mid_of = |b: (i32, i32)| vec2(b.0 as f32 + 0.5, b.1 as f32 + 0.5) * BLOCK;
        let key_of = |b: (i32, i32)| {
            let far = mid_of(b).distance(vec2(eye.x, eye.z)) > 170.0;
            let rev = (0..16).map(|k| sim.stream.rev.get(&(b.0 * 4 + k % 4, b.1 * 4 + k / 4)).copied().unwrap_or(0)).sum();
            (b.0, b.1, far, rev)
        };
        // 刚换世界时全都要重排，几个核一起
        let ready: Vec<_> = if fresh { together(|| order.par_iter().map(|b| grow(sim, key_of(*b))).collect()) } else { vec![] };
        ready.into_iter().zip(&order).for_each(|(g, b)| self.fill(queue, slot_of(*b), key_of(*b), g));
        for b in order {
            let (slot, mid, key) = (slot_of(b), mid_of(b), key_of(b));
            let rev = key.3;
            let old = self.woods[slot].key;
            if old != Some(key) {
                // 真假交接的那一帧必须立刻换，其余的慢慢来
                let swap = old.is_some_and(|o| (o.0, o.1) == (b.0, b.1) && o.3 != rev);
                if swap || budget > 0 {
                    budget -= (!swap) as usize;
                    self.fill(queue, slot, key, grow(sim, key));
                } else if old.is_some_and(|o| (o.0, o.1) != (b.0, b.1)) {
                    continue;
                }
            }
            let w = &self.woods[slot];
            if w.key.is_none() || w.lo >= w.hi {
                continue;
            }
            let g = Grove {
                at: w.ranges.clone(),
                mid: vec3(mid.x, (w.lo + w.hi) / 2.0, mid.y),
                r: vec3(BLOCK / 2.0, (w.hi - w.lo) / 2.0, BLOCK / 2.0).length() + 3.0,
            };
            if mid.distance(vec2(eye.x, eye.z)) < 190.0 {
                near.push(g.clone());
            }
            if sees(g.mid, g.r) {
                out.push(g);
            }
        }
        (out, near)
    }
    fn top(&self, x: f32, z: f32, s: f32) -> f32 {
        let k = (FAR_N / 16) as i32;
        let f = |v: f32| (v / BLOCK) as i32 + k / 2;
        let (x0, z0, n) = (f(x), f(z), (s / BLOCK) as i32);
        let mut top: f32 = 0.0;
        for z in z0.max(0)..(z0 + n).min(k) {
            for x in x0.max(0)..(x0 + n).min(k) {
                top = top.max(self.tops[(z * k + x) as usize]);
            }
        }
        top
    }
    fn fill(&mut self, queue: &wgpu::Queue, slot: usize, key: Key, g: Lot) {
        let a = (slot * CAP) as u32;
        let ends = g.ends.map(|e| a + e);
        if !g.inst.is_empty() {
            queue.write_buffer(&self.grove, a as u64 * 80, bytemuck::cast_slice(&g.inst));
        }
        self.woods[slot] = Wood { key: Some(key), ranges: [a..ends[0], ends[0]..ends[1], ends[1]..ends[2]], lo: g.lo, hi: g.hi };
    }
    /// 离开时变过的地方，远景也跟着变
    fn repaint(&mut self, queue: &wgpu::Queue, sim: &Sim) {
        let w = sim.stream.terrain.wide();
        for t in &sim.stream.faded[self.cursor.min(sim.stream.faded.len())..] {
            let o = ((t.0 as f32 * TILE / FAR_STEP) as i32 + FAR_N as i32 / 2, (t.1 as f32 * TILE / FAR_STEP) as i32 + FAR_N as i32 / 2);
            for (x, z, [h, lv, grass, soot]) in sim.faded(*t) {
                let (x, z) = (o.0 + x as i32, o.1 + z as i32);
                if x < 0 || z < 0 || x >= FAR_N as i32 || z >= FAR_N as i32 {
                    continue;
                }
                let i = z as usize * FAR_N + x as usize;
                let trees = if soot > 0.4 { 0.0 } else { w.far[i][2].floor() };
                let v = [h, lv, trees + grass.clamp(0.0, 1.0) * 0.99 + (soot * 8.0).round() * 16.0, w.far[i][3]];
                queue.write_buffer(&self.far, i as u64 * 16, bytemuck::cast_slice(&v));
            }
        }
        self.cursor = sim.stream.faded.len();
    }
    pub fn draw_ground(&self, ps: &mut wgpu::RenderPass) {
        if self.count > 0 {
            ps.set_vertex_buffer(0, self.nodes.slice(..));
            ps.set_index_buffer(self.index.slice(..), wgpu::IndexFormat::Uint32);
            ps.draw_indexed(0..(Q - 1) * (Q - 1) * 6, 0, 0..self.count);
        }
    }
    pub fn draw_woods<'a>(&self, ps: &mut wgpu::RenderPass, mesh: &[Range<u32>; 3], seen: impl Iterator<Item = &'a Grove>) {
        ps.set_vertex_buffer(1, self.grove.slice(..));
        for r in seen {
            for (m, r) in mesh.iter().zip(&r.at) {
                if !r.is_empty() {
                    ps.draw_indexed(m.clone(), 0, r.clone());
                }
            }
        }
    }
}
