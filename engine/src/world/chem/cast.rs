//! 浇铸：化开的东西凉下来凝住。聚在坑里的凝成坑的形状，摊在平地上的凝成一张；铁水、玻璃液、奶酪、蜡都一样。
use super::blend::{gather, kindred};
use super::*;
use crate::content::blend::Share;
use crate::base::table::{Map, Set};
use crate::content::geom::Shape as Geo;
use crate::world::lump::Lump;
use rapier3d::prelude::Pose;
use std::sync::Arc;

/// 平均不到这么深（米）的一层，不照坑的样子，照摊开的样子
const THIN: f32 = 0.006;
/// 不到这么多（立方米，约两公斤铁）的一小滴凝成一滴，不用去量坑
const DROP: f32 = 3e-4;
/// 每格采几个点量坑的形状，一件最长分几小格
const FINE: usize = 12;
const MOST: usize = 14;
/// 照水平面一量，外圈有这么多被漫到，就是没有坑兜着，是平地上的一摊；坑沿上溢出去一点的不算
const BRIM: f32 = 0.25;
/// 摊着的凝成一张，长边分几小格；平均不到这么薄（米）就缩成一滴，一滴多扁
const WIDE: usize = 28;
const FILM: f32 = 0.002;
const FLAT: f32 = 0.14;
const MOSTLY: f32 = 0.85;
/// 半米以内已经有这么多块同样的，新凝的一小摊就粘到最大的那块上，不再多出一块
const CLUMP: usize = 6;

/// 量底下那块的高低，几米一格
const FINER: f32 = 0.05;
/// 一片化开的东西底下是什么：地面，加上更沉的一层液体，或者一块已经凝住的
struct Bed {
    under: Map<usize, f32>,
    high: Map<(i32, i32), f32>,
}
impl Bed {
    fn at(&self, f: &Field, p: Vec2) -> f32 {
        let g = f.ground(p.x, p.y);
        if self.under.is_empty() && self.high.is_empty() {
            return g;
        }
        let deep = f.cell(p.x, p.y).and_then(|c| self.under.get(&c)).copied().unwrap_or(0.0);
        let q = (p / FINER).floor();
        self.high.get(&(q.x as i32, q.y as i32)).map_or(g + deep, |y| y.max(g + deep))
    }
}

