//! 自己做工具：把两件东西绑成一件，握着柄挥动。
//! 没有配方，绑出来的是什么样就按什么样算：多重、多长、头多硬、有没有刃。
use engine::base::math::*;
use engine::content::geom::half_extents;
use engine::content::matter::Phase;
use engine::world::heft::Heft;
use rapier3d::prelude::{Pose, RigidBodyHandle};

use super::camera::Aim;
use super::cues::Cue;
use super::Game;
use crate::hero::Deed;

/// 比这重的抡不起来（公斤）
const HEAVY: f32 = 22.0;
/// 柄至少这么长才算有柄（米，半长）
const SHORT: f32 = 0.16;
/// 绑在一起时留多宽的缝，由绳子收紧
const SEAM: f32 = 0.01;

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k.clamp(0.0, 1.0)
}
/// 一件工具用起来是什么感觉
pub(super) fn feel(h: &Heft) -> String {
    let head = if h.hard > 0.85 { "头很硬" } else if h.hard > 0.5 { "头硬" } else { "头不硬" };
    let edge = if h.edge > 0.4 { "，有刃" } else { "" };
    format!("{:.1} 公斤，{head}{edge}", h.kg)
}
impl Game {
    /// 有柄、抡得动的东西：握哪里（部件坐标）、柄朝头的方向和旁边的方向
    pub(super) fn graspable(&self, i: usize) -> Option<(Heft, Vec3, Vec3, Vec3)> {
        let (h, d, half) = self.sim.handle(i)?;
        if self.sim.body_mass(i) > HEAVY || half < SHORT {
            return None;
        }
        // 全身的位置都按抓着的那个部件算
        let to = self.sim.pose(i).inverse() * self.sim.pose(h);
        let d2 = to.rotation * d;
        Some((self.sim.heft(i), to.transform_point(d * -(half - 0.12)), d2, d2.any_orthonormal_vector()))
    }
    /// 越重抡得越慢，1 是平常
    pub(super) fn brisk(&self) -> f32 {
        self.me.held.as_ref().and_then(|h| h.wield).map_or(1.0, |h| 1.0 / (1.0 + (h.kg - 3.0).max(0.0) / 14.0))
    }
    /// 握着的工具这一刻该朝哪：平时斜在身前，抡起来先往后扬，再劈向准星
    pub(super) fn poise(&self) -> Vec3 {
        let f = vec3(-self.me.yaw.sin(), 0.0, -self.me.yaw.cos());
        let s = self.me.swing;
        let low = self.me.pitch.clamp(-0.9, 0.6);
        let a = if !(0.0..1.0).contains(&s) {
            0.95
        } else if s < 0.30 {
            mix(0.95, 2.2, s / 0.30)
        } else if s < 0.48 {
            mix(2.2, low - 0.1, (s - 0.30) / 0.18)
        } else {
            mix(low - 0.1, 0.95, (s - 0.6) / 0.4)
        };
        f * a.cos() + Vec3::Y * a.sin()
    }
    /// 挥动手里的工具。press 是这一帧刚按下
    pub(super) fn wield(&mut self, press: bool) {
        if press && self.me.swing > 0.95 {
            (self.me.swing, self.me.strike) = (0.0, true);
        }
        if !self.me.strike || self.me.swing <= 0.48 {
            return;
        }
        self.me.strike = false;
        let Some((with, h)) = self.me.held.as_ref().and_then(|h| Some((h.part, h.wield?))) else { return };
        let dir = self.me.dir();
        let reach = 2.4 + h.reach.min(1.6);
        let force = h.blow() / Heft::HAMMER.blow();
        let front = self.me.pos + dir * (0.6 + h.reach.min(1.6) * 0.8);
        if self.wild.hurt(front, 1.5, 75.0 * force * (0.6 + 0.4 * h.hard) * (1.0 + h.edge)) {
            self.fx.shake = self.fx.shake.max(0.12);
        }
        if h.edge > 0.3 && self.sever(reach) {
            return self.cue(Cue::Snap);
        }
        let Some(Aim { part: Some(p), at, .. }) = self.aim(reach) else { return self.cue(Cue::Miss) };
        let hit = self.sim.strike(with, p, at, dir);
        self.fx.shake = self.fx.shake.max(0.16 * force.min(1.6));
        let title = |i: usize| self.sim.lib().get(self.sim.parts[i].mat).title.clone();
        if hit.broke {
            self.say("磕碎了，换个更硬的头");
        } else if hit.bite < 0.25 && hit.e > 0.0 {
            self.say(format!("敲不动{}，这个头太软", title(p)));
        }
    }
    /// 这两样东西是不是能绑到一起的散件
    pub(super) fn bindable(&self, a: usize, b: usize) -> bool {
        let ok = |i: usize| {
            let p = &self.sim.parts[i];
            let m = self.sim.lib().get(p.mat);
            p.alive && p.mix.is_none() && m.phase == Phase::Solid && !m.soft && !self.sim.is_fixed(i) && self.sim.body_mass(i) < super::hands::LIGHT
        };
        ok(a) && ok(b) && self.sim.parts[a].body != self.sim.parts[b].body
    }
    /// 把 b 绑到手里的 a 上。有长柄的，另一件绑在柄的那一头
    pub(super) fn bind(&mut self, a: usize, b: usize) {
        // 哪件当柄：更细长的那件
        let slim = |i: usize| self.sim.handle(i).filter(|_| self.sim.siblings(i).len() == 1).map(|h| h.2);
        let (ha, hb) = (slim(a), slim(b));
        let a_holds = ha.unwrap_or(0.0) >= hb.unwrap_or(0.0);
        let old = self.body_pose(b);
        self.offer(a, b, a_holds && ha.is_some(), !a_holds);
        match self.sim.lash(a, b) {
            Ok(i) => {
                let (pos, dist) = (self.sim.pos(i), 1.3);
                self.me.held = None;
                self.take_hold(i, pos, dist);
                let held = self.me.held.as_ref().map(|h| self.sim.parts[h.part].body);
                self.sim.hold(held);
                self.do_now(Deed::Lash, 1.4);
                self.sim.event("tie");
                self.cue(Cue::Place);
                self.say(match self.me.held.as_ref().and_then(|h| h.wield) {
                    Some(h) => format!("绑牢了：{}。左键挥动", feel(&h)),
                    None => "绑牢了".into(),
                });
            }
            Err(e) => {
                let (h, p) = old;
                self.sim.phys.bodies[h].set_position(p, true);
                self.cue(Cue::Blocked);
                self.say(e);
            }
        }
    }
    fn body_pose(&self, i: usize) -> (RigidBodyHandle, Pose) {
        let h = self.sim.parts[i].body;
        (h, *self.sim.phys.bodies[h].position())
    }
    /// 把地上的 b 拿起来凑到手里的 a 旁边。a_haft：a 是柄；b_haft：b 是柄
    fn offer(&mut self, a: usize, b: usize, a_haft: bool, b_haft: bool) {
        let half = |i: usize| {
            let p = &self.sim.parts[i];
            half_extents(&p.geo, p.size * p.scale)
        };
        let (pa, pb) = (self.sim.pose(a), self.sim.pose(b));
        let (sa, sb) = (half(a), half(b));
        // 在 a 看来 b 该在哪
        let to = if a_haft || b_haft {
            let (haft, sh, sl) = if a_haft { (a, sa, sb) } else { (b, sb, sa) };
            let (_, d, long) = self.sim.handle(haft).unwrap();
            let k = d.abs().max_position();
            // 头贴在柄的侧面，离柄端留一点；头最薄的那面贴着柄，长边横过来，刃朝外
            let thin = (0..3).min_by(|p, q| sl[*p].total_cmp(&sl[*q])).unwrap();
            let wide = (0..3).max_by(|p, q| sl[*p].total_cmp(&sl[*q])).unwrap();
            let wide = if wide == thin { (thin + 1) % 3 } else { wide };
            let side = Vec3::AXES[(k + 1) % 3];
            let cross = side.cross(d);
            let mid = 3 - thin - wide;
            let mut m = [Vec3::ZERO; 3];
            (m[thin], m[wide]) = (side, cross);
            m[mid] = m[(mid + 1) % 3].cross(m[(mid + 2) % 3]);
            let turn = Quat::from_mat3(&Mat3::from_cols(m[0], m[1], m[2])).normalize();
            let off = d * (long - sl[mid]).max(long * 0.4) + side * (sh[(k + 1) % 3] + sl[thin] + SEAM);
            // lump 在 haft 坐标里的位置
            let l = Pose::from_parts(off, turn);
            if a_haft { pa * l } else { pa * l.inverse() }
        } else {
            let u = (pb.translation - pa.translation).with_y(0.0).normalize_or(self.me.dir());
            let far = |s: Vec3, q: Quat| (q.inverse() * u * s).abs().element_sum();
            Pose::from_parts(pa.translation + u * (far(sa, pa.rotation) + far(sb, pb.rotation) + SEAM), pb.rotation)
        };
        // 整件跟着部件一起挪
        let (h, at) = self.body_pose(b);
        let next = to * pb.inverse() * at;
        self.sim.phys.bodies[h].set_position(next, true);
        self.sim.phys.bodies[h].set_linvel(Vec3::ZERO, true);
        self.sim.phys.bodies[h].set_angvel(Vec3::ZERO, true);
    }
}
