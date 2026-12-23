//! 活动窗口的地表：把变过的格子传给显卡，挑出要画的区块。
use super::*;

/// 要画的区块，都是地形格子里的一段
#[derive(Default)]
pub(super) struct Land {
    pub land: Vec<Range<u32>>,
    pub pools: Vec<Range<u32>>,
    /// 会往近处投影子的
    pub close: Vec<Range<u32>>,
}
impl Renderer {
    pub(super) fn upload_land(&mut self, sim: &Sim) {
        let f = &sim.field;
        let lib = sim.lib();
        let cols: Vec<_> = f.kinds.iter().map(|m| (vec3_of(lib.get(*m).color).powf(1.9), lib.get(*m).name == "molten_iron")).collect();
        let cell = |i: usize| {
            let a = [vec4(f.h[i], f.depth(i), f.t[i], f.ice[i]), vec4(f.grass[i], f.soot[i], f.damp[i], f.fire[i])];
            let (mut c, mut s, mut hot) = (Vec3::ZERO, 0.0, 0.0);
            for (k, (col, m)) in cols.iter().enumerate() {
                let d = f.liq[k][i];
                c += *col * d;
                s += d;
                hot += if *m { d } else { 0.0 };
            }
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
        let slot = |x: usize, z: usize| {
            let r = |v: i32| v.rem_euclid(N as i32) as usize;
            r(f.at.1 + z as i32) * N + r(f.at.0 + x as i32)
        };
        let seen = (sim.stream.uid, f.id);
        let all = self.seen.0 != seen.0;
        let old = ((f.at.0 - self.corner.0) / B as i32, (f.at.1 - self.corner.1) / B as i32);
        let moved = self.seen != seen;
        (self.seen, self.corner) = (seen, f.at);
        if moved {
            self.blocks = (0..NB * NB).map(span_of).collect();
        }
        let stale = |x: usize, z: usize| {
            let had = |v: usize, d: i32| (0..NB as i32).contains(&(v as i32 + d));
            all || f.awake[z * NB + x] > 0 || moved && !(had(x, old.0) && had(z, old.1))
        };
        // 只传有变化的区块，相邻的合成一段；跨过缓冲边界时断开
        for z in 0..NB {
            let mut x = 0;
            while x < NB {
                if !stale(x, z) {
                    x += 1;
                    continue;
                }
                let from = x;
                while x < NB && stale(x, z) && (x == from || slot(x * B, z * B) > slot(from * B, z * B)) {
                    self.blocks[z * NB + x] = span_of(z * NB + x);
                    x += 1;
                }
                for row in z * B..(z + 1) * B {
                    let (a, b) = (row * N + from * B, row * N + x * B);
                    let (mut fd, mut ld) = (Vec::with_capacity((b - a) * 2), Vec::with_capacity(b - a));
                    for i in a..b {
                        let (q, l) = cell(i);
                        fd.extend(q);
                        ld.push(l);
                    }
                    let to = slot(from * B, row) as u64;
                    self.queue.write_buffer(&self.field, to * 32, bytemuck::cast_slice(&fd));
                    self.queue.write_buffer(&self.liquid, to * 16, bytemuck::cast_slice(&ld));
                    if moved {
                        self.queue.write_buffer(&self.zone, to * 4, bytemuck::cast_slice(&f.zone[a..b]));
                    }
                }
            }
        }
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
