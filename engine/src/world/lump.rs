//! 会一部分一部分化掉的冰块：分成小格，每格记着还剩多少。只从露在外面的格子化起，
//! 凹坑、圆角、穿洞和断成两截都是这样来的，不用另外规定。
use rapier3d::prelude::SharedShape;
use rayon::prelude::*;

use crate::base::crew::together;
use crate::base::math::*;
use crate::content::geom::{Hull, Shape as Geo};

/// 最长的一边大约分成几格；再小也不小于这么多米
const FINE: f32 = 9.0;
const LEAST: f32 = 0.025;
/// 剩到几成，表面就退过这一格的中心
const SKIN: f32 = 0.5;
/// 碰撞用的凸块，每块跨几格
const CHUNK: usize = 3;
const SIDES: [([isize; 3], Vec3); 6] = [
    ([-1, 0, 0], Vec3::NEG_X),
    ([1, 0, 0], Vec3::X),
    ([0, -1, 0], Vec3::NEG_Y),
    ([0, 1, 0], Vec3::Y),
    ([0, 0, -1], Vec3::NEG_Z),
    ([0, 0, 1], Vec3::Z),
];

#[derive(Clone, Debug, Default)]
pub struct Lump {
    pub(crate) n: [usize; 3],
    pub(crate) cell: Vec3,
    /// 第一格的角在部件坐标里的位置
    pub(crate) org: Vec3,
    /// 每格还剩几成，0 到 1
    pub(crate) fill: Vec<f32>,
    /// 露在外面的面积按格子数出来偏大，乘上它才和原来的形状一致
    pub(crate) trim: f32,
    /// 上次更新画面、更新碰撞以后化了几格的量，那时是第几步
    pub(crate) seen: (f32, u64),
    pub(crate) felt: (f32, u64),
}
impl Lump {
    /// 这一点（块自己的坐标）在不在块里头
    pub fn holds(&self, q: Vec3) -> bool {
        let c = ((q - self.org) / self.cell).floor();
        let inside = c.min_element() >= 0.0 && (0..3).all(|k| (c[k] as usize) < self.n[k]);
        inside && self.fill[((c.z as usize) * self.n[1] + c.y as usize) * self.n[0] + c.x as usize] > 0.5
    }
    /// 把一个形状切成小格。size 是真正的大小，area 是它的表面积
    pub fn of(geo: &Geo, size: Vec3, area: f32) -> Lump {
        let he = crate::content::geom::half_extents(geo, size).max(Vec3::splat(0.002));
        let step = (he.max_element() * 2.0 / FINE).max(LEAST);
        let n = (he * 2.0 / step).to_array().map(|x| (x.round() as usize).clamp(4, 12));
        let cell = he * 2.0 / vec3(n[0] as f32, n[1] as f32, n[2] as f32);
        let mut l = Lump { n, cell, org: -he, fill: vec![1.0; n[0] * n[1] * n[2]], trim: 1.0, ..Default::default() };
        if !matches!(geo, Geo::Box) {
            // 每格取 27 个点，看几个在里面
            let h = Hull::of(geo, size);
            let sides = |h: &Hull| -> Vec<(Vec3, f32)> {
                let mid = h.verts.iter().sum::<Vec3>() / h.verts.len().max(1) as f32;
                let side = |f: &Vec<u16>| {
                    let (v, m) = (h.verts[f[0] as usize], h.normal(f).try_normalize()?);
                    let m = if m.dot(v - mid) < 0.0 { -m } else { m };
                    Some((m, m.dot(v)))
                };
                h.faces.iter().filter_map(side).collect()
            };
            let cells: Vec<_> = if h.cells.is_empty() { vec![sides(&h)] } else { h.cells.iter().map(sides).collect() };
            for c in 0..l.fill.len() {
                let at = l.center(c);
                let dot = |k: usize| vec3((k % 3) as f32 - 1.0, (k / 3 % 3) as f32 - 1.0, (k / 9) as f32 - 1.0) / 3.0 * cell;
                let inside = (0..27).filter(|k| cells.iter().any(|c| c.iter().all(|(m, d)| m.dot(at + dot(*k)) <= *d + 1e-5))).count();
                l.fill[c] = inside as f32 / 27.0;
            }
        }
        l.trim = area / l.bare().max(1e-6);
        l
    }
    fn at(&self, c: usize) -> [usize; 3] {
        [c % self.n[0], c / self.n[0] % self.n[1], c / self.n[0] / self.n[1]]
    }
    fn center(&self, c: usize) -> Vec3 {
        let p = self.at(c);
        self.org + (vec3(p[0] as f32, p[1] as f32, p[2] as f32) + 0.5) * self.cell
    }
    fn next(&self, c: usize, d: [isize; 3]) -> Option<usize> {
        let p = self.at(c);
        let mut q = [0; 3];
        for k in 0..3 {
            q[k] = p[k].checked_add_signed(d[k]).filter(|x| *x < self.n[k])?;
        }
        Some((q[2] * self.n[1] + q[1]) * self.n[0] + q[0])
    }
    /// 一共还有几格的量
    pub fn cells(&self) -> f32 {
        self.fill.iter().sum()
    }
    /// 挨个说出露在外面的面：第几格、面的中心、朝向、露出几成、多大
    fn faces(&self, mut f: impl FnMut(usize, Vec3, Vec3, f32)) {
        let c = self.cell;
        let size = [c.y * c.z, c.y * c.z, c.x * c.z, c.x * c.z, c.x * c.y, c.x * c.y];
        for i in 0..self.fill.len() {
            if self.fill[i] <= 0.0 {
                continue;
            }
            for (k, (d, m)) in SIDES.iter().enumerate() {
                let beside = self.next(i, *d).map_or(0.0, |j| self.fill[j]);
                let bare = (1.0 - beside / SKIN).min(1.0);
                if bare > 0.0 {
                    f(i, self.center(i) + *m * c * 0.5, *m, bare * size[k]);
                }
            }
        }
    }
    fn bare(&self) -> f32 {
        let mut a = 0.0;
        self.faces(|i, _, _, s| a += s * (self.fill[i] / SKIN).min(1.0));
        a
    }
    pub fn area(&self) -> f32 {
        self.bare() * self.trim
    }
    /// 化掉几格的量。take 说每个露在外面的面受多少热（面的中心、朝向）。返回真的化掉多少
    pub fn melt(&mut self, much: f32, take: impl Fn(Vec3, Vec3) -> f32) -> f32 {
        let mut left = much;
        let mut w = vec![0.0f32; self.fill.len()];
        for _ in 0..200 {
            if left <= 1e-6 {
                break;
            }
            w.fill(0.0);
            self.faces(|i, p, m, s| w[i] += s * take(p, m));
            let (all, top) = w.iter().fold((0.0, 0.0f32), |a, x| (a.0 + x, a.1.max(*x)));
            if all <= 0.0 {
                break;
            }
            // 一次最多化掉半格，里面的露出来了再接着化
            let step = left.min(0.5 * all / top);
            for (f, w) in self.fill.iter_mut().zip(&w) {
                let x = (step * w / all).min(*f);
                *f = if *f - x < 1e-4 { 0.0 } else { *f - x };
                left -= x;
            }
        }
        let done = much - left.max(0.0);
        self.seen.0 += done;
        self.felt.0 += done;
        done
    }
    /// 断开的部分各自拿出来，大的在前。每一份的格子和原来一样，只是别处都空了
    pub fn split(&self) -> Vec<Lump> {
        let mut mark = vec![usize::MAX; self.fill.len()];
        let mut sizes = vec![];
        for s in 0..self.fill.len() {
            if mark[s] != usize::MAX || self.fill[s] < SKIN {
                continue;
            }
            let (id, mut kg, mut todo) = (sizes.len(), 0.0, vec![s]);
            mark[s] = id;
            while let Some(c) = todo.pop() {
                kg += self.fill[c];
                for (d, _) in SIDES {
                    if let Some(j) = self.next(c, d).filter(|j| mark[*j] == usize::MAX && self.fill[*j] >= SKIN) {
                        mark[j] = id;
                        todo.push(j);
                    }
                }
            }
            sizes.push((id, kg));
        }
        if sizes.len() < 2 {
            return vec![self.clone()];
        }
        // 快化没的薄层跟着挨着它的那一份，哪份都不挨的算最大的
        sizes.sort_by(|a, b| b.1.total_cmp(&a.1));
        let near = |c: usize| SIDES.iter().filter_map(|(d, _)| self.next(c, *d)).map(|j| mark[j]).find(|m| *m != usize::MAX);
        let whose: Vec<usize> = (0..mark.len()).map(|c| if mark[c] != usize::MAX { mark[c] } else { near(c).unwrap_or(sizes[0].0) }).collect();
        sizes
            .iter()
            .map(|(id, _)| {
                let mut l = self.clone();
                l.fill.iter_mut().zip(&whose).for_each(|(f, w)| if w != id { *f = 0.0 });
                l
            })
            .collect()
    }
    /// 重心，部件坐标
    pub fn heart(&self) -> Vec3 {
        let s = (0..self.fill.len()).fold(Vec3::ZERO, |a, c| a + self.center(c) * self.fill[c]);
        s / self.cells().max(1e-6)
    }
    /// 外面再包一圈空格以后，第 p 格还剩几成
    fn look(&self, p: [usize; 3]) -> f32 {
        if (0..3).any(|k| p[k] == 0 || p[k] > self.n[k]) {
            return 0.0;
        }
        self.fill[((p[2] - 1) * self.n[1] + p[1] - 1) * self.n[0] + p[0] - 1]
    }
    fn place(&self, p: [usize; 3]) -> Vec3 {
        self.org + (vec3(p[0] as f32, p[1] as f32, p[2] as f32) - 0.5) * self.cell
    }
    /// 八个相邻格子中心围成的小方块，一个角一个角地看
    fn cube(&self, q: [usize; 3]) -> [(Vec3, f32); 8] {
        std::array::from_fn(|k| {
            let p = [q[0] + (k & 1), q[1] + (k >> 1 & 1), q[2] + (k >> 2 & 1)];
            (self.place(p), self.look(p))
        })
    }
    /// 表面穿过小方块十二条棱的哪些点
    fn cuts(c: &[(Vec3, f32); 8]) -> impl Iterator<Item = Vec3> + '_ {
        (0..8usize).flat_map(move |a| {
            [1, 2, 4].into_iter().filter(move |d| a & d == 0).filter_map(move |d| {
                let ((p, x), (q, y)) = (c[a], c[a | d]);
                ((x >= SKIN) != (y >= SKIN)).then(|| p.lerp(q, (SKIN - x) / (y - x)))
            })
        })
    }
    /// 画出来的样子：表面是平滑的。整块都化得只剩薄薄一层时没有面
    pub fn skin(&self) -> Hull {
        let m = self.n.map(|n| n + 1);
        let id = |q: [usize; 3]| (q[2] * m[1] + q[1]) * m[0] + q[0];
        let mut have = vec![u16::MAX; m[0] * m[1] * m[2]];
        let mut h = Hull::default();
        for z in 0..m[2] {
            for y in 0..m[1] {
                for x in 0..m[0] {
                    let c = self.cube([x, y, z]);
                    let (mut sum, mut k) = (Vec3::ZERO, 0.0);
                    Self::cuts(&c).for_each(|p| (sum, k) = (sum + p, k + 1.0));
                    if k == 0.0 {
                        continue;
                    }
                    let mut slope = Vec3::ZERO;
                    for (i, (_, f)) in c.iter().enumerate() {
                        let s = |b: usize| if i >> b & 1 == 1 { -f } else { *f };
                        slope += vec3(s(0), s(1), s(2));
                    }
                    have[id([x, y, z])] = h.verts.len() as u16;
                    h.verts.push(sum / k);
                    h.smooth.push((slope / self.cell).normalize_or(Vec3::Y));
                }
            }
        }
        // 每条穿过表面的棱，四周的四个小方块连成一个面
        for z in 0..m[2] {
            for y in 0..m[1] {
                for x in 0..m[0] {
                    let q = [x, y, z];
                    let here = self.look(q) >= SKIN;
                    for d in 0..3 {
                        let (e, f) = ((d + 1) % 3, (d + 2) % 3);
                        let mut to = q;
                        to[d] += 1;
                        if q[e] == 0 || q[f] == 0 || here == (self.look(to) >= SKIN) {
                            continue;
                        }
                        let v = |a: usize, b: usize| {
                            let mut p = q;
                            p[e] -= a;
                            p[f] -= b;
                            have[id(p)]
                        };
                        let mut face = vec![v(1, 1), v(0, 1), v(0, 0), v(1, 0)];
                        if !here {
                            face.reverse();
                        }
                        h.faces.push(face);
                    }
                }
            }
        }
        h
    }
    /// 碰撞用的形状：基本是凸的就用一整块，挖了坑、穿了洞就分成几块凸的
    pub fn solid(&self) -> Option<SharedShape> {
        let m = self.n.map(|n| n + 1);
        let points = |from: [usize; 3], to: [usize; 3], whole: bool| {
            let mut v = vec![];
            for z in from[2]..to[2] {
                for y in from[1]..to[1] {
                    for x in from[0]..to[0] {
                        let c = self.cube([x, y, z]);
                        v.extend(Self::cuts(&c));
                        // 和隔壁那块相接的地方，里面的点也要算上，两块才严丝合缝
                        if !whole && (0..3).any(|k| [x, y, z][k] == from[k] || [x, y, z][k] + 1 == to[k]) {
                            v.extend(c.iter().filter(|q| q.1 >= SKIN).map(|q| q.0));
                        }
                    }
                }
            }
            // 夹在一条线中间的点不影响外形，去掉以后算得快
            for k in 0..3 {
                let (e, f) = ((k + 1) % 3, (k + 2) % 3);
                v.sort_by(|a: &Vec3, b| a[e].total_cmp(&b[e]).then(a[f].total_cmp(&b[f])).then(a[k].total_cmp(&b[k])));
                v.dedup();
                let same = |a: Vec3, b: Vec3| a[e] == b[e] && a[f] == b[f];
                v = (0..v.len()).filter(|i| !(*i > 0 && i + 1 < v.len() && same(v[i - 1], v[*i]) && same(v[*i], v[i + 1]))).map(|i| v[i]).collect();
            }
            v
        };
        let hull = |v: Vec<Vec3>| if v.len() < 4 { None } else { SharedShape::convex_hull(&v) };
        let one = hull(points([0; 3], m, true))?;
        let real = self.cells() * self.cell.element_product();
        if real > one.mass_properties(1.0).mass() * 0.99 {
            return Some(one);
        }
        let cuts = m.map(|m| m.div_ceil(CHUNK));
        let block = |k: usize| {
            let k = [k % cuts[0], k / cuts[0] % cuts[1], k / cuts[0] / cuts[1]];
            let edge = |up: usize| std::array::from_fn(|a| m[a] * (k[a] + up) / cuts[a]);
            hull(points(edge(0), edge(1), false)).map(|h| (rapier3d::prelude::Pose::IDENTITY, h))
        };
        let parts: Vec<_> = together(|| (0..cuts.iter().product()).into_par_iter().filter_map(block).collect());
        if parts.is_empty() { Some(one) } else { Some(SharedShape::compound(parts)) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn block() -> Lump {
        let s = Vec3::splat(0.45);
        Lump::of(&Geo::Box, s, 4.86)
    }
    #[test]
    fn whole_block_keeps_its_shape() {
        let l = block();
        let (v, _, a) = l.skin().measure();
        assert!((l.area() - 4.86).abs() < 1e-3 && (v / 0.729 - 1.0).abs() < 0.05 && (a / 4.86 - 1.0).abs() < 0.12, "{v} {a}");
        assert!(l.skin().verts.iter().all(|p| p.abs().max_element() < 0.4501));
        assert!(l.solid().unwrap().as_compound().is_none());
    }
    #[test]
    fn heat_on_one_side_digs_there() {
        let mut l = block();
        let hot = vec3(0.45, 0.0, 0.0);
        let near = |p: Vec3, _: Vec3| (1.0 + p.distance_squared(hot) / 0.04).powi(-3);
        let all = l.cells();
        assert!((l.melt(all * 0.1, near) - all * 0.1).abs() < 0.01);
        assert!((l.cells() - all * 0.9).abs() < 0.01, "化掉的和剩下的对不上");
        let v = l.skin().verts;
        let at = |s: f32| v.iter().filter(|p| p.y.abs() < 0.08 && p.z.abs() < 0.08).map(|p| p.x * s).fold(f32::MIN, f32::max);
        assert!(at(1.0) < 0.36 && at(-1.0) > 0.44, "热的一面 {}，背面 {}", at(1.0), at(-1.0));
        assert!((l.skin().measure().0 / (l.cells() * l.cell.element_product()) - 1.0).abs() < 0.08);
        // 一直对着烧会烧穿，碰撞也跟着有洞
        while l.fill[l.fill.len() / 2] > 0.0 {
            assert!(l.melt(2.0, near) > 1.9);
        }
        assert!(l.solid().unwrap().as_compound().is_some());
    }
    #[test]
    fn corners_go_round_and_nothing_is_left() {
        let mut l = block();
        let all = l.cells();
        l.melt(all * 0.4, |_, _| 1.0);
        let far = l.skin().verts.iter().map(|p| p.length()).fold(0.0, f32::max);
        let flat = l.skin().verts.iter().map(|p| p.x).fold(0.0, f32::max);
        assert!(far < flat * 1.45, "角没有变圆：{far} {flat}");
        l.melt(all, |_, _| 1.0);
        assert!(l.cells() < 1e-3 && l.skin().verts.is_empty());
    }
    #[test]
    fn cut_through_gives_two() {
        let mut l = block();
        l.melt(l.cells() * 0.35, |p, _| if p.x.abs() < 0.1 { 1.0 } else { 0.0 });
        let v = l.split();
        assert_eq!(v.len(), 2);
        assert!((v.iter().map(|x| x.cells()).sum::<f32>() - l.cells()).abs() < 1e-3);
        assert!(v[0].heart().x * v[1].heart().x < 0.0);
    }
    /// 圆的、尖的、薄的也切得开
    #[test]
    fn any_shape() {
        for (g, s) in [(Geo::Sph, Vec3::splat(0.3)), (Geo::Cyl(0.5), vec3(0.2, 0.4, 0.2)), (Geo::Box, vec3(0.5, 0.5, 0.02))] {
            let (v, a) = crate::content::geom::measure(&g, s);
            let l = Lump::of(&g, s, a);
            let got = l.cells() * l.cell.element_product();
            assert!((got / v - 1.0).abs() < 0.15 && !l.skin().faces.is_empty() && l.solid().is_some(), "{g:?} {got} {v}");
        }
    }
}
