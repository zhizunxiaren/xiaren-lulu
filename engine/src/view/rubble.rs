//! 飞起来的碎块、爆炸后不散的烟柱、塌房子扬起的尘。只管看，不碰模拟。
use crate::base::math::*;
use crate::view::render::Extra;

/// 最多同时有多少碎块
const MOST: usize = 160;
/// 烟柱冒多久
const SMOULDER: f32 = 9.0;
/// 一秒里最多扬起多少团大尘
const DUSTY: f32 = 60.0;

struct Clod {
    p: Vec3,
    v: Vec3,
    axis: Vec3,
    turn: f32,
    spin: f32,
    size: Vec3,
    color: [f32; 3],
    look: u32,
    age: f32,
    life: f32,
    /// 还拖着尘
    trail: bool,
}
#[derive(Default)]
pub struct Rubble {
    clods: Vec<Clod>,
    /// 弹坑上的烟柱：在哪、多久了、多大
    pits: Vec<(Vec3, f32, f32)>,
    /// 还能扬多少尘
    left: f32,
}
/// 这一帧要添的烟：在哪、多大、往哪飘、颜色、浓淡、多久散
pub(super) type Haze = (Vec3, f32, Vec3, Vec3, f32, f32);

impl Rubble {
    /// 迸出 n 块。size 是大块的半边长
    pub(super) fn burst(&mut self, rng: &mut Rng, p: Vec3, n: usize, size: f32, speed: f32, color: Vec3, look: u32) {
        for _ in 0..n {
            if self.clods.len() >= MOST {
                return;
            }
            let u = rng.v();
            // 小块多，大块少
            let s = size * (0.3 + 0.7 * rng.f() * rng.f());
            // 木头断口是长条的茬
            let shape = if look == 1 { vec3(0.35, 0.22, 1.5) } else { vec3(rng.r(0.7, 1.1), rng.r(0.5, 0.9), rng.r(0.7, 1.2)) };
            self.clods.push(Clod {
                p: p + u * size,
                v: vec3(u.x, 0.55 + 0.9 * rng.f(), u.z) * speed * rng.r(0.5, 1.2),
                axis: rng.v().normalize_or(Vec3::X),
                turn: rng.f() * 6.28,
                spin: rng.r(4.0, 14.0),
                size: shape * s,
                color: (color * rng.r(0.75, 1.15)).to_array(),
                look,
                age: 0.0,
                life: rng.r(2.6, 5.0),
                trail: s > 0.07 && speed > 6.0,
            });
        }
    }
    /// 炸过的坑，接着冒一阵烟
    pub(super) fn smoulder(&mut self, p: Vec3, k: f32) {
        self.pits.push((p, 0.0, k));
        if self.pits.len() > 6 {
            self.pits.remove(0);
        }
    }
    /// 能扬几团尘：一整座房子塌下来也不会糊住画面
    pub(super) fn ration(&mut self, want: f32) -> usize {
        let n = want.min(self.left);
        self.left -= n;
        n as usize
    }
    pub(super) fn update(&mut self, rng: &mut Rng, dt: f32, wind: Vec2, ground: impl Fn(f32, f32) -> f32) -> Vec<Haze> {
        let mut out = vec![];
        self.left = (self.left + DUSTY * dt).min(DUSTY * 0.5);
        for c in &mut self.clods {
            c.age += dt;
            c.v.y -= 9.8 * dt;
            c.p += c.v * dt;
            c.turn += c.spin * dt;
            let low = ground(c.p.x, c.p.z) + c.size.min_element();
            if c.p.y < low {
                c.p.y = low;
                // 落地弹一两下，就躺着不动了
                let hard = c.v.y < -1.6;
                c.v = if hard { vec3(c.v.x * 0.45, -c.v.y * 0.28, c.v.z * 0.45) } else { Vec3::ZERO };
                c.spin *= if hard { 0.5 } else { 0.0 };
                c.trail = false;
            }
            if c.trail && c.age < 0.9 && rng.f() < dt * 14.0 {
                out.push((c.p, 0.14, c.v * 0.12, vec3(0.34, 0.29, 0.23), 0.30, 1.1));
            }
        }
        self.clods.retain(|c| c.age < c.life);
        for (p, age, k) in &mut self.pits {
            *age += dt;
            let fade = 1.0 - *age / SMOULDER;
            if rng.f() < dt * 9.0 * fade.max(0.0) {
                let (j, g) = (rng.v(), rng.r(0.12, 0.24));
                let v = vec3(wind.x * 0.4 + j.x * 0.3, 1.9 + 1.2 * fade, wind.y * 0.4 + j.z * 0.3);
                out.push((*p + vec3(j.x, 0.2, j.z) * 0.7 * *k, 0.55 * *k + 0.2, v, vec3(g * 1.08, g, g * 0.92), 0.22 + 0.30 * fade, 5.5));
            }
        }
        self.pits.retain(|p| p.1 < SMOULDER);
        out
    }
    /// 画出来的方块。快没了的时候缩下去
    pub fn bits(&self) -> impl Iterator<Item = Extra> + '_ {
        self.clods.iter().map(|c| {
            let k = ((c.life - c.age) / 0.5).clamp(0.05, 1.0);
            Extra { kind: 0, pos: c.p, rot: Quat::from_axis_angle(c.axis, c.turn), size: c.size * k, color: c.color, look: c.look, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper: 1.0 }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rubble_lands_and_goes_away() {
        let (mut r, mut rng) = (Rubble::default(), Rng::new(3));
        r.burst(&mut rng, vec3(0.0, 1.0, 0.0), 900, 0.2, 9.0, Vec3::ONE, 2);
        r.smoulder(Vec3::ZERO, 1.0);
        assert_eq!(r.bits().count(), MOST);
        let mut top = 0.0f32;
        let mut smoke = 0;
        for n in 0..1200 {
            smoke += r.update(&mut rng, 1.0 / 60.0, Vec2::ZERO, |_, _| 0.0).iter().filter(|h| h.5 > 5.0).count();
            assert!(r.bits().all(|b| b.pos.y > 0.0));
            top = top.max(r.bits().map(|b| b.pos.y).fold(0.0, f32::max));
            // 三秒后烟还在冒
            if n == 180 {
                assert!(smoke > 10, "{smoke}");
            }
        }
        assert!(top > 3.0, "{top}");
        assert_eq!(r.bits().count(), 0);
        assert!(r.pits.is_empty());
    }
    #[test]
    fn dust_is_rationed() {
        let (mut r, mut rng) = (Rubble::default(), Rng::new(3));
        let mut all = 0;
        for _ in 0..60 {
            r.update(&mut rng, 1.0 / 60.0, Vec2::ZERO, |_, _| 0.0);
            all += (0..40).map(|_| r.ration(5.0)).sum::<usize>();
        }
        assert!((20..=61).contains(&all), "{all}");
    }
}
