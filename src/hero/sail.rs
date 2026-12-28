//! 双手举着一面大布时的样子。玩法每帧写进 `Hero::sail`，松手就是 None。
use engine::base::math::*;

#[derive(Clone, Copy, Debug)]
pub struct Sail {
    /// 左手、右手握在哪里（世界坐标）
    pub hold: [Vec3; 2],
    /// 布的朝向：x 右、y 上、负 z 前
    pub turn: Quat,
    /// 相对风：风减去自己的速度（米/秒）
    pub air: Vec3,
    /// 托起的力是人和布总重的几倍。站在地上时 0 到 1，飞稳了约 1
    pub lift: f32,
    /// 0 没事，0.6 以上快失速，1 已经失速
    pub stall: f32,
}
