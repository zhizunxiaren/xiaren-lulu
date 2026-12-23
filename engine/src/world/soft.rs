//! 软的东西：绳子和布，以及用绳子把两样东西绑在一起。
use crate::base::math::*;
use crate::content::matter::MatId;
use crate::world::sim::*;

/// 绳子的一头：系在哪个部件上（None 是地面），世界坐标里的位置
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    pub part: Option<usize>,
    pub at: Vec3,
}
/// 一根绳子此刻的样子，已经按画面的时刻插好值
#[derive(Clone, Debug)]
pub struct Strand {
    pub id: usize,
    pub pts: Vec<Vec3>,
    /// 半径（米）
    pub r: f32,
    pub mat: MatId,
    pub color: [f32; 3],
    /// 每个点的温度 ℃ 和湿度 0..1
    pub t: Vec<f32>,
    pub wet: Vec<f32>,
    /// 每个点烧焦了几成，0..1
    pub char: Vec<f32>,
}
/// 一块布此刻的样子：w 列，按行排的点。gone 按格子记，长 (w-1)*(行数-1)，按行排，烧掉的为真
#[derive(Clone, Debug)]
pub struct Sheet {
    pub id: usize,
    pub w: usize,
    pub pts: Vec<Vec3>,
    pub mat: MatId,
    pub color: [f32; 3],
    pub t: Vec<f32>,
    pub wet: Vec<f32>,
    pub char: Vec<f32>,
    pub gone: Vec<bool>,
}
impl Sim {
    /// 用一根长 len 的绳子把两头系起来，返回绳子的编号。太远、系不住时返回 None
    pub fn tie(&mut self, _a: Knot, _b: Knot, _len: f32) -> Option<usize> {
        None
    }
    /// 解开。绳子还在的话返回 true
    pub fn untie(&mut self, _id: usize) -> bool {
        false
    }
    /// 准星碰到的绳子：编号和碰到的位置
    pub fn strand_at(&self, _o: Vec3, _d: Vec3, _max: f32) -> Option<(usize, Vec3)> {
        None
    }
    /// 准星碰到的布
    pub fn sheet_at(&self, _o: Vec3, _d: Vec3, _max: f32) -> Option<(usize, Vec3)> {
        None
    }
    /// 砍断绳子或撕开布
    pub fn cut(&mut self, _id: usize, _at: Vec3) -> bool {
        false
    }
    /// 把没系在部件上的那一头挪到 at，end 是 0 或 1
    pub fn haul(&mut self, _id: usize, _end: usize, _at: Vec3) -> bool {
        false
    }
    pub fn strands(&self) -> Vec<Strand> {
        vec![]
    }
    pub fn sheets(&self) -> Vec<Sheet> {
        vec![]
    }
}
