//! 数学类型统一来自 Rapier 所用的 glam，避免两套向量互转。
pub use rapier3d::glamx::glam::{dvec3, dvec4, ivec2, vec2, vec3, vec4, DMat4, Mat3, Mat4, Quat, IVec2, Vec2, Vec3, Vec4};

/// 固定种子的随机数：同样的输入得到同样的世界
#[derive(Clone, Debug)]
pub struct Rng(u32);
impl Rng {
    pub fn new(s: u32) -> Self {
        Rng(s.wrapping_mul(2654435761) | 1)
    }
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    pub fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / 16777216.0
    }
    pub fn r(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn v(&mut self) -> Vec3 {
        vec3(self.r(-1.0, 1.0), self.r(-1.0, 1.0), self.r(-1.0, 1.0))
    }
}

pub fn aabb(p: Vec3, q: Quat, h: Vec3) -> (Vec3, Vec3) {
    let m = Mat3::from_quat(q);
    let e = m.x_axis.abs() * h.x + m.y_axis.abs() * h.y + m.z_axis.abs() * h.z;
    (p - e, p + e)
}
