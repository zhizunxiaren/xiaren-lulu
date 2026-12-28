//! 活动窗口的地表：把变过的格子传给显卡，挑出要画的区块。
use crate::base::crew::together;
use crate::content::matter::Break;
use rayon::prelude::*;

use super::*;
use crate::view::guise;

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
/// 地表分三份放在显存里：高低冷热、液体、地貌
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Dst {
    Land,
    Pool,
    Zone,
}
/// 算好、等着传的一个区块
struct Sent {
    /// 放在显存第几块，是窗口里的第几块
    to: usize,
    b: usize,
    land: bool,
    pool: bool,
    line: Vec<Vec4>,
    zone: Vec<u32>,
    span: Option<(f32, f32, bool)>,
}
/// 一格里几种浆还没混匀：按深浅分成两边，各是什么颜色、第二边占几成、花纹有多清楚，编成三个整数的两倍，
/// 加在颜色上（颜色都不到 2），着色器先拆开再用，见 scene.wgsl 的 duo。even 是混匀了几成
fn swirl(mut mix: Vec<(Vec3, f32)>, even: f32) -> Vec3 {
    let show: f32 = 1.0 - guise::smooth(0.12, 0.64, even);
    let shade = |c: Vec3| c.dot(vec3(0.3, 0.55, 0.15));
    mix.sort_by(|a, b| shade(a.0).total_cmp(&shade(b.0)));
    // 从差得最远的地方分开
    let Some(cut) = (1..mix.len()).max_by(|a, b| {
        let gap = |k: usize| shade(mix[k].0) - shade(mix[k - 1].0);
        gap(*a).total_cmp(&gap(*b))
    }) else { return Vec3::ZERO };
    let side = |v: &[(Vec3, f32)]| (v.iter().map(|x| x.0 * x.1).sum::<Vec3>() / v.iter().map(|x| x.1).sum::<f32>().max(1e-9), v.iter().map(|x| x.1).sum::<f32>());
    let ((one, a), (two, b)) = (side(&mix[..cut]), side(&mix[cut..]));
    let (k, show) = ((b / (a + b).max(1e-9) * 8.0).round().clamp(1.0, 7.0) as u32, (show * 7.0).round() as u32);
    if show == 0 || one.distance(two) < 0.02 {
        return Vec3::ZERO;
    }
    let (one, two) = (guise::dab(one), guise::dab(two));
    vec3((one >> 4) as f32, (k << 7 | show << 4 | one & 15) as f32, two as f32) * 2.0
}
impl Renderer {
    /// 世界每秒只变几十次，画面每秒可能要画一百多次，所以变过的区块分几帧传完：
    /// 脚边的当帧就传，其余的轮流，每帧只传一部分。和上次一样的不传。
    pub(super) fn upload_land(&mut self, sim: &Sim, eye: Vec3) {
        let f = &sim.field;
        let lib = sim.lib();
        let cols: Vec<_> = f.kinds.iter().map(|m| (vec3_of(lib.get(*m).color).powf(1.9), match lib.get(*m) {
            // 化开的奶酪、蜡这些，每格照温度另算
            _ if guise::paste(lib, *m) => 0.0,
            // 1 是烧化的玻璃、金属，2 是烧化的石头：面上结着黑壳
            m if m.freeze < 400.0 || !m.freeze.is_finite() => 0.0,
            m if m.freezes.is_none_or(|k| lib.get(k).brk == Break::Crumble) => 2.0,
            _ => 1.0,
        }, guise::paste(lib, *m).then(|| lib.get(*m)), guise::haze(lib, *m))).collect();
        let basin = self.sort_water(sim);
        // 一个区块：先高低冷热，每格两个，再是液体，每格一个
        let fill = |b: usize, out: &mut [Vec4], zone: &mut [u32]| {
            let (land, pool) = out.split_at_mut(CELLS * 2);
            for r in 0..B {
                let from = (b / NB * B + r) * N + b % NB * B;
                zone[r * B..][..B].copy_from_slice(&f.zone[from..from + B]);
                // 十几种液体，一行里多半一种都没有：先挑出有的
                let mut pools = [(Vec3::ZERO, 0.0); B];
                let (mut heat, mut haze) = ([0.0; B], [0.0; B]);
                // 这一格里有几种浆
                let mut pastes = [0u8; B];
                for ((col, m, paste, murky), l) in cols.iter().zip(&f.liq).filter(|x| !x.1.is_dry()) {
                    let l = &l[from..from + B];
                    if l.iter().any(|d| *d != 0.0) {
                        for (k, d) in l.iter().enumerate().filter(|(_, d)| **d != 0.0) {
                            pools[k].0 += *col * *d;
                            pools[k].1 += *d;
                            haze[k] += *murky * *d;
                            pastes[k] += paste.is_some() as u8;
                            // 浆写成负的，和烧红的分开
                            heat[k] += paste.map_or(*m, |p| -guise::curd(p, f.t[from + k], sim.set_share(from + k))) * *d;
                        }
                    }
                }
                let row = |v: &'_ [f32]| -> [f32; B] { v[from..][..B].try_into().unwrap() };
                let (h, t, ice, grass, soot, damp, fire, arid) = (row(&f.h), row(&f.t), row(&f.ice), row(&f.grass), row(&f.soot), row(&f.damp), row(&f.fire), row(&f.arid));
                for (k, (c, s)) in pools.into_iter().enumerate() {
                    let i = from + k;
                    // 熔岩的壳和水面的冰放在同一个数里
                    let shell = if s > 0.0 && f.molten(i) { f.crust(i) } else { ice[k] };
                    let to = r * B + k;
                    land[to * 2] = vec4(h[k], s, t[k], shell);
                    land[to * 2 + 1] = vec4(grass[k], soot[k], damp[k] - f.parched(arid[k], grass[k]) * (1.0 - damp[k] * 3.0).max(0.0), fire[k]);
                    // 洒在地上的一摊记成一点点负数，着色器另外给它收边
                    let loose = if heat[k] == 0.0 && !basin[i] { -0.02 } else { 0.0 };
                    // 颜色不到 1，多浑写成两倍的整数加在红上，着色器先拆开再用
                    let murk = Vec3::X * 2.0 * (haze[k] / s.max(1e-9)).ceil();
                    let more = if pastes[k] > 1 && murk.x == 0.0 {
                        let mix: Vec<_> = cols.iter().zip(&f.liq).filter(|x| x.0.2.is_some()).map(|(c, l)| (c.0, l.at(i))).filter(|x| x.1 > 0.0).collect();
                        swirl(mix, sim.recipe_at(i).1)
                    } else {
                        murk
                    };
                    pool[to] = if s > 0.0 { (c / s + more).extend(heat[k] / s + loose) } else { Vec4::ZERO };
                }
            }
        };
        let span_of = |b: usize| {
            let (x0, z0) = (b % NB * B, b / NB * B);
            // 多看一格：区块边上的三角形用到隔壁的点
            const WIDE: usize = B + 3;
            let (mut lo, mut hi, mut wet) = ([f32::MAX; WIDE], [f32::MIN; WIDE], [false; WIDE]);
            let (left, right) = (x0.max(1) - 1, (x0 + B + 2).min(N));
            for z in z0.max(1) - 1..(z0 + B + 2).min(N) {
                let row = z * N + left..z * N + right;
                let mut deep = [0.0f32; WIDE];
                for l in f.liq.iter().filter(|l| !l.is_dry()) {
                    deep.iter_mut().zip(&l[row.clone()]).for_each(|(a, d)| *a += d);
                }
                // 一列一列各记各的，最后再合，一条指令能算好几格
                for (((h, d), lo), (hi, wet)) in f.h[row].iter().zip(&deep).zip(&mut lo).zip(hi.iter_mut().zip(&mut wet)) {
                    *lo = if *h < *lo { *h } else { *lo };
                    *hi = if h + d > *hi { h + d } else { *hi };
                    *wet |= *d > 0.0;
                }
            }
            (lo.into_iter().fold(f32::MAX, f32::min), hi.into_iter().fold(f32::MIN, f32::max), wet.contains(&true))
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
            let one = |b: usize| {
                let (x, z) = ((b % NB) as i32 + old.0, (b / NB) as i32 + old.1);
                let had = |v: i32| (0..NB as i32).contains(&v);
                // 原来在边上的区块少看了一格，也重算
                let inner = |v: i32| (1..NB as i32 - 1).contains(&v);
                let k = (z * NB as i32 + x) as usize;
                (all || !had(x) || !had(z) || late[k], if !all && inner(x) && inner(z) { was[k] } else { span_of(b) })
            };
            // 挪一格只要重算边上一两百块，不到半毫秒。这时别的核多半正忙着，叫它们来反而可能等上好几毫秒
            let (late_now, blocks) = if all { together(|| (0..NB * NB).into_par_iter().map(one).unzip()) } else { (0..NB * NB).map(one).unzip() };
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
            return self.upload_all(&fill, &slot);
        }
        // 挪窗口的那一帧，新露出来的已经够多了，别处变过的留到后面几帧
        let count = self.late.iter().filter(|l| **l).count();
        let mut left = if moved { 0 } else { count.div_ceil(6).max(8) };
        let from = self.cursor;
        let mut list = vec![];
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
            list.push((slot(b), b));
        }
        if list.is_empty() {
            return;
        }
        // 显存里挨着的排在一起，好并成一段传
        list.sort_unstable();
        let sent = &self.sent;
        let work = |&(to, b): &(usize, usize)| {
            let (mut line, mut zone) = (vec![Vec4::ZERO; CELLS * 3], vec![0u32; CELLS]);
            fill(b, &mut line, &mut zone);
            let had = &sent[to * CELLS * 3..][..CELLS * 3];
            let (land, pool) = (had[..CELLS * 2] != line[..CELLS * 2], had[CELLS * 2..] != line[CELLS * 2..]);
            // 新露出来的刚才已经算过
            let span = ((land || pool) && !fresh(b)).then(|| span_of(b));
            Sent { to, b, land, pool, line, zone, span }
        };
        // 也自己算，不叫别的核，道理同上。真有很多块要重算时走的是 upload_all
        let done: Vec<Sent> = list.iter().map(work).collect();
        // 每次 write_buffer 都要另开一块内存，几百次加起来好几毫秒。并成一次写进中转的缓冲，画之前再各抄到位
        let mut pack = std::mem::take(&mut self.pack);
        pack.clear();
        let mut put = |kind: Dst, to: usize, d: &[u8]| {
            let (src, dst) = (pack.len() as u64, (to * d.len()) as u64);
            pack.extend_from_slice(d);
            match self.copies.last_mut().filter(|c| c.0 == kind && c.2 + c.3 == dst && c.1 + c.3 == src) {
                Some(c) => c.3 += d.len() as u64,
                None => self.copies.push((kind, src, dst, d.len() as u64)),
            }
        };
        done.iter().filter(|s| s.land).for_each(|s| put(Dst::Land, s.to, bytemuck::cast_slice(&s.line[..CELLS * 2])));
        done.iter().filter(|s| s.pool).for_each(|s| put(Dst::Pool, s.to, bytemuck::cast_slice(&s.line[CELLS * 2..])));
        done.iter().filter(|_| moved).for_each(|s| put(Dst::Zone, s.to, bytemuck::cast_slice(&s.zone)));
        for s in done {
            if s.land || s.pool {
                self.sent[s.to * CELLS * 3..][..CELLS * 3].copy_from_slice(&s.line);
            }
            if let Some(o) = s.span {
                self.blocks[s.b] = o;
            }
        }
        self.pack = pack;
        let pack = &self.pack;
        if pack.is_empty() {
            return;
        }
        if self.relay.as_ref().is_none_or(|r| r.size() < pack.len() as u64) {
            self.relay = Some(self.dev.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (pack.len() as u64).next_power_of_two().max(1 << 20),
                usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        self.queue.write_buffer(self.relay.as_ref().unwrap(), 0, pack);
    }
    /// 哪些格是大水面、哪些是洒出来的一摊。连成多大一片是慢慢变的，半秒看一次；换了的区块重传
    fn sort_water(&mut self, sim: &Sim) -> std::sync::Arc<Vec<bool>> {
        let f = &sim.field;
        let moved = self.seen != (sim.stream.uid, f.id) || self.corner != f.at;
        let due = sim.ticks.saturating_sub(self.basin.1) >= 30 || sim.ticks < self.basin.1;
        if !(moved || due && f.awake.iter().any(|a| *a > 0)) {
            return self.basin.0.clone();
        }
        // 多半只有水这一种，不用另加一遍
        let mut wet = f.liq.iter().filter(|l| !l.is_dry());
        let first: &[f32] = wet.next().map_or(&[], |l| l);
        let mut sum = vec![];
        for l in wet {
            if sum.is_empty() {
                sum = first.to_vec();
            }
            sum.iter_mut().zip(l.iter()).for_each(|(a, d)| *a += d);
        }
        let depth = if sum.is_empty() { first } else { &sum };
        // 窗口挪了，上一次的答案跟着挪过去
        let (dx, dz) = (f.at.0 - self.corner.0, f.at.1 - self.corner.1);
        let old = &self.basin.0;
        let was: Vec<bool> = if (dx, dz) == (0, 0) {
            old.to_vec()
        } else {
            let mut was = vec![false; N * N];
            let n = N as i32;
            let (a, b) = (dx.clamp(0, n) as usize, (n + dx).clamp(0, n) as usize);
            for z in (0..n).filter(|z| a < b && (0..n).contains(&(z + dz))) {
                was[z as usize * N + (a as i32 - dx) as usize..][..b - a].copy_from_slice(&old[(z + dz) as usize * N..][a..b]);
            }
            was
        };
        let now = basin::basins(depth, &was);
        if !moved {
            for (b, late) in self.late.iter_mut().enumerate() {
                let row = |r: usize| (b / NB * B + r) * N + b % NB * B;
                *late |= (0..B).any(|r| now[row(r)..][..B] != was[row(r)..][..B]);
            }
        }
        self.basin = (std::sync::Arc::new(now), sim.ticks);
        self.basin.0.clone()
    }
    /// 把中转缓冲里的地表抄到位，每帧画之前录一次
    pub(super) fn relay(&mut self, enc: &mut wgpu::CommandEncoder) {
        let Some(from) = &self.relay else { return };
        for (kind, src, dst, len) in self.copies.drain(..) {
            let to = match kind {
                Dst::Land => &self.field,
                Dst::Pool => &self.liquid,
                Dst::Zone => &self.zone,
            };
            enc.copy_buffer_to_buffer(from, src, to, dst, len);
        }
    }
    /// 整片地表一次传完：各区块互不相干，几个核一起算，直接写进要传的那块内存，不另抄一遍
    fn upload_all(&mut self, fill: &(dyn Fn(usize, &mut [Vec4], &mut [u32]) + Sync), slot: &dyn Fn(usize) -> usize) {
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
                fill(*b, sent, &mut kind);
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
