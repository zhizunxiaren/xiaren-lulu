//! 凸多面体：断裂时按 Voronoi 切分，渲染时三角化。
use crate::content::lang::Prim;
use crate::base::math::*;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hull {
    pub verts: Vec<Vec3>,
    /// 每个面按逆时针（从外看）列出顶点
    pub faces: Vec<Vec<u16>>,
    /// 每个顶点的法线。有它就按圆滑的表面画，形状也不一定是凸的
    pub smooth: Vec<Vec3>,
    /// 形状不是凸的时候，它由这几块凸的拼成，碰撞和破碎用它们。凸的是空的
    pub cells: Vec<Hull>,
}

#[derive(Debug, Clone)]
pub enum Shape {
    Box,
    Cyl(f32),
    Sph,
    Hull(std::sync::Arc<Hull>),
}

impl Hull {
    pub fn cuboid(h: Vec3) -> Hull {
        let v = (0..8)
            .map(|i| vec3([-h.x, h.x][i & 1], [-h.y, h.y][i >> 1 & 1], [-h.z, h.z][i >> 2 & 1]))
            .collect();
        Hull {
            verts: v,
            faces: vec![
                vec![0, 4, 6, 2],
                vec![1, 3, 7, 5],
                vec![0, 1, 5, 4],
                vec![2, 6, 7, 3],
                vec![0, 2, 3, 1],
                vec![4, 5, 7, 6],
            ],
            ..Default::default()
        }
    }
    pub fn cylinder(r: f32, hh: f32, taper: f32, n: usize) -> Hull {
        let mut v = vec![];
        for (y, k) in [(-hh, 1.0), (hh, taper.max(0.02))] {
            for i in 0..n {
                let a = std::f32::consts::TAU * i as f32 / n as f32;
                v.push(vec3(a.cos() * r * k, y, a.sin() * r * k));
            }
        }
        let n = n as u16;
        let mut f = vec![(0..n).collect::<Vec<_>>(), (n..2 * n).rev().collect()];
        for i in 0..n {
            let j = (i + 1) % n;
            f.push(vec![i, n + i, n + j, j]);
        }
        Hull { verts: v, faces: f, ..Default::default() }
    }
    pub fn sphere(r: Vec3) -> Hull {
        Hull::ball(r, 6, 10)
    }
    /// 球，横着分 lat 圈，竖着分 lon 瓣
    pub fn ball(r: Vec3, lat: usize, lon: usize) -> Hull {
        let mut v = vec![vec3(0.0, -r.y, 0.0)];
        for i in 1..lat {
            let p = std::f32::consts::PI * i as f32 / lat as f32;
            for j in 0..lon {
                let a = std::f32::consts::TAU * j as f32 / lon as f32;
                v.push(vec3(p.sin() * a.cos(), -p.cos(), p.sin() * a.sin()) * r);
            }
        }
        v.push(vec3(0.0, r.y, 0.0));
        let id = |i: usize, j: usize| (1 + (i - 1) * lon + j % lon) as u16;
        let top = (v.len() - 1) as u16;
        let mut f = vec![];
        for j in 0..lon {
            f.push(vec![0, id(1, j), id(1, j + 1)]);
            f.push(vec![top, id(lat - 1, j + 1), id(lat - 1, j)]);
            for i in 1..lat - 1 {
                f.push(vec![id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        Hull { verts: v, faces: f, ..Default::default() }
    }
    pub fn of(shape: &Shape, size: Vec3) -> Hull {
        match shape {
            Shape::Box => Hull::cuboid(size),
            Shape::Cyl(t) => Hull::cylinder(size.x, size.y, *t, 10),
            Shape::Sph => Hull::sphere(size),
            Shape::Hull(h) => h.scaled(size),
        }
    }
    pub fn scaled(&self, size: Vec3) -> Hull {
        Hull {
            verts: self.verts.iter().map(|v| *v * size).collect(),
            faces: self.faces.clone(),
            smooth: self.smooth.clone(),
            cells: self.cells.iter().map(|c| c.scaled(size)).collect(),
        }
    }
    /// 包住全部顶点的凸形
    pub fn wrap(&self) -> Hull {
        let Ok((verts, tris)) = rapier3d::parry::transformation::try_convex_hull(&self.verts) else { return self.clone() };
        Hull { verts, faces: tris.iter().map(|t| t.iter().map(|i| *i as u16).collect()).collect(), ..Default::default() }
    }
    pub fn normal(&self, f: &[u16]) -> Vec3 {
        let p = |i: usize| self.verts[f[i] as usize];
        let mut n = Vec3::ZERO;
        for i in 1..f.len() - 1 {
            n += (p(i) - p(0)).cross(p(i + 1) - p(0));
        }
        n
    }
    /// 体积、重心、表面积
    pub fn measure(&self) -> (f32, Vec3, f32) {
        let (mut vol, mut c, mut area) = (0.0, Vec3::ZERO, 0.0);
        let o = self.verts.iter().sum::<Vec3>() / self.verts.len().max(1) as f32;
        for f in &self.faces {
            area += self.normal(f).length() / 2.0;
            let a = self.verts[f[0] as usize] - o;
            for i in 1..f.len() - 1 {
                let (b, d) = (self.verts[f[i] as usize] - o, self.verts[f[i + 1] as usize] - o);
                let v = a.dot(b.cross(d)) / 6.0;
                vol += v;
                c += (a + b + d) / 4.0 * v;
            }
        }
        (vol.abs(), if vol.abs() > 1e-12 { o + c / vol } else { o }, area)
    }
    /// 保留 n·x <= d 的一侧
    pub fn clip(&self, n: Vec3, d: f32) -> Option<Hull> {
        let s: Vec<f32> = self.verts.iter().map(|v| n.dot(*v) - d).collect();
        if s.iter().all(|x| *x <= 1e-6) {
            return Some(self.clone());
        }
        if s.iter().all(|x| *x >= -1e-6) {
            return None;
        }
        let mut out = Hull::default();
        let mut map = vec![u16::MAX; self.verts.len()];
        let mut cuts: Vec<((u16, u16), u16)> = vec![];
        for f in &self.faces {
            let mut g = vec![];
            for i in 0..f.len() {
                let (a, b) = (f[i] as usize, f[(i + 1) % f.len()] as usize);
                if s[a] <= 0.0 {
                    if map[a] == u16::MAX {
                        map[a] = out.verts.len() as u16;
                        out.verts.push(self.verts[a]);
                    }
                    g.push(map[a]);
                }
                if (s[a] <= 0.0) != (s[b] <= 0.0) {
                    let key = (a.min(b) as u16, a.max(b) as u16);
                    let id = cuts.iter().find(|c| c.0 == key).map(|c| c.1).unwrap_or_else(|| {
                        let t = s[a] / (s[a] - s[b]);
                        out.verts.push(self.verts[a].lerp(self.verts[b], t));
                        let id = out.verts.len() as u16 - 1;
                        cuts.push((key, id));
                        id
                    });
                    g.push(id);
                }
            }
            if g.len() >= 3 {
                out.faces.push(g);
            }
        }
        // 封口：切点绕法线排序
        let mut cap: Vec<u16> = cuts.iter().map(|c| c.1).collect();
        if cap.len() >= 3 {
            let c = cap.iter().map(|i| out.verts[*i as usize]).sum::<Vec3>() / cap.len() as f32;
            let u = n.any_orthonormal_vector();
            let w = n.cross(u);
            let ang = |i: &u16| {
                let p = out.verts[*i as usize] - c;
                p.dot(w).atan2(p.dot(u))
            };
            cap.sort_by(|a, b| ang(a).total_cmp(&ang(b)));
            out.faces.push(cap);
        }
        (out.faces.len() >= 4).then_some(out)
    }
    /// 以种子点做 Voronoi 切分；`stretch` 把距离沿各轴缩放，得到长条形碎片
    pub fn voronoi(&self, seeds: &[Vec3], stretch: Vec3) -> Vec<Hull> {
        (0..seeds.len()).filter_map(|i| self.region(seeds, i, stretch)).collect()
    }
    /// 离第 i 个种子最近的那一片
    pub(crate) fn region(&self, seeds: &[Vec3], i: usize, stretch: Vec3) -> Option<Hull> {
        let (k2, a) = (stretch * stretch, seeds[i]);
        let mut h = self.clone();
        for (j, b) in seeds.iter().enumerate() {
            if i != j {
                let n = (*b - a) * k2;
                if n.length() < 1e-9 {
                    continue;
                }
                let l = n.length();
                h = h.clip(n / l, n.dot((a + *b) / 2.0) / l)?;
            }
        }
        Some(h)
    }
    pub fn recenter(mut self) -> (Hull, Vec3) {
        let c = self.measure().1;
        self.shift(-c);
        (self, c)
    }
}

/// 体积、表面积
pub fn measure(shape: &Shape, s: Vec3) -> (f32, f32) {
    use std::f32::consts::PI;
    match shape {
        Shape::Box => (8.0 * s.x * s.y * s.z, 8.0 * (s.x * s.y + s.y * s.z + s.x * s.z)),
        Shape::Cyl(t) => {
            let (r, q, h) = (s.x, s.x * t, s.y * 2.0);
            let sl = (h * h + (r - q) * (r - q)).sqrt();
            (PI * h / 3.0 * (r * r + r * q + q * q), PI * (r * r + q * q + (r + q) * sl))
        }
        Shape::Sph => {
            let r = (s.x * s.y * s.z).cbrt();
            (4.0 / 3.0 * PI * r * r * r, 4.0 * PI * r * r)
        }
        Shape::Hull(h) => {
            let h = h.scaled(s);
            (h.measure().0, h.bare())
        }
    }
}
/// 外接盒半边长（局部坐标）
pub fn half_extents(shape: &Shape, s: Vec3) -> Vec3 {
    match shape {
        Shape::Hull(h) => h.verts.iter().fold(Vec3::ZERO, |a, v| a.max(v.abs())) * s,
        _ => s,
    }
}
impl From<(Prim, f32)> for Shape {
    fn from(p: (Prim, f32)) -> Self {
        match p.0 {
            Prim::Box => Shape::Box,
            Prim::Cyl => Shape::Cyl(p.1),
            Prim::Sph => Shape::Sph,
        }
    }
}
