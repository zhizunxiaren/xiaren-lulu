//! 有棱角的东西落在地上，怎么算碰着哪里。
//! 碰撞库拿它和底下每个小三角形各算一遍，一块碎石要算四五十个点，几百块一起落地就慢了。
//! 陷得最深的地方只会是三种：它的尖角、地面鼓起来的顶点、它的棱横跨地面的一道棱。只看这三样。
use rapier3d::parry::query::details::{NormalConstraints, ShapeCastOptions};
use rapier3d::parry::query::*;
use rapier3d::parry::shape::{HeightField, PackedFeatureId, Shape};
use rapier3d::prelude::{Pose, Vector};

#[derive(Clone, Copy)]
pub(crate) struct Rubble;

/// 地面的顶点、棱比两旁高出多少才算鼓起来（米）；平地上有尖角托着就够了
const BUMP: f32 = 0.004;
/// 比这还短的棱不看横跨（米）
const SHORT: f32 = 0.2;
/// 陷进地里超过这么深才算放不下（米）；再浅的放下去自己会顶出来
const SUNK: f32 = 0.15;
/// 半条对角线比这长的整箱整垛（米）照碰撞库的办法细算：件数少，不费时；只托着几个角，推起来容易偏
const WHOLE: f32 = 0.5;

/// 碰着的一个点：哪块三角形、它的朝向、地上的点、东西上的点（各自的坐标）、陷多深、是哪个角
struct Hit {
    tri: u32,
    n: Vector,
    on: Vector,
    at: Vector,
    dist: f32,
    id: PackedFeatureId,
}
/// 这一点正下方是哪块三角形：编号、朝向、三角形上的一点
fn under(f: &HeightField, p: Vector) -> Option<(u32, Vector, Vector)> {
    let (i, j) = f.cell_at_point(p)?;
    let (a, b) = f.triangles_at(i, j);
    let id = (j * f.nrows() + i) as u32;
    let half = (f.nrows() * f.ncols()) as u32;
    let u = (p.x - f.x_at(j)) / f.cell_width() + (p.z - f.z_at(i)) / f.cell_height();
    let (t, id) = if u <= 1.0 { (a?, id) } else { (b?, id + half) };
    let n = t.normal()?;
    Some((id, n * n.y.signum(), t.a))
}
/// 一件东西的尖角和面。面记朝外的方向和面上的一点
struct Solid<'a> {
    tips: std::borrow::Cow<'a, [Vector]>,
    edges: std::borrow::Cow<'a, [[u32; 2]]>,
    shape: &'a dyn Shape,
}
impl<'a> Solid<'a> {
    fn of(shape: &'a dyn Shape) -> Option<Solid<'a>> {
        let (tips, edges) = if let Some(h) = shape.as_convex_polyhedron() {
            (h.points().into(), h.edges().iter().map(|e| e.vertices).collect::<Vec<_>>().into())
        } else {
            let e = shape.as_cuboid()?.half_extents;
            let side = |k: usize, bit: usize, e: f32| if k & bit == 0 { -e } else { e };
            let tips = (0..8).map(|k| Vector::new(side(k, 1, e.x), side(k, 2, e.y), side(k, 4, e.z))).collect::<Vec<_>>();
            const EDGES: [[u32; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
            (tips.into(), EDGES[..].into())
        };
        Some(Solid { tips, edges, shape })
    }
    /// 从里面的 q 顺着 way 走多远出去；q 在外面是负的，挨不着是 None
    fn exit(&self, q: Vector, way: Vector) -> Option<f32> {
        let mut far = f32::MAX;
        let mut pass = |n: Vector, o: Vector| {
            let (s, c) = ((q - o).dot(n), way.dot(n));
            if c > 1e-4 {
                far = far.min(-s / c);
            }
            c > 1e-4 || s <= 0.0
        };
        let ok = match (self.shape.as_convex_polyhedron(), self.shape.as_cuboid()) {
            (Some(h), _) => h.faces().iter().all(|f| pass(f.normal, h.points()[h.vertices_adj_to_face()[f.first_vertex_or_edge as usize] as usize])),
            (_, Some(b)) => Vector::AXES.iter().all(|a| [*a, -*a].into_iter().all(|n| pass(n, n * b.half_extents.dot(*a)))),
            _ => false,
        };
        (ok && far < f32::MAX).then_some(far)
    }
}
/// to 把东西的坐标换到地面的坐标
fn touch(f: &HeightField, h: &Solid, to: &Pose, reach: f32) -> Vec<Hit> {
    let mut out = vec![];
    let (mut lo, mut hi) = (Vector::splat(f32::MAX), Vector::splat(f32::MIN));
    for (k, v) in h.tips.iter().enumerate() {
        let p = to.transform_point(*v);
        (lo, hi) = (lo.min(p), hi.max(p));
        let Some((tri, n, a)) = under(f, p) else { continue };
        let dist = (p - a).dot(n);
        if dist < reach {
            out.push(Hit { tri, n, on: p - n * dist, at: *v, dist, id: PackedFeatureId::vertex(k as u32) });
        }
    }
    let (w, d) = (f.cell_width(), f.cell_height());
    let (rows, cols) = (f.nrows(), f.ncols());
    let near = |v: f32, o: f32, s: f32, n: usize| ((v - o) / s).clamp(0.0, n as f32);
    let (j0, j1) = (near(lo.x, f.x_at(0), w, cols).ceil() as usize, near(hi.x, f.x_at(0), w, cols).floor() as usize);
    let (i0, i1) = (near(lo.z, f.z_at(0), d, rows).ceil() as usize, near(hi.z, f.z_at(0), d, rows).floor() as usize);
    let y = |i: usize, j: usize| f.heights()[(i, j)] * f.scale().y;
    // 底下的地最高到哪里
    let mut top = f32::MIN;
    for j in j0.saturating_sub(1)..=(j1 + 1).min(cols) {
        for i in i0.saturating_sub(1)..=(i1 + 1).min(rows) {
            top = top.max(y(i, j));
        }
    }
    for j in j0..=j1 {
        for i in i0..=i1 {
            let g = Vector::new(f.x_at(j), y(i, j), f.z_at(i));
            if g.y < lo.y - reach || g.x < lo.x || g.x > hi.x || g.z < lo.z || g.z > hi.z {
                continue;
            }
            // 比两旁都连成的线高，才可能顶着。这片地到头了，看不见那边是不是低下去，一律算
            let ridge = |a: Option<(usize, usize)>, b: (usize, usize)| match a {
                Some(a) if b.0 <= rows && b.1 <= cols => g.y - (y(a.0, a.1) + y(b.0, b.1)) * 0.5,
                _ => BUMP,
            };
            let up = ridge(i.checked_sub(1).map(|i| (i, j)), (i + 1, j)).max(ridge(j.checked_sub(1).map(|j| (i, j)), (i, j + 1)));
            if up < BUMP {
                continue;
            }
            let Some((tri, n, _)) = under(f, g) else { continue };
            // 顺着地面的朝向往下，从东西的哪个面出去
            let (q, down) = (to.inverse_transform_point(g), to.rotation.inverse() * -n);
            let Some(deep) = h.exit(q, down).filter(|d| *d > -reach) else { continue };
            let id = PackedFeatureId::face((i * (cols + 1) + j) as u32);
            out.push(Hit { tri, n, on: g, at: q + down * deep, dist: -deep, id });
        }
    }
    // 横跨：顺着棱走，每过地面的一道棱量一次离地多高，两头都比它高的地方就是架着的
    let grid = |p: Vector| ((p.x - f.x_at(0)) / w, (p.z - f.z_at(0)) / d);
    let mut marks: Vec<(f32, bool)> = vec![];
    for (e, [a, b]) in h.edges.iter().enumerate() {
        let (a, b) = (h.tips[*a as usize], h.tips[*b as usize]);
        let (p, q) = (to.transform_point(a), to.transform_point(b));
        if p.y.min(q.y) > top + reach || (p.x - q.x).hypot(p.z - q.z) < SHORT {
            continue;
        }
        let ((u0, v0), (u1, v1)) = (grid(p), grid(q));
        marks.clear();
        marks.extend([(0.0, false), (1.0, false)]);
        for (s0, s1, last) in [(u0, u1, cols as f32), (v0, v1, rows as f32), (u0 + v0, u1 + v1, f32::MAX)] {
            let (lo, hi) = (s0.min(s1).max(0.0).ceil(), s0.max(s1).min(last).floor());
            for k in 0..(hi - lo + 1.0).max(0.0) as usize {
                let line = lo + k as f32;
                let s = (line - s0) / (s1 - s0);
                if s > 0.0 && s < 1.0 {
                    marks.push((s, last < f32::MAX && (line == 0.0 || line == last)));
                }
            }
        }
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gap = |s: f32| {
            let g = p.lerp(q, s);
            // 正好在边线上的，别因为差一丝丝算到外面去
            let hold = |v: f32, a: f32, b: f32| if (v - v.clamp(a, b)).abs() < 1e-3 { v.clamp(a, b) } else { v };
            let g = Vector::new(hold(g.x, f.x_at(0), f.x_at(cols)), g.y, hold(g.z, f.z_at(0), f.z_at(rows)));
            under(f, g).map(|(tri, n, o)| ((g - o).dot(n), tri, n, g))
        };
        for k in 1..marks.len() - 1 {
            let (s, rim) = marks[k];
            let Some((dist, tri, n, g)) = gap(s).filter(|x| x.0 < reach) else { continue };
            let (l, r) = (marks[k - 1].0, marks[k + 1].0);
            let flat = match (gap(l), gap(r)) {
                (Some(a), Some(b)) => a.0 + (b.0 - a.0) * (s - l) / (r - l).max(1e-6),
                _ => f32::MAX,
            };
            if rim || flat - dist > BUMP {
                out.push(Hit { tri, n, on: g - n * dist, at: a.lerp(b, s), dist, id: PackedFeatureId::edge((e * 64 + k % 64) as u32) });
            }
        }
    }
    out
}
impl QueryDispatcher for Rubble {
    /// 放在这里会不会插进地里。碰撞库自己不会答有棱角的东西和地面这一问，当成没碰着
    fn intersection_test(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape) -> Result<ShapeIntersection, Unsupported> {
        let hits = if let (Some(f), Some(h)) = (g1.as_heightfield(), Solid::of(g2)) {
            touch(f, &h, pos12, -SUNK)
        } else if let (Some(h), Some(f)) = (Solid::of(g1), g2.as_heightfield()) {
            touch(f, &h, &pos12.inverse(), -SUNK)
        } else {
            return Err(Unsupported);
        };
        Ok(ShapeIntersection::new(!hits.is_empty()))
    }
    fn distance(&self, _: &Pose, _: &dyn Shape, _: &dyn Shape) -> Result<ShapeDistance, Unsupported> {
        Err(Unsupported)
    }
    fn contact(&self, _: &Pose, _: &dyn Shape, _: &dyn Shape, _: f32) -> Result<Option<Contact>, Unsupported> {
        Err(Unsupported)
    }
    fn closest_points(&self, _: &Pose, _: &dyn Shape, _: &dyn Shape, _: f32) -> Result<ClosestPoints, Unsupported> {
        Err(Unsupported)
    }
    fn cast_shapes(&self, _: &Pose, _: Vector, _: &dyn Shape, _: &dyn Shape, _: ShapeCastOptions) -> Result<Option<ShapeCastHit>, Unsupported> {
        Err(Unsupported)
    }
    fn cast_shapes_nonlinear(&self, _: &NonlinearRigidMotion, _: &dyn Shape, _: &NonlinearRigidMotion, _: &dyn Shape, _: f32, _: f32, _: bool) -> Result<Option<ShapeCastHit>, Unsupported> {
        Err(Unsupported)
    }
}
impl<M: Default + Clone, C: Default + Copy> PersistentQueryDispatcher<M, C> for Rubble {
    fn contact_manifolds(&self, pos12: &Pose, g1: &dyn Shape, g2: &dyn Shape, reach: f32, all: &mut Vec<ContactManifold<M, C>>, _: &mut Option<ContactManifoldsWorkspace>) -> Result<(), Unsupported> {
        if [g1, g2].iter().any(|g| g.as_cuboid().is_some_and(|b| b.half_extents.length() > WHOLE)) {
            return Err(Unsupported);
        }
        let (hits, flip, turn) = if let (Some(f), Some(h)) = (g1.as_heightfield(), Solid::of(g2)) {
            (touch(f, &h, pos12, reach), false, *pos12)
        } else if let (Some(h), Some(f)) = (Solid::of(g1), g2.as_heightfield()) {
            let to = pos12.inverse();
            (touch(f, &h, &to, reach), true, to)
        } else {
            return Err(Unsupported);
        };
        let old = std::mem::take(all);
        for h in hits {
            let k = all.iter().position(|m| h.tri == if flip { m.subshape2 } else { m.subshape1 }).unwrap_or_else(|| {
                let same = old.iter().find(|m| h.tri == if flip { m.subshape2 } else { m.subshape1 });
                let (a, b) = if flip { (0, h.tri) } else { (h.tri, 0) };
                let mut m = ContactManifold::with_data(a, b, same.map_or_else(M::default, |m| m.data.clone()));
                let mine = turn.rotation.inverse() * -h.n;
                (m.local_n1, m.local_n2) = if flip { (mine, h.n) } else { (h.n, mine) };
                all.push(m);
                all.len() - 1
            });
            let fid = PackedFeatureId::face(h.tri);
            let mut c = TrackedContact::flipped(h.on, h.at, fid, h.id, h.dist, flip);
            // 接着上一步的力道算，才站得稳；从一块三角形挪到旁边那块也算同一个角
            let mine = |c: &TrackedContact<C>| if flip { c.fid1 } else { c.fid2 };
            if let Some(o) = old.iter().flat_map(|m| &m.points).find(|o| mine(o) == h.id) {
                c.data = o.data;
            }
            all[k].points.push(c);
        }
        Ok(())
    }
    fn contact_manifold_convex_convex(&self, _: &Pose, _: &dyn Shape, _: &dyn Shape, _: Option<&dyn NormalConstraints>, _: Option<&dyn NormalConstraints>, _: f32, _: &mut ContactManifold<M, C>) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
}
