//! 绳子和布怎么画。绳子是一节节首尾相接的圆柱，和别的部件同一批画，不多一次绘制；
//! 布每帧把网格写进碎块缓冲的末尾，每块布画一次，影子再一次。
use super::mesh::Vtx;
use super::*;

/// 绳子的外观编号，见 scene.wgsl
const ROPE: u32 = 12;
const CLOTH: u32 = 13;
/// 拧一圈有多长，是半径的几倍。和着色器里的一致
const LAY: f32 = 7.0;

/// 被酸蚀了几成：没烧焦、没融化，却比原来轻了的铁和石头
pub(super) fn etch(p: &Part, m: &Material) -> f32 {
    if !matches!(crate::view::guise::like(m, 18.0), 2 | 3) || p.mix.is_some() || p.char > 0.0 || p.t > m.melt - 5.0 {
        return 0.0;
    }
    ((1.0 - p.mass / p.mass0) * 2.6).clamp(0.0, 1.0)
}
/// 过 b、c 两点的圆滑曲线，k 从 0 到 1；a 和 d 是前后的邻居
fn curve(a: Vec3, b: Vec3, c: Vec3, d: Vec3, k: f32) -> Vec3 {
    let (k2, k3) = (k * k, k * k * k);
    0.5 * (2.0 * b + (c - a) * k + (2.0 * a - 5.0 * b + 4.0 * c - d) * k2 + (3.0 * b - a - 3.0 * c + d) * k3)
}
/// 把一根绳子变成圆柱。fine 是每两点之间分几节
pub(super) fn rope(s: &Strand, fine: usize, put: &mut dyn FnMut(Inst)) {
    let n = s.pts.len();
    if n < 2 {
        return;
    }
    let at = |i: isize| {
        // 两头各补一个对称的点
        let l = n as isize - 1;
        let i2 = i.clamp(0, l) as usize;
        if i < 0 { s.pts[0] * 2.0 - s.pts[1] } else if i > l { s.pts[n - 1] * 2.0 - s.pts[n - 2] } else { s.pts[i2] }
    };
    let val = |v: &[f32], x: f32, or: f32| {
        let i = (x as usize).min(n - 1);
        let (a, b) = (v.get(i).copied().unwrap_or(or), v.get(i + 1).or(v.get(i)).copied().unwrap_or(or));
        a + (b - a) * x.fract()
    };
    let (mut p, mut long) = (s.pts[0], 0.0f32);
    // 截面的朝向一节一节传下去，绳股才接得上
    let mut q = Quat::from_rotation_arc(Vec3::Y, (s.pts[1] - s.pts[0]).normalize_or(Vec3::Y));
    for i in 0..n - 1 {
        for k in 0..fine {
            let e = (k + 1) as f32 / fine as f32;
            let j = i as isize;
            let to = if fine == 1 { s.pts[i + 1] } else { curve(at(j - 1), at(j), at(j + 1), at(j + 2), e) };
            let d = to - p;
            let l = d.length();
            if l < 1e-4 || !l.is_finite() {
                continue;
            }
            q = (Quat::from_rotation_arc(q * Vec3::Y, d / l) * q).normalize();
            let x = i as f32 + e - 0.5 / fine as f32;
            let char = val(&s.char, x, 0.0);
            // 烧焦的地方变细。两头各多出一点，弯的地方不露缝
            let r = s.r * (1.0 - 0.45 * char);
            let mid = (p + to) / 2.0;
            put(Inst {
                pt: [mid.x, mid.y, mid.z, 1.0],
                q: q.to_array(),
                sl: [r, l / 2.0 + r * 0.35, r, ROPE as f32],
                ct: [s.color[0], s.color[1], s.color[2], val(&s.t, x, 20.0)],
                st: [val(&s.wet, x, 0.0), char, ((long + l / 2.0) / (s.r * LAY)).fract(), 0.0],
            });
            long += l;
            p = to;
        }
    }
}
/// 布上的一点：位置、朝向（长度带着湿度）、布上的坐标和烧焦
#[derive(Clone, Copy)]
struct Dot {
    p: Vec3,
    n: Vec3,
    uv: Vec2,
    burn: f32,
    wet: f32,
}
/// 把一块布变成两面的三角形。fine 是每格再分几份
pub(super) fn cloth(s: &Sheet, fine: usize, out: &mut Vec<Vtx>) {
    let (w, h) = (s.w, s.pts.len() / s.w.max(1));
    if w < 2 || h < 2 {
        return;
    }
    let at = |x: isize, y: isize| {
        let (cx, cy) = (x.clamp(0, w as isize - 1), y.clamp(0, h as isize - 1));
        let p = s.pts[cy as usize * w + cx as usize];
        // 边外面的点按里面的对称补出来
        let (ix, iy) = ((2 * cx - x).clamp(0, w as isize - 1), (2 * cy - y).clamp(0, h as isize - 1));
        if x == cx && y == cy { p } else { p * 2.0 - s.pts[iy as usize * w + ix as usize] }
    };
    let gone = |x: isize, y: isize| x >= 0 && y >= 0 && x < w as isize - 1 && y < h as isize - 1 && s.gone.get(y as usize * (w - 1) + x as usize).copied().unwrap_or(false);
    let cell = s.pts[0].distance(s.pts[1]).clamp(0.02, 0.6);
    let val = |v: &[f32], x: usize, y: usize, fx: f32, fy: f32, or: f32| {
        let g = |x: usize, y: usize| v.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or(or);
        let (a, b) = (g(x, y) + (g(x + 1, y) - g(x, y)) * fx, g(x, y + 1) + (g(x + 1, y + 1) - g(x, y + 1)) * fx);
        a + (b - a) * fy
    };
    let (gw, gh) = ((w - 1) * fine + 1, (h - 1) * fine + 1);
    let mut dots: Vec<Dot> = Vec::with_capacity(gw * gh);
    for j in 0..gh {
        for i in 0..gw {
            let (x, y) = (i / fine, j / fine);
            let (fx, fy) = ((i % fine) as f32 / fine as f32, (j % fine) as f32 / fine as f32);
            let (xi, yi) = (x as isize, y as isize);
            let p = if fine == 1 {
                s.pts[y * w + x]
            } else {
                let row = |k: isize| curve(at(xi - 1, yi + k), at(xi, yi + k), at(xi + 1, yi + k), at(xi + 2, yi + k), fx);
                curve(row(-1), row(0), row(1), row(2), fy)
            };
            let hot = ((val(&s.t, x, y, fx, fy, 20.0) - 480.0) / 900.0).clamp(0.0, 1.0);
            let char = val(&s.char, x, y, fx, fy, 0.0).clamp(0.0, 1.0);
            let burn = if hot > 0.0 { 1.0 + hot } else { char };
            dots.push(Dot { p, n: Vec3::Y, uv: vec2(i as f32, j as f32) * cell / fine as f32, burn, wet: val(&s.wet, x, y, fx, fy, 0.0) });
        }
    }
    for j in 0..gh {
        for i in 0..gw {
            let g = |i: usize, j: usize| dots[j * gw + i].p;
            let (a, b) = (g((i + 1).min(gw - 1), j) - g(i.saturating_sub(1), j), g(i, (j + 1).min(gh - 1)) - g(i, j.saturating_sub(1)));
            dots[j * gw + i].n = a.cross(b).normalize_or(Vec3::Y);
        }
    }
    let lost = |i: usize, j: usize| gone((i / fine) as isize, (j / fine) as isize);
    // 烧穿的洞：洞边的点往里参差地缩，不是一格格的方洞
    if s.gone.iter().any(|g| *g) {
        let old: Vec<Vec3> = dots.iter().map(|d| d.p).collect();
        for j in 0..gh {
            for i in 0..gw {
                let (mut to, mut all) = (Vec3::ZERO, 0);
                for (di, dj) in [(0isize, 0isize), (-1, 0), (0, -1), (-1, -1)] {
                    let (ci, cj) = (i as isize + di, j as isize + dj);
                    if ci < 0 || cj < 0 || ci as usize >= gw - 1 || cj as usize >= gh - 1 {
                        continue;
                    }
                    if !lost(ci as usize, cj as usize) {
                        let q = |x: usize, y: usize| old[y * gw + x];
                        let (x, y) = (ci as usize, cj as usize);
                        to += (q(x, y) + q(x + 1, y) + q(x, y + 1) + q(x + 1, y + 1)) / 4.0;
                        all += 1;
                    }
                }
                if (1..4).contains(&all) && !(i == 0 || j == 0 || i == gw - 1 || j == gh - 1) {
                    let k = ((i * 73 + j * 151) as f32 * 0.618).fract();
                    let d = &mut dots[j * gw + i];
                    d.p = d.p.lerp(to / all as f32, 0.15 + 0.75 * k);
                    // 烧出来的洞一圈焦边，撕开的口子干干净净
                    if d.burn > 0.3 {
                        d.burn = d.burn.max(0.9);
                    }
                }
            }
        }
    }
    // 两面隔开一点，各朝各的方向
    let side = |d: &Dot, f: f32| Vtx { p: d.p + d.n * f * 0.005, n: d.n * f * (1.0 + d.wet.clamp(0.0, 1.0) * 0.4546), ins: vec3(d.uv.x, d.uv.y, d.burn) };
    for j in 0..gh - 1 {
        for i in 0..gw - 1 {
            if lost(i, j) {
                continue;
            }
            let c = [&dots[j * gw + i], &dots[j * gw + i + 1], &dots[(j + 1) * gw + i + 1], &dots[(j + 1) * gw + i]];
            for (f, o) in [(1.0, [0, 1, 2, 0, 2, 3]), (-1.0, [0, 2, 1, 0, 3, 2])] {
                out.extend(o.map(|k| side(c[k], f)));
            }
        }
    }
}
type Lists = [Vec<Inst>; SHAPES];
impl Renderer {
    /// 挑出看得见、投影子的绳子和布，加进这一帧要画的东西里
    pub(super) fn pick_soft(&mut self, sim: &Sim, f: &Frame, trail: &mut Trail, lists: &mut Lists, dark: &mut Lists, hulls: &mut Vec<(Range<u32>, Inst, bool, bool)>) {
        let (ropes, sheets) = (sim.strands(), sim.sheets());
        let ball = |p: &[Vec3]| {
            let mid = p.iter().sum::<Vec3>() / p.len().max(1) as f32;
            (mid, p.iter().map(|q| q.distance(mid)).fold(0.0, f32::max) + 0.1)
        };
        for s in ropes.iter().chain(&self.strands) {
            let (mid, r) = ball(&s.pts);
            let (show, cast) = (f.shows(mid, r), f.casts(mid, r));
            if !show && !cast {
                continue;
            }
            let fine = if f.tier > 0 && mid.distance(f.eye) - r < 9.0 { 2 } else { 1 };
            let mut all = vec![];
            rope(s, fine, &mut |i| {
                all.push(i);
                if show {
                    lists[CORD].push(i);
                }
                if cast {
                    dark[CORD].push(i);
                }
            });
            if show {
                trail.rope(s.id, &all);
            }
        }
        let mut v: Vec<Vtx> = vec![];
        // 近的先画：布太多、缓冲装不下时，少的是最远的
        let mut all: Vec<(&Sheet, Vec3, f32)> = sheets.iter().chain(&self.sheets).map(|s| (s, ball(&s.pts))).map(|(s, b)| (s, b.0, b.1)).collect();
        all.sort_by(|a, b| a.1.distance(f.eye).total_cmp(&b.1.distance(f.eye)));
        for (s, mid, r) in all {
            let (show, cast) = (f.shows(mid, r), f.casts(mid, r));
            if !show && !cast {
                continue;
            }
            let a = v.len();
            cloth(s, if f.tier > 0 && mid.distance(f.eye) - r < 9.0 && v.len() < SOFT_VERTS / 2 { 2 } else { 1 }, &mut v);
            if v.len() > SOFT_VERTS {
                v.truncate(a);
                break;
            }
            let t = s.t.iter().sum::<f32>() / s.t.len().max(1) as f32;
            let at = |n: usize| (HULL_VERTS + n) as u32;
            let i = Inst { pt: [mid.x, mid.y, mid.z, 2.2], q: Quat::IDENTITY.to_array(), sl: [1.0, 1.0, 1.0, CLOTH as f32], ct: [s.color[0], s.color[1], s.color[2], t.min(400.0)], st: [0.0, 0.0, 0.5, 0.0] };
            if show {
                trail.sheet(s.id, at(a)..at(v.len()), &i);
            }
            hulls.push((at(a)..at(v.len()), i, false, show));
        }
        if !v.is_empty() {
            self.queue.write_buffer(&self.hulls, HULL_VERTS as u64 * 36, bytemuck::cast_slice(&v));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(n: usize) -> Strand {
        let f = |i: usize| i as f32 / (n - 1) as f32;
        let pts = (0..n).map(|i| vec3(f(i) * 2.0, 2.0 - 3.0 * f(i) * (1.0 - f(i)), (f(i) * 7.0).sin() * 0.2)).collect();
        Strand { id: 0, pts, r: 0.02, mat: Default::default(), color: [0.7, 0.5, 0.3], t: vec![20.0; n], wet: vec![0.0; n], char: (0..n).map(f).collect() }
    }
    fn flag(w: usize, h: usize) -> Sheet {
        let pts = (0..w * h).map(|i| vec3((i % w) as f32 * 0.2, 2.0 - (i / w) as f32 * 0.2, ((i % w) as f32).sin() * 0.05)).collect();
        let n = w * h;
        Sheet { id: 0, w, pts, mat: Default::default(), color: [0.7, 0.2, 0.2], t: vec![20.0; n], wet: vec![1.0; n], char: vec![0.0; n], gone: vec![false; (w - 1) * (h - 1)] }
    }
    /// 每一节的头接着上一节的尾，绳股的花纹也接得上
    #[test]
    fn ropes_have_no_gaps() {
        for fine in [1, 2] {
            let (s, mut l) = (line(14), vec![]);
            rope(&s, fine, &mut |i| l.push(i));
            assert_eq!(l.len(), 13 * fine);
            let end = |i: &Inst, k: f32| {
                let q = Quat::from_array(i.q);
                (vec3(i.pt[0], i.pt[1], i.pt[2]) + q * Vec3::Y * (i.sl[1] - i.sl[0] * 0.35) * k, q)
            };
            for w in l.windows(2) {
                let ((a, qa), (b, qb)) = (end(&w[0], 1.0), end(&w[1], -1.0));
                assert!(a.distance(b) < 1e-3, "两节之间断开 {}", a.distance(b));
                // 截面没有突然打转
                assert!((qa * Vec3::X).dot(qb * Vec3::X) > 0.85);
                let lay = |i: &Inst, k: f32| i.st[2] + k * (i.sl[1] - i.sl[0] * 0.35) / (s.r * LAY);
                let d = (lay(&w[0], 1.0) - lay(&w[1], -1.0)).rem_euclid(1.0);
                assert!(d.min(1.0 - d) < 0.02, "绳股错开了 {d}");
            }
            assert!(l.last().unwrap().sl[0] < l[0].sl[0] * 0.7, "烧焦的一头没有变细");
        }
    }
    /// 布有两面，烧掉的格子不画，湿度藏在法线的长度里；少给了数也不会崩
    #[test]
    fn cloth_has_two_sides_and_holes() {
        let mut s = flag(6, 5);
        let mut whole = vec![];
        cloth(&s, 1, &mut whole);
        assert_eq!(whole.len(), 5 * 4 * 12);
        assert!(whole.iter().all(|v| v.p.is_finite() && ((v.n.length() - 1.0) * 2.2 - 1.0).abs() < 0.01));
        for t in whole.chunks(3) {
            let n = (t[1].p - t[0].p).cross(t[2].p - t[0].p);
            assert!(n.dot(t[0].n) > 0.0, "三角形的正面和法线不在一边，会整片看不见");
        }
        s.gone[7] = true;
        for (fine, lost) in [(1, 12), (2, 48)] {
            let (mut a, mut b) = (vec![], vec![]);
            cloth(&flag(6, 5), fine, &mut a);
            cloth(&s, fine, &mut b);
            assert_eq!(a.len() - b.len(), lost);
            assert!(b.iter().all(|v| v.ins.z == 0.0), "撕开的口子不该有焦边");
            let mut burnt = s.clone();
            [8, 9, 14, 15].iter().for_each(|k| burnt.char[*k] = 0.5);
            b.clear();
            cloth(&burnt, fine, &mut b);
            assert!(b.iter().any(|v| v.ins.z > 0.8), "烧穿的洞边没有焦");
        }
        let mut out = vec![];
        cloth(&Sheet { t: vec![], wet: vec![], char: vec![], gone: vec![], ..s.clone() }, 2, &mut out);
        cloth(&Sheet { w: 0, pts: vec![], ..s.clone() }, 2, &mut out);
        cloth(&Sheet { w: 6, pts: s.pts[..6].to_vec(), ..s }, 2, &mut out);
        rope(&Strand { pts: vec![Vec3::ZERO; 5], ..line(5) }, 2, &mut |_| panic!("没有长度的绳子不该画"));
        rope(&Strand { t: vec![], wet: vec![], char: vec![], ..line(5) }, 2, &mut |_| {});
        rope(&Strand { pts: vec![], ..line(5) }, 2, &mut |_| {});
    }
    #[test]
    fn marks_do_not_mix() {
        for look in 0..14u32 {
            for (etch, power) in [(0.0, 0.0), (0.4, 0.0), (1.0, 1.5), (0.0, 0.5)] {
                let m = mark(look, etch, power);
                assert_eq!(m & 31, look);
                assert_eq!((m >> 5) & 7, (etch * 7.0f32).ceil() as u32);
                assert_eq!(((m & LIVE) != 0, (m & FLOW) != 0), (power > WEAK, power > 0.0 && power <= WEAK));
                assert_eq!(m as f32 as u32, m);
            }
        }
    }
}
