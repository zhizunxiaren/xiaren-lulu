//! 基本形状、碎块和地形格子的网格。
use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Vtx {
    pub p: Vec3,
    pub n: Vec3,
    pub ins: Vec3,
}
/// 基本形状：圆柱的边数和段数、球的细分次数
pub(super) fn meshes(n: usize, rings: usize, fine: usize) -> (Vec<Vtx>, [std::ops::Range<u32>; 3]) {
    let mut v: Vec<Vtx> = vec![];
    let tri = |v: &mut Vec<Vtx>, mut t: [Vtx; 3]| {
        let n = (t[1].p - t[1].ins * 0.1 - t[0].p + t[0].ins * 0.1).cross(t[2].p - t[2].ins * 0.1 - t[0].p + t[0].ins * 0.1);
        if n.dot(t[0].n + t[1].n + t[2].n) < 0.0 {
            t.swap(1, 2);
        }
        v.extend(t);
    };
    // 倒角盒子：每个角 3 个点，分属 3 个面
    let c = |s: Vec3, a: usize| {
        let mut ins = s;
        ins[a] = 0.0;
        Vtx { p: s, n: Vec3::AXES[a] * s[a], ins }
    };
    let sg = [-1.0, 1.0];
    for a in 0..3 {
        let (b, d) = ((a + 1) % 3, (a + 2) % 3);
        let mk = |x: f32, y: f32, z: f32| {
            let mut s = Vec3::ZERO;
            s[a] = x;
            s[b] = y;
            s[d] = z;
            s
        };
        for x in sg {
            let q = [mk(x, -1.0, -1.0), mk(x, 1.0, -1.0), mk(x, 1.0, 1.0), mk(x, -1.0, 1.0)].map(|s| c(s, a));
            tri(&mut v, [q[0], q[1], q[2]]);
            tri(&mut v, [q[0], q[2], q[3]]);
            for y in sg {
                // 沿 d 方向的棱，连接 a 面和 b 面
                let (s0, s1) = (mk(x, y, -1.0), mk(x, y, 1.0));
                tri(&mut v, [c(s0, a), c(s1, a), c(s1, b)]);
                tri(&mut v, [c(s0, a), c(s1, b), c(s0, b)]);
            }
        }
    }
    for i in 0..8 {
        let s = vec3(sg[i & 1], sg[i >> 1 & 1], sg[i >> 2 & 1]);
        tri(&mut v, [c(s, 0), c(s, 1), c(s, 2)]);
    }
    let r0 = 0..v.len() as u32;
    let p = |i: usize, y: f32| {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        vec3(a.cos(), y, a.sin())
    };
    for i in 0..n {
        for k in 0..rings {
            let (y0, y1) = (k as f32 / rings as f32 * 2.0 - 1.0, (k + 1) as f32 / rings as f32 * 2.0 - 1.0);
            let m = |i, y| Vtx { p: p(i, y), n: p(i, 0.0), ins: Vec3::ZERO };
            tri(&mut v, [m(i, y0), m(i + 1, y0), m(i + 1, y1)]);
            tri(&mut v, [m(i, y0), m(i + 1, y1), m(i, y1)]);
        }
        for y in sg {
            let m = |q| Vtx { p: q, n: Vec3::Y * y, ins: Vec3::ZERO };
            tri(&mut v, [m(Vec3::Y * y), m(p(i, y)), m(p(i + 1, y))]);
        }
    }
    let r1 = r0.end..v.len() as u32;
    // 细分八面体球
    let mut t: Vec<[Vec3; 3]> = vec![];
    for i in 0..8 {
        t.push([Vec3::X * sg[i & 1], Vec3::Y * sg[i >> 1 & 1], Vec3::Z * sg[i >> 2 & 1]]);
    }
    for _ in 0..fine {
        t = t
            .into_iter()
            .flat_map(|[a, b, c]| {
                let (d, e, f) = ((a + b).normalize(), (b + c).normalize(), (a + c).normalize());
                [[a, d, f], [d, b, e], [f, e, c], [d, e, f]]
            })
            .collect();
    }
    for q in t {
        tri(&mut v, q.map(|p| Vtx { p, n: p, ins: Vec3::ZERO }));
    }
    let r2 = r1.end..v.len() as u32;
    (v, [r0, r1, r2])
}
/// 相邻三角形共用一样的顶点，显卡就不用重复算。返回每种形状在次序表里的段落
pub(super) fn share((v, rs): (Vec<Vtx>, [Range<u32>; 3]), verts: &mut Vec<Vtx>, idx: &mut Vec<u32>) -> [Range<u32>; 3] {
    let mut have: HashMap<[u32; 9], u32> = HashMap::new();
    rs.map(|r| {
        let a = idx.len() as u32;
        for x in &v[r.start as usize..r.end as usize] {
            idx.push(*have.entry(bytemuck::cast(*x)).or_insert_with(|| {
                verts.push(*x);
                verts.len() as u32 - 1
            }));
        }
        a..idx.len() as u32
    })
}
/// 地形格子的顶点次序。按区块排列，看不见的区块整块跳过；边缘的区块补成退化三角形，保证每块一样长
/// step 是每几格取一个点，远处的影子用粗的就够
pub(super) fn cells(step: usize) -> Vec<u32> {
    let mut idx: Vec<u32> = vec![];
    for b in 0..NB * NB {
        for z in (0..B).step_by(step) {
            for x in (0..B).step_by(step) {
                let (x, z) = (b % NB * B + x, b / NB * B + z);
                let (x1, z1) = ((x + step).min(N - 1), (z + step).min(N - 1));
                let at = |x: usize, z: usize| (z * N + x) as u32;
                if x < x1 && z < z1 {
                    idx.extend([at(x, z), at(x, z1), at(x1, z), at(x1, z), at(x, z1), at(x1, z1)]);
                } else {
                    idx.extend([0; 6]);
                }
            }
        }
    }
    idx
}
impl Renderer {
    /// 碎块的顶点在缓冲里的位置，没传过就现在传
    pub(super) fn hull_range(&mut self, h: &Arc<Hull>) -> std::ops::Range<u32> {
        let key = Arc::as_ptr(h) as usize;
        if let Some(r) = self.hull_map.get(&key) {
            return r.1.clone();
        }
        let mut v = vec![];
        for f in h.faces.iter().filter(|_| !h.smooth.is_empty()) {
            let at = |i: usize| Vtx { p: h.verts[f[i] as usize], n: h.smooth[f[i] as usize], ins: Vec3::ZERO };
            (1..f.len() - 1).for_each(|i| v.extend([at(0), at(i), at(i + 1)]));
        }
        for f in h.faces.iter().filter(|_| h.smooth.is_empty()) {
            let n = h.normal(f).normalize_or(Vec3::Y);
            let c = f.iter().map(|i| h.verts[*i as usize]).sum::<Vec3>() / f.len() as f32;
            // 几块拼的，朝里的面是真的朝里
            let n = if h.cells.is_empty() && n.dot(c) < 0.0 { -n } else { n };
            for i in 1..f.len() - 1 {
                let mut t = [f[0], f[i], f[i + 1]].map(|i| h.verts[i as usize]);
                if (t[1] - t[0]).cross(t[2] - t[0]).dot(n) < 0.0 {
                    t.swap(1, 2);
                }
                v.extend(t.map(|p| Vtx { p, n, ins: Vec3::ZERO }));
            }
        }
        if self.hull_at as usize + v.len() > HULL_VERTS {
            self.hull_at = 0;
            self.hull_map.clear();
        }
        let r = self.hull_at..self.hull_at + v.len() as u32;
        self.queue.write_buffer(&self.hulls, self.hull_at as u64 * 36, bytemuck::cast_slice(&v));
        self.hull_at = r.end;
        self.hull_map.insert(key, (h.clone(), r.clone()));
        r
    }
}
