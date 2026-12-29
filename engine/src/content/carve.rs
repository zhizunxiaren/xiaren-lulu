//! 从一个形体上挖掉别的形体：什么形状都能挖，也能一层套一层。
//! 看得见的表面是一张网，由 boolmesh 算；碰撞和破碎要凸的，另外顺着挖的那几个面切成几块。
//! 两样从同样的形体算出来，各有各的细法：看的圆边分得细，碰的分得粗。
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use boolmesh::prelude::{compute_boolean, Manifold, OpType};

use crate::base::math::*;
use crate::content::geom::{self, Hull, Shape};
use crate::content::lang::Prim;

/// 看的圆边分几段；球横着分几圈
const FINE: (usize, usize) = (32, 16);
/// 碰的圆边分几段
const ROUGH: usize = 16;
/// 小于原来这么多分之一的碎屑不算一块
const CRUMB: f32 = 1e-5;

/// 一个形体，和它摆在哪
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub prim: Prim,
    pub taper: f32,
    pub size: Vec3,
    pub pos: Vec3,
    pub rot: Quat,
    /// 已经挖过的，照这个样子，不看上面的 prim、taper、size
    pub cut: Option<Arc<Cut>>,
}
/// 挖好的形状，照实际大小写，外接盒正对着原点
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub hull: Arc<Hull>,
    pub vol: f32,
    pub area: f32,
}
type Mesh = Manifold<boolmesh::Vec3>;

