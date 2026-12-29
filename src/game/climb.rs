//! 攀爬：走着顶住墙、半空里碰到墙，就自己贴上去。贴着以后前后左右都能爬，空格蹿一截，E 松手。
//! 按住往下再按空格是蹬开墙往后跳；爬到顶自己翻上去；挂着不动不费体力，也缓不过来。
use engine::base::math::*;
use engine::world::sim::*;

use super::feel::Climb;
use super::player::Player;
use super::Input;

/// 从身体中间往上下各多高的地方探墙（米）
const REACH: [f32; 3] = [0.5, 0.0, -0.5];
/// 手够得着多远的墙
const FAR: f32 = 1.0;
/// 斜着往后仰的山坡，上半身离坡面更远，伸长了手还够得着
const LEAN: f32 = 1.5;
/// 比这陡就站不住，会往下出溜，歇不了气
const SHEER: f32 = 0.35;
/// 体力少于这么多就贴不上去
const LEAST: f32 = 0.12;
/// 比这陡才算墙：法线往上的分量
const STEEP: f32 = 0.62;
/// 头顶这么近有东西盖着就算在屋里（米）
const INDOORS: f32 = 3.5;
/// 掉得比这慢，一把就抓稳；再快就得先往下蹭一段（米每秒）
const FAST: f32 = 9.0;

/// 正贴着的墙
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cling {
    /// 墙朝外的方向，水平的
    pub out: Vec3,
    /// 往上蹿还剩几秒，朝哪边：往右、往上
    leap: f32,
    aim: Vec2,
    /// 翻墙头还剩几秒
    over: f32,
    /// 正绕过墙的外角，要挪到哪；还剩几秒
    bend: Option<(Vec3, f32)>,
    /// 雨里爬了多久；正往下滑还剩几秒
    wet: f32,
    slip: f32,
    /// 掉下来时抓住的：手还在往下蹭，多快
    skid: f32,
}
/// 这一帧贴着墙怎么动
pub(super) struct Hang {
    pub vel: Vec3,
}

/// 从 o 往 to 看，够得着的地方有没有爬得了的墙：离多远、朝外的方向
fn wall(sim: &Sim, o: Vec3, to: Vec3, far: f32) -> Option<(f32, Vec3)> {
    let (part, at, n) = sim.ray(o, to, far)?;
    // 会动的东西和树叶爬不了
    let firm = part.is_none_or(|p| sim.is_fixed(p) && !sim.lib().get(sim.parts[p].mat).soft);
    let out = vec3(n.x, 0.0, n.z).normalize_or_zero();
    let d = at.distance(o);
    // 说好够到 FAR 的，坡往后仰就放宽到 LEAN
    let near = far < FAR || d < FAR || n.y > 0.3;
    (firm && near && n.y < STEEP && n.y > -0.5 && out.dot(to) < -0.5).then_some((d, out))
}

