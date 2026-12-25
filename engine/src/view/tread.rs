//! 草被踩倒的痕迹：镜头周围 64 米见方，每 25 厘米记一次。只管样子，不影响世界。
//! 每格只记什么时候压的、多重、往哪边倒，草怎么慢慢起来由着色器按时间算，所以没人走动时什么都不用传。
use crate::base::math::*;
use crate::world::sim::Sim;

/// 每边多少格、一格多大（米）。和 scene.wgsl 里的 TREAD 一致
pub const N: i32 = 256;
pub const STEP: f32 = 0.25;
/// 压倒以后躺多久，再过多久完全起来（秒）。和 scene.wgsl 里的一致
const LIE: f32 = 5.0;
const RISE: f32 = 24.0;
/// 离镜头多远以内的重东西才记
const REACH: f32 = 30.0;

pub struct Tread {
    /// 什么时候压的；整数部分是压得多重（0 到 255），小数部分是往哪边倒（一圈）
    cells: Vec<[f32; 2]>,
    /// 哪些行变了还没传
    late: Vec<bool>,
    corner: Option<(i32, i32)>,
    /// 上次看地上摆着什么是几时
    looked: f32,
}
impl Default for Tread {
    fn default() -> Tread {
        Tread { cells: vec![[0.0; 2]; (N * N) as usize], late: vec![true; N as usize], corner: None, looked: f32::MIN }
    }
}
fn slot(x: i32, z: i32) -> usize {
    (z.rem_euclid(N) * N + x.rem_euclid(N)) as usize
}
/// 压过 age 秒以后还倒着几成
fn bent(age: f32) -> f32 {
    1.0 - smooth(LIE, LIE + RISE, age)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
impl Tread {
    /// 窗口跟着镜头走：按世界坐标循环存放，新露出来的行列清空
    pub fn follow(&mut self, eye: Vec3) {
        let to = ((eye.x / STEP).floor() as i32 - N / 2, (eye.z / STEP).floor() as i32 - N / 2);
        let Some(old) = self.corner.replace(to).filter(|o| *o != to) else { return };
        let gone = |old: i32, new: i32| if new > old { old..new.min(old + N) } else { (new + N).max(old)..old + N };
        for x in gone(old.0, to.0) {
            (0..N).for_each(|z| self.wipe(x, z));
        }
        for z in gone(old.1, to.1) {
            (0..N).for_each(|x| self.wipe(x, z));
        }
    }
    fn wipe(&mut self, x: i32, z: i32) {
        let c = &mut self.cells[slot(x, z)];
        if c[1] != 0.0 {
            *c = [0.0; 2];
            self.late[z.rem_euclid(N) as usize] = true;
        }
    }
    /// 一只脚或一件东西压在 at，半径 r，压得多重（0 到 1），正往 go 走
    pub fn press(&mut self, at: Vec2, r: f32, hard: f32, go: Vec2, now: f32) {
        let Some(corner) = self.corner else { return };
        let cell = |v: f32| (v / STEP).floor() as i32;
        for z in cell(at.y - r)..=cell(at.y + r) {
            for x in cell(at.x - r)..=cell(at.x + r) {
                let off = (vec2(x as f32, z as f32) + 0.5) * STEP - at;
                let inside = (0..N).contains(&(x - corner.0)) && (0..N).contains(&(z - corner.1));
                if !inside || off.length() > r.max(STEP * 0.71) {
                    continue;
                }
                let c = &mut self.cells[slot(x, z)];
                let was = c[1].floor() / 255.0 * bent(now - c[0]);
                // 站着不动时隔一会儿才续一次，不用每帧都传
                if was > hard + 0.01 || was > hard - 0.01 && now - c[0] < 1.0 {
                    continue;
                }
                // 顺着走的方向倒，两边的往外倒一点；原地压着的往四周倒
                let way = go.normalize_or_zero() + off / r * 0.6;
                let turn = (way.y.atan2(way.x) / std::f32::consts::TAU).rem_euclid(1.0).min(0.99);
                *c = [now, (hard.clamp(0.0, 1.0) * 255.0).round() + turn];
                self.late[z.rem_euclid(N) as usize] = true;
            }
        }
    }
    /// 在地上动的重东西：滚着的石头、推着的箱子、倒下的树
    pub fn weigh(&mut self, sim: &Sim, eye: Vec3, now: f32) {
        // 摆着不动的矮东西也压着草，不然草叶会从木板里穿出来。每隔一会儿看一遍就够了
        let look = !(self.looked..self.looked + LIE * 0.5).contains(&now);
        if look {
            self.looked = now;
        }
        for p in sim.parts.iter().filter(|p| p.alive) {
            if look {
                self.cover(sim, p, eye, now);
            }
            let Some(b) = sim.phys.bodies.get(p.body).filter(|b| b.is_dynamic() && !b.is_sleeping() && b.mass() > 4.0) else { continue };
            let Some(k) = p.col.and_then(|c| sim.phys.colliders.get(c)) else { continue };
            let (v, c) = (b.linvel(), k.position().translation);
            if v.length() < 0.05 || c.distance_squared(eye) > REACH * REACH {
                continue;
            }
            let half = p.size * p.scale;
            // 最长的那根轴在地上投下的一条，沿着它一段段压过去
            let axes = [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z].map(|a| k.position().rotation * a);
            let flat = axes.map(|a| vec2(a.x, a.z).length());
            let long = (0..3).max_by(|a, b| flat[*a].total_cmp(&flat[*b])).unwrap_or(0);
            let wide = (0..3).filter(|i| *i != long).map(|i| flat[i]).fold(0.0, f32::max);
            let r = (wide * 0.85).clamp(0.13, 1.5);
            let count = ((flat[long] / r).ceil() as i32).clamp(1, 12);
            let drop: f32 = axes.iter().enumerate().filter(|a| a.0 != long).map(|a| a.1.y.abs()).sum();
            let hard = (0.45 + b.mass() / 60.0).min(1.0);
            for n in -count..=count {
                let q = c + axes[long] * (n as f32 / count as f32) * (1.0 - r / flat[long].max(r)).max(0.0);
                if q.y - drop - sim.ground(q.x, q.z) < 0.12 {
                    self.press(vec2(q.x, q.z), r, hard, vec2(v.x, v.z), now);
                }
            }
        }
    }
    /// 平放在地上的板子、箱子、石头底下，草全倒着
    fn cover(&mut self, sim: &Sim, p: &crate::world::sim::Part, eye: Vec3, now: f32) {
        let Some(k) = p.col.and_then(|c| sim.phys.colliders.get(c)) else { return };
        let (c, half) = (k.position().translation, p.size * p.scale);
        if c.distance_squared(eye) > REACH * REACH {
            return;
        }
        let axes = [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z].map(|a| k.position().rotation * a);
        // 哪根轴最竖：它是厚度，另外两根铺成一片
        let up = (0..3).max_by(|a, b| (axes[*a].y.abs() / half[*a].max(1e-3)).total_cmp(&(axes[*b].y.abs() / half[*b].max(1e-3)))).unwrap_or(1);
        let (u, v) = (axes[(up + 1) % 3], axes[(up + 2) % 3]);
        // 高的东西草挨着长没关系，窄的盖不住一格
        if axes[up].y.abs() > 0.45 || u.length().min(v.length()) < 0.07 {
            return;
        }
        let steps = |a: Vec3| ((a.length() / (STEP * 0.5)).ceil() as i32).clamp(1, 24);
        let (nu, nv) = (steps(u), steps(v));
        for i in -nu..=nu {
            for j in -nv..=nv {
                let q = c + u * (i as f32 / nu as f32) + v * (j as f32 / nv as f32);
                if (q.y - axes[up].y.abs() - sim.ground(q.x, q.z)).abs() < 0.15 {
                    self.press(vec2(q.x, q.z), 0.05, 1.0, Vec2::ZERO, now);
                }
            }
        }
    }
    /// 这里的草现在倒了几成
    pub fn at(&self, p: Vec2, now: f32) -> f32 {
        let c = self.cells[slot((p.x / STEP).floor() as i32, (p.y / STEP).floor() as i32)];
        c[1].floor() / 255.0 * bent(now - c[0])
    }
    /// 换了一块显卡，它什么都没有：整张重新传
    pub(super) fn renew(&mut self) {
        self.late.fill(true);
    }
    /// 把变过的行交给显卡
    pub(super) fn send(&mut self, mut put: impl FnMut(u64, &[u8])) {
        for (z, late) in self.late.iter_mut().enumerate().filter(|l| *l.1) {
            *late = false;
            put(z as u64 * N as u64 * 8, bytemuck::cast_slice(&self.cells[z * N as usize..][..N as usize]));
        }
    }
}
