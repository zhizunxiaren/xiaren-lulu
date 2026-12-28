//! 空气动力：风吹在每一面上推多大的劲。薄板迎着一点角度就有升力，角度太大气流贴不住就失速；
//! 成块的东西只有阻力。布也用这一套（soft/motion.rs）。水里归浮力管。
//! 力总是朝着相对风推，不会凭空给出能量。
use super::*;

/// 空气多重（公斤/立方米）
const RHO: f32 = 1.2;
/// 气流刚开始贴不住、完全脱开的迎角的正弦：17 度、28 度
const STALL: (f32, f32) = (0.292, 0.469);
/// 完全脱开、正对着风的平板的阻力系数；角度小的时候怎么降下来
const FLAT: f32 = 1.17;
const WAKE: (f32, f32) = (0.44, 0.56);
/// 风擦着面过去带着它走：两面合起来的摩擦系数
const SKIN: f32 = 0.02;
/// 绷紧的布前沿的吸力收得回几成
const TAUT: f32 = 0.8;
/// 布鼓起的弧多给的升力，占原先算的卷涡升力几成
const BOW: f32 = 0.3;
/// 成块的东西的阻力系数：方的、圆柱、球
const BLUNT: (f32, f32, f32) = (1.05, 0.8, 0.45);
/// 厚度占宽度几成以下算薄板，几成以上算块
const THIN: (f32, f32) = (0.15, 0.4);
/// 风力不到体重的这么多成就不算：石头、瓷片掉几米只差一点点，看不出来，省下每步都算
const FAINT: f32 = 0.25;
/// 推到它体重的几成，睡着的才叫醒
const STIR: f32 = 0.4;
/// 睡着的隔多少步看一次
const NAP: u64 = 30;
/// 吊在底下的人自己挡多大的风：阻力系数乘面积（平方米）
const MAN: f32 = 0.5;

fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 平板垂直于板面的力的系数。sin 是迎角的正弦，slim 是展弦比（横着风有多宽比顺着风有多长）。
/// 小角度时气流贴着板，升力和两侧卷上来的涡一起算（Polhamus）；失速后按脱开的平板算（Hoerner）
pub(crate) fn normal_force(sin: f32, slim: f32) -> f32 {
    let sin = sin.clamp(0.0, 1.0);
    let cos = (1.0 - sin * sin).sqrt();
    let held = std::f32::consts::TAU * slim / (2.0 + (4.0 + slim * slim).sqrt()) * sin * cos + std::f32::consts::PI * sin * sin;
    let torn = FLAT * sin / (WAKE.0 * sin + WAKE.1);
    held + (torn - held) * ease(STALL.0, STALL.1, sin)
}
/// 压力中心从正中往迎风那边挪几成弦长：贴着风时在前四分之一处，正对着风时在正中
pub(crate) fn ahead(sin: f32) -> f32 {
    0.25 * (1.0 - sin.clamp(0.0, 1.0))
}
/// 相对风速 v 的动压（帕）
pub(crate) fn pressure(v: Vec3) -> f32 {
    0.5 * RHO * v.length_squared()
}
/// 一小片面受的力（牛）：n 是法线，area 平方米，slim 是它所在的整块面的展弦比，skin 是擦着面带它走的系数
pub(crate) fn sail(v: Vec3, n: Vec3, area: f32, slim: f32, skin: f32) -> Vec3 {
    let s = v.length();
    if s < 1e-3 {
        return Vec3::ZERO;
    }
    let over = v.dot(n);
    let q = 0.5 * RHO * s * s * area;
    n * (over.signum() * q * normal_force(over.abs() / s, slim)) + (v - n * over) * (q * skin / s)
}
/// 绷紧的布被风吹得鼓起一点弧，前沿裹着圆杆，气流绕过去不断开：把板面往迎风那边拽，抵掉一部分阻力。
/// 理想的吸力扣掉诱导阻力，收回几成由 TAUT 定；合起来总还是阻力，不会凭空给出能量。失速后没有
pub(crate) fn suction(v: Vec3, n: Vec3, area: f32, slim: f32) -> Vec3 {
    let s = v.length();
    if s < 1e-3 {
        return Vec3::ZERO;
    }
    let over = v.dot(n);
    let sin = (over.abs() / s).min(1.0);
    let k = std::f32::consts::TAU * slim / (2.0 + (4.0 + slim * slim).sqrt());
    let held = TAUT * sin * sin * (1.0 - ease(STALL.0, STALL.1, sin)) * 0.5 * RHO * s * s * area;
    // 气流没有断开，两侧不卷涡：normal_force 里算进去的那一份留下 BOW 成算弧面多出来的升力，只横着风推，不往后拽
    let n = n * over.signum();
    (n * (n.dot(v)) - v).normalize_or_zero() * (held * (k - k * k / (std::f32::consts::PI * slim)).max(0.0))
        - (n * (1.0 - BOW) + v * (BOW * sin / s)) * (held * std::f32::consts::PI)
}
/// 展弦比：长宽各一半是 a、b 的一块面，风顺着面往 (x, y) 走
pub(crate) fn slim(a: f32, b: f32, x: f32, y: f32) -> f32 {
    let l = x.hypot(y);
    if l < 1e-4 { 1.0 } else { a * b / ((x / l * a).powi(2) + (y / l * b).powi(2)).max(1e-8) }
}

