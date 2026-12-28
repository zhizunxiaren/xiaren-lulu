//! 喷口：气从口子里冲出去，反过来推着容器走；冲出去的那股气也吹得动前面的东西。压力和流量见 chem/press.rs。
use super::*;

/// 容器上开的一个口子（部件自己的坐标）：在哪、朝哪喷、半径（米）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vent {
    pub at: Vec3,
    pub aim: Vec3,
    pub r: f32,
}
/// 正在喷的一股
#[derive(Clone, Copy, Debug)]
pub struct Jet {
    /// 从哪个部件的哪个口子喷出来
    pub part: usize,
    pub vent: Vent,
    /// 反推多大劲（牛），刚出口多快（米/秒）
    pub force: f32,
    pub fast: f32,
    /// 这么大的劲还要持续多久（秒）
    pub(crate) left: f32,
}
/// 喷流越走越宽越慢：出口几倍口径以内不减速，每走一米宽多少米
const CORE: f32 = 6.2;
const WIDEN: f32 = 0.1;
/// 慢到这么多就不算了（米/秒）
const FADED: f32 = 1.0;

impl Sim {
    /// 每步把反推力加到容器上
    pub(super) fn thrust(&mut self) {
        let mut ran = false;
        for k in 0..self.jets.len() {
            let j = self.jets[k];
            self.jets[k].left -= DT;
            let Some(p) = self.parts.get(j.part).filter(|p| p.alive) else { continue };
            let (h, w) = (p.body, self.pose(j.part));
            let Some(b) = self.phys.bodies.get_mut(h).filter(|b| b.is_dynamic()) else { continue };
            b.apply_impulse_at_point(w.rotation * j.vent.aim * (-j.force * DT), w.transform_point(j.vent.at), true);
            // 有劲推着的，连同它的轮子，起步再慢也是真在走，不当成快停下的碎块按住
            let heavy = b.mass();
            if j.force > heavy * 0.5 {
                ran |= b.linvel().with_y(0.0).length() > 1.0;
                let mates: Vec<_> = self.phys.impulse_joints.attached_joints(h).flat_map(|(a, b, ..)| [a, b]).chain([h]).collect();
                for m in mates {
                    if let Some(b) = self.bodies.get_mut(&m) {
                        (b.slow, b.stay, b.towed) = (0, 0, true);
                    }
                }
            }
        }
        if ran {
            self.event("jet_run");
        }
        let parts = &self.parts;
        self.jets.retain(|j| j.left > -DT * 0.5 && parts[j.part].alive);
    }
    /// 正在喷的各股，画面和声音用
    pub fn jets(&self) -> &[Jet] {
        &self.jets
    }
    /// 喷流在 p 处吹出多大的风。wide 是挨吹的东西多大（半径，米）：比喷流宽，就只有当中一块吃着劲，
    /// 摊到整面上算，推它的劲不会比反推的还大。own 说哪些刚体不吹自己
    pub(super) fn blast_of_jets(&self, p: Vec3, wide: f32, own: &dyn Fn(RigidBodyHandle) -> bool) -> Vec3 {
        let mut sum = Vec3::ZERO;
        for j in &self.jets {
            if !self.parts.get(j.part).is_some_and(|q| q.alive && !own(q.body)) {
                continue;
            }
            let w = self.pose(j.part);
            let (o, dir) = (w.transform_point(j.vent.at), w.rotation * j.vent.aim);
            let far = (p - o).dot(dir);
            // 出口比空气轻的、热的那股，吹得动东西的只有它带的动量：折成一样密的空气从多大的口子出来
            let d = 2.0 * (j.force / (1.2 * std::f32::consts::PI * j.fast.max(1.0).powi(2))).sqrt();
            if far <= 0.0 || j.fast * CORE * d < FADED * far {
                continue;
            }
            let side = (p - o - dir * far).length();
            let w = (WIDEN * far + d * 0.5).powi(2);
            let all = w + 2.0 * wide * wide;
            sum += dir * (j.fast * (CORE * d / far).min(1.0) * (w / all).sqrt() * (-side * side / all).exp());
        }
        sum
    }
}
