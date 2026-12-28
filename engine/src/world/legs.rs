//! 人怎么在世界里挪步：迈台阶、贴着坡、被墙挡住、浮在水里、陷进地里要拉回来。
//! 玩家和村民用的是同一份，只是腿脚不一样（`HERO`、`FOLK`）。想往哪走、走多快、跳不跳，由各自决定。
use rapier3d::control::{CharacterAutostep, CharacterCollision, CharacterLength, KinematicCharacterController};
use rapier3d::parry::shape::Capsule;
use rapier3d::prelude::*;

use super::sim::{groups, Sim, G_PLAYER, G_SOLID, G_TERRAIN};
use crate::base::math::*;

/// 身体中心离脚底多高
pub const FEET: f32 = 0.87;
/// 身体中心离地至少这么高，再低就是陷进去了
const LOW: f32 = 0.85;
/// 水没过脚底这么深就浮起来
const FLOAT: f32 = 0.95;
/// 浮着的时候，水面在脚底以上多少
const LINE: f32 = 1.15;
/// 人推东西的力气（牛）和站在上面压下去的分量
const PUSH: f32 = 850.0;
const WEIGHT: f32 = 420.0;
/// 踩一脚（一步之内）最多把脚下那一点压得多快（米/秒）
const TIP: f32 = 3.0;

/// 一个人的腿脚
pub struct Legs {
    /// 身体半宽
    pub wide: f32,
    /// 一步迈得上多高的台阶，台阶面至少多宽
    pub rise: f32,
    pub tread: f32,
    /// 下坡下台阶时，离地不到这么多就贴着走
    pub cling: f32,
    /// 走得上多陡的坡（弧度）
    pub slope: f32,
}
pub const HERO: Legs = Legs { wide: 0.30, rise: 0.38, tread: 0.15, cling: 0.25, slope: 0.95 };
pub const FOLK: Legs = Legs { wide: 0.26, rise: 0.45, tread: 0.12, cling: 0.30, slope: 1.0 };

