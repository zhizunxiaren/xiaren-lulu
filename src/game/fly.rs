//! 举着一面大布借风飞。认的是“绷开的布够不够大”，不认它叫什么：风筝、扯下来的帆都行。
//! 手只管这面布的朝向，托不托得起来、往哪边走，都由风力和重量算出来。
use engine::base::math::*;
use engine::world::sim::Sim;

use super::life::KG;
use super::player::{Held, Player};
use super::Input;
use crate::hero::sail as hero;

/// 绷开的布有这么大（平方米）才兜得住人；再重的就举不动了（公斤）
const SAIL: f32 = 2.5;
const HEAVY: f32 = 30.0;
/// 手举在身体中心往上多高
const REACH: f32 = 0.90;
/// 平飞时前沿抬多高，按前、按后各压多少，收腿落地时抬多高（弧度）
const LEVEL: f32 = 0.0;
const DIVE: f32 = 0.27;
const CLIMB: f32 = 0.24;
const FLARE: f32 = 0.75;
/// 倾着转弯最多歪多少
const BANK: f32 = 0.55;
/// 手感：迎角不让它自己越过这么多；按着后就由着人，会失速
const EASY: f32 = 0.22;
const HARD: f32 = 0.36;
/// 背着的那块滑翔布张开有多大：翼展和前后宽（米）
pub(crate) const CLOTH: Vec2 = Vec2::new(6.0, 3.0);
/// 离世界边上这么近就自己往回兜
const RIM: f32 = 45.0;
/// 离地这么高以内算准备落地
const LOW: f32 = 4.0;

