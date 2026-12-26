//! 自己做工具：把两件东西绑成一件，握着柄挥动。
//! 没有配方，绑出来的是什么样就按什么样算：多重、多长、头多硬、有没有刃。
use engine::base::math::*;
use engine::content::geom::half_extents;
use engine::content::matter::{Break, MatId, Phase};
use engine::world::heft::{Heft, Struck};
use engine::world::sim::DT;
use rapier3d::prelude::{Pose, RigidBodyHandle};

use super::camera::Aim;
use super::cues::Cue;
use super::{Game, Input};
use crate::hero::Deed;

/// 比这重的抡不起来（公斤）
const HEAVY: f32 = 22.0;
/// 拿着了火的木棍戳一下，顶火杖喷多久（秒）
const TORCH: f32 = 0.6;
/// 柄至少这么长才算有柄（米，半长）
const SHORT: f32 = 0.16;
/// 绑在一起时留多宽的缝，由绳子收紧
const SEAM: f32 = 0.01;

/// 早按了多久以内还算数（秒）
const BUFFER: f32 = 0.35;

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
    /// 自己做的工具按样子叫：绑着石头的是石锤，有刃的是石斧；光一根细长木头是木棍
    pub(super) fn nickname(&self, i: usize) -> Option<String> {
        let (haft, _, _) = self.sim.handle(i)?;
        let title = |i: usize| self.sim.lib().get(self.sim.parts[i].mat).title.clone();
        let rest = self.sim.siblings(i).iter().copied().filter(|j| *j != haft && self.sim.parts[*j].alive);
        let head = rest.max_by(|a, b| self.sim.parts[*a].mass.total_cmp(&self.sim.parts[*b].mass));
        match head {
            Some(j) => self.sim.lashed(haft, j).map(|_| format!("{}{}", title(j).chars().next().unwrap_or('石'), if self.sim.heft(i).edge > 0.4 { "斧" } else { "锤" })),
            None => (self.sim.body_mass(i) < HEAVY && title(haft) == "木头").then(|| "木棍".into()),
        }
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
    /// 木头的家伙往滚烫的熔岩里一戳就引着了；着了的往哪儿戳，哪儿就挨一下火
    fn torch(&mut self, with: usize, reach: f32) {
        let Some(at) = self.aim(reach).map(|a| a.at) else { return };
        let body = self.sim.siblings(with).to_vec();
        if body.iter().any(|i| self.sim.parts[*i].burning) {
            return self.sim.tool_fire(at, TORCH);
        }
        let f = &self.sim.field;
        if f.cell(at.x, at.z).is_some_and(|c| f.molten(c) && !f.holds(c) && at.y < f.h[c] + f.depth(c) + 0.3) {
            let tip = self.sim.pos(with);
            self.sim.tool_fire(tip, TORCH);
        }
    }
    /// 该不该抡下一下。按住就一下接一下；上一下快收完时按的先记着，不白按。ready 是收到几成才抡得动
    pub(super) fn again(&mut self, i: &Input, ready: f32) -> Option<bool> {
        if i.lmb_down || i.rmb_down {
            (self.me.again, self.me.on) = (Some((BUFFER, i.rmb_down)), true);
        }
        self.me.on &= i.lmb || i.rmb || i.lmb_down || i.rmb_down;
        if self.me.swing <= ready || self.me.strike {
            self.me.again = self.me.again.map(|(t, d)| (t - DT, d)).filter(|a| a.0 > 0.0);
            return None;
        }
        // 按住不放的，按着哪个键就接着做哪样
        let hold = self.me.on.then_some(!i.lmb && i.rmb);
        self.me.again.take().map(|a| a.1).or(hold)
    }
    /// 砸实了：越重越硬顿得越久，镜头跟着一震
    pub(super) fn thump(&mut self, force: f32) {
        self.me.jolt = (0.045 * force).clamp(0.02, 0.09);
        self.fx.shake = self.fx.shake.max(0.16 * force.min(1.6));
    }
    /// 挥动手里的工具
    pub(super) fn wield(&mut self, i: &Input) {
        if self.again(i, 0.95).is_some() {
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
        self.torch(with, reach);
        let front = self.me.pos + dir * (0.6 + h.reach.min(1.6) * 0.8);
        if self.wild.hurt(front, 1.5, 75.0 * force * (0.6 + 0.4 * h.hard) * (1.0 + h.edge)) {
            self.fx.shake = self.fx.shake.max(0.12);
        }
        if h.edge > 0.3 && self.sever(reach) {
            return self.cue(Cue::Snap);
        }
        // 有刃的对着草地挥就是割草
        if let Some(a) = self.aim(reach).filter(|a| a.part.is_none() && h.edge > 0.3) {
            if self.sim.mow(a.at).is_some() {
                return self.cue(Cue::Snap);
            }
        }
        let Some(Aim { part: Some(p), at, .. }) = self.aim(reach) else { return self.cue(Cue::Miss) };
        // 砍芦苇：割倒切成段，堆在脚边
        if h.edge > 0.3 && self.sim.ents[self.sim.parts[p].ent].name == "reed" {
            if let Some(c) = self.sim.chop_reed(p) {
                self.say(format!("割下一堆芦苇段，{:.1} 公斤", self.sim.body_mass(c)));
                return self.cue(Cue::Snap);
            }
        }
        let mat = self.sim.parts[p].mat;
        let set = self.set_in(p);
        let hit = self.sim.strike(with, p, at, dir);
        self.thump(force);
        self.after_blow(mat, set, hit);
    }
    /// 还冻在冰里、砌在石头里：砸冰的时候敲偏了碰到铁，不用报敲不动
    pub(super) fn set_in(&self, part: usize) -> bool {
        let brk = |i: usize| self.sim.lib().get(self.sim.parts[i].mat).brk;
        self.sim.parts[part].bonds.iter().any(|b| matches!(brk(b.0), Break::Shatter | Break::Crumble))
    }
    /// 敲完说一声：敲不动，还是自己碎了
    pub(super) fn after_blow(&mut self, mat: engine::content::matter::MatId, set: bool, hit: Struck) {
        let m = self.sim.lib().get(mat);
        let (name, title) = (m.name.clone(), m.title.clone());
        if hit.bite > 0.3 {
            self.sim.event(&format!("mine_{name}"));
        }
        if hit.broke {
            self.say("磕碎了，换个更硬的头");
        } else if hit.bite < 0.25 && !set {
            self.say(format!("敲不动{title}，这个头太软。绑个更硬的试试"));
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
        const HOW: &str = "公斤绳子。对着密草按 F 拔一把，再按 G 就能搓出绳来；芦苇也行";
        // 连一小段绳子都没有，就先别动它们
        let Some(rope) = self.cord_at_hand() else {
            self.refuse();
            return self.say(format!("绑东西要绳子，大约 0.3 {HOW}"));
        };
        // 哪件当柄：更细长的那件
        let slim = |i: usize| self.sim.handle(i).filter(|_| self.sim.siblings(i).len() == 1).map(|h| h.2);
        let (ha, hb) = (slim(a), slim(b));
        let a_holds = ha.unwrap_or(0.0) >= hb.unwrap_or(0.0);
        let old = self.body_pose(b);
        self.offer(a, b, a_holds && ha.is_some(), !a_holds);
        match self.sim.lash_with(rope, a, b) {
            Ok(i) => {
                // 用掉多少绳子，就从身边的绳子上剪掉多少
                let cord = self.sim.lashed(a, b);
                let need = cord.map_or(0.0, |c| self.sim.cord_kg(c));
                if !self.pay_cord(rope, need) {
                    if let Some(c) = cord {
                        self.sim.untie(c);
                    }
                    self.me.held = None;
                    self.take_hold(a, self.sim.pos(a), 1.3);
                    self.refuse();
                    return self.say(format!("绳子不够，要 {need:.1} {HOW}"));
                }
                let (pos, dist) = (self.sim.pos(i), 1.3);
                self.me.held = None;
                self.take_hold(i, pos, dist);
                let held = self.me.held.as_ref().map(|h| self.sim.parts[h.part].body);
                self.sim.hold(held);
                self.do_now(Deed::Lash, 1.4);
                self.cue(Cue::Place);
                match self.me.held.as_ref().and_then(|h| h.wield) {
                    Some(h) if h.edge > 0.4 => self.sim.event("made_axe"),
                    Some(h) if h.hard > 0.5 && h.kg > 1.5 => self.sim.event("made_hammer"),
                    _ => {}
                }
                self.say(match self.me.held.as_ref().and_then(|h| h.wield) {
                    Some(h) => format!("绑牢了：{}。左键挥动", feel(&h)),
                    None => "绑牢了".into(),
                });
            }
            Err(e) => {
                let (h, p) = old;
                self.sim.phys.bodies[h].set_position(p, true);
                self.refuse();
                self.say(e);
            }
        }
    }
    /// 手边的绳子用哪种：脚边地上的先用，再看背包里的；哪种料子搓的都行，挑最多的
    fn cord_at_hand(&self) -> Option<MatId> {
        let me = self.me.pos;
        let lib = self.sim.lib();
        let near = (0..self.sim.parts.len()).filter(|i| self.sim.parts[*i].alive && self.sim.siblings(*i).len() == 1 && self.sim.pos(*i).distance(me) < 3.0).map(|i| (self.sim.parts[i].mat, self.sim.parts[i].mass));
        let bag = self.me.bag.items.iter().filter(|p| p.title == lib.get(p.mat).title).map(|p| (p.mat, p.kg));
        let v: Vec<(MatId, f32)> = near.chain(bag).filter(|x| lib.is_cord(x.0)).collect();
        v.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|x| x.0)
    }
    /// 从手边这种绳子里剪掉 need 公斤，脚边地上的先剪，再剪背包里的。不够就一点不动，返回 false
    fn pay_cord(&mut self, rope: MatId, need: f32) -> bool {
        let title = self.sim.lib().get(rope).title.clone();
        let me = self.me.pos;
        let near = (0..self.sim.parts.len()).find(|i| {
            let p = &self.sim.parts[*i];
            p.alive && p.mat == rope && p.mass >= need && self.sim.siblings(*i).len() == 1 && self.sim.pos(*i).distance(me) < 3.0
        });
        if let Some(i) = near {
            return self.sim.spend(i, need);
        }
        // 背包里的拿出来剪一段，剩下的放回去
        let Some(k) = self.me.bag.items.iter().position(|p| p.title == title && p.kg >= need) else { return false };
        let p = self.me.bag.items.remove(k);
        let Some(i) = self.sim.unpocket(p, me + Vec3::Y * 2.5).first().copied() else { return false };
        let ok = self.sim.spend(i, need);
        if self.sim.parts[i].alive {
            if let Ok(p) = self.sim.pocket(i) {
                self.me.bag.items.insert(k, p);
            }
        }
        ok
    }
    /// 能搓成绳的：手里的干草、棉花、布条，或者准星指着的芦苇、地上的干草。看的是料子和形状，见 Sim::stems
    pub(super) fn fibre(&self) -> Option<usize> {
        let i = self.held_part().or_else(|| self.pointed(4.2)?.part)?;
        let p = &self.sim.parts[i];
        let m = self.sim.lib().get(p.mat);
        // 长在地上的软杆子（芦苇）就地搓；别的要拿得动
        let handy = m.soft || !self.sim.is_fixed(i) && self.sim.body_mass(i) < 12.0;
        (p.alive && !p.burning && handy && self.sim.stems(i).is_some()).then_some(i)
    }
    /// 搓成一卷绳子，装得下就收进背包
    pub(super) fn spin(&mut self, i: usize) {
        match self.sim.twist(i) {
            Ok(c) => {
                self.me.held = None;
                self.do_now(Deed::Lash, 1.2);
                self.keep(c, "搓成了绳子");
            }
            Err(e) => {
                self.refuse();
                self.say(e);
            }
        }
    }
    /// 刚做好、刚拔下的东西：背包装得下就收起来，装不下就留在地上
    fn keep(&mut self, i: usize, what: &str) {
        let kg = self.sim.body_mass(i);
        let half = self.extent(i).1;
        let t = self.sim.parts[i].t;
        let got = self.me.bag.takes(kg, half, t).is_ok().then(|| self.sim.pocket(i).ok()).flatten();
        self.cue(Cue::Grab);
        self.say(format!("{what}，{kg:.1} 公斤{}", if got.is_some() { "，收进了背包" } else { "，放在脚边" }));
        self.me.bag.items.extend(got);
    }
    /// 空手对着密草拔一把，拿在手里
    pub(super) fn pluck(&mut self) -> bool {
        let Some(a) = self.aim(3.6).filter(|a| a.part.is_none()) else { return false };
        let Some(i) = self.sim.mow(a.at) else { return false };
        self.take_hold(i, self.sim.pos(i), 1.2);
        self.do_now(Deed::Pick, 0.6);
        self.cue(Cue::Grab);
        self.say(format!("拔了一把干草，{:.1} 公斤。按 G 搓成绳，按 F 收进背包", self.sim.body_mass(i)));
        true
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
