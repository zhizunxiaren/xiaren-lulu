//! 举着一面大布借风飞。认的是“绷开的布够不够大”，不认它叫什么：风筝、扯下来的帆都行。
//! 人只说想往哪边去；两只手自己把布摆成最合适的样子，托多高、走多快由风力和重量算出来。
use engine::base::math::*;
use engine::world::sim::{Blow, Sim};

use super::life::KG;
use super::player::{Held, Player};
use super::Input;
use crate::story::GLIDE;
use crate::hero::sail as hero;

/// 绷开的布有这么大（平方米）才兜得住人；再重的就举不动了（公斤）
const SAIL: f32 = 2.5;
const HEAVY: f32 = 30.0;
/// 手举在身体中心往上多高
const REACH: f32 = 0.90;
/// 按着方向时想在空气里飞多快，不按键时多快，寻常每秒往下落多少（米/秒）
const CRUISE: f32 = 8.0;
const DRIFT: f32 = 4.2;
const SINK: f32 = 1.5;
/// 迎面的风超过这么多就加快，最多加这么多（米/秒）
const HEAD: (f32, f32) = (4.5, 9.0);
/// 离地这么高以内自己抬前沿减速
const LOW: f32 = 2.6;
/// 布比空气走得快这么多以后，多出来的劲拿去往上升：每快一米升多少，最多升多快
const SURGE: (f32, f32, f32) = (9.0, 0.5, 4.5);
/// 快慢和高低怎么换：每快一米，往上带多少（米/秒）
const TRADE: f32 = 0.45;
/// 想要的速度多久追上（秒），两只手最多吃得住几倍重力那么大的劲（米/秒²）
const BRISK: f32 = 0.22;
const GRIP: f32 = 34.0;
/// 往上的风有这么大（米/秒）就算在热气里；四周热气偏向一边时，偏得越多靠过去越快
const HOT: f32 = 0.7;
const PULL: f32 = 0.6;
/// 四周这么远（米）的热气都觉得到
const FEEL: f32 = 3.0;
/// 横风比这小才兜得住热气；灌满以后往上的劲抵得上风再快多少，热气多快算灌满（米/秒）
const STILL: f32 = 4.0;
const FULL: (f32, f32) = (4.0, 1.6);
/// 掉得比这还快时，布先不全张开（米/秒）
const REEF: f32 = 7.5;
/// 布的特性：缝成一格一格、迎风鼓成厚厚一片，兜住的风抵得上这么多倍大的平布
const LOFT: f32 = 4.6;
/// 背着的那块滑翔布张开有多大：翼展和前后宽（米）
pub(crate) const CLOTH: Vec2 = Vec2::new(6.0, 3.0);
/// 张着布一口气能飞多少秒；收起来以后剩这么多体力才张得开
const TIRE: f32 = 40.0;
const READY: f32 = 0.06;
/// 离世界边上这么近就自己往回兜
const RIM: f32 = 45.0;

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
    /// 迎着风张开了。没张开时布顺着风飘，不吃劲
    pub open: bool,
    /// 身边的风，抹平了一阵一阵的抖动
    air: Vec3,
    /// 张开着在半空多久了，和现在离地多高
    pub aloft: f32,
    pub high: f32,
    pub blow: Blow,
    /// 架子挂在树枝、杆子上了：人站在哪里手才够得着它
    pub snag: Option<Vec3>,
}
/// 飞着的人此刻怎么样，交给画人、出声、摆镜头的。每帧从 `Game::flight` 取
#[derive(Clone, Copy, Debug, Default)]
pub struct Flight {
    /// 布张开着；从张开或收起那一刻起过了几秒
    pub open: bool,
    pub since: f32,
    /// 人的速度（米/秒，世界坐标），身子朝哪边（弧度），每秒转多少
    pub vel: Vec3,
    pub yaw: f32,
    pub spin: f32,
    /// 脚底离下面的地或水多高（米）
    pub high: f32,
    /// 身边往上走的风（米/秒）：热气、迎着坡翻上来的风。没有就是 0
    pub rise: f32,
    /// 体力剩几成，0 到 1
    pub breath: f32,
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
            open: false,
            air: Vec3::ZERO,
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
    /// 半空里按一下张开，再按一下收起；站稳、落水、没力气了自己收起。tap 是这一帧刚按下空格
    pub(super) fn unfurl(&mut self, sim: &Sim, i: &Input, tap: bool, swim: bool) {
        let mut open = self.wing().is_some_and(|s| s.open);
        if open {
            let off = tap || i.take && self.cloth.is_some();
            open = !(off || self.grounded || swim || self.climb || self.breath <= 0.0 || self.state.stiff());
        } else if tap && !self.grounded && self.coyote <= 0.0 && !swim && !self.climb && self.breath > READY {
            // 眼看就要落地时按的，是想接着再跳一下
            let high = self.pos.y - floor(sim, self.pos);
            open = (high > 0.45 || self.vel.y > 0.0) && (self.sail().is_some() || self.held.is_none() && self.line.is_none() && sim.happened.contains(GLIDE));
            if open {
                self.spread(sim, high);
            }
        }
        if !open || self.held.is_some() {
            self.cloth = None;
        }
        if let Some(s) = self.wing_mut() {
            s.open = open;
        }
        let f = &mut self.flight;
        if f.open != open {
            (f.open, f.since) = (open, 0.0);
        }
        self.glide = open && self.cloth.is_some();
    }
    /// 半空里张开：手里举着风筝就张它，空着手就张背上的滑翔布
    fn spread(&mut self, sim: &Sim, high: f32) {
        let v = vec2(self.vel.x, self.vel.z);
        if self.held.is_none() {
            let yaw = if v.length() > 1.0 { (-v.x).atan2(-v.y) } else { self.yaw };
            self.cloth = Some(Sail { frame: Quat::IDENTITY, grip: Vec3::ZERO, yaw, nose: 0.0, bank: 0.0, open: true, air: Vec3::ZERO, aloft: 0.0, high, blow: Blow::default(), snag: None });
        }
        let air = sim.wind_at(self.pos + Vec3::Y * 2.0);
        self.wing_mut().unwrap().air = air;
    }
    /// 在高处松开了别的东西，背上有滑翔布就顺手张开。张开了是真
    pub(super) fn bail(&mut self, sim: &Sim) -> bool {
        let can = !self.grounded && self.held.is_none() && self.breath > READY && sim.happened.contains(GLIDE);
        if can {
            self.spread(sim, self.pos.y - floor(sim, self.pos));
        }
        can
    }
    /// 收起正张着的布；手里举着的还举着
    pub(super) fn fold(&mut self) {
        if let Some(s) = self.wing_mut() {
            (s.open, s.aloft) = (false, 0.0);
        }
        (self.flight.open, self.flight.since) = (false, 0.0);
    }
    fn wing_mut(&mut self) -> Option<&mut Sail> {
        match &mut self.held {
            Some(Held { sail: Some(s), .. }) => Some(s),
            _ => self.cloth.as_mut(),
        }
    }
    /// 举着没张开的大布过一帧：顺着风摆平，不吃劲
    pub(super) fn bear(&mut self, sim: &Sim, want: Vec3, dt: f32) {
        let (pos, facing, on) = (self.pos, self.yaw, self.grounded);
        let Some(s) = self.wing_mut() else { return };
        s.aloft = 0.0;
        s.blow = Blow::default();
        s.high = pos.y - floor(sim, pos);
        let to = if want.length() > 0.1 { (-want.x).atan2(-want.z) } else { facing };
        s.yaw += (wrap(to - s.yaw)).clamp(-5.0 * dt, 5.0 * dt);
        // 走在坡上时架子顺着坡摆，翼尖、前沿才不刮地
        let up = |x: f32, z: f32| {
            let p = pos + Quat::from_rotation_y(s.yaw) * vec3(x, 0.0, z);
            (sim.ground(p.x, p.z) - pos.y).clamp(-3.0, 3.0)
        };
        let (across, along) = if on { ((up(-3.2, 0.0) - up(3.2, 0.0)) / 6.4, (up(0.0, -2.2) - up(0.0, 1.6)) / 3.8) } else { (0.0, 0.0) };
        s.nose = swing(s.nose, 0.03 + along.atan().clamp(-0.2, 0.5), 1.6, dt);
        s.bank = swing(s.bank, across.atan().clamp(-0.6, 0.6), 2.0, dt);
    }
    /// 张着大布过一帧：先定下想要的速度，再把各种摆法都按风力算一遍，挑最接近的那种
    pub(super) fn fly(&mut self, sim: &Sim, want: Vec3, dt: f32) {
        self.breath = (self.breath - self.tire * dt / if self.fed > 0.0 { TIRE * 2.0 } else { TIRE }).max(0.0);
        let (pos, vel) = (self.pos, self.vel);
        let part = self.sail().is_some().then(|| self.held.as_ref().unwrap().part);
        let kg = KG + self.bag.kg() + part.map_or(0.0, |p| sim.body_mass(p));
        // 撕破、烧掉的那些不算，剩多大算多大
        let size = match part {
            Some(p) => {
                let m2: f32 = sim.sail(p).iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum();
                vec2((m2 * 2.0).sqrt(), (m2 / 2.0).sqrt())
            }
            None => CLOTH,
        } * LOFT.sqrt();
        let at = pos + Vec3::Y * 2.0;
        let wind = part.map_or_else(|| sim.wind_at(at), |p| sim.wind_round(p, at));
        // 布有好几米宽，热气柱偏在一边也兜得住，越偏越漏
        let (mut heat, mut pull) = (sim.hot_draft(at), Vec3::ZERO);
        let own = heat;
        for (r, k) in [(1.2, 0.9), (FEEL, 0.5)] {
            for q in 0..8 {
                let d = Quat::from_rotation_y(q as f32 * std::f32::consts::FRAC_PI_4) * Vec3::NEG_Z;
                let up = sim.hot_draft(at + d * r);
                heat = heat.max(up * k);
                pull += d * up;
            }
        }
        // 底下没什么横风、热气直直往上冒：热气灌满布兜，自己也往上拱，托人的劲抵得上更快的风
        let hot = heat > HOT && vec2(wind.x, wind.z).length() < STILL;
        let wind = if hot { wind + Vec3::Y * (heat - own + FULL.0 * (heat / FULL.1).min(1.0)) } else { wind };
        let Some(s) = self.wing_mut() else { return };
        s.aloft += dt;
        s.high = pos.y - floor(sim, pos);
        s.air = s.air.lerp(wind, 1.0 - (-dt * 5.0).exp());
        let go = vel - wind;
        let ahead = vec3(go.x, 0.0, go.z);
        // 往哪边去：快飞出世界了就往回；不按键就照着现在的方向慢慢飘
        let want = homing(sim, pos, go).unwrap_or(want);
        let facing = Quat::from_rotation_y(s.yaw) * Vec3::NEG_Z;
        let steer = want.length() > 0.1;
        let to = if steer { want.normalize() } else if ahead.length() > 1.0 { ahead.normalize() } else { facing };
        // 不按键：哪边的热气旺就往哪边靠。热气里布平摊着就托得住人，不用往前冲，直直往上升
        let rest = !steer && hot;
        let to = if rest && pull.length() > 0.1 { pull.normalize() } else { to };
        let near = (s.high / LOW).clamp(0.0, 1.0);
        let fast = if steer { CRUISE * (0.85 + 0.15 * near) * want.length().min(1.0).max(0.5) } else { DRIFT * (0.8 + 0.2 * near) };
        // 顶着大风时压快一点，不至于一直往后退
        let fast = fast + if steer { (-s.air.dot(to) - HEAD.0).clamp(0.0, HEAD.1) } else { 0.0 };
        let fast = if rest { fast.min(pull.length() * PULL) } else { fast };
        let now = ahead.length();
        // 快了就顺势往上带，把快劲换成高；慢了就低一低头，把高换成快
        let brim = SURGE.0.max(fast + 1.0);
        let swap = (now.min(brim) - fast) * TRADE + (now - brim).max(0.0) * SURGE.1;
        let climb = s.air.y + swap.clamp(-1.0, SURGE.2) - SINK * (0.6 + 0.4 * near);
        let flat = if now > 2.5 && !rest {
            // 拐弯是斜着身子兜过去，不是刹住再走，快劲不丢
            let dir = ahead / now;
            let off = (dir.z * to.x - dir.x * to.z).atan2(dir.dot(to));
            vec3(dir.z, 0.0, -dir.x) * (off * now / BRISK).clamp(-GRIP, GRIP) + dir * ((fast - now) / BRISK).clamp(-GRIP, GRIP) * (off.cos().max(0.0))
        } else {
            (s.air + to * fast - vel).with_y(0.0) / BRISK
        };
        // 掉得快、离地又近：剩下这点高度刹得住要多大劲，就使多大劲
        let stop = if go.y < -3.0 { go.y * go.y / (2.0 * (s.high - 1.0).max(0.3)) + 10.0 } else { 0.0 };
        let ask = (flat + Vec3::Y * ((climb - vel.y) / BRISK)).clamp_length_max(GRIP.max(stop));
        // 前沿对着来的风，歪多少、抬多高挑着来
        let yaw = if ahead.length() > 1.0 { (-go.x).atan2(-go.z) } else { (-to.x).atan2(-to.z) };
        let path = go.y.atan2(ahead.length().max(0.1));
        let lay = |attack: f32, bank: f32| Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-bank) * Quat::from_rotation_x(path + attack);
        let step = dt.max(1e-3);
        // 寻常不抬过头：布还兜着风的时候才拐得动。直直往下掉、要落地时才整面挡着风
        let most = if rest || go.y < -4.2 || s.high < 0.8 { 1.5 } else { 0.36 };
        // 掉得很快时一下子全张开会猛地一拽：先兜住一部分风，慢下来再全放开
        // 离地近了等不得慢慢来，要多大劲就放开多少
        let full = 0.66 * go.length_squared().max(1.0) * size.x * size.y / kg;
        let part_way = if go.y < -3.0 { (REEF / go.length()).powi(2).max(1.3 * stop / full).min(1.0) } else { 1.0 };
        let size = size * part_way.sqrt();
        let worth = |attack: f32, bank: f32| {
            let got = (Sim::ride_in(wind, size, lay(attack, bank), vel, kg, step).0 - vel) / step;
            (got - ask).length_squared()
        };
        let mut best = (f32::MAX, 0.1, 0.0);
        let look = |a: f32, b: f32, best: &mut (f32, f32, f32)| {
            let (a, b) = (a.clamp(0.0, most), b.clamp(-1.4, 1.4));
            let w = worth(a, b);
            if w < best.0 {
                *best = (w, a, b);
            }
        };
        for a in [0.02, 0.06, 0.11, 0.17, 0.24, 0.32, 0.45, 0.65, 0.95, 1.35] {
            for b in -5..=5 {
                look(a, b as f32 * 0.25, &mut best);
            }
        }
        let mut wide = vec2(0.04, 0.12);
        for _ in 0..4 {
            let (_, a, b) = best;
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                look(a + x * wide.x, b + y * wide.y, &mut best);
            }
            wide *= 0.5;
        }
        let (v, blow) = Sim::ride_in(wind, size, lay(best.1, best.2), vel, kg, step);
        s.blow = blow;
        // 画面上的架子慢半拍跟过去，不一抖一抖
        // 侧风一阵大一阵小，只差一点时身子就朝着要去的方向，不跟着晃
        let aim = (-to.x).atan2(-to.z);
        let off = wrap(yaw - aim);
        let swerve = if steer { ((off.abs() - 0.2) / 0.4).clamp(0.0, 1.0) } else { 1.0 };
        let yaw = if steer { aim + off * swerve } else { yaw };
        s.yaw += wrap(yaw - s.yaw) * (1.0 - (-dt * 9.0).exp());
        s.nose = swing(s.nose, (path + best.1).clamp(-0.5, 0.9), 3.0, dt);
        s.bank = swing(s.bank, best.2.clamp(-0.6, 0.6) * (0.3 + 0.7 * swerve), 4.0, dt);
        if dt > 0.0 {
            self.vel = v;
        }
        // 四周的隐形墙只有六十米高，飞得更高时到边上也停住
        let edge = sim.terrain().bound() - 1.5;
        for k in [0, 2] {
            if self.pos[k].abs() > edge && self.pos[k] * self.vel[k] > 0.0 {
                self.vel[k] = 0.0;
            }
        }
    }
}
/// 快飞出世界边上了，该往哪边飞才回得来
fn homing(sim: &Sim, p: Vec3, go: Vec3) -> Option<Vec3> {
    let bound = sim.terrain().bound();
    let rim = bound - RIM.min(bound * 0.3);
    let out = vec2(p.x, p.z) - vec2(p.x, p.z).clamp(Vec2::splat(-rim), Vec2::splat(rim));
    let go = vec2(go.x, go.z).normalize_or_zero();
    // 已经朝着里面了就还给人
    (out != Vec2::ZERO && go.dot(out.normalize()) > -0.5).then(|| vec3(-out.x, 0.0, -out.y).normalize())
}
/// 脚底往下最近的实地或水面，中心高度减去它就是离地多高
pub(super) fn floor(sim: &Sim, p: Vec3) -> f32 {
    sim.ground(p.x, p.z).max(sim.field.level(p.x, p.z).map_or(f32::MIN, |l| l.0)) + engine::world::legs::FEET
}