/// 走了一步的结果
pub struct Step {
    pub by: Vec3,
    pub grounded: bool,
    /// 一路碰到了什么
    pub hits: Vec<CharacterCollision>,
}
impl Legs {
    /// 从 pos 起挪 by 这么远，挡住了就沿着滑。cling 为真时贴着地走，跳起来和游泳时不贴
    pub fn step(&self, sim: &Sim, pos: Vec3, by: Vec3, cling: bool, dt: f32, q: QueryFilter) -> Step {
        let cc = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.02),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(self.rise),
                min_width: CharacterLength::Absolute(self.tread),
                include_dynamic_bodies: true,
            }),
            snap_to_ground: cling.then_some(CharacterLength::Absolute(self.cling)),
            max_slope_climb_angle: self.slope,
            ..Default::default()
        };
        let mut hits = vec![];
        let qp = sim.phys.query_pipeline_with_filter(q);
        let mv = cc.move_shape(dt, &qp, &Capsule::new_y(0.55, self.wide), &Pose::from_translation(pos), by, |c| hits.push(c));
        Step { by: mv.translation, grounded: mv.grounded, hits }
    }
}
/// 人只和地形、硬物体碰撞
pub fn solid<'a>() -> QueryFilter<'a> {
    QueryFilter::default().groups(groups(G_PLAYER, G_TERRAIN | G_SOLID))
}
/// 水没过脚底多深；深到要游了没有
pub fn depth(sim: &Sim, pos: Vec3) -> (f32, bool) {
    let deep = sim.field.level(pos.x, pos.z).map_or(0.0, |l| l.0 - (pos.y - FEET));
    (deep, deep > FLOAT)
}
/// 浮在水里时，身体往水面走的速度
pub fn float(deep: f32) -> f32 {
    (deep - LINE) * 2.5
}
/// 身体中心低到陷进地里了，就给出该在的高度。ground 是那里的地面
pub fn sunk(y: f32, ground: f32) -> Option<f32> {
    (y < ground + LOW).then_some(ground + LOW)
}
/// 身子稍微收一收，能不能待在这里
pub fn fits(sim: &Sim, at: Vec3, q: QueryFilter) -> bool {
    sim.phys.intersect_shape(Pose::from_translation(at), &Capsule::new_y(0.54, 0.28), q).next().is_none()
}
/// 头顶着桥板、脚踩着斜坡，两头一夹哪边都挪不动：只要 want 那边真有空当，就给出挪过去的一小步
pub fn squeeze(sim: &Sim, pos: Vec3, want: Vec3, dt: f32, q: QueryFilter) -> Option<Vec3> {
    let to = want.normalize_or_zero();
    let y = [0.0, -0.03, 0.03].into_iter().find(|y| fits(sim, pos + (to * 0.05 + Vec3::Y * *y), q))?;
    Some((to * 1.5 * dt).clamp_length_max(0.05) + Vec3::Y * y)
}
/// 卡在柱子和桥板的缝里，朝哪边都挪不动：找最近一处看得见、待得下的空当。四面只要有一面能动就不算卡住
pub fn wriggle(sim: &Sim, pos: Vec3, q: QueryFilter) -> Option<Vec3> {
    let round = |n: usize| (0..n).map(move |k| Quat::from_rotation_y(k as f32 / n as f32 * std::f32::consts::TAU) * Vec3::X);
    let free = |by: Vec3| fits(sim, pos + by, q);
    if round(8).any(|d| [0.0, 0.08].iter().any(|y| free(d * 0.15 + Vec3::Y * *y))) {
        return None;
    }
    let seen = |by: Vec3| sim.ray_past(sim.held, pos, by.normalize(), by.length()).is_none();
    let dry = |by: Vec3| pos.y + by.y - LOW > sim.ground(pos.x + by.x, pos.z + by.z) - 0.05;
    let near = (1..=8).flat_map(|r| round(16).flat_map(move |d| [0.0, -0.3, 0.3, -0.6, 0.6, 0.9].map(|y| d * r as f32 * 0.2 + Vec3::Y * y)));
    let mut all: Vec<Vec3> = near.collect();
    all.sort_by(|a, b| a.length().total_cmp(&b.length()));
    all.into_iter().find(|by| dry(*by) && free(*by) && seen(*by))
}
/// 把碰到的东西推一把。力气有上限：轻的推得动，重的推不动，也不会一碰就碎。
/// skip 是另有办法推的那个刚体
pub fn shove(sim: &mut Sim, hits: &[CharacterCollision], pos: Vec3, vel: Vec3, dt: f32, skip: Option<RigidBodyHandle>) {
    let ph = &mut sim.phys;
    let mut done = vec![];
    for c in hits {
        let Some(h) = ph.colliders.get(c.handle).and_then(|k| k.parent()) else { continue };
        let n = c.hit.normal1 * c.translation_remaining.dot(c.hit.normal1).signum();
        let stand = n.y < -0.5;
        let b = &mut ph.bodies[h];
        if !b.is_dynamic() || done.contains(&(h, stand)) {
            continue;
        }
        done.push((h, stand));
        if stand {
            // 站在上面就是压上体重。轻东西蹭到个边，脚会滑开，不会一脚把它踩得飞转起来
            let (mid, push) = (b.center_of_mass(), Vec3::NEG_Y * WEIGHT * dt);
            let arm = pos - Vec3::Y * LOW - mid;
            let turn = arm.cross(push);
            let tip = (b.mass_properties().effective_world_inv_inertia * turn).cross(arm).length();
            b.apply_impulse_at_point(push, mid + arm * (TIP / tip.max(TIP)).sqrt(), true);
            sim.trod.push((h, WEIGHT * dt));
            continue;
        }
        if skip == Some(h) {
            continue;
        }
        let to = vec3(n.x, 0.0, n.z).normalize_or_zero();
        // 跑得再快，碰到东西也只按小跑的劲推，坛子罐子不会一撞就碎
        let gap = vel.dot(to).min(5.0) * 0.9 - b.linvel().dot(to);
        if gap > 0.0 {
            let mut at = pos + to * 0.3;
            at.y = at.y.min(b.center_of_mass().y - 0.15);
            b.apply_impulse_at_point(to * (gap * b.mass()).min(PUSH * dt), at, true);
        }
    }
}
