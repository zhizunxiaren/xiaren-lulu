//! 急水和落水看得见的样子、听得见的响：顺着水漂的白沫，溅起来的水花，落水底下的水雾；还有东西冒的汽。
//! 只读模拟给的水流（field.flow）、落水（sim.falls）和冒汽（signs.vapours），不碰模拟。
use crate::base::math::*;
use crate::world::signs::Fall;
use crate::world::sim::Sim;

/// 多急的水开始起白沫，多急溅水花（米每秒）
const FOAM: f32 = 0.7;
const SPLASH: f32 = 1.7;
/// 看眼睛周围多远（米）；每平方米每秒看几次
const WIDE: f32 = 26.0;
const OFTEN: f32 = 1.6;
/// 落水每次现算要一两毫秒，隔这么久问一次
const ASK: f32 = 0.5;
/// 落水多远以内才画、才响
const FAR: f32 = 90.0;

/// 要添的一点东西
#[derive(Clone, Copy, Debug)]
pub(super) enum Wet {
    /// 顺水漂的白沫：在哪、往哪漂、多大、多浓
    Fleck(Vec3, Vec3, f32, f32),
    /// 溅起来的水珠
    Drop(Vec3, Vec3, f32),
    /// 水雾和汽：在哪、多大、往哪飘、多浓、多久散
    Mist(Vec3, f32, Vec3, f32, f32),
}
#[derive(Default)]
pub struct Torrent {
    falls: Vec<Fall>,
    next: f32,
    /// 急水平均有多响、在哪
    rush: (f32, Vec3),
    /// 冒汽攒到几团了
    steam: f32,
}
/// 水从高处砸下来有多大的劲（千瓦）
fn power(f: &Fall) -> f32 {
    f.rate * 9.8 * f.drop / 1000.0
}
impl Torrent {
    /// 这一帧添些什么；less 是画质低或粒子多时少添一点
    pub(super) fn update(&mut self, sim: &Sim, rng: &mut Rng, dt: f32, eye: Vec3, less: bool, taken: &dyn Fn(Vec3) -> bool) -> Vec<Wet> {
        let mut out = vec![];
        let f = &sim.field;
        let some = if less { 0.35 } else { 1.0 };
        let tries = (WIDE * 2.0).powi(2) * OFTEN * dt.min(0.05) * some;
        let tries = tries as usize + (rng.f() < tries.fract()) as usize;
        let (mut loud, mut from) = (0.0, Vec3::ZERO);
        for _ in 0..tries {
            let q = vec2(eye.x + rng.r(-WIDE, WIDE), eye.z + rng.r(-WIDE, WIDE));
            let Some(i) = f.cell(q.x, q.y) else { continue };
            let (v, d) = (f.flow[i], f.depth(i));
            let go = v.length();
            if go < FOAM || d < 0.015 || f.t[i] > 90.0 {
                continue;
            }
            let p = vec3(q.x, f.h[i] + d, q.y);
            let k = ((go - FOAM) / 2.0).min(1.0);
            let near = (0.3 + 0.7 * k) * (d / 0.12).min(1.0) / (1.0 + p.distance_squared(eye) * 0.012);
            (loud, from) = (loud + near, from + p * near);
            let v = vec3(v.x, 0.0, v.y);
            out.push(Wet::Fleck(p + Vec3::Y * 0.03, v * 0.9, rng.r(0.05, 0.12) * (1.0 + k), 0.16 + 0.24 * k));
            if go > SPLASH && rng.f() < k {
                for _ in 0..3 {
                    let up = Vec3::Y * rng.r(0.6, 1.8) * (0.5 + k);
                    out.push(Wet::Drop(p + Vec3::Y * 0.04, v * rng.r(0.5, 1.0) + up + rng.v() * 0.4, rng.r(0.010, 0.022)));
                }
            }
        }
        if tries > 0 {
            // 看的地方是随机挑的，慢慢平均才不会一顿一顿
            let k = 1.0 - (-dt * 3.0).exp();
            let now = (loud / tries as f32 * 14.0).min(1.0);
            self.rush.0 += (now - self.rush.0) * k;
            if loud > 0.0 {
                let at = from / loud;
                self.rush.1 = if self.rush.0 < 0.02 { at } else { self.rush.1.lerp(at, k) };
            }
        }
        self.next -= dt;
        if self.next <= 0.0 {
            self.next = ASK;
            self.falls = sim.falls();
            self.falls.retain(|f| f.at.distance(eye) < FAR);
        }
        for w in &self.falls {
            let (kw, d) = (power(w), w.at.distance(eye));
            // 几百瓦是一道小水帘，几十千瓦是瀑布
            let big = (kw / 20.0).sqrt().min(1.5);
            if rng.f() < (4.0 + 34.0 * big) * dt * some {
                let side = rng.v() * vec3(1.0, 0.0, 1.0) * (0.4 + 1.4 * big);
                out.push(Wet::Mist(w.at + side + Vec3::Y * 0.15, 0.12 + 0.30 * big, vec3(0.0, 0.7 + 0.7 * big, 0.0) + side * 0.3, 0.14 + 0.14 * big.min(1.0), 1.6));
            }
            if d < 40.0 && rng.f() < (8.0 + 70.0 * big) * dt * some {
                let v = rng.v() * vec3(1.0, 0.0, 1.0) * (0.8 + big) + Vec3::Y * rng.r(0.8, 2.0) * (0.6 + big);
                out.push(Wet::Drop(w.at + Vec3::Y * 0.05 + rng.v() * vec3(1.0, 0.0, 1.0) * (0.4 + 1.2 * big), v, rng.r(0.014, 0.036)));
            }
        }
        for v in &sim.signs.vapours {
            let d = v.at.distance(eye);
            // taken：那里正喷着一股气，另有画法
            if d > 60.0 || taken(v.at) {
                continue;
            }
            // 一壶水每秒冒不到一克，浇灭一堆火一下子几十克
            let much = (v.rate / 0.02).sqrt();
            self.steam += (2.5 + 11.0 * much).min(22.0) * dt * some * if d > 25.0 { 0.5 } else { 1.0 };
            while self.steam >= 1.0 {
                self.steam -= 1.0;
                let s = (0.07 + 0.08 * much).min(0.30);
                let up = vec3(0.0, 0.7 + 0.35 * much.min(3.0), 0.0) + rng.v() * 0.25;
                out.push(Wet::Mist(v.at + rng.v() * vec3(1.0, 0.3, 1.0) * (0.04 + s), s, up, (0.10 + 0.05 * much).min(0.19), rng.r(1.3, 2.0)));
            }
        }
        out
    }
    /// 水声：多响、在哪、有多急（1 是白水）、有多宽厚（1 是大瀑布）
    pub fn sound(&self, eye: Vec3) -> (f32, Vec3, f32, f32) {
        let (mut most, mut at, mut thick) = (self.rush.0 * 0.8, self.rush.1, 0.35 * self.rush.0);
        for w in &self.falls {
            let (kw, d) = (power(w), w.at.distance(eye));
            let big = (kw / 20.0).sqrt().min(1.0);
            // 越大的瀑布传得越远；不到一百瓦的只是滴答
            let g = (0.25 + 0.75 * big) * (kw / 0.1).min(1.0) / (1.0 + (d / (5.0 + 22.0 * big)).powi(2));
            if g > most {
                (most, at, thick) = (g, w.at, big);
            }
        }
        (most, at, (most * 2.0).min(1.0), thick)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::signs::Fall;

    #[test]
    fn bigger_falls_carry_farther() {
        let one = |rate, drop, d: f32| Torrent { falls: vec![Fall { id: (0, 0), at: vec3(d, 0.0, 0.0), rate, drop }], ..Default::default() }.sound(Vec3::ZERO);
        let (small, big) = (one(5.0, 0.6, 20.0), one(900.0, 3.0, 20.0));
        assert!(big.0 > small.0 * 4.0 && big.3 > small.3 + 0.5, "{small:?} {big:?}");
        assert!(one(900.0, 3.0, 4.0).0 > big.0 && one(900.0, 3.0, 80.0).0 < 0.15);
        assert_eq!(Torrent::default().sound(Vec3::ZERO).0, 0.0);
    }
}