impl Player {
    /// 走完一帧，把飞得怎么样记下来
    pub(super) fn log_flight(&mut self, sim: &Sim, dt: f32) {
        let yaw = self.wing().filter(|s| s.open).map_or(self.yaw, |s| s.yaw);
        let high = self.pos.y - floor(sim, self.pos);
        let rise = self.wing().filter(|s| s.open).map_or(0.0, |s| s.air.y.max(0.0));
        let f = &mut self.flight;
        let spin = if dt > 0.0 { wrap(yaw - f.yaw) / dt } else { 0.0 };
        *f = Flight { since: f.since + dt, vel: self.vel, yaw, spin: f.spin + (spin - f.spin) * (1.0 - (-dt * 12.0).exp()), high, rise, breath: self.breath, open: f.open };
    }
}
impl super::Game {
    /// 张没张着布、飞得怎么样
    pub fn flight(&self) -> Flight {
        self.me.flight
    }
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
                // 背上的布只画出三成的倾斜：急转弯时整片竖起来，会从背后把人挡住
                None => (me.pos + Vec3::Y * 0.80, Sail { bank: s.bank * 0.3, ..s.clone() }.turn()),
            };
            let kg = KG + me.bag.kg() + me.held.as_ref().map_or(0.0, |h| self.sim.body_mass(h.part));
            hero::Sail {
                hold: [-1.0, 1.0].map(|k| at + turn * Vec3::X * k * 0.24),
                turn,
                air: s.blow.wind,
                lift: s.blow.force.y / (kg * 9.81),
                stall: 0.0,
                high: s.high,
            }
        };
        let to = me.wing().map(pose).or(self.line_pose());
        // 真的飞起来了，不是蹦了一下
        let soar = me.sail().is_some_and(|s| s.aloft > 2.5 && s.high > 3.0 || s.aloft > 6.0);
        self.me.hero.sail = to;
        if soar {
            self.sim.event("soar");
        }
    }
    /// 举着大布时画面上的几行：飞多高、风从哪来，要紧的提醒
    pub(super) fn sail_note(&self) -> Option<(String, Option<&'static str>)> {
        let s = self.me.wing()?;
        let w = self.sim.wind_at(self.me.pos + Vec3::Y * 2.0);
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
            return Some((from, None));
        }
        let warn = if homing(&self.sim, self.me.pos, self.me.vel - w).is_some() {
            Some("再往外什么都没有了，正往回飞")
        } else if self.me.breath < 0.2 {
            Some("快没力气了，找个地方落下")
        } else {
            None
        };
        let up = if self.me.vel.y > 0.5 { "　正往上升" } else { "" };
        Some((format!("离地 {:.0} 米{up}　{from}", s.high.max(0.0)), warn))
    }
    pub(super) fn sail_keys(&self) -> Option<&'static str> {
        let Some(s) = self.me.wing() else {
            // 往下掉着，背上又有布：告诉人怎么张开
            let me = &self.me;
            let fall = !me.grounded && !me.swim && !me.climb && me.held.is_none() && me.vel.y < -3.0 && me.breath > READY && self.sim.happened.contains(GLIDE);
            return fall.then_some("空格　张开滑翔布");
        };
        Some(if s.aloft > 0.0 {
            "W A S D 往哪边按就往哪边飞　空格或 E 收起"
        } else if !self.me.grounded {
            "空格　张开"
        } else {
            "跳起来再按一下空格张开，从高处走远一点　左键放下"
        })
    }
    /// 正举着能带人的大布：离地多少秒了，站在地上是 0
    pub fn flying(&self) -> Option<f32> {
        self.me.sail().map(|s| s.aloft)
    }
    /// 检查用：手里那面布现在怎么样
    pub fn fly_note(&self) -> String {
        self.me.wing().map_or(String::new(), |s| format!("{} 前沿 {:.2} 歪 {:.2} 迎角 {:.2} 风 {:.1} 力 {:.0} 体力 {:.2}", if s.open { "张开" } else { "收着" }, s.nose, s.bank, s.blow.attack, s.blow.wind.length(), s.blow.force.length(), self.me.breath))
    }
}
