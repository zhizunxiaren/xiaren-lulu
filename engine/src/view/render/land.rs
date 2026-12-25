//! 活动窗口的地表：把变过的格子传给显卡，挑出要画的区块。
use crate::base::crew::together;
use rayon::prelude::*;

use super::*;
use crate::world::field::Field;

/// 要传给显卡的一块内存，切成每段 size 字节，好让几个核各写各的
pub(in crate::view) fn cut(v: &mut wgpu::QueueWriteBufferView, size: usize) -> Vec<wgpu::WriteOnly<'_, [u8]>> {
    let mut rest = v.slice(..);
    std::iter::from_fn(|| rest.split_off(..size)).collect()
}

/// 一个区块多少格
const CELLS: usize = B * B;

/// 要画的区块，都是地形格子里的一段
#[derive(Default)]
pub(super) struct Land {
    pub land: Vec<Range<u32>>,
    pub pools: Vec<Range<u32>>,
    /// 会往近处投影子的
    pub close: Vec<Range<u32>>,
}
impl Renderer {
    /// 世界每秒只变几十次，画面每秒可能要画一百多次，所以变过的区块分几帧传完：
    /// 脚边的当帧就传，其余的轮流，每帧只传一部分。和上次一样的不传。
    pub(super) fn upload_land(&mut self, sim: &Sim, eye: Vec3) {
        let f = &sim.field;
        let lib = sim.lib();
        let cols: Vec<_> = f.kinds.iter().map(|m| (vec3_of(lib.get(*m).color).powf(1.9), match lib.get(*m).name.as_str() {
            // 1 是一般的熔化的东西，2 是熔岩：面上结着黑壳
            "lava" => 2.0,
            n if n.starts_with("molten_") => 1.0,
            _ => 0.0,
        })).collect();
        let cell = |i: usize| {
            let (mut c, mut s, mut hot) = (Vec3::ZERO, 0.0, 0.0);
            for ((col, m), l) in cols.iter().zip(&f.liq) {
                let d = l[i];
                if d != 0.0 {
                    c += *col * d;
                    s += d;
                    hot += *m * d;
                }
            }
            // 熔岩的壳和水面的冰放在同一个数里
            let shell = if f.molten(i) { f.crust(i) } else { f.ice[i] };
            let a = [vec4(f.h[i], s, f.t[i], shell), vec4(f.grass[i], f.soot[i], f.damp[i] - f.thirst(i) * (1.0 - f.damp[i] * 3.0).max(0.0), f.fire[i])];
            (a, if s > 0.0 { (c / s).extend(hot / s) } else { Vec4::ZERO })
        };
        let span_of = |b: usize| {
            let (x0, z0) = (b % NB * B, b / NB * B);
            // 多看一格：区块边上的三角形用到隔壁的点
            let mut o = (f32::MAX, f32::MIN, false);
            for z in z0.max(1) - 1..(z0 + B + 2).min(N) {
                for x in x0.max(1) - 1..(x0 + B + 2).min(N) {
                    let (h, d) = (f.h[z * N + x], f.depth(z * N + x));
                    o = (o.0.min(h), o.1.max(h + d), o.2 || d > 0.0);
                }
            }
            o
        };
        // 显存里按世界坐标循环存放：窗口移动时，留下的部分不用重传
        let slot = |b: usize| {
            let r = |v: i32| v.div_euclid(B as i32).rem_euclid(NB as i32) as usize;
            r(f.at.1 + (b / NB * B) as i32) * NB + r(f.at.0 + (b % NB * B) as i32)
        };
        let seen = (sim.stream.uid, f.id);
        let all = self.seen.0 != seen.0;
        let old = ((f.at.0 - self.corner.0) / B as i32, (f.at.1 - self.corner.1) / B as i32);
        let moved = self.seen != seen;
        (self.seen, self.corner) = (seen, f.at);
        if moved {
            // 留下的区块，高度范围和没传完的记号跟着挪
            let was = std::mem::take(&mut self.blocks);
            let late = std::mem::take(&mut self.late);
            let (late_now, blocks): (Vec<bool>, Vec<_>) = together(|| {
                (0..NB * NB)
                    .into_par_iter()
                    .map(|b| {
                        let (x, z) = ((b % NB) as i32 + old.0, (b / NB) as i32 + old.1);
                        let had = |v: i32| (0..NB as i32).contains(&v);
                        // 原来在边上的区块少看了一格，也重算
                        let inner = |v: i32| (1..NB as i32 - 1).contains(&v);
                        let k = (z * NB as i32 + x) as usize;
                        (all || !had(x) || !had(z) || late[k], if !all && inner(x) && inner(z) { was[k] } else { span_of(b) })
                    })
                    .unzip()
            });
            (self.late, self.blocks) = (late_now, blocks);
        }
        // 离上次画隔了好几步（读档、截图），一次传完
        let jump = all || sim.ticks.saturating_sub(self.ticks) > 12;
        self.ticks = sim.ticks;
        for (late, awake) in self.late.iter_mut().zip(&f.awake) {
            *late |= *awake > 0;
        }
        let me = [eye.x, eye.z].map(|v| (v / (B as f32 * CELL)).floor() as i32);
        let near = |b: usize| {
            let (x, z) = ((b % NB) as i32 + f.at.0 / B as i32, (b / NB) as i32 + f.at.1 / B as i32);
            (x - me[0]).abs().max((z - me[1]).abs()) <= 1
        };
        // 新露出来的区块显存里是别处的旧数据，必须马上换掉
        let fresh = |b: usize| {
            let had = |v: usize, d: i32| (0..NB as i32).contains(&(v as i32 + d));
            moved && !(had(b % NB, old.0) && had(b / NB, old.1))
        };
        // 换了世界或走得太远，留不下多少，整片一次写完最快
        let whole = all || moved && (0..NB * NB).filter(|b| fresh(*b)).count() > NB * NB / 2;
        if whole {
            return self.upload_all(f, &cell, &slot);
        }
        let (mut line, mut zone) = ([Vec4::ZERO; CELLS * 3], [0u32; CELLS]);
        let mut left = self.late.iter().filter(|l| **l).count().div_ceil(6).max(8);
        let from = self.cursor;
        for k in 0..NB * NB {
            let b = (from + k) % (NB * NB);
            if !self.late[b] {
                continue;
            }
            if !(jump || fresh(b) || near(b)) {
                if left == 0 {
                    continue;
                }
                left -= 1;
                self.cursor = b + 1;
            }
            self.late[b] = false;
            let (x0, z0) = (b % NB * B, b / NB * B);
            for k in 0..CELLS {
                let (q, l) = cell((z0 + k / B) * N + x0 + k % B);
                (line[k * 2], line[k * 2 + 1], line[CELLS * 2 + k]) = (q[0], q[1], l);
                zone[k] = f.zone[(z0 + k / B) * N + x0 + k % B];
            }
            let to = slot(b);
            let had = &mut self.sent[to * CELLS * 3..][..CELLS * 3];
            let (a, c) = (had[..CELLS * 2] != line[..CELLS * 2], had[CELLS * 2..] != line[CELLS * 2..]);
            if a || c {
                had.copy_from_slice(&line);
                if !moved {
                    self.blocks[b] = span_of(b);
                }
            }
            let at = (to * CELLS) as u64;
            if a {
                self.queue.write_buffer(&self.field, at * 32, bytemuck::cast_slice(&line[..CELLS * 2]));
            }
            if c {
                self.queue.write_buffer(&self.liquid, at * 16, bytemuck::cast_slice(&line[CELLS * 2..]));
            }
            if moved {
                self.queue.write_buffer(&self.zone, at * 4, bytemuck::cast_slice(&zone));
            }
        }
    }
    /// 整片地表一次传完：各区块互不相干，几个核一起算，直接写进要传的那块内存，不另抄一遍
    fn upload_all(&mut self, f: &Field, cell: &(dyn Fn(usize) -> ([Vec4; 2], Vec4) + Sync), slot: &dyn Fn(usize) -> usize) {
        self.late.fill(false);
        let mut from = vec![0; NB * NB];
        (0..NB * NB).for_each(|b| from[slot(b)] = b);
        let q = &self.queue;
        let room = |b: &wgpu::Buffer, size: usize| q.write_buffer_with(b, 0, ((N * N * size) as u64).try_into().unwrap()).expect("显存写不进去");
        let (mut land, mut pool, mut zone) = (room(&self.field, 32), room(&self.liquid, 16), room(&self.zone, 4));
        let sent = &mut self.sent;
        let (land, pool, zone) = (cut(&mut land, CELLS * 32), cut(&mut pool, CELLS * 16), cut(&mut zone, CELLS * 4));
        together(|| {
            let out = land.into_par_iter().zip(pool).zip(zone);
            out.zip(sent.par_chunks_mut(CELLS * 3)).zip(&from).for_each(|((((mut land, mut pool), mut zone), sent), b)| {
                let mut kind = [0u32; CELLS];
                for k in 0..CELLS {
                    let i = (b / NB * B + k / B) * N + b % NB * B + k % B;
                    let (q, l) = cell(i);
                    (sent[k * 2], sent[k * 2 + 1], sent[CELLS * 2 + k], kind[k]) = (q[0], q[1], l, f.zone[i]);
                }
                land.copy_from_slice(bytemuck::cast_slice(&sent[..CELLS * 2]));
                pool.copy_from_slice(bytemuck::cast_slice(&sent[CELLS * 2..]));
                zone.copy_from_slice(bytemuck::cast_slice(&kind));
            });
        });
    }
    pub(super) fn pick_land(&self, sim: &Sim, f: &Frame) -> Land {
        let mut o = Land::default();
        for (b, (lo, hi, wet)) in self.blocks.iter().enumerate() {
            let (x, z) = (b % NB, b / NB);
            // 没有远景的场地，边缘的点会被拉到地平线，所以总是画
            let edge = !sim.sea && (x == 0 || z == 0 || (x + 1) * B >= N - 1 || (z + 1) * B >= N - 1);
            let side = B as f32 * CELL;
            let c = vec3((x as f32 + 0.5) * side + f.org.x, (lo + hi) / 2.0, (z as f32 + 0.5) * side + f.org.y);
            let span = vec3(side / 2.0, (hi - lo) / 2.0, side / 2.0).length();
            if f.casts(c, span) {
                o.close.push((b * B * B * 6) as u32..((b + 1) * B * B * 6) as u32);
            }
            if !edge && !f.sees(c, span + 0.5) {
                continue;
            }
            let r = (b * B * B * 6) as u32..((b + 1) * B * B * 6) as u32;
            // 地面从近到远一块一块画，山后面的不用上色；水面连成一段
            o.land.push(r.clone());
            if *wet {
                match o.pools.last_mut() {
                    Some(q) if q.end == r.start => q.end = r.end,
                    _ => o.pools.push(r),
                }
            }
        }
        let far = |r: &Range<u32>| {
            let b = r.start as usize / (B * B * 6);
            let mid = f.org + vec2((b % NB) as f32 + 0.5, (b / NB) as f32 + 0.5) * (B as f32 * CELL);
            (mid.distance(vec2(f.eye.x, f.eye.z)) * 8.0) as u32
        };
        o.land.sort_by_cached_key(far);
        o
    }
}