/// 举在头上的那面布
#[derive(Clone, Debug)]
pub(crate) struct Sail {
    /// 布自己的三个方向（右、上、后）在刚体坐标里怎么摆，手抓在刚体的哪里
    frame: Quat,
    pub grip: Vec3,
    /// 现在朝哪边、前沿抬多高、往右歪多少
    pub yaw: f32,
    pub nose: f32,
    pub bank: f32,
    /// 起飞时还按着往前跑的键、抬前沿的键，松开过才算压低前沿、准备落地
    run: bool,
    hop: bool,
    /// 离地多久了，和现在离地多高
    pub aloft: f32,
    pub high: f32,
    pub blow: Blow,
    /// 架子挂在树枝、杆子上了：人站在哪里手才够得着它
    pub snag: Option<Vec3>,
}
/// 这一步风给了多大的力
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Blow {
    pub force: Vec3,
    pub area: f32,
    /// 迎面来的风（米/秒），和布面的夹角，是不是失速了
    pub wind: Vec3,
    pub attack: f32,
    pub stall: bool,
}
impl Sail {
    /// 这件东西上有没有一面举得起来的大布。from 是人的朝向：两头一样时朝着人看的那边
    pub fn find(sim: &Sim, part: usize, from: Vec3) -> Option<Sail> {
        if sim.is_fixed(part) || sim.body_mass(part) > HEAVY {
            return None;
        }
        let at = sim.phys.bodies[sim.parts[part].body].position().inverse();
        let tri: Vec<(Vec3, Vec3)> = sim.sail(part).iter().map(|t| {
            let t = t.map(|p| at.transform_point(p));
            ((t[0] + t[1] + t[2]) / 3.0, (t[1] - t[0]).cross(t[2] - t[0]) / 2.0)
        }).collect();
        let first = tri.first()?.1;
        let up = tri.iter().map(|t| t.1 * t.1.dot(first).signum()).sum::<Vec3>();
        let area: f32 = tri.iter().map(|t| t.1.length()).sum();
        if up.length() < SAIL.max(area * 0.5) {
            return None;
        }
        let mid = tri.iter().map(|t| t.0 * t.1.length()).sum::<Vec3>() / area;
        // 架子、握把在哪一面，那一面就朝下
        let all = sim.siblings(part);
        let low = all.iter().map(|i| sim.parts[*i].local.translation * sim.parts[*i].mass).sum::<Vec3>() / sim.body_mass(part);
        let up = up.normalize();
        let side = (mid - low).dot(up);
        let up = if side.abs() > 0.01 { up * side.signum() } else { up * (at.rotation.inverse() * up).y.signum() };
        // 最长的方向是左右
        let (a, b) = up.any_orthonormal_pair();
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (p, n) in &tri {
            let (x, y, w) = ((*p - mid).dot(a), (*p - mid).dot(b), n.length());
            (xx, xy, yy) = (xx + x * x * w, xy + x * y * w, yy + y * y * w);
        }
        let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
        let span = a * turn.cos() + b * turn.sin();
        let ahead = up.cross(span);
        // 两边往后掠的，中间那头是前面
        let wide = tri.iter().map(|t| (t.0 - mid).dot(span).abs() * t.1.length()).sum::<f32>() / area;
        let sweep = tri.iter().map(|(p, n)| ((*p - mid).dot(span).abs() - wide) * (*p - mid).dot(ahead) * n.length()).sum::<f32>() / (area * wide * wide);
        let ahead = if sweep.abs() > 0.05 { -ahead * sweep.signum() } else { ahead * ahead.dot(at.rotation * from).signum() };
        let deep = all.iter().map(|i| (sim.parts[*i].local.translation - mid).dot(up)).fold(0.0, f32::min);
        Some(Sail {
            frame: Quat::from_mat3(&Mat3::from_cols(ahead.cross(up), up, -ahead)),
            grip: mid + up * deep,
            yaw: (-from.x).atan2(-from.z),
            nose: 0.0,
            bank: 0.0,
            run: false,
            hop: false,
            aloft: 0.0,
            high: 0.0,
            blow: Blow::default(),
            snag: None,
        })
    }
    /// 刚体此刻该是什么朝向
    pub fn turn(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_z(-self.bank) * Quat::from_rotation_x(self.nose) * self.frame.inverse()
    }
    /// 两只手该举到哪
    pub fn hands(&self, me: Vec3) -> Vec3 {
        me + Vec3::Y * REACH + Quat::from_rotation_y(self.yaw) * vec3(0.0, 0.0, -0.16)
    }
    /// 快失速了，或者已经失速
    pub fn stalls(&self) -> bool {
        self.aloft > 0.4 && (self.blow.stall || self.blow.attack > 0.30) && self.high > 2.0
    }
}
/// 一个角朝着目标转，每秒最多 rate
fn swing(now: f32, to: f32, rate: f32, dt: f32) -> f32 {
    now + (to - now).clamp(-rate * dt, rate * dt)
}
fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + t / 2.0).rem_euclid(t) - t / 2.0
}
impl Player {
    /// 手里举着的大布
    pub(crate) fn sail(&self) -> Option<&Sail> {
        self.held.as_ref()?.sail.as_ref()
    }
    /// 托着人的那面布：手里举着的，或者张开的滑翔布
    pub(crate) fn wing(&self) -> Option<&Sail> {
        self.sail().or(self.cloth.as_ref())
    }
    /// 被布带在半空
    pub fn aloft(&self) -> bool {
        self.wing().is_some_and(|s| s.aloft > 0.0)
    }
    /// 张开、收起背上的滑翔布
    pub(super) fn unfurl(&mut self, i: &Input) {
        if !self.glide {
            self.cloth = None;
        } else if self.cloth.is_none() {
            let v = vec2(self.vel.x, self.vel.z);
            let yaw = if v.length() > 1.0 { (-v.x).atan2(-v.y) } else { self.yaw };
            self.cloth = Some(Sail { frame: Quat::IDENTITY, grip: Vec3::ZERO, yaw, nose: 0.0, bank: 0.0, run: i.fwd > 0.0, hop: true, aloft: 0.0, high: 0.0, blow: Blow::default(), snag: None });
        }
    }
    /// 举着大布过一帧：手把布摆成什么朝向，风和重量把人带成什么速度
    pub(super) fn fly(&mut self, sim: &Sim, i: &Input, want: Vec3, dt: f32) {
        let kg = KG + self.bag.kg();
        let high = self.pos.y - super::fly::floor(sim, self.pos);
        let (part, s) = match (&mut self.held, &mut self.cloth) {
            (Some(Held { part, sail: Some(s), .. }), _) => (Some(*part), s),
            (_, Some(s)) => (None, s),
            _ => return,
        };
        let wind = wind_at(sim, self.pos + Vec3::Y * 2.0);
        let go = self.vel - wind;
        s.high = high;
        if self.grounded {
            // 脚着地：朝着要去的方向，跑起来前沿抬一点，按住空格抬得更高
            s.aloft = 0.0;
            (s.run, s.hop) = (i.fwd > 0.0, i.jump);
            let to = if want.length() > 0.1 { (-want.x).atan2(-want.z) } else { self.yaw };
            s.yaw += (wrap(to - s.yaw)).clamp(-5.0 * dt, 5.0 * dt);
            let nose = if i.jump { 0.26 } else if self.pace > 3.0 { 0.19 } else { 0.03 };
            s.nose = swing(s.nose, nose, 1.6, dt);
            s.bank = swing(s.bank, 0.0, 2.0, dt);
        } else {
            s.aloft += dt;
            s.run &= i.fwd > 0.0;
            s.hop &= i.jump;
            // 布像风向标，自己会转去对着来的风
            let flat = vec2(go.x, go.z).length();
            if flat > 1.5 {
                let by = wrap((-go.x).atan2(-go.z) - s.yaw).clamp(-1.0, 1.0) * (1.0 - (-dt * 3.5).exp());
                s.yaw += by;
                self.yaw += by;
            }
            let side = homing(sim, self.pos, go).unwrap_or(i.side);
            s.bank = swing(s.bank, side * BANK, 1.7, dt);
            let land = s.high < LOW && (i.fwd < 0.0 || i.jump && !s.hop);
            let ask = if land { FLARE } else if i.jump || i.fwd < 0.0 { CLIMB } else if i.fwd > 0.0 && !s.run { -DIVE } else { LEVEL };
            // 迎角太大时前沿自己会往下沉，把速度找回来
            let go = (Quat::from_rotation_y(s.yaw) * Quat::from_rotation_z(-s.bank)).inverse() * go;
            let path = go.y.atan2((-go.z).max(0.1));
            let most = if land { 1.3 } else if i.jump || i.fwd < 0.0 { HARD } else { EASY };
            let to = ask.min(path + most).max(-1.2);
            s.nose = swing(s.nose, to, if land { 2.6 } else { 1.3 }, dt);
        }
        let (v, blow) = match part {
            Some(part) => ride(sim, part, s.turn(), self.vel, kg, dt),
            None => ride_sheet(sim, self.pos + Vec3::Y * 1.2, CLOTH, s.turn(), self.vel, kg, dt),
        };
        self.vel = v;
        s.blow = blow;
    }
}
/// 快飞出世界边上了，该往哪边歪才兜得回来
fn homing(sim: &Sim, p: Vec3, go: Vec3) -> Option<f32> {
    let bound = sim.terrain().bound();
    let rim = bound - RIM.min(bound * 0.3);
    let out = vec2(p.x, p.z) - vec2(p.x, p.z).clamp(Vec2::splat(-rim), Vec2::splat(rim));
    let go = vec2(go.x, go.z).normalize_or_zero();
    // 已经朝着里面了就还给人
    (out != Vec2::ZERO && go.dot(out.normalize()) > -0.5).then(|| if go.perp_dot(-out) >= 0.0 { 1.0 } else { -1.0 })
}
/// 脚底往下最近的实地或水面，中心高度减去它就是离地多高
pub(super) fn floor(sim: &Sim, p: Vec3) -> f32 {
    sim.ground(p.x, p.z).max(sim.field.level(p.x, p.z).map_or(f32::MIN, |l| l.0)) + engine::world::legs::FEET
}