impl Sim {
    /// 第 i 格的 m 号液体凉到凝固了：连着的一片一起成形；大半还淌着就先等着。
    /// hot 记着这一轮看过、还没凝够的格子，同一片不用重看
    pub(super) fn cast(&mut self, m: usize, i: usize, hot: &mut Set<(usize, usize)>) {
        if hot.contains(&(m, i)) {
            return;
        }
        let pg = self.pg.clone();
        let l = pg.lib.get(self.field.kinds[m]);
        if l.freezes.is_none() {
            return;
        }
        let (pool, own) = self.puddle(m, i);
        let deep = |f: &Field, c: usize| own.iter().map(|k| f.liq[*k].at(c)).sum::<f32>();
        // 一格格从薄处凝起，大半凝透了才成一整块
        let set = |c: usize| own.iter().filter_map(|k| self.setting.get(&self.setting_key(*k, c))).fold(0.0, |a: f32, x| a.max(x.min(1.0)));
        let done = |c: &usize| set(*c) * deep(&self.field, *c);
        if pool.iter().map(done).sum::<f32>() < MOSTLY * pool.iter().map(|c| deep(&self.field, *c)).sum::<f32>() {
            hot.extend(pool.iter().flat_map(|c| own.iter().map(|k| (*k, *c))));
            return;
        }
        let vol: f32 = pool.iter().map(|c| deep(&self.field, *c) * AREA).sum();
        let t = pool.iter().map(|c| self.field.t[*c] * deep(&self.field, *c)).sum::<f32>() * AREA / vol;
        // 离开很久再回来时，早就凉透了
        let t = t.min(1200.0);
        let Some((solid, kg)) = self.recipe_of(&pool, &own) else { return };
        let bed = self.bed(&pool, &own, kg / vol);
        if vol < DROP {
            return self.sheet(&own, solid, &pool, (vol, kg), t, &bed);
        }
        let (lo, hi) = pool.iter().map(|c| self.field.pos(*c)).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        let (lo, hi) = (lo - CELL, hi + CELL);
        // 坑底细细量一遍
        let step = CELL / FINE as f32;
        let (nx, nz) = (((hi.x - lo.x) / step).round() as usize, ((hi.y - lo.y) / step).round() as usize);
        let spot = |k: usize| lo + (vec2((k % nx) as f32, (k / nx) as f32) + 0.5) * step;
        let floor: Vec<f32> = (0..nx * nz).map(|k| spot(k)).map(|p| bed.at(&self.field, p)).collect();
        let (base, top) = floor.iter().fold((f32::MAX, f32::MIN), |a, y| (a.0.min(*y), a.1.max(*y)));
        let holds = |y: f32| floor.iter().map(|f| (y - f).max(0.0)).sum::<f32>() * step * step;
        let (mut a, mut b) = (base, top + vol / ((hi.x - lo.x) * (hi.y - lo.y)));
        for _ in 0..30 {
            let y = (a + b) / 2.0;
            if holds(y) < vol { a = y } else { b = y }
        }
        let y = b;
        let wet: Vec<usize> = (0..floor.len()).filter(|k| floor[*k] < y).collect();
        // 平地上摊着薄薄一层的，照摊开的样子成一张；聚在坑里的，照坑的样子，面上是平的
        let rim = |k: usize| k % nx == 0 || k % nx == nx - 1 || k < nx || k >= nx * (nz - 1);
        let out = wet.iter().filter(|k| rim(**k)).count() as f32 / (2 * (nx + nz)) as f32;
        let runs = out > BRIM;
        if runs || vol / (wet.len().max(1) as f32 * step * step) < THIN {
            return self.sheet(&own, solid, &pool, (vol, kg), t, &bed);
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
                    let g = bed.at(&self.field, q);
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
            return self.sheet(&own, solid, &pool, (vol, kg), t, &bed);
        }
        self.drain(&pool, &own);
        let at = mid + heart + Vec3::Y * 0.004;
        let area = lump.area();
        let id = self.spawn_piece(solid, Geo::Hull(Arc::new(skin)), Vec3::ONE, Pose::from_translation(at), kg, Vec3::ZERO, t);
        self.unaligned(id);
        let dense = self.lib().get(solid).density;
        let p = &mut self.parts[id];
        (p.lump, p.vol, p.area) = (Some(Box::new(lump)), kg / dense, area);
        self.collider(id);
        self.event("cast");
    }
    /// 和第 i 格的 m 连成一片、混成一家的：哪些格子，哪几层
    fn puddle(&self, m: usize, i: usize) -> (Vec<usize>, Vec<usize>) {
        let pg = self.pg.clone();
        let f = &self.field;
        // 从面上往下结冰的（水、牛奶）自己凝不成块，跟着别的一起冻住才算
        let runs: Vec<usize> = (0..f.kinds.len()).filter(|k| !f.liq[*k].is_dry() && pg.lib.get(f.kinds[*k]).freezes.is_some() && !f.crusts(*k)).collect();
        let flood = |own: &[usize]| {
            let mut pool = vec![i];
            let mut seen = Set::from_iter([i]);
            let mut k = 0;
            while k < pool.len() && pool.len() < 400 {
                let c = pool[k];
                k += 1;
                for n in [c.wrapping_sub(1), c + 1, c.wrapping_sub(N), c + N] {
                    if n < N * N && own.iter().any(|k| f.liq[*k].at(n) > 0.0) && seen.insert(n) {
                        pool.push(n);
                    }
                }
            }
            pool
        };
        if runs.len() < 2 && (0..f.kinds.len()).all(|k| k == m || f.liq[k].at(i) <= 0.0) {
            return (flood(&[m]), vec![m]);
        }
        let area = flood(&runs);
        let kg = |k: usize| area.iter().map(|c| f.liq[k].at(*c)).sum::<f32>() * AREA * pg.lib.get(f.kinds[k]).density;
        let near = self.family(f.kinds[m], i);
        let all: Vec<Share> = runs.iter().copied().chain(near.iter().filter_map(|x| f.slot(x.0)).filter(|k| f.crusts(*k))).map(|k| (f.kinds[k], kg(k))).filter(|x| x.1 > 0.0).collect();
        let own: Vec<usize> = kindred(&pg.lib, f.kinds[m], all).iter().filter_map(|x| f.slot(x.0)).collect();
        let own = if own.contains(&m) { own } else { vec![m] };
        let solid: Vec<usize> = own.iter().copied().filter(|k| !f.crusts(*k)).collect();
        (flood(&solid), own)
    }
    /// 这一片该凝成什么材料，一共多少公斤
    fn recipe_of(&mut self, pool: &[usize], own: &[usize]) -> Option<(MatId, f32)> {
        let pg = self.pg.clone();
        let each: Vec<Share> = own.iter().map(|k| (self.field.kinds[*k], pool.iter().map(|c| self.field.liq[*k].at(*c)).sum::<f32>() * AREA * pg.lib.get(self.field.kinds[*k]).density)).collect();
        let kg = each.iter().map(|x| x.1).sum();
        let mix = gather(each.iter().flat_map(|(m, kg)| pg.lib.recipe(*m).into_iter().map(move |(s, k)| (s, k * kg))).collect());
        if own.len() == 1 {
            return Some((pg.lib.get(self.field.kinds[own[0]]).freezes?, kg));
        }
        let veined = !self.smooth(pool, own);
        Some((self.alloy(&mix, veined)?, kg))
    }
    fn drain(&mut self, pool: &[usize], own: &[usize]) {
        for c in pool {
            for k in own {
                self.field.liq[*k][*c] = 0.0;
                self.setting.remove(&self.setting_key(*k, *c));
            }
            self.field.ice[*c] = self.field.ice[*c].min(self.field.depth(*c));
            self.folded.remove(&self.spot_key(*c));
            self.field.wake(*c);
        }
    }
    /// 这一片底下垫着什么：混不开的、比它沉的液体，和已经凝在那里的别的块
    fn bed(&self, pool: &[usize], own: &[usize], density: f32) -> Bed {
        let f = &self.field;
        let under: Vec<usize> = (0..f.kinds.len()).filter(|k| !own.contains(k) && self.lib().get(f.kinds[*k]).density > density && pool.iter().any(|c| f.liq[*k].at(*c) > 0.0)).collect();
        let (lo, hi) = pool.iter().map(|c| f.pos(*c)).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        let (lo, hi) = (lo - CELL, hi + CELL);
        let g = pool.iter().map(|c| f.h[*c]).fold((f32::MAX, f32::MIN), |a, y| (a.0.min(y), a.1.max(y)));
        let deep = pool.iter().map(|c| f.depth(*c)).fold(0.0, f32::max);
        // 只看铺在地上、比这一摊高不了多少的
        let set = |j: &usize| {
            let p = &self.parts[*j];
            p.lump.is_some() && p.mix.is_none() && Some(p.body) != self.held && self.part_aabb(*j).1.y < g.1 + deep + 0.3
        };
        let tops: Vec<usize> = self.near(vec3(lo.x, g.0 - 0.2, lo.y), vec3(hi.x, g.1 + deep + 0.1, hi.y)).into_iter().filter(set).collect();
        let mut high = Map::default();
        if !tops.is_empty() {
            let y = g.1 + deep + 0.5;
            let (a, b) = ((lo / FINER).floor(), (hi / FINER).ceil());
            for z in a.y as i32..b.y as i32 {
                for x in a.x as i32..b.x as i32 {
                    let p = (vec2(x as f32, z as f32) + 0.5) * FINER;
                    if let Some((Some(j), at, _)) = self.ray(vec3(p.x, y, p.y), -Vec3::Y, y - g.0 + 0.2) {
                        if tops.contains(&j) {
                            high.insert((x, z), at.y);
                        }
                    }
                }
            }
        }
        Bed { under: pool.iter().map(|c| (*c, under.iter().map(|k| f.liq[*k].at(*c)).sum::<f32>())).filter(|x| x.1 > 0.0).collect(), high }
    }
    /// 一摊东西就在原地、照它摊开的样子凝成一张：中间厚边上薄，边缘不齐
    fn sheet(&mut self, own: &[usize], solid: MatId, pool: &[usize], (vol, kg): (f32, f32), t: f32, bed: &Bed) {
        let pg = self.pg.clone();
        let height = |f: &Field, c: usize| own.iter().map(|k| f.liq[*k].at(c)).sum::<f32>();
        // 边上只沾了一点油星的不算进形状里，那点分量归到大片上
        let most = pool.iter().map(|c| height(&self.field, *c)).fold(0.0, f32::max);
        let body: Vec<usize> = pool.iter().copied().filter(|c| height(&self.field, *c) > 0.1 * most).collect();
        let deep: Map<usize, f32> = body.iter().map(|c| (*c, height(&self.field, *c))).collect();
        let mean = deep.values().sum::<f32>() / body.len() as f32;
        let (lo, hi) = body.iter().map(|c| self.field.pos(*c)).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        self.drain(pool, own);
        let heart = body.iter().map(|c| self.field.pos(*c) * deep[c]).sum::<Vec2>() / (mean * body.len() as f32);
        self.event("set");
        if self.stick(solid, kg, heart, t) {
            return;
        }
        if vol < DROP || mean < FILM {
            return self.drip(solid, kg, heart, t);
        }
        let (lo, hi) = (lo - CELL, hi + CELL);
        let size = hi - lo;
        let grain = (size.max_element() / WIDE as f32).max(0.04);
        let n = [(size.x / grain).ceil() as usize, (size.y / grain).ceil() as usize];
        let step = size / vec2(n[0] as f32, n[1] as f32);
        // 边落在湿格子的边上，和化开时画的那一摊一样大；拐角匀圆，再叫它参差一点
        let depth = |f: &Field, p: Vec2| {
            let (u, v) = (p.x / CELL, p.y / CELL);
            let (x, z) = (u.floor(), v.floor());
            let mut d = Vec2::ZERO;
            let mut all = 0.0;
            for k in 0..16 {
                let (a, b) = ((k % 4) as f32 - 1.0, (k / 4) as f32 - 1.0);
                let g = (-1.7 * ((u - x - a).powi(2) + (v - z - b).powi(2))).exp();
                all += g;
                if let Some(h) = f.cell((x + a) * CELL, (z + b) * CELL).and_then(|c| deep.get(&c)) {
                    d += vec2(*h, 1.0) * g;
                }
            }
            d /= all;
            let ragged = (p.x * 17.3 + p.y * 5.1).sin() + (p.y * 14.9 - p.x * 7.7).sin() + (p.x * 31.0 + p.y * 27.0).sin();
            // 离边还有多远：零是边上，半格往里就是整个厚度
            let edge = d.y - 0.43 + ragged * 0.03;
            // 边从一小格中间穿过去的，按盖住几成算，边才是顺的，不是一级级的台阶
            let cover = (0.5 + edge / (0.8 * step.max_element() / CELL)).clamp(0.0, 1.0);
            if cover <= 0.0 { (0.0, 0.0) } else { (d.x / d.y * (0.3 + edge.max(0.0) * 2.5).min(1.0), cover) }
        };
        let spot = |x: usize, z: usize| lo + (vec2(x as f32, z as f32) + 0.5) * step;
        let mut grid: Vec<(f32, f32, f32, f32)> = (0..n[0] * n[1]).map(|k| spot(k % n[0], k / n[0])).map(|p| (bed.at(&self.field, p), depth(&self.field, p))).map(|(g, (d, c))| (g, d, g, c)).collect();
        // 坡上一格比一格低，底下垫到旁边那格的高度，才连得成一张
        for k in 0..grid.len() {
            let (x, z) = (k % n[0], k / n[0]);
            let by = [(x > 0, k.wrapping_sub(1)), (x + 1 < n[0], k + 1), (z > 0, k.wrapping_sub(n[0])), (z + 1 < n[1], k + n[0])];
            grid[k].2 = by.into_iter().filter(|b| b.0 && grid[b.1].1 > 0.0).fold(grid[k].0, |a, b| a.min(grid[b.1].0));
        }
        let all = grid.iter().map(|g| g.1 * g.3).sum::<f32>() * step.element_product();
        if all <= 0.0 {
            return self.drip(solid, kg, heart, t);
        }
        let scale = vol / all;
        let wet = || grid.iter().filter(|g| g.1 > 0.0);
        let base = wet().map(|g| g.2).fold(f32::MAX, f32::min);
        let top = wet().map(|g| g.0 + g.1 * scale).fold(f32::MIN, f32::max);
        let tall = (((top - base) / (mean * 0.5)).ceil() as usize).clamp(4, MOST);
        let cell = vec3(step.x, (top - base) / tall as f32, step.y);
        let mut fill = vec![0.0f32; n[0] * tall * n[1]];
        for (k, (g, d, low, cover)) in grid.iter().enumerate().filter(|g| g.1.1 > 0.0) {
            // 太薄的一层也要画得出来
            let up = g + (d * scale).max(cell.y * 0.9);
            // 底下垫满一层，不然薄薄一片正好跨在两层中间，哪层都不到一半，就成了洞
            let low = base + ((low - base) / cell.y + 1e-3).floor() * cell.y;
            for h in 0..tall {
                let f = base + h as f32 * cell.y;
                fill[(k / n[0] * tall + h) * n[0] + k % n[0]] = ((up.min(f + cell.y) - low.max(f)) / cell.y).clamp(0.0, 1.0) * cover;
            }
        }
        let mid = vec3((lo.x + hi.x) / 2.0, (base + top) / 2.0, (lo.y + hi.y) / 2.0);
        let mut lump = Lump { n: [n[0], tall, n[1]], cell, org: vec3(lo.x, base, lo.y) - mid, fill, trim: 1.0, ..Default::default() };
        let off = lump.heart();
        lump.org -= off;
        let skin = lump.skin();
        if skin.verts.is_empty() {
            return self.drip(solid, kg, heart, t);
        }
        let area = lump.area();
        let id = self.spawn_piece(solid, Geo::Hull(Arc::new(skin)), Vec3::ONE, Pose::from_translation(mid + off + Vec3::Y * 0.003), kg, Vec3::ZERO, t);
        self.unaligned(id);
        let p = &mut self.parts[id];
        (p.lump, p.vol, p.area) = (Some(Box::new(lump)), kg / pg.lib.get(solid).density, area);
        self.collider(id);
    }
    /// 边化边凝的，四周挤满了同样的碎块：新凝的粘上去，块数不会越滚越多
    fn stick(&mut self, m: MatId, kg: f32, at: Vec2, t: f32) -> bool {
        let at = vec3(at.x, self.field.ground(at.x, at.y), at.y);
        let e = Vec3::splat(0.5);
        let same = |j: &usize| self.parts[*j].mat == m && self.parts[*j].mix.is_none();
        let v: Vec<usize> = self.near(at - e, at + e).into_iter().filter(same).collect();
        let big = v.iter().copied().max_by(|a, b| self.parts[*a].mass.total_cmp(&self.parts[*b].mass).then(b.cmp(a)));
        let Some(j) = big.filter(|j| v.len() >= CLUMP && kg < self.parts[*j].mass) else { return false };
        let (c, q) = (self.capacity(j), kg * self.lib().get(m).cp);
        let p = &mut self.parts[j];
        p.t = (p.t * c + t * q) / (c + q);
        p.mass += kg;
        self.rebase(j, -kg);
        self.resize(j);
        true
    }
    /// 一小滴凝成扁扁的一片
    fn drip(&mut self, solid: MatId, kg: f32, at: Vec2, t: f32) {
        let g = self.field.ground(at.x, at.y);
        // 铁和玻璃落下来的时候还红热着，几滴挨着就焊成一堆，见 pile_up
        if kg < 0.05 || self.lib().get(solid).melt >= WELD {
            return self.emit(solid, kg, vec3(at.x, g + 0.02, at.y), t);
        }
        let r = (kg / self.lib().get(solid).density / (3.14 * 2.0 * FLAT)).cbrt();
        let pose = Pose::from_translation(vec3(at.x, g + r * FLAT + 0.003, at.y));
        let id = self.spawn_piece(solid, Geo::Cyl(0.85), vec3(r, r * FLAT, r), pose, kg, Vec3::ZERO, t);
        self.unaligned(id);
        self.parts[id].level = 1;
    }
}
