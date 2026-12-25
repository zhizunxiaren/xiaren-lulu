//! 游戏的图标：晚霞里一座积木搭的灯塔，两道光扫过海面。窗口、任务栏和 exe 都用它。
//! 在处理器上照图形算出来，要多大画多大。
use engine::base::math::*;
use engine::view::icon::paint_at;
use engine::world::stream::Ghost;

use crate::hero::smooth;

/// exe 里放的几种大小，从大到小
pub const SIZES: [usize; 7] = [256, 128, 64, 48, 32, 24, 16];

fn brick(kind: u8, y: f32, r: f32, tall: f32, taper: f32, color: [f32; 3], look: u32) -> Ghost {
    Ghost { pos: vec3(0.0, y + tall, 0.0), rot: Quat::IDENTITY, size: vec3(r, tall, r), kind, taper, color, look, char: 0.0, soft: false }
}
/// 塔身一圈白一圈红，上面是灯室和尖顶，脚下一块带凸点的绿底板
fn tower() -> Vec<Ghost> {
    let (cream, red, dark) = ([0.86, 0.80, 0.68], [0.72, 0.13, 0.07], [0.09, 0.11, 0.16]);
    let mut v = vec![Ghost { size: vec3(0.74, 0.09, 0.74), ..brick(0, -0.18, 0.74, 0.09, 1.0, [0.16, 0.36, 0.10], 11) }];
    for (x, z) in [(-0.55, 0.55), (0.0, 0.55), (0.55, 0.55), (0.55, 0.0), (0.55, -0.55), (-0.55, 0.0)] {
        let s = brick(1, 0.0, 0.13, 0.035, 1.0, [0.19, 0.42, 0.12], 11);
        v.push(Ghost { pos: s.pos + vec3(x, 0.0, z), ..s });
    }
    for k in 0..5 {
        let r = 0.54 - 0.050 * k as f32;
        v.push(brick(1, 0.33 * k as f32, r, 0.165, 1.0 - 0.050 / r, if k % 2 == 0 { cream } else { red }, 11));
    }
    v.push(brick(1, 1.65, 0.45, 0.045, 1.0, dark, 11));
    v.push(brick(1, 1.74, 0.26, 0.17, 1.0, [1.0, 0.86, 0.42], 11));
    v.push(brick(1, 2.08, 0.42, 0.035, 1.0, dark, 11));
    v.push(brick(1, 2.15, 0.39, 0.17, 0.25, red, 11));
    v
}
fn over(under: Vec3, c: Vec3, a: f32) -> Vec3 {
    under.lerp(c, a.clamp(0.0, 1.0))
}
/// n 见方，每个像素红绿蓝和不透明度，颜色没有乘过不透明度
pub fn badge(n: usize) -> Vec<u8> {
    // 小图标先画大再缩，边才干净；太小时塔占得满一点才认得出
    let k = (256 / n).clamp(2, 8);
    let m = n * k;
    let small = 1.0 - smooth(24.0, 64.0, n as f32);
    let tall = 0.80 + 0.10 * small;
    let side = (m as f32 * tall) as usize;
    let art = paint_at(&tower(), side, Quat::from_rotation_x(0.16) * Quat::from_rotation_y(0.62));
    let (left, top) = ((m - side) / 2, (m as f32 * (0.955 - tall)) as usize);
    // 灯在图里的位置（占边长几成）
    let lamp = vec2(0.5, 0.955 - tall + tall * 0.215);
    let at = |x: usize, y: usize| -> [f32; 4] {
        let p = vec2(x as f32 + 0.5, y as f32 + 0.5) / m as f32;
        // 圆角方块
        let r = 0.21;
        let d = ((p - 0.5).abs() - 0.5 + r).max(Vec2::ZERO).length() - r;
        let a = (0.5 - d * m as f32).clamp(0.0, 1.0);
        if a <= 0.0 {
            return [0.0; 4];
        }
        let sea = 0.735;
        let (night, dusk, glow) = (vec3(0.085, 0.105, 0.27), vec3(0.46, 0.22, 0.42), vec3(0.99, 0.60, 0.30));
        let mut c = if p.y < sea {
            let t = p.y / sea;
            night.lerp(dusk, smooth(0.05, 0.62, t)).lerp(glow, smooth(0.55, 1.0, t))
        } else {
            // 海面映着霞光，几道横波
            let t = (p.y - sea) / (1.0 - sea);
            let wave = (p.y * 150.0 + (p.x * 9.0).sin() * 1.3).sin() * (1.0 - small);
            vec3(0.75, 0.42, 0.36).lerp(vec3(0.05, 0.13, 0.27), smooth(-0.1, 0.55, t)) * (1.0 + 0.07 * wave)
        };
        // 两道光，越远越宽越淡
        for s in [-1.0f32, 1.0] {
            let to = p - lamp;
            let along = to.x * s;
            if along > 0.0 {
                let off = (to.y + along * 0.16 * s).abs() / (0.018 + along * 0.17);
                c = over(c, vec3(1.0, 0.90, 0.62), (1.0 - smooth(0.55, 1.0, off)) * (1.0 - along * 1.1));
            }
        }
        c = over(c, vec3(1.0, 0.80, 0.42), 0.75 * (1.0 - smooth(0.0, 0.20, p.distance(lamp))));
        if (left..left + side).contains(&x) && (top..top + side).contains(&y) {
            let i = ((y - top) * side + x - left) * 4;
            let q = [0, 1, 2, 3].map(|j| art[i + j] as f32 / 255.0);
            c = vec3(q[0], q[1], q[2]) + c * (1.0 - q[3]);
        }
        // 灯芯亮得发白，盖在塔上
        c = over(c, vec3(1.0, 0.96, 0.80), 0.95 * (1.0 - smooth(0.015, 0.075, p.distance(lamp))));
        // 边上一圈细亮线
        c = over(c, vec3(1.0, 0.86, 0.62), 0.22 * smooth(-0.014, -0.006, d) * (1.0 - small));
        [c.x, c.y, c.z, a]
    };
    let mut out = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut s = [0.0f32; 4];
            for j in 0..k * k {
                let v = at(x * k + j % k, y * k + j / k);
                (0..3).for_each(|i| s[i] += v[i] * v[3]);
                s[3] += v[3];
            }
            let a = s[3].max(1e-4);
            out.extend([s[0] / a, s[1] / a, s[2] / a, s[3] / (k * k) as f32].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        }
    }
    out
}
/// 存成 ico：几种大小都放进去，每张是不压缩的位图，老系统也认
pub fn ico() -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut data: Vec<u8> = vec![];
    for n in SIZES {
        let px = badge(n);
        let mask = n.div_ceil(32) * 4 * n;
        let size = 40 + n * n * 4 + mask;
        out.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((size as u32).to_le_bytes());
        out.extend(((6 + 16 * SIZES.len() + data.len()) as u32).to_le_bytes());
        for v in [40, n as u32, 2 * n as u32, 1 | 32 << 16, 0, (n * n * 4 + mask) as u32, 0, 0, 0, 0] {
            data.extend(v.to_le_bytes());
        }
        for y in (0..n).rev() {
            for p in px[y * n * 4..(y + 1) * n * 4].chunks(4) {
                data.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        data.resize(data.len() + mask, 0);
    }
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 四个角是空的，中间是实的；灯那里最亮；十六个像素时塔和天也分得开
    #[test]
    fn badge_reads_at_every_size() {
        for n in SIZES {
            let v = badge(n);
            let at = |x: f32, y: f32| -> [u8; 4] { v[((y * n as f32) as usize * n + (x * n as f32) as usize) * 4..][..4].try_into().unwrap() };
            let bright = |c: [u8; 4]| c[0] as i32 + c[1] as i32 + c[2] as i32;
            assert_eq!(v.len(), n * n * 4);
            assert!(at(0.0, 0.0)[3] < 90 && at(0.5, 0.5)[3] == 255, "{n}");
            assert!(bright(at(0.5, 0.27)) > bright(at(0.12, 0.12)) + 200, "{n} 灯不亮");
            assert!(bright(at(0.5, 0.45)) - bright(at(0.12, 0.45)) != 0, "{n}");
        }
    }
    /// 存在 tools 里打包用的 ico 就是这里画出来的；改了画法要用 `shot badge` 重存
    #[test]
    fn stored_icon_is_current() {
        let here = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/island.ico");
        let old = std::fs::read(here).unwrap();
        let new = ico();
        assert_eq!(old.len(), new.len());
        // 各台机器的小数差一点点，不逐字节比
        let off = old.iter().zip(&new).filter(|(a, b)| a.abs_diff(**b) > 3).count();
        assert!(off < new.len() / 200, "tools/island.ico 过时了，跑 shot \"badge tools\" 重存，差 {off} 处");
    }
}
