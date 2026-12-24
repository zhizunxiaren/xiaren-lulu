//! 浇铸：烧化的铁和玻璃聚在低处，凉下来凝成那个坑的形状。
use super::*;
use crate::base::table::Set;
use crate::content::geom::Shape as Geo;
use crate::world::lump::Lump;
use rapier3d::prelude::Pose;
use std::sync::Arc;

/// 平均不到这么深（米）的一层不成形，还是凝成零散的小块
const THIN: f32 = 0.006;
/// 不到这么多（立方米，约两公斤铁）的一小滴也不成形，不用去量坑
const DROP: f32 = 3e-4;
/// 每格采几个点量坑的形状，一件最长分几小格
const FINE: usize = 12;
const MOST: usize = 14;

impl Sim {
    /// 第 i 格的 m 号液体凉到凝固了：连着的一片一起凝。已经处理好了（成了形，或者整片还烫着）返回真。
    /// hot 记着这一轮看过、还烫着的格子，同一片不用重看
    pub(super) fn cast(&mut self, m: usize, i: usize, hot: &mut Set<(usize, usize)>) -> bool {
        if hot.contains(&(m, i)) {
            return true;
        }
        let pg = self.pg.clone();
        let l = pg.lib.get(self.field.kinds[m]);
        let Some(solid) = l.freezes else { return false };
        let mut pool = vec![i];
        let mut seen = Set::from_iter([i]);
        let mut k = 0;
        while k < pool.len() && pool.len() < 400 {
            let c = pool[k];
            k += 1;
            for n in [c.wrapping_sub(1), c + 1, c.wrapping_sub(N), c + N] {
                if n < N * N && self.field.liq[m][n] > 0.0 && seen.insert(n) {
                    pool.push(n);
                }
            }
        }
        let vol: f32 = pool.iter().map(|c| self.field.liq[m][*c] * AREA).sum();
        let t = pool.iter().map(|c| self.field.t[*c] * self.field.liq[m][*c]).sum::<f32>() * AREA / vol;
        // 薄薄的边先凉，中间还是烫的：整片平均凉到了才一起凝
        if t >= l.freeze {
            hot.extend(pool.into_iter().map(|c| (m, c)));
            return true;
        }
        if vol < DROP {
            return false;
        }
        let (lo, hi) = pool.iter().map(|c| self.field.pos(*c)).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        let (lo, hi) = (lo - CELL, hi + CELL);
        // 坑底细细量一遍
        let step = CELL / FINE as f32;
        let (nx, nz) = (((hi.x - lo.x) / step).round() as usize, ((hi.y - lo.y) / step).round() as usize);
        let spot = |k: usize| lo + (vec2((k % nx) as f32, (k / nx) as f32) + 0.5) * step;
        let floor: Vec<f32> = (0..nx * nz).map(|k| spot(k)).map(|p| self.field.ground(p.x, p.y)).collect();
        let (base, top) = floor.iter().fold((f32::MAX, f32::MIN), |a, y| (a.0.min(*y), a.1.max(*y)));
        let holds = |y: f32| floor.iter().map(|f| (y - f).max(0.0)).sum::<f32>() * step * step;
        let (mut a, mut b) = (base, top + vol / ((hi.x - lo.x) * (hi.y - lo.y)));
        for _ in 0..30 {
            let y = (a + b) / 2.0;
            if holds(y) < vol { a = y } else { b = y }
        }
        let y = b;
        let wet: Vec<usize> = (0..floor.len()).filter(|k| floor[*k] < y).collect();
        if wet.is_empty() || vol / (wet.len() as f32 * step * step) < THIN {
            return false;
        }
        let (p0, p1) = wet.iter().map(|k| spot(*k)).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        let (p0, p1) = (p0 - step / 2.0, p1 + step / 2.0);
        let size = vec3(p1.x - p0.x, y - base, p1.y - p0.y);
        let grain = size.max_element() / MOST as f32;
        let n = size.to_array().map(|s| ((s / grain).ceil() as usize).clamp(4, MOST));
        let cell = size / vec3(n[0] as f32, n[1] as f32, n[2] as f32);
        let org = vec3(p0.x, base, p0.y);
        let mut fill = vec![0.0f32; n[0] * n[1] * n[2]];
        for x in 0..n[0] {
            for z in 0..n[2] {
                for s in 0..9 {
                    let q = p0 + (vec2(x as f32, z as f32) + (vec2((s % 3) as f32, (s / 3) as f32) + 0.5) / 3.0) * vec2(cell.x, cell.z);
                    let g = self.field.ground(q.x, q.y);
                    for (h, f) in (0..n[1]).map(|h| (h, base + h as f32 * cell.y)) {
                        fill[(z * n[1] + h) * n[0] + x] += ((f + cell.y - g.max(f)) / cell.y).clamp(0.0, 1.0) / 9.0;
                    }
                }
            }
        }
        let mid = org + size / 2.0;
        let mut lump = Lump { n, cell, org: org - mid, fill, trim: 1.0, ..Default::default() };
        let heart = lump.heart();
        lump.org -= heart;
        let skin = lump.skin();
        if skin.verts.is_empty() {
            return false;
        }
        let kg = vol * l.density;
        for c in &pool {
            self.field.liq[m][*c] = 0.0;
            self.field.wake(*c);
        }
        let at = mid + heart + Vec3::Y * 0.004;
        let area = lump.area();
        let id = self.spawn_piece(solid, Geo::Hull(Arc::new(skin)), Vec3::ONE, Pose::from_translation(at), kg, Vec3::ZERO, t.min(1200.0));
        let p = &mut self.parts[id];
        (p.lump, p.vol, p.area) = (Some(Box::new(lump)), kg / pg.lib.get(solid).density, area);
        self.collider(id);
        self.event("cast");
        true
    }
}