// ───────────── 下面三样等引擎的接口来了就换掉，名字和它一致 ─────────────
/// 那一点的风（米/秒）
pub(super) fn wind_at(sim: &Sim, p: Vec3) -> Vec3 {
    let w = sim.field.wind;
    let f = |x: f32, z: f32| sim.ground(x, z).max(0.0);
    let d = 12.0;
    let slope = vec2(f(p.x + d, p.z) - f(p.x - d, p.z), f(p.x, p.z + d) - f(p.x, p.z - d)) / (2.0 * d);
    // 火上方的热气往上冲
    let hot = sim.nav.fires.iter().filter(|f| f.y < p.y && p.y - f.y < 26.0 && vec2(f.x - p.x, f.z - p.z).length() < 3.5).count();
    let up = w.dot(slope).clamp(-3.0, 10.0) * (-(p.y - f(p.x, p.z)).max(0.0) / 45.0).exp() + (hot as f32 * 1.5 + 3.0 * hot.min(1) as f32).min(8.0);
    vec3(w.x, up, w.y)
}
/// 人和手里那件连成一个质点，按这个朝向在风里走一步
fn ride(sim: &Sim, part: usize, turn: Quat, vel: Vec3, kg: f32, dt: f32) -> (Vec3, Blow) {
    let at = sim.phys.bodies[sim.parts[part].body].position().rotation.inverse();
    let air = wind_at(sim, sim.pos(part)) - vel;
    let (mut n, mut area) = (Vec3::ZERO, 0.0);
    for t in sim.sail(part) {
        let a = turn * (at * ((t[1] - t[0]).cross(t[2] - t[0]) / 2.0));
        n += a * a.dot(air).signum();
        area += a.length();
    }
    drift(air, n.normalize_or(Vec3::Y), area, vel, kg, kg + sim.body_mass(part), dt)
}
/// 同上，但托着人的是一块不在世界里的布：翼展和前后多宽
fn ride_sheet(sim: &Sim, at: Vec3, size: Vec2, turn: Quat, vel: Vec3, kg: f32, dt: f32) -> (Vec3, Blow) {
    drift(wind_at(sim, at) - vel, turn * Vec3::Y, size.x * size.y, vel, kg, kg, dt)
}
fn drift(air: Vec3, n: Vec3, area: f32, vel: Vec3, _kg: f32, all: f32, dt: f32) -> (Vec3, Blow) {
    let mut b = Blow { area, wind: air, ..Default::default() };
    let v = air.length();
    if v > 0.1 && area > 0.0 {
        let u = air / v;
        let n = if n.dot(u) < 0.0 { -n } else { n };
        let a = u.dot(n).clamp(0.0, 1.0).asin();
        // 贴着流时升力随迎角长，过了十七八度就散了，像一块迎风的板
        let hold = 1.0 - ((a - 0.30) / 0.12).clamp(0.0, 1.0);
        let lift = 3.9 * a * hold + 1.15 * (2.0 * a).sin() * (1.0 - hold);
        let drag = 0.05 + lift * lift / 9.7 + 1.25 * a.sin().powi(2) * (1.0 - hold);
        let across = (n - u * n.dot(u)).normalize_or_zero();
        b.force = (across * lift + u * drag) * (0.6 * v * v * area);
        (b.attack, b.stall) = (a, a > 0.32);
    }
    // 人自己也兜一点风
    let own = air * v * 0.6 * 0.45;
    (vel + ((b.force + own) / all - Vec3::Y * 9.81) * dt, b)
}
impl super::Game {
    /// 把手里、背上那面布的样子交给画人的
    pub(super) fn rig(&mut self) {
        let me = &self.me;
        let pose = |s: &Sail| {
            let (at, turn) = match me.held.as_ref().filter(|h| self.sim.parts[h.part].alive) {
                // 按画面的时刻取架子的位置，手才贴得住握把
                Some(h) => {
                    let (own, seen) = (self.sim.parts[h.part].local.inverse(), self.sim.seen(h.part));
                    (seen.transform_point(own.transform_point(s.grip)), seen.rotation * own.rotation * s.frame)
                }
                None => (me.pos + Vec3::Y * 0.80, s.turn()),
            };
            let kg = KG + me.bag.kg() + me.held.as_ref().map_or(0.0, |h| self.sim.body_mass(h.part));
            let stall = if s.blow.stall { 1.0 } else { (s.blow.attack / 0.42).min(0.9) };
            hero::Sail {
                hold: [-1.0, 1.0].map(|k| at + turn * Vec3::X * k * 0.24),
                turn,
                air: s.blow.wind,
                lift: s.blow.force.y / (kg * 9.81),
                stall: if s.aloft > 0.0 { stall } else { 0.0 },
                high: s.high,
            }
        };
        let to = me.wing().map(pose);
        // 真的飞起来了，不是蹦了一下
        let soar = me.sail().is_some_and(|s| s.aloft > 2.5 && s.high > 3.0);
        self.me.hero.sail = to;
        if soar {
            self.sim.event("soar");
        }
    }
    /// 举着大布时画面上的几行：风从哪来、飞多高，要紧的提醒
    pub(super) fn sail_note(&self) -> Option<(String, Option<&'static str>)> {
        let s = self.me.wing()?;
        let w = wind_at(&self.sim, self.me.pos + Vec3::Y * 2.0);
        let v = vec2(w.x, w.z);
        let from = if v.length() < 0.5 {
            "没有风".to_string()
        } else {
            // 风从哪边来，按人看的方向说
            let a = wrap(w.x.atan2(w.z) - self.me.yaw);
            let k = ((a / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize;
            format!("风 {:.0} 米/秒，{}", v.length(), ["迎面吹来", "从左前方来", "从左边来", "从左后方来", "从背后来", "从右后方来", "从右边来", "从右前方来"][k])
        };
        if s.aloft <= 0.0 {
            let warn = (v.length() > 3.0 && vec2(w.x, w.z).dot(vec2(self.me.dir().x, self.me.dir().z)) > 0.0).then_some("背着风飞不起来，转过来迎着风");
            return Some((from, warn));
        }
        let up = self.me.vel.y;
        let climb = if up > 0.3 { format!("上升 {up:.1}") } else if up < -0.3 { format!("下沉 {:.1}", -up) } else { "平飞".into() };
        let warn = if homing(&self.sim, self.me.pos, self.me.vel - w).is_some() {
            Some("再往外什么都没有了，正兜着圈往回飞")
        } else if s.stalls() {
            Some("前沿抬得太高，托不住了：按 W 压低")
        } else if s.high < 12.0 && up < -5.0 {
            Some("落得太快：按住 S 抬起前沿")
        } else {
            None
        };
        Some((format!("离地 {:.0} 米　{climb}　前进 {:.0} 米/秒　{from}", s.high.max(0.0), vec2(self.me.vel.x, self.me.vel.z).length()), warn))
    }
    pub(super) fn sail_keys(&self) -> Option<&'static str> {
        let s = self.me.wing()?;
        Some(if self.me.cloth.is_some() {
            "W 压低前沿加速　S 抬起前沿减速　A D 倾着转弯　松开空格收起"
        } else if s.aloft > 0.0 {
            "W 压低前沿加速　S 抬起前沿减速　A D 倾着转弯　快落地时按住 S　E 松手"
        } else {
            "迎着风往前跑，按住空格抬起前沿就能离地　左键放下"
        })
    }
    /// 正举着能带人的大布：离地多少秒了，站在地上是 0
    pub fn flying(&self) -> Option<f32> {
        self.me.sail().map(|s| s.aloft)
    }
    /// 检查用：手里那面布现在怎么样
    pub fn fly_note(&self) -> String {
        self.me.wing().map_or(String::new(), |s| format!("前沿 {:.2} 歪 {:.2} 迎角 {:.2} 风 {:.1} 力 {:.0} 布 {:.1}{}", s.nose, s.bank, s.blow.attack, s.blow.wind.length(), s.blow.force.length(), s.blow.area, if s.stalls() { " 失速" } else { "" }))
    }
}
