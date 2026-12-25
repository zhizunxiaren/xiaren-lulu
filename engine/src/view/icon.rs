//! 东西的小图标：照真实的外形、颜色和烧焦的样子，在处理器上画成一张小图。
//! 长条的东西斜着放，重的一头朝右上；其余的从斜上方看。
use crate::base::math::*;
use crate::world::stream::Ghost;

/// 图标的边长（像素）
pub const SIDE: usize = 96;
/// 四周留空几成
const EDGE: f32 = 0.05;
/// 圆柱最细画多粗（占边长几成），再细就看不清了
const THIN: f32 = 0.014;
/// 光从左上前方来
const LIGHT: Vec3 = vec3(-0.46, 0.70, 0.55);

struct Solid {
    pos: Vec3,
    inv: Quat,
    half: Vec3,
    kind: u8,
    taper: f32,
    round: f32,
    look: u32,
    color: Vec3,
    /// 画面上占哪一块：左、下、右、上
    area: [f32; 4],
}
impl Solid {
    fn dist(&self, p: Vec3) -> f32 {
        let q = self.inv * (p - self.pos);
        let h = self.half;
        match self.kind {
            1 => {
                let r = h.x * mix(1.0, self.taper, (q.y / h.y * 0.5 + 0.5).clamp(0.0, 1.0));
                let d = vec2(vec2(q.x, q.z * h.x / h.z).length() - r, q.y.abs() - h.y) + self.round;
                (d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - self.round) * 0.9
            }
            2 => ((q / h).length() - 1.0) * h.min_element(),
            _ => {
                let bump = if self.look == 2 { (noise(q / h * 1.6 + h * 40.0) - 0.5) * 0.9 * self.round } else { 0.0 };
                let d = q.abs() - h + self.round;
                (d.max(Vec3::ZERO).length() + d.max_element().min(0.0) - self.round + bump) * 0.8
            }
        }
    }
    /// 这一点本来的颜色，带上材料的纹路
    fn paint(&self, p: Vec3, unit: f32) -> Vec3 {
        let q = self.inv * (p - self.pos);
        let grain = match self.look {
            1 => {
                // 木纹顺着长边走
                let k = self.half.max_position();
                let (a, b) = (q[(k + 1) % 3], q[(k + 2) % 3]);
                0.78 + 0.44 * noise(vec3(a * 9.0, b * 9.0, q[k] * 0.9) / unit)
            }
            2 | 7 => 0.80 + 0.40 * noise(q * 14.0 / unit),
            // 盘起来的绳子，一圈套一圈
            6 if self.kind == 1 && self.half.y < self.half.x * 0.6 => {
                let r = vec2(q.x, q.z).length();
                let u = if q.y.abs() > self.half.y * 0.85 { r } else { q.y } / self.half.x * 5.0;
                let bump = (1.0 - ((u - u.floor()) * 2.0 - 1.0).powi(2)).max(0.0).sqrt();
                (0.40 + 0.70 * bump) * if r < self.half.x * 0.34 { 0.25 } else { 1.0 }
            }
            5 | 8 => 0.70 + 0.60 * noise(q * 26.0 / unit),
            6 => 0.88 + 0.24 * noise(q * 40.0 / unit),
            _ => 1.0,
        };
        self.color * grain
    }
}
fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
fn dot([x, y, z]: [i32; 3]) -> f32 {
    let n = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ z.wrapping_mul(1274126177)) as u32;
    let n = (n ^ n >> 13).wrapping_mul(1103515245);
    ((n ^ n >> 16) & 0xffff) as f32 / 65535.0
}
/// 平滑的随机起伏，0..1
fn noise(p: Vec3) -> f32 {
    let (i, f) = (p.floor(), p - p.floor());
    let f = f * f * (3.0 - 2.0 * f);
    let i = i.to_array().map(|v| v as i32);
    let at = |x, y, z| dot([i[0] + x, i[1] + y, i[2] + z]);
    let row = |y, z| mix(at(0, y, z), at(1, y, z), f.x);
    mix(mix(row(0, 0), row(1, 0), f.y), mix(row(0, 1), row(1, 1), f.y), f.z)
}
fn corners(g: &Ghost) -> impl Iterator<Item = Vec3> + '_ {
    (0..8).map(|k| g.pos + g.rot * (g.size * vec3(if k & 1 > 0 { 1.0 } else { -1.0 }, if k & 2 > 0 { 1.0 } else { -1.0 }, if k & 4 > 0 { 1.0 } else { -1.0 })))
}
/// 怎么转过来看。看的方向是 -Z，上是 +Y
fn turn(all: &[Ghost]) -> Quat {
    let pts: Vec<(Vec3, f32)> = all.iter().flat_map(|g| corners(g).map(|p| (p, g.size.element_product().max(1e-9)))).collect();
    let n = pts.len() as f32;
    let mid = pts.iter().map(|p| p.0).sum::<Vec3>() / n;
    let mut m = Mat3::ZERO;
    for (p, _) in &pts {
        let d = *p - mid;
        m += Mat3::from_cols(d * d.x, d * d.y, d * d.z);
    }
    // 最长的方向
    let mut l = vec3(0.31, 0.90, 0.27);
    for _ in 0..24 {
        l = (m * l).normalize_or(Vec3::Y);
    }
    let span = |a: Vec3| pts.iter().fold((f32::MAX, f32::MIN), |s, p| (s.0.min(p.0.dot(a)), s.1.max(p.0.dot(a))));
    let long = span(l).1 - span(l).0;
    let mut t = l.any_orthonormal_vector();
    let mut wide = 0.0;
    for k in 0..12 {
        let a = Quat::from_axis_angle(l, k as f32 * std::f32::consts::PI / 12.0) * l.any_orthonormal_vector();
        let s = span(a).1 - span(a).0;
        if s > wide {
            (t, wide) = (a, s);
        }
    }
    if long < wide * 1.7 {
        return Quat::from_rotation_x(0.50) * Quat::from_rotation_y(0.62);
    }
    // 重心偏向哪头，那头就朝右上
    let kg: f32 = pts.iter().map(|p| p.1).sum();
    let heavy = pts.iter().map(|p| p.0 * p.1).sum::<Vec3>() / kg;
    let (lo, hi) = span(l);
    if heavy.dot(l) < (lo + hi) / 2.0 - long * 0.02 {
        l = -l;
    }
    let flat = Quat::from_mat3(&Mat3::from_cols(t.cross(l), l, t.cross(l).cross(l))).normalize().inverse();
    Quat::from_rotation_z(-std::f32::consts::FRAC_PI_4) * Quat::from_rotation_x(-0.30) * Quat::from_rotation_y(0.95) * flat
}
/// 画成 SIDE 见方的一张图，每个像素红绿蓝和不透明度，颜色已经乘过不透明度
pub fn paint(all: &[Ghost]) -> Vec<u8> {
    if all.is_empty() { vec![0u8; SIDE * SIDE * 4] } else { paint_at(all, SIDE, turn(all)) }
}
/// 同上，自己定多大、怎么转过来看（看的方向是 -Z，上是 +Y）
pub fn paint_at(all: &[Ghost], side: usize, q: Quat) -> Vec<u8> {
    let mut out = vec![0u8; side * side * 4];
    let seen = all.iter().flat_map(corners).map(|p| q * p).fold((Vec3::MAX, Vec3::MIN), |a, p| (a.0.min(p), a.1.max(p)));
    let (mid, half) = ((seen.0 + seen.1) / 2.0, (seen.1 - seen.0) / 2.0);
    // 一格图标对应多少米
    let unit = (half.x.max(half.y) * 2.0 / (1.0 - EDGE * 2.0)).max(1e-3);
    let px = unit / side as f32;
    let back = half.z + unit * 0.2;
    let solids: Vec<Solid> = all.iter().map(|g| {
        let mut h = g.size.max(Vec3::splat(px * 0.6));
        if g.kind == 1 {
            (h.x, h.z) = (h.x.max(unit * THIN), h.z.max(unit * THIN));
        }
        let r = h.min_element();
        let pos = q * g.pos - mid;
        let wide = corners(g).map(|p| q * p - mid).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, p| [a[0].min(p.x), a[1].min(p.y), a[2].max(p.x), a[3].max(p.y)]);
        let more = unit * THIN + px * 2.0;
        let c = Vec3::from_array(g.color) * (1.0 - 0.82 * g.char.clamp(0.0, 1.0));
        Solid {
            pos,
            inv: (q * g.rot).inverse(),
            half: h,
            kind: g.kind,
            taper: g.taper,
            round: r * match g.look { 2 => 0.55, 5 | 8 => 0.5, 6 | 9 => 0.35, _ => 0.14 },
            look: g.look,
            color: c,
            area: [wide[0] - more, wide[1] - more, wide[2] + more, wide[3] + more],
        }
    }).collect();
    let light = LIGHT.normalize();
    let mut here: Vec<&Solid> = vec![];
    for y in 0..side {
        for x in 0..side {
            let at = vec2(x as f32 + 0.5 - side as f32 / 2.0, side as f32 / 2.0 - y as f32 - 0.5) * px;
            here.clear();
            here.extend(solids.iter().filter(|s| at.x > s.area[0] && at.x < s.area[2] && at.y > s.area[1] && at.y < s.area[3]));
            if here.is_empty() {
                continue;
            }
            let near = |p: Vec3| here.iter().map(|s| (s.dist(p), *s)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            // 往里走，记下最近擦过多远：边上的像素按这个淡出
            let (mut z, mut best) = (back, (f32::MAX, back));
            for _ in 0..48 {
                let d = near(at.extend(z)).0;
                if d < best.0 {
                    best = (d, z);
                }
                if d < px * 0.08 || z < -back {
                    break;
                }
                z -= d.max(px * 0.15);
            }
            let cover = (1.1 - best.0 / px).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let p = at.extend(best.1);
            let s = near(p).1;
            let e = px * 1.1;
            let d = |v: Vec3| s.dist(p + v * e) - s.dist(p - v * e);
            let n = vec3(d(Vec3::X), d(Vec3::Y), d(Vec3::Z)).normalize_or(Vec3::Z);
            // 缝里、绳子边上暗一点，看得出是两件东西
            let gap = (near(p + n * px * 3.0).0 / (px * 3.0)).clamp(0.0, 1.0);
            let sun = n.dot(light).max(0.0);
            let shiny = match s.look { 3 => 0.75, 4 | 9 | 10 => 0.65, 0 => 0.12, _ => 0.04 };
            let glint = n.dot((light + Vec3::Z).normalize()).max(0.0).powi(if s.look == 3 { 18 } else { 30 }) * shiny;
            let c = s.paint(p, unit) * (0.26 + 0.18 * n.y.max(0.0) + 0.92 * sun) * (0.45 + 0.55 * gap) + Vec3::splat(glint);
            // 深色的东西在深色底板上也要看得清轮廓
            let rim = (1.0 - n.z).clamp(0.0, 1.0).powi(3) * 0.07;
            let c = ((c + rim).clamp(Vec3::ZERO, Vec3::ONE)).powf(1.0 / 2.2) * cover * 255.0;
            let k = (y * side + x) * 4;
            out[k..k + 4].copy_from_slice(&[c.x as u8, c.y as u8, c.z as u8, (cover * 255.0) as u8]);
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn part(kind: u8, pos: Vec3, size: Vec3, look: u32, color: [f32; 3]) -> Ghost {
        Ghost { pos, rot: Quat::IDENTITY, size, kind, taper: if kind == 1 { 1.0 } else { 2.0 }, color, look, char: 0.0, soft: false }
    }
    fn ink(v: &[u8], x: usize, y: usize) -> [u8; 4] {
        v[(y * SIDE + x) * 4..][..4].try_into().unwrap()
    }
    /// 木棍绑石头：斜着放，石头在右上，四个边都没有画出去，两样东西颜色分得开
    #[test]
    fn stone_hammer_points_up_right() {
        let wood = part(1, Vec3::ZERO, vec3(0.02, 0.5, 0.02), 1, [0.5, 0.3, 0.12]);
        let stone = part(0, vec3(0.0, -0.5, 0.0), vec3(0.09, 0.07, 0.07), 2, [0.4, 0.4, 0.42]);
        let t = std::time::Instant::now();
        let v = paint(&[wood, stone]);
        assert!(t.elapsed().as_millis() < 60, "{:?}", t.elapsed());
        let n = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| y.flat_map(|y| x.clone().map(move |x| (x, y))).filter(|(x, y)| ink(&v, *x, *y)[3] > 128).count();
        let half = SIDE / 2;
        assert!(n(half..SIDE, 0..half) * 2 > n(0..half, half..SIDE) * 3, "重的一头要在右上");
        assert!(n(0..half, half..SIDE) > 40, "柄要看得见");
        assert!(n(0..half, 0..half) < 60 && n(half..SIDE, half..SIDE) < 60, "斜着放");
        assert!((0..SIDE).all(|k| [(k, 0), (k, SIDE - 1), (0, k), (SIDE - 1, k)].iter().all(|p| ink(&v, p.0, p.1)[3] == 0)), "画到边外了");
    }
    /// 烧焦的画得黑，空的什么都不画
    #[test]
    fn burnt_is_darker() {
        let w = part(0, Vec3::ZERO, Vec3::splat(0.3), 1, [0.5, 0.3, 0.12]);
        let sum = |g: Ghost| paint(&[g]).chunks(4).map(|c| c[0] as u32).sum::<u32>();
        assert!(sum(Ghost { char: 1.0, ..w }) * 3 < sum(w) * 2);
        assert!(paint(&[]).iter().all(|b| *b == 0));
    }
}