/// 风吹在一件东西上（整件刚体，连同系在它上面的布）
#[derive(Clone, Copy, Debug, Default)]
pub struct Blow {
    /// 合力（牛）和绕重心的转矩（牛米），不含重力
    pub force: Vec3,
    pub torque: Vec3,
    /// 主要的那块面朝着哪边的总面积（平方米）；撕破、烧掉的不算
    pub area: f32,
    /// 相对风：风减去它自己的速度（米/秒）
    pub wind: Vec3,
    /// 迎角（弧度）：0 是贴着风，π/2 是正对着风。各块面按大小平均
    pub attack: f32,
    /// 气流已经贴不住了
    pub stall: bool,
    /// 垂直于相对风、顺着相对风的力各多大（牛）
    pub lift: f32,
    pub drag: f32,
}
impl Blow {
    fn of(force: Vec3, torque: Vec3, area: f32, wind: Vec3, sin: f32) -> Blow {
        let to = wind.normalize_or_zero();
        let along = force.dot(to);
        Blow { force, torque, area, wind, attack: sin.clamp(0.0, 1.0).asin(), stall: sin > (STALL.0 + STALL.1) * 0.5, lift: (force - to * along).length(), drag: along }
    }
}
/// kg 公斤的一个质点在 wind 里走 dt 秒，返回新速度。push 说以某个速度动着时受多大力、力随速度变得多快
fn glide(mut v: Vec3, wind: Vec3, kg: f32, dt: f32, push: impl Fn(Vec3) -> (Vec3, f32)) -> Vec3 {
    let kg = kg.max(1.0);
    let pull = |v: Vec3, f: Vec3| {
        let r = wind - v;
        Vec3::Y * -9.81 + (f + r * (0.5 * RHO * MAN * r.length())) / kg
    };
    let n = (push(v).1 * dt / kg * 4.0).ceil().clamp(1.0, 16.0);
    let dt = dt / n;
    for _ in 0..n as usize {
        // 按走到半路的速度算力，绕着弯也不会越走越快
        let half = v + pull(v, push(v).0) * (dt * 0.5);
        v += pull(half, push(half).0) * dt;
    }
    v
}
/// 作用在一处的力
pub(crate) struct Push {
    pub at: Vec3,
    pub f: Vec3,
    /// 多大一块、和风夹的角的正弦
    pub area: f32,
    pub sin: f32,
}
/// 几处的力加起来
struct Sum {
    force: Vec3,
    torque: Vec3,
    /// 速度每变每秒一米，力大约变多少（牛秒/米）
    stiff: f32,
    /// 转起来以后空气拦着它的劲（牛米秒）
    spin: f32,
    area: f32,
    sin: f32,
}
/// 这个刚体现在在哪、怎么动。也可以是假设的
#[derive(Clone, Copy)]
struct Motion {
    pose: Pose,
    com: Vec3,
    vel: Vec3,
    spin: Vec3,
}
impl Motion {
    fn at(&self, p: Vec3) -> Vec3 {
        self.vel + self.spin.cross(p - self.com)
    }
}
impl Sim {
    /// 部件 i 摆成 w、以 vel 动着，在 wind 里受的力
    fn blown(&self, i: usize, w: Pose, wind: Vec3, vel: Vec3) -> Push {
        let p = &self.parts[i];
        let he = geom::half_extents(&p.geo, p.size * p.scale).max(Vec3::splat(1e-3));
        let v = wind - vel;
        let l = w.rotation.inverse() * v;
        let s = v.length().max(1e-4);
        // 外接盒里实际占了几成
        let full = 8.0 * geom::half_extents(&p.geo, p.size).max(Vec3::splat(1e-3)).element_product();
        let fill = (p.vol / full).clamp(0.05, 1.0);
        let a = he.min_position();
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let thin = 1.0 - ease(THIN.0, THIN.1, he[a] / he[b].min(he[c]));
        let dry = 1.0 - p.float.clamp(0.0, 1.0);
        let (mut f, mut off, mut area, mut sin) = (Vec3::ZERO, Vec3::ZERO, 0.0, 1.0);
        if thin < 1.0 {
            // 块：迎着风的影子有多大
            let shade = 4.0 * (l.x.abs() * he.y * he.z + l.y.abs() * he.x * he.z + l.z.abs() * he.x * he.y) / s * fill.powf(0.667);
            let cd = match p.geo {
                Geo::Sph => BLUNT.2,
                Geo::Cyl(_) => BLUNT.1,
                _ => BLUNT.0,
            };
            f += v / s * (pressure(v) * cd * shade * (1.0 - thin));
            area += shade * (1.0 - thin);
        }
        if thin > 0.0 {
            let wide = 4.0 * he[b] * he[c] * fill;
            sin = l[a].abs() / s;
            let flat = vec2(l[b], l[c]);
            f += sail(v, w.rotation * Vec3::AXES[a], wide * thin, slim(he[b], he[c], flat.x, flat.y), SKIN);
            if let Some(d) = flat.try_normalize() {
                let chord = 2.0 * vec2(d.x * he[b], d.y * he[c]).length();
                off = w.rotation * (Vec3::AXES[b] * d.x + Vec3::AXES[c] * d.y) * (-chord * ahead(sin) * thin);
            }
            area += wide * thin;
        }
        Push { at: w.translation + off, f: f * dry, area: area * dry, sin }
    }
    /// 刚体 h 连同系在它上面的布受的力，绕 m 的重心合起来
    fn blowing(&self, h: RigidBodyHandle, m: Motion, wind: Vec3) -> Sum {
        let mut s = Sum { force: Vec3::ZERO, torque: Vec3::ZERO, stiff: 0.0, spin: 0.0, area: 0.0, sin: 0.0 };
        let add = |s: &mut Sum, x: Push, v: Vec3| {
            s.force += x.f;
            s.torque += (x.at - m.com).cross(x.f);
            s.stiff += RHO * v.length() * x.area * 2.0;
            s.area += x.area;
            s.sin += x.area * x.sin;
        };
        let Some(b) = self.bodies.get(&h) else { return s };
        // 倒下的树另有枝叶兜风的阻尼，不算两遍
        let shaggy = self.phys.bodies.get(h).is_some_and(|b| b.linear_damping() > 0.0);
        let (mut lo, mut hi, mut shade) = (Vec3::MAX, Vec3::MIN, 0.0);
        let to = (wind - m.vel).normalize_or_zero();
        for i in &b.parts {
            let p = &self.parts[*i];
            let mat = self.pg.lib.get(p.mat);
            // 一堆粉、装在锅里的东西吹不起来
            if mat.phase != Phase::Solid || shaggy && mat.soft {
                continue;
            }
            let w = m.pose * p.local;
            let v = m.at(w.translation);
            let x = self.blown(*i, w, wind, v);
            let he = geom::half_extents(&p.geo, p.size * p.scale);
            // 自己转着，两头扫过空气也有阻力
            s.spin += RHO * ((wind - v).length() + m.spin.length() * he.length()) * x.area * he.length_squared() * 0.5;
            let (a, z) = aabb(w.translation, w.rotation, he);
            let e = (z - a).max(Vec3::splat(1e-3));
            (lo, hi, shade) = (lo.min(a), hi.max(z), shade + shadow(e, to));
            add(&mut s, x, wind - v);
        }
        // 箱子是几块板拼的，前面的挡着后面的：几块加起来不会比整件的影子还大
        if b.parts.len() > 1 && shade > 0.0 {
            let k = (shadow((hi - lo).max(Vec3::ZERO), to) / shade).min(1.0);
            (s.force, s.torque, s.stiff, s.spin, s.area, s.sin) = (s.force * k, s.torque * k, s.stiff * k, s.spin * k, s.area * k, s.sin * k);
        }
        for (c, x) in self.softs.iter().filter(|c| c.w > 1).flat_map(|c| self.canvas(c, h, m.pose, wind, &|p| m.at(p)).into_iter().map(move |x| (c, x))) {
            let v = wind - m.at(x.at);
            s.spin += RHO * v.length() * x.area * ((x.at - m.com).length_squared() + c.du * c.dv) * 0.5;
            add(&mut s, x, v);
        }
        s
    }
    /// 停在 p 的这件东西迎着多大的风，自己身上的部件不算挡风
    fn wind_on_body(&self, p: Vec3, h: RigidBodyHandle) -> Vec3 {
        self.wind_past(p, self.bodies.get(&h).map_or(0.0, |b| b.size * 0.8), &|b| b == h)
    }
    fn motion(&self, h: RigidBodyHandle) -> Option<Motion> {
        let b = self.phys.bodies.get(h)?;
        Some(Motion { pose: *b.position(), com: b.center_of_mass(), vel: b.linvel(), spin: b.angvel() })
    }
    /// 一件东西身上的绳和布共多重（公斤），湿的更重。几处分着系的，各摊一份
    fn rigging(&self, h: RigidBodyHandle) -> (f32, Vec3) {
        let all = self.softs.iter().filter(|c| c.w > 1).filter_map(|c| Some((self.canvas_share(c, h)?, c)));
        all.fold((0.0, Vec3::ZERO), |s, (k, c)| {
            let kg = c.weight(&self.pg.lib) * k;
            (s.0 + kg, s.1 + (c.lo + c.hi) * 0.5 * kg)
        })
    }
    /// 风这会儿推着部件 part 所在的整件东西多大劲，按它现在的姿态和速度算
    pub fn aero(&self, part: usize) -> Blow {
        let Some(m) = self.motion(self.parts[part].body) else { return Blow::default() };
        self.tally(self.parts[part].body, m, self.wind_on_body(m.com, self.parts[part].body))
    }
    /// 同上，但当它朝着 turn、以 vel 平着动
    pub fn aero_as(&self, part: usize, turn: Quat, vel: Vec3) -> Blow {
        let h = self.parts[part].body;
        let Some(m) = self.posed(h, turn, vel) else { return Blow::default() };
        self.tally(h, m, self.wind_on_body(m.com, h))
    }
    fn posed(&self, h: RigidBodyHandle, turn: Quat, vel: Vec3) -> Option<Motion> {
        let m = self.motion(h)?;
        // 绕重心转过去
        let arm = m.pose.inverse_transform_point(m.com);
        Some(Motion { pose: Pose::from_parts(m.com - turn * arm, turn), vel, spin: Vec3::ZERO, ..m })
    }
    fn tally(&self, h: RigidBodyHandle, m: Motion, wind: Vec3) -> Blow {
        let s = self.blowing(h, m, wind);
        Blow::of(s.force, s.torque, s.area, wind - m.vel, s.sin / s.area.max(1e-6))
    }
    /// 一个人（kg 公斤，连背包）拿着、吊着 part 那件东西，连成一个质点走 dt 秒：重力和风力一起算，返回新的速度。
    /// turn 是那件东西的朝向，vel 是人的速度。脚下的支撑、墙的阻挡由调用者管。
    /// 风给多少就得多少，能量不会凭空多出来
    pub fn ride(&self, part: usize, turn: Quat, vel: Vec3, kg: f32, dt: f32) -> (Vec3, Blow) {
        let h = self.parts[part].body;
        let Some(m) = self.posed(h, turn, vel) else { return (vel - Vec3::Y * 9.81 * dt, Blow::default()) };
        let wind = self.wind_on_body(m.com, h);
        let all = kg + self.body_mass(part) + self.rigging(h).0;
        let v = glide(vel, wind, all, dt, |v| {
            let s = self.blowing(h, Motion { vel: v, ..m }, wind);
            (s.force, s.stiff)
        });
        (v, self.tally(h, m, wind))
    }
    /// 同上，但拿的不是世界里的部件，是 at 处一块平布：size 是翼展和前后多宽（米），
    /// turn 是布的朝向（x 右、y 上、负 z 朝前），布自己的重量算在 kg 里
    pub fn ride_sheet(&self, at: Vec3, size: Vec2, turn: Quat, vel: Vec3, kg: f32, dt: f32) -> (Vec3, Blow) {
        Sim::ride_in(self.wind_at(at), size, turn, vel, kg, dt)
    }
    /// at 处的风，part 那件东西自己不算挡风
    pub fn wind_round(&self, part: usize, at: Vec3) -> Vec3 {
        let h = self.parts[part].body;
        self.wind_past(at, self.bodies.get(&h).map_or(0.0, |b| b.size * 0.8), &|b| b == h)
    }
    /// 同 `ride_sheet`，风已经量好了：一帧里要拿几十种摆法比一比的，不用每次重新量
    pub fn ride_in(wind: Vec3, size: Vec2, turn: Quat, vel: Vec3, kg: f32, dt: f32) -> (Vec3, Blow) {
        let (n, area) = (turn * Vec3::Y, size.x * size.y);
        let on = |v: Vec3| {
            let r = turn.inverse() * v;
            let k = slim(size.x, size.y, r.x, r.z);
            sail(v, n, area, k, SKIN) + suction(v, n, area, k)
        };
        let v = glide(vel, wind, kg, dt, |v| (on(wind - v), RHO * (wind - v).length() * area * 2.0));
        let r = wind - vel;
        let l = turn.inverse() * r;
        let sin = l.y.abs() / r.length().max(1e-4);
        let flat = vec2(l.x, l.z).normalize_or_zero();
        let arm = turn * vec3(flat.x, 0.0, flat.y) * -(ahead(sin) * (flat * size).length());
        let f = on(r);
        (v, Blow::of(f, arm.cross(f), area, r, sin))
    }
    /// 吊在绳头上的人自己也兜风
    pub(super) fn hanger_drag(&mut self) {
        let Some((p, v, kg)) = self.hanger.and_then(|h| self.phys.bodies.get(h.0)).map(|b| (b.translation(), b.linvel(), b.mass())) else { return };
        let r = self.wind_past(p, 0.4, &|_| false) - v;
        let push = r * (0.5 * RHO * MAN * r.length() * DT);
        // 一步最多追上风
        let push = push.clamp_length_max(r.length() * kg);
        self.phys.bodies[self.hanger.unwrap().0].apply_impulse(push, true);
        if let Some(h) = &mut self.hanger {
            h.2 = v + push / kg + self.phys.gravity * DT;
        }
    }
    /// 每步在物理之前走一次：把风力加到能动的东西上
    pub(super) fn aerodynamics(&mut self) {
        self.heat_watch();
        // 系在能动的东西上的布，把刚体找出来；多半一块也没有
        let mut rigged: Vec<RigidBodyHandle> = vec![];
        for p in self.softs.iter().filter(|s| s.w > 1).flat_map(|s| &s.pins).filter_map(|p| p.part) {
            let h = self.parts[p].body;
            if !rigged.contains(&h) && self.bodies.get(&h).is_some_and(|b| !b.fixed) {
                rigged.push(h);
            }
        }
        let mut todo = vec![];
        for (h, b) in &self.bodies {
            if b.fixed || Some(*h) == self.held {
                continue;
            }
            let Some(rb) = self.phys.bodies.get(*h).filter(|b| b.is_enabled()) else { continue };
            let asleep = rb.is_sleeping();
            if asleep && (self.ticks + b.parts[0] as u64) % NAP != 0 {
                continue;
            }
            let (c, own) = (rb.center_of_mass(), rb.linvel().length() + rb.angvel().length() * b.size);
            let sail = if rigged.contains(h) { 1e3 } else { 0.0 };
            let wide = sail + b.parts.iter().map(|i| self.parts[*i].area * self.parts[*i].scale.powi(2)).sum::<f32>() * 0.5;
            // 石头、木箱在微风里根本吹不动，先筛掉，不必看地形和遮挡
            let most = |v: f32| 0.5 * RHO * v * v * wide * 1.5;
            let floor = rb.mass() * 9.81 * if asleep { STIR } else { FAINT };
            if most(own + self.breath(c)) > floor {
                todo.push((*h, floor, asleep));
            }
        }
        for (h, floor, asleep) in todo {
            let Some(m) = self.motion(h) else { continue };
            let wind = self.wind_on_body(m.com, h);
            let s = self.blowing(h, m, wind);
            let (kg, mid) = self.rigging(h);
            if s.force.length() < floor && kg == 0.0 || asleep && s.force.length() < floor {
                continue;
            }
            let line = self.tether(h);
            let rb = &mut self.phys.bodies[h];
            // 很轻的东西一步只追到和风一样快，不会来回抖；力臂让它转起来，实际挪得更动
            let ease = |kg: f32| (kg / (s.stiff * DT * 1.75).max(1e-6)).min(1.0);
            // 被绷紧的绳子拴着，往外的那份力推不动它，全由绳子接着，有多大给多大
            let held = line.map_or(0.0, |l| l.0.dot(-s.force.normalize_or_zero()).max(0.0).powi(2));
            let ease = ease(rb.mass()) * (1.0 - held) + ease(rb.mass() + line.map_or(0.0, |l| l.1)) * held;
            rb.apply_impulse(s.force * (DT * ease) - Vec3::Y * (kg * 9.81 * DT), true);
            let inertia = rb.mass_properties().local_mprops.principal_inertia().min_element().max(1e-6);
            let droop = if kg > 0.0 { (mid / kg - m.com).cross(Vec3::Y * (-kg * 9.81)) } else { Vec3::ZERO };
            let brake = s.spin / (1.0 + s.spin * DT / inertia);
            rb.apply_torque_impulse((s.torque * ease + droop - m.spin * brake) * DT, true);
        }
    }
}
/// 外接盒 e 朝 to 那边投下的影子多大
fn shadow(e: Vec3, to: Vec3) -> f32 {
    e.x * e.y * to.z.abs() + e.y * e.z * to.x.abs() + e.z * e.x * to.y.abs()
}