impl Player {
    /// 脚底下真有站得住的地方；身子蹭着陡壁不算
    fn footing(&self, sim: &Sim) -> bool {
        self.grounded && sim.ray(self.pos, -Vec3::Y, 1.05).is_some_and(|h| h.2.y > STEEP)
    }
    /// 踩着的是站不住的陡壁，正往下出溜
    pub(super) fn slides(&self, sim: &Sim) -> bool {
        sim.ray(self.pos, -Vec3::Y, 1.6).is_some_and(|h| h.2.y < SHEER)
    }
    /// 正贴着墙往下蹭：多快、手按在墙上哪一点
    pub(super) fn skids(&self) -> Option<(f32, Vec3)> {
        self.cling.filter(|c| c.skid > 0.0).map(|c| (c.skid, self.pos + Vec3::Y * 0.6 - c.out * 0.35))
    }
    /// 松开墙。过一会儿才会再贴上去
    fn unhand(&mut self, f: &Climb) {
        self.cling = None;
        self.off = f.again;
    }
    /// 该不该贴上去
    fn reach(&mut self, sim: &Sim, i: &Input, want: Vec3, swim: bool, f: &Climb, dt: f32) {
        self.off = (self.off - dt).max(0.0);
        let to = want.normalize_or_zero();
        let able = want.length() > 0.5 && self.off <= 0.0 && !swim && !self.spent && self.breath > LEAST && self.held.is_none() && self.line.is_none() && self.leash.is_none() && self.using <= 0.0 && !self.state.stiff();
        let see = |h: f32| wall(sim, self.pos + Vec3::Y * h, to, LEAN);
        let near = |w: Option<(f32, Vec3)>, far: f32| w.filter(|w| w.0 < far);
        // 头顶盖着东西就是在屋里、洞里：走路蹭到墙不贴，要爬得按空格
        let under = || sim.ray(self.pos + Vec3::Y * 0.8, Vec3::Y, INDOORS).is_some();
        let hit = if !able {
            None
        } else if self.grounded {
            // 齐胸以上的墙才算；矮的按住空格也翻得过去
            let low = near(see(REACH[2]), 0.85);
            let tall = low.filter(|_| see(REACH[0]).is_some());
            self.lean_on = if tall.is_some() && self.pace < 1.0 { self.lean_on + dt } else { 0.0 };
            if i.jump && self.pace < 1.0 { low } else { tall.filter(|_| self.lean_on > f.touch && !under()) }
        } else if self.vel.y < 3.4 {
            // 斜着靠过去也算：量的是离墙面多远。掉得快时墙扑面而来，早一点伸手
            let far = 0.62 + (-self.vel.y - FAST).max(0.0) * 0.02;
            see(REACH[1]).filter(|w| w.0 * -w.1.dot(to) < far).filter(|_| see(REACH[0]).is_some() || see(REACH[2]).is_some())
        } else {
            None
        };
        if let Some((_, out)) = hit {
            self.lean_on = 0.0;
            self.cling = Some(Cling { out, leap: 0.0, aim: Vec2::Y, over: 0.0, bend: None, wet: 0.0, slip: 0.0, skid: if self.vel.y < -FAST { -self.vel.y } else { 0.0 } });
        }
    }
    /// 贴着墙过一帧。返回 None 就是没贴着，照平常走。tap 是这一帧刚按下空格
    pub(super) fn scale(&mut self, sim: &Sim, i: &Input, want: Vec3, tap: &mut bool, swim: bool, f: &Climb, dt: f32) -> Option<Hang> {
        if self.cling.is_none() {
            self.reach(sim, i, want, swim, f, dt);
            // 刚贴上去的这一下空格已经用掉了
            *tap &= self.cling.is_none();
        }
        let mut c = self.cling?;
        if i.take || swim || self.state.stiff() || self.held.is_some() || self.line.is_some() {
            self.unhand(f);
            return None;
        }
        let to = -c.out;
        let right = to.cross(Vec3::Y);
        // 镜头转到墙那头看着人时，左右反过来才顺手
        let turn = if self.right().dot(right) < -0.2 { -1.0 } else { 1.0 };
        let ask = vec2(i.side * turn, i.fwd).clamp_length_max(1.0);
        if std::mem::take(tap) && c.over <= 0.0 && c.leap <= 0.0 {
            if ask.y < -0.3 {
                self.unhand(f);
                self.vel = c.out * f.kick[0] + Vec3::Y * f.kick[1];
                self.coyote = 0.0;
                return None;
            }
            (c.leap, c.aim) = (f.hop, if ask.length() > 0.3 { ask.normalize() } else { Vec2::Y });
            self.breath -= f.cost * self.tire * (1.0 - self.bag.guard.climb);
        }
        // 手、胸、膝盖各探一下
        let hits = REACH.map(|h| wall(sim, self.pos + Vec3::Y * h, to, LEAN));
        let seen: Vec<(f32, Vec3)> = hits.iter().flatten().copied().collect();
        let mut vel;
        if c.over > 0.0 {
            // 正翻过墙头
            c.over -= dt;
            vel = to * f.over[1] + Vec3::Y * 0.6;
            if c.over <= 0.0 || self.footing(sim) {
                self.cling = None;
                self.vel = vel;
                return None;
            }
        } else if let Some((at, left)) = c.bend {
            let d = (at - self.pos).with_y(0.0);
            c.bend = (left > dt && d.length() > 0.06).then_some((at, left - dt));
            vel = d.normalize_or_zero() * f.side * 1.3;
        } else if !seen.is_empty() {
            let out = seen.iter().map(|w| w.1).sum::<Vec3>().normalize_or(c.out);
            c.out = c.out.lerp(out, 1.0 - (-14.0 * dt).exp()).normalize_or(out);
            let gap = seen.iter().map(|w| w.0).fold(f32::INFINITY, f32::min) - f.gap;
            let mut go = right * ask.x * f.side + Vec3::Y * ask.y * f.speed;
            if c.leap > 0.0 {
                // 猛地一蹿，越来越慢
                let v = f.leap * (c.leap / f.hop).sqrt();
                go = right * c.aim.x * v + Vec3::Y * c.aim.y * v;
            }
            // 拐进墙角：前面又是一面墙，就转到那面上
            let side = right * go.dot(right).signum();
            if let Some((_, o)) = wall(sim, self.pos, side, f.gap + 0.12).filter(|_| ask.x.abs() > 0.3) {
                c.out = o;
            }
            // 手够不着了，下半身还贴着：到顶了，撑一把上去
            if hits[0].is_none() && go.y > 0.1 {
                go = Vec3::Y * f.over[0] + to * if hits[1].is_none() { 1.0 } else { 0.0 };
            }
            vel = go + to * (gap * 8.0).clamp(-2.0, 2.0);
        } else if ask.x.abs() > 0.3 {
            // 绕过墙的外角：探到拐过去的那一面
            let side = right * ask.x.signum();
            let from = self.pos + side * 0.4 + to * (f.gap + 0.35);
            let Some((d, o)) = wall(sim, from, -side, 0.9) else {
                self.unhand(f);
                return None;
            };
            c.out = o;
            c.bend = Some((from - side * d + o * f.gap, 0.8));
            vel = side * f.side;
        } else if self.vel.y > 0.5 {
            c.over = 0.25;
            vel = to * f.over[1] + Vec3::Y * 0.6;
        } else {
            self.unhand(f);
            return None;
        }
        let busy = ask.length().max((c.leap > 0.0 || c.over > 0.0) as u32 as f32);
        c.leap = (c.leap - dt).max(0.0);
        // 下雨手滑，戴着冰爪就不滑
        let rain = sim.field.rain > 0.2 && self.bag.guard.climb <= 0.0 && c.over <= 0.0 && sim.open_sky(self.pos + c.out * 0.5 + Vec3::Y);
        c.wet = if rain { c.wet + busy * dt } else { 0.0 };
        if c.wet > f.slick {
            (c.wet, c.slip, c.leap) = (0.0, f.slide[0], 0.0);
        }
        if c.slip > 0.0 {
            c.slip -= dt;
            vel.y = -f.slide[1];
        }
        if c.skid > 0.0 {
            // 掉得越快，刹住要蹭得越远，也越费体力
            vel.y = -c.skid;
            self.breath -= self.tire * f.catch[1] * c.skid.min(f.catch[0] * dt);
            c.skid = (c.skid - f.catch[0] * dt).max(0.0);
            c.leap = 0.0;
        }
        self.breath -= self.tire * (1.0 - self.bag.guard.climb) * busy * dt / if self.fed > 0.0 { f.fed } else { f.wind };
        // 脚踩到地还往下，就站到地上
        if self.breath <= 0.0 || self.footing(sim) && ask.y < 0.1 && c.leap <= 0.0 && c.over <= 0.0 {
            self.unhand(f);
            return None;
        }
        self.cling = Some(c);
        self.coyote = 0.0;
        Some(Hang { vel })
    }
}
