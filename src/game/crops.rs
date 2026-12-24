//! 田里的庄稼：地旱着就枯黄、叶子耷拉着；脚下的地湿透以后，慢慢转绿、挺起来。
use engine::base::math::*;
use engine::view::render::Extra;

use super::Game;

/// 走到多近才画叶子，多近才画弯下去的叶尖
const SEEN: f32 = 55.0;
const FINE: f32 = 24.0;
const DRY: [f32; 3] = [0.62, 0.47, 0.22];
const GREEN: [f32; 3] = [0.24, 0.46, 0.10];

impl Game {
    /// 每一株画几片叶子，颜色和下垂的程度看它脚下那格地还旱几成
    pub(super) fn crops(&self, eye: Vec3, out: &mut Vec<Extra>) {
        let s = &self.sim;
        for (i, p) in s.parts.iter().enumerate().filter(|(_, p)| p.alive && p.anchor && s.ents[p.ent].name == "sprout") {
            let at = s.pos(i);
            let d = at.distance(eye);
            let Some(c) = s.field.cell(at.x, at.z).filter(|_| d < SEEN && !p.burning && p.char < 0.3) else { continue };
            let green = 1.0 - s.field.thirst(c);
            let foot = at - Vec3::Y * p.size.y;
            let tall = p.size.y * 2.0;
            for n in 0..7 {
                let r = |k: f32| (p.seed * 91.7 + n as f32 * 12.9 + k * 37.3).sin().abs();
                // 枯的往外倒，绿的往上长
                let lean = 0.95 - 0.62 * green + 0.25 * r(1.0) + (self.time * 1.6 + r(2.0) * 6.0).sin() * 0.03;
                let q = Quat::from_rotation_y(n as f32 * 0.898 + r(3.0)) * Quat::from_rotation_x(lean);
                let half = tall * (0.36 + 0.10 * r(4.0) + 0.16 * green);
                let root = foot + Vec3::Y * tall * 0.12 * n as f32 / 7.0;
                let tint = 0.85 + 0.3 * r(5.0);
                let color = std::array::from_fn(|k| (DRY[k] + (GREEN[k] - DRY[k]) * green) * tint);
                let mut leaf = |pos: Vec3, rot: Quat, size: Vec3| out.push(Extra { kind: 0, pos, rot, size, color, look: 11, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper: 2.0 });
                leaf(root + q * Vec3::Y * half, q, vec3(0.020, half, 0.004));
                if d < FINE {
                    let tip = half * 0.55;
                    let bent = q * Quat::from_rotation_x(1.15 - 0.55 * green);
                    leaf(root + q * Vec3::Y * half * 2.0 + bent * Vec3::Y * tip * 0.96, bent, vec3(0.014, tip, 0.004));
                }
            }
        }
    }
}