/// 从 base 上挖掉 tools。None 是一点没碰着；不然是剩下的几块（断开了就不止一块，全挖没了就是空的）：
/// 样子，和它的中心在 base 坐标里的位置
pub fn carve(base: &Solid, tools: &[Solid]) -> Result<Option<Vec<(Arc<Cut>, Vec3)>>, String> {
    let near = |t: &&Solid| {
        let back = base.rot.inverse();
        let (a, b) = aabb(back * (t.pos - base.pos), back * t.rot, t.half());
        let h = base.half();
        (a - h).max(-h - b).max_element() < -1e-5
    };
    let tools: Vec<Solid> = tools.iter().filter(near).cloned().collect();
    if tools.is_empty() {
        return Ok(None);
    }
    // 同一样东西摆了很多个，存一次盘又要全算一遍：算过的记着，画的时候也共用一份
    type Done = Option<Vec<(Arc<Cut>, Vec3)>>;
    static DONE: Mutex<Option<HashMap<Vec<u32>, Done>>> = Mutex::new(None);
    let mut key = vec![];
    let whole = Solid { pos: Vec3::ZERO, rot: Quat::IDENTITY, ..base.clone() };
    let back = base.rot.inverse();
    let tools: Vec<Solid> = tools.into_iter().map(|t| Solid { pos: back * (t.pos - base.pos), rot: (back * t.rot).normalize(), ..t }).collect();
    for s in std::iter::once(&whole).chain(&tools) {
        s.key(&mut key);
    }
    if let Some(d) = DONE.lock().ok().and_then(|d| d.as_ref()?.get(&key).cloned()) {
        return Ok(d);
    }
    let out = work(&whole, &tools)?;
    if let Ok(mut d) = DONE.lock() {
        let d = d.get_or_insert_default();
        if d.len() > 2000 {
            d.clear();
        }
        d.insert(key, out.clone());
    }
    Ok(out)
}
fn work(base: &Solid, tools: &[Solid]) -> Result<Option<Vec<(Arc<Cut>, Vec3)>>, String> {
    let whole = base.rough();
    let least = whole.iter().map(|c| c.measure().0).sum::<f32>() * CRUMB;
    let mut cells = whole;
    let mut hit = false;
    for t in tools.iter().flat_map(|t| t.rough()) {
        let planes = t.planes();
        let mut next = vec![];
        for c in cells {
            match minus(&c, &planes, least) {
                Some(v) => {
                    hit = true;
                    next.extend(v);
                }
                None => next.push(c),
            }
        }
        cells = next;
    }
    if !hit {
        return Ok(None);
    }
    if cells.is_empty() {
        return Ok(Some(vec![]));
    }
    let first = base.mesh(false)?;
    let full = net(&first).measure();
    let mut left = first;
    for t in tools {
        match compute_boolean(&left, &t.mesh(true)?, OpType::Subtract) {
            Ok(m) if !m.hs.is_empty() => left = m,
            // 一点不剩时它报的是“没有顶点”
            Ok(_) => return Ok(Some(vec![])),
            Err(e) if e.contains("empty") => return Ok(Some(vec![])),
            Err(e) => return Err(e),
        }
    }
    // 圆的分成了多边形，会小一点点，照原来的真体积、真面积补回来
    let (vol, area) = match &base.cut {
        Some(c) => (c.vol, c.area),
        None => geom::measure(&(base.prim, base.taper).into(), base.size),
    };
    let (kv, ka) = (vol / full.0.max(1e-12), area / full.2.max(1e-12));
    let out = part(cells, &left).into_iter().map(|(cells, mut hull)| {
        let (lo, hi) = hull.verts.iter().fold((Vec3::MAX, Vec3::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        let mid = (lo + hi) / 2.0;
        hull.cells = cells;
        hull.shift(-mid);
        let (v, _, a) = hull.measure();
        (Arc::new(Cut { hull: Arc::new(hull), vol: v * kv, area: a * ka }), mid)
    });
    Ok(Some(out.collect()))
}
impl Solid {
    /// 外接盒半边长
    pub fn half(&self) -> Vec3 {
        self.cut.as_ref().map_or(self.size, |c| geom::half_extents(&Shape::Hull(c.hull.clone()), Vec3::ONE))
    }
    fn key(&self, k: &mut Vec<u32>) {
        k.extend([self.prim as u32, self.taper.to_bits()]);
        k.extend(self.size.to_array().iter().chain(&self.pos.to_array()).chain(&self.rot.to_array()).map(|x| x.to_bits()));
        if let Some(c) = &self.cut {
            k.push(c.hull.verts.len() as u32);
            k.extend(c.hull.verts.iter().flat_map(|v| v.to_array()).map(|x| x.to_bits()));
        }
    }
    fn place(&self, v: Vec3) -> Vec3 {
        self.pos + self.rot * v
    }
    /// 碰撞用的凸块
    fn rough(&self) -> Vec<Hull> {
        let mut v = match (&self.cut, self.prim) {
            (Some(c), _) => c.hull.cells.clone(),
            (_, Prim::Box) => vec![Hull::cuboid(self.size)],
            (_, Prim::Cyl) => {
                // 多边形一半在圆外、一半在圆内：正好塞得进洞的东西不会被角卡住
                let k = (std::f32::consts::PI / ROUGH as f32).cos().sqrt().recip();
                let mut h = Hull::cylinder(1.0, self.size.y, self.taper, ROUGH);
                h.verts.iter_mut().for_each(|p| *p *= vec3(self.size.x * k, 1.0, self.size.z * k));
                // 先顺着侧面切，两头最后切，切出来的块少
                h.faces.rotate_left(2);
                vec![h]
            }
            (_, Prim::Sph) => {
                // 多面体比球小，放大到体积一样
                let h = Hull::ball(Vec3::ONE, 6, 12);
                let k = (4.0 / 3.0 * std::f32::consts::PI / h.measure().0).cbrt();
                vec![h.scaled(self.size * k)]
            }
        };
        for h in &mut v {
            h.verts.iter_mut().for_each(|p| *p = self.place(*p));
            h.outward();
        }
        v
    }
    /// 看的网。hole 是要挖掉的，它的面以后朝着洞里，法线先反过来
    fn mesh(&self, hole: bool) -> Result<Mesh, String> {
        let (mut at, mut tris, mut way): (Vec<Vec3>, Vec<usize>, Vec<Vec3>) = (vec![], vec![], vec![]);
        if let Some(c) = &self.cut {
            at = c.hull.verts.clone();
            for f in &c.hull.faces {
                tris.extend(f.iter().map(|i| *i as usize));
                way.extend(f.iter().map(|i| c.hull.smooth[*i as usize]));
            }
        } else {
            let (h, s) = match self.prim {
                Prim::Box => (Hull::cuboid(self.size), self.size),
                Prim::Cyl => {
                    let mut h = Hull::cylinder(1.0, self.size.y, self.taper, FINE.0);
                    h.verts.iter_mut().for_each(|p| *p *= vec3(self.size.x, 1.0, self.size.z));
                    (h, self.size)
                }
                Prim::Sph => (Hull::ball(self.size, FINE.1, FINE.0), self.size),
            };
            let mut h = h;
            h.outward();
            for f in &h.faces {
                let flat = h.normal(f).normalize_or(Vec3::Y);
                let bend = |p: Vec3| match self.prim {
                    Prim::Cyl if flat.y.abs() < 0.9999 || self.taper < 0.02 && f.len() < 5 => {
                        // 侧面：径向，再加上收口的坡度
                        let r = vec3(p.x / (s.x * s.x), 0.0, p.z / (s.z * s.z)).normalize_or(flat);
                        (r * vec3(flat.x, 0.0, flat.z).length() + Vec3::Y * flat.y).normalize_or(flat)
                    }
                    Prim::Sph => (p / (s * s)).normalize_or(flat),
                    _ => flat,
                };
                for i in 1..f.len() - 1 {
                    for k in [f[0], f[i], f[i + 1]] {
                        tris.push(k as usize);
                        way.push(bend(h.verts[k as usize]));
                    }
                }
            }
            at.extend(h.verts);
        }
        let pos: Vec<f64> = at.iter().flat_map(|p| self.place(*p).to_array()).map(|x| x as f64).collect();
        let sign = if hole { -1.0 } else { 1.0 };
        let val: Vec<_> = way.iter().map(|n| (self.rot * *n * sign).to_array().map(|x| x as f64).into()).collect();
        Manifold::new_with_values(&pos, &tris, &val)
    }
}
/// 凸块 a 挖掉凸块 b（只要它的面），剩下的切成几块凸的。没碰着是 None
fn minus(a: &Hull, b: &[(Vec3, f32)], least: f32) -> Option<Vec<Hull>> {
    let mut rest = a.clone();
    let mut out = vec![];
    for (n, d) in b {
        let inside = rest.clip(*n, *d)?;
        if inside.measure().0 < least {
            return None;
        }
        if let Some(o) = rest.clip(-*n, -*d).filter(|o| o.measure().0 > least) {
            out.push(o);
        }
        rest = inside;
    }
    Some(out)
}
/// 两块凸的挨着的那一片有多大
fn touch(a: &Hull, b: &Hull) -> f32 {
    let (la, ha) = a.span();
    let (lb, hb) = b.span();
    if (la - hb).max(lb - ha).max_element() > 1e-4 {
        return 0.0;
    }
    let mine = b.planes();
    let mut sum = 0.0;
    for (f, (n, d)) in a.faces.iter().zip(a.planes()) {
        let Some(k) = mine.iter().position(|(m, e)| n.dot(*m) < -0.99999 && (d + e).abs() < 1e-4) else { continue };
        // 把 a 的这个面裁到 b 的面里
        let mut p: Vec<Vec3> = f.iter().map(|i| a.verts[*i as usize]).collect();
        for (j, (m, e)) in mine.iter().enumerate() {
            if j != k {
                p = trim(&p, *m, *e);
            }
        }
        sum += (1..p.len().max(2) - 1).map(|i| (p[i] - p[0]).cross(p[i + 1] - p[0])).sum::<Vec3>().length() / 2.0;
    }
    sum
}
/// 多边形只留 n·x <= d 的那边
fn trim(p: &[Vec3], n: Vec3, d: f32) -> Vec<Vec3> {
    let mut out = vec![];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (x, y) = (n.dot(a) - d, n.dot(b) - d);
        if x <= 0.0 {
            out.push(a);
        }
        if (x < 0.0) != (y < 0.0) && x != y {
            out.push(a.lerp(b, x / (x - y)));
        }
    }
    out
}
/// 哪几块凸的连成一体，和一共有多少面贴在一起看不见
fn groups(cells: &[Hull]) -> (Vec<Vec<usize>>, Vec<f32>) {
    let mut who: Vec<usize> = (0..cells.len()).collect();
    let mut shut = vec![0.0; cells.len()];
    for i in 0..cells.len() {
        for j in 0..i {
            let a = touch(&cells[i], &cells[j]);
            if a > 1e-8 {
                shut[i] += a;
                shut[j] += a;
                let (x, y) = (who[i], who[j]);
                who.iter_mut().filter(|w| **w == x).for_each(|w| *w = y);
            }
        }
    }
    let mut order: Vec<usize> = who.clone();
    order.sort_unstable();
    order.dedup();
    let v: Vec<Vec<usize>> = order.iter().map(|g| (0..cells.len()).filter(|i| who[*i] == *g).collect()).collect();
    let shut = v.iter().map(|g| g.iter().map(|i| shut[*i]).sum()).collect();
    (v, shut)
}
/// 切成了互不相连的几截就分开，每截带着自己的凸块和自己那部分表面
fn part(cells: Vec<Hull>, m: &Mesh) -> Vec<(Vec<Hull>, Hull)> {
    let sets = groups(&cells).0;
    if sets.len() < 2 {
        return vec![(cells, net(m))];
    }
    // 表面按相连分成几片，每片归离它最近的那一截
    let n = m.hs.len() / 3;
    let mut who: Vec<usize> = (0..n).collect();
    for i in 0..n {
        // 从没去过的一片起，走遍相连的三角形
        if who[i] != i {
            continue;
        }
        let mut todo = vec![i];
        let mut seen = vec![];
        while let Some(t) = todo.pop() {
            for h in &m.hs[3 * t..3 * t + 3] {
                if let Some(o) = h.pair().map(|p| p / 3).filter(|o| *o > i && who[*o] == *o) {
                    who[o] = i;
                    todo.push(o);
                    seen.push(o);
                }
            }
        }
    }
    let all: Vec<Vec<(Vec3, f32)>> = cells.iter().map(|c| c.planes()).collect();
    let mut mine: HashMap<usize, usize> = HashMap::new();
    let mut lists = vec![vec![]; sets.len()];
    for t in 0..n {
        let g = match mine.entry(who[t]) {
            Entry::Occupied(e) => *e.get(),
            Entry::Vacant(e) => {
                // 用这一片里最大的三角形来认
                let big = (t..n).filter(|k| who[*k] == t).max_by(|a, b| spot(m, *a).2.total_cmp(&spot(m, *b).2)).unwrap_or(t);
                let (c, way, _) = spot(m, big);
                let p = c - way * 1e-3;
                let far = |i: usize| all[i].iter().map(|(n, d)| n.dot(p) - d).fold(f32::MIN, f32::max);
                let best = |g: &Vec<usize>| g.iter().map(|i| far(*i)).fold(f32::MAX, f32::min);
                let k = (0..sets.len()).min_by(|a, b| best(&sets[*a]).total_cmp(&best(&sets[*b]))).unwrap();
                *e.insert(k)
            }
        };
        lists[g].push(t);
    }
    let mut cells: Vec<Option<Hull>> = cells.into_iter().map(Some).collect();
    sets.iter().zip(lists).filter(|(_, l)| !l.is_empty()).map(|(g, l)| (g.iter().filter_map(|i| cells[*i].take()).collect(), pick(m, l.into_iter()))).collect()
}
/// 第 t 个三角形：中心、朝向、两倍面积
fn spot(m: &Mesh, t: usize) -> (Vec3, Vec3, f32) {
    let [a, b, c] = std::array::from_fn(|k| at(m, m.hs[3 * t + k].tail));
    let n = (b - a).cross(c - a);
    ((a + b + c) / 3.0, n.normalize_or_zero(), n.length())
}
fn at(m: &Mesh, i: usize) -> Vec3 {
    let p = m.ps[i];
    vec3(p.x as f32, p.y as f32, p.z as f32)
}
fn net(m: &Mesh) -> Hull {
    pick(m, 0..m.hs.len() / 3)
}
/// 挑几个三角形做成表面。同一个点上朝向不同的算两个顶点，棱才是棱
fn pick(m: &Mesh, tris: impl Iterator<Item = usize>) -> Hull {
    let mut h = Hull::default();
    let mut have: HashMap<(usize, [i32; 3]), u16> = HashMap::new();
    for t in tris {
        let flat = spot(m, t).1;
        let f = (3 * t..3 * t + 3).map(|k| {
            let v = m.vals[k];
            let n = vec3(v.x as f32, v.y as f32, v.z as f32).normalize_or(flat);
            *have.entry((m.hs[k].tail, (n * 1000.0).round().to_array().map(|x| x as i32))).or_insert_with(|| {
                h.verts.push(at(m, m.hs[k].tail));
                h.smooth.push(n);
                (h.verts.len() - 1) as u16
            })
        });
        let f = f.collect();
        h.faces.push(f);
    }
    h
}
impl Hull {
    /// 每个面朝哪、离原点多远。只有凸的才说得准
    fn planes(&self) -> Vec<(Vec3, f32)> {
        self.faces.iter().map(|f| {
            let n = self.normal(f).normalize_or_zero();
            (n, f.iter().map(|i| n.dot(self.verts[*i as usize])).sum::<f32>() / f.len() as f32)
        }).collect()
    }
    fn span(&self) -> (Vec3, Vec3) {
        self.verts.iter().fold((Vec3::MAX, Vec3::MIN), |a, v| (a.0.min(*v), a.1.max(*v)))
    }
    /// 凸块的每个面都朝外
    fn outward(&mut self) {
        let o = self.verts.iter().sum::<Vec3>() / self.verts.len().max(1) as f32;
        for k in 0..self.faces.len() {
            let f = &self.faces[k];
            if self.normal(f).dot(self.verts[f[0] as usize] - o) < 0.0 {
                self.faces[k].reverse();
            }
        }
    }
    pub(super) fn shift(&mut self, by: Vec3) {
        self.verts.iter_mut().for_each(|v| *v += by);
        self.cells.iter_mut().for_each(|c| c.shift(by));
    }
    /// 碎开：挖过的先把每个凸块照样切，再把连着的拼回一块。返回每一块和它的表面积
    pub fn shatter(&self, seeds: &[Vec3], stretch: Vec3) -> Vec<Hull> {
        if self.cells.is_empty() {
            return self.voronoi(seeds, stretch);
        }
        let least = self.cells.iter().map(|c| c.measure().0).sum::<f32>() * CRUMB;
        let mut out = vec![];
        for k in 0..seeds.len() {
            let bits: Vec<Hull> = self.cells.iter().filter_map(|c| c.region(seeds, k, stretch)).filter(|c| c.measure().0 > least).collect();
            for g in groups(&bits).0 {
                out.push(Hull::of_cells(g.iter().map(|i| bits[*i].clone()).collect()));
            }
        }
        out
    }
    /// 几块凸的拼成一块
    fn of_cells(mut cells: Vec<Hull>) -> Hull {
        if cells.len() == 1 {
            return cells.pop().unwrap();
        }
        let mut h = Hull::default();
        for c in &cells {
            let k = h.verts.len() as u16;
            h.verts.extend(&c.verts);
            h.faces.extend(c.faces.iter().map(|f| f.iter().map(|i| i + k).collect::<Vec<_>>()));
        }
        h.cells = cells;
        h
    }
    /// 露在外面的面积：凸块之间贴着的不算
    pub fn bare(&self) -> f32 {
        let all = self.measure().2;
        // 有网的表面就是网；没有网的是几块拼的
        if self.cells.is_empty() || !self.smooth.is_empty() { all } else { all - groups(&self.cells).1.iter().sum::<f32>() }
    }
}
/// 一样的形状只留一份，读档以后画的时候还能共用
pub fn share(h: Hull) -> Arc<Hull> {
    static HAVE: Mutex<Vec<std::sync::Weak<Hull>>> = Mutex::new(vec![]);
    let Ok(mut v) = HAVE.lock() else { return Arc::new(h) };
    v.retain(|w| w.strong_count() > 0);
    if let Some(a) = v.iter().filter_map(|w| w.upgrade()).find(|a| **a == h) {
        return a;
    }
    let a = Arc::new(h);
    v.push(Arc::downgrade(&a));
    a
}
