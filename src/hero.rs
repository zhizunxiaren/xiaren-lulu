//! 玩家角色：身体由基本体拼成，动作全部按速度、瞄准方向和手里的东西实时算出。
use engine::base::math::*;
use engine::view::render::Extra;

pub mod gait;
use gait::{Gait, Move};

const TAU: f32 = std::f32::consts::TAU;
/// 长相和衣着
#[derive(Clone)]
pub struct Look {
    pub hair: [f32; 3],
    pub coat: [f32; 3],
    pub trouser: [f32; 3],
    pub scarf: Option<[f32; 3]>,
    pub pack: bool,
    /// none straw cap band
    pub hat: String,
    pub size: f32,
}
impl Look {
    pub fn hero() -> Look {
        Look { hair: HAIR, coat: COAT, trouser: TROUSER, scarf: Some(SCARF), pack: true, hat: "none".into(), size: 1.0 }
    }
    /// 从内容里的人物定义读取
    pub fn of(d: &engine::content::lang::Def) -> Look {
        let c = |k: &str, o: [f32; 3]| d.nums(k).map_or(o, |v| v.to_array());
        let coat = c("coat", COAT);
        Look {
            hair: c("hair", HAIR),
            coat,
            trouser: [coat[0] * 0.35 + 0.16, coat[1] * 0.35 + 0.14, coat[2] * 0.35 + 0.12],
            scarf: None,
            pack: false,
            hat: d.str("hat").into(),
            size: d.num("size", 1.0),
        }
    }
}
const SKIN: [f32; 3] = [0.80, 0.60, 0.46];
const HAIR: [f32; 3] = [0.22, 0.14, 0.10];
const COAT: [f32; 3] = [0.16, 0.38, 0.42];
const TROUSER: [f32; 3] = [0.34, 0.28, 0.22];
const LEATHER: [f32; 3] = [0.33, 0.20, 0.12];
const SCARF: [f32; 3] = [0.78, 0.26, 0.16];

/// 本帧的动作依据
pub struct Act {
    /// 脚底位置
    pub feet: Vec3,
    pub vel: Vec3,
    pub grounded: bool,
    pub swim: bool,
    pub look_yaw: f32,
    pub pitch: f32,
    pub tool: usize,
    /// 正在使用工具
    pub using: bool,
    /// 挥锤进度 0..1
    pub swing: f32,
    /// 手里物体的位置
    pub held: Option<Vec3>,
    /// 手抓着的那一块：中心、朝向、半长。手会贴到它离身体最近的表面
    pub grip: Option<(Vec3, Quat, Vec3)>,
    /// 手里的东西有多重（千克）
    pub load: f32,
    /// 工具瞄准点
    pub target: Vec3,
    /// 张着滑翔布、贴着石壁攀爬
    pub glide: bool,
    pub climb: bool,
}
/// 动作里值得出声、扬尘的瞬间
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beat {
    /// 一只脚踩实了。0 是左脚
    Step { foot: usize, speed: f32 },
    /// 落地时的下落速度
    Land { fall: f32 },
    /// 蹬地起跳
    Jump,
    /// 急停时鞋底搓地
    Skid,
    /// 锤子抡下来
    Swing,
    /// 把东西搬起来，重的更费力
    Lift { load: f32 },
    /// 扔出去
    Toss { load: f32 },
}
/// 有质量的弹簧：追目标时会冲过头再回来
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}
impl Spring {
    /// w 越大越快；z 小于 1 会冲过头
    fn go(&mut self, to: f32, w: f32, z: f32, dt: f32) {
        let n = (dt * 240.0).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.v += ((to - self.x) * w * w - self.v * 2.0 * z * w) * h;
            self.x += self.v * h;
        }
    }
}
pub struct Hero {
    pub look: Look,
    pub yaw: f32,
    pub gait: Gait,
    pub tip: Vec3,
    /// 这一帧发生的动作瞬间，播完声音后清空
    pub beats: Vec<Beat>,
    /// 四条腿的步态相位
    phase: f32,
    speed: f32,
    air: f32,
    aim: f32,
    aim_hold: f32,
    carry: f32,
    swim: f32,
    /// 转身的角速度
    spin: f32,
    /// 胯相对身体朝向的偏转：横着走时腿朝着去的方向
    hips: f32,
    /// 前后、左右倾
    pitch: Spring,
    roll: Spring,
    /// 身子的惯性：起步落在后面，急停冲到前面
    drift: [Spring; 2],
    /// 胯往下沉
    drop: Spring,
    /// 出手的后坐力
    kick: Spring,
    turn: f32,
    fall: f32,
    /// 腿不够长时胯降低多少
    sink: f32,
    time: f32,
    last: Vec3,
    accel: Vec3,
    skid: f32,
    /// 从抡锤开始算起，和 Act::swing 同一把尺子，收势时会超过 1
    blow: f32,
    swing: f32,
    using: bool,
    /// 抡锤和扔东西之前右手在哪（视线坐标）
    grip: (Vec3, Vec3),
    from: (Vec3, Vec3),
    /// 扔出去多久了
    toss: f32,
    load: f32,
    /// 手刚抓住东西，还没搬起来
    heave: f32,
    brace: f32,
}
fn ease(a: &mut f32, b: f32, k: f32, dt: f32) {
    *a += (b - *a) * (1.0 - (-k * dt).exp());
}
fn wrap(a: f32) -> f32 {
    (a + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0
}
/// 两段肢体的关节位置
fn joint(a: Vec3, b: &mut Vec3, l1: f32, l2: f32, pole: Vec3) -> Vec3 {
    let mut d = *b - a;
    let l = d.length().clamp(0.05, (l1 + l2) * 0.999);
    d = d.normalize_or(-Vec3::Y);
    *b = a + d * l;
    let x = (l1 * l1 - l2 * l2 + l * l) / (2.0 * l);
    let h = (l1 * l1 - x * x).max(0.0).sqrt();
    a + d * x + (pole - d * pole.dot(d)).normalize_or(Vec3::Z) * h
}
struct Body {
    out: Vec<Extra>,
}
impl Body {
    fn put(&mut self, kind: usize, pos: Vec3, rot: Quat, size: Vec3, color: [f32; 3], look: u32, taper: f32) {
        self.out.push(Extra { kind, pos, rot, size, color, look, glow: 0.0, t: 20.0, taper });
    }
    /// 海上的帆船，长约 11 米；at 在水线上，船头朝 -z
    fn ship(&mut self, at: Vec3, q: Quat) {
        let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
        let (hull, deck, sail) = ([0.24, 0.15, 0.10], [0.46, 0.32, 0.20], [0.80, 0.76, 0.66]);
        self.put(0, w(0.0, 0.55, 0.6), q, vec3(1.45, 0.85, 3.9), hull, 0, 1.0);
        for s in [-1.0f32, 1.0] {
            // 船头收拢的两块侧板
            self.put(0, w(s * 0.72, 0.62, -4.2), q * Quat::from_rotation_y(-s * 0.48), vec3(0.16, 0.92, 1.6), hull, 0, 1.0);
        }
        self.put(0, w(0.0, 0.5, -3.7), q, vec3(0.8, 0.8, 0.9), hull, 0, 1.0);
        self.put(0, w(0.0, 1.42, 0.4), q, vec3(1.35, 0.05, 3.9), deck, 0, 1.0);
        self.put(0, w(0.0, 2.1, 3.3), q, vec3(1.1, 0.75, 1.0), deck, 0, 1.0);
        self.limb(w(0.0, 1.3, -0.6), w(0.0, 8.6, -0.6), 0.11, 0.07, hull, 0);
        self.limb(w(-2.0, 7.4, -0.6), w(2.0, 7.4, -0.6), 0.06, 0.06, hull, 0);
        self.put(0, w(0.0, 5.2, -0.75), q * Quat::from_rotation_x(0.10), vec3(1.8, 2.1, 0.05), sail, 0, 1.0);
        // 船头的人
        self.limb(w(0.0, 1.5, -3.6), w(0.0, 2.4, -3.6), 0.17, 0.15, [0.20, 0.34, 0.42], 0);
        self.ball(w(0.0, 2.72, -3.6), 0.15, [0.80, 0.60, 0.46], 0);
    }
    fn ball(&mut self, p: Vec3, r: f32, c: [f32; 3], look: u32) {
        self.put(2, p, Quat::IDENTITY, Vec3::splat(r), c, look, 3.0);
    }
    /// 从 a 到 b 的一段肢体，粗细从 ra 到 rb
    fn limb(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, c: [f32; 3], look: u32) {
        let d = b - a;
        let q = Quat::from_rotation_arc(Vec3::Y, d.normalize_or(Vec3::Y));
        self.put(1, (a + b) / 2.0, q, vec3(ra, d.length() / 2.0, ra), c, look, rb / ra);
        self.ball(a, ra, c, look);
        self.ball(b, rb, c, look);
    }
}

impl Hero {
    pub fn new() -> Hero {
        let s = Spring::default();
        Hero {
            look: Look::hero(),
            yaw: 0.0,
            gait: Gait::new(),
            tip: Vec3::ZERO,
            beats: vec![],
            phase: 0.0,
            speed: 0.0,
            air: 0.0,
            aim: 0.0,
            aim_hold: 0.0,
            carry: 0.0,
            swim: 0.0,
            spin: 0.0,
            hips: 0.0,
            pitch: s,
            roll: s,
            drift: [s; 2],
            drop: s,
            kick: s,
            turn: 0.0,
            fall: 0.0,
            sink: 0.0,
            time: 0.0,
            last: Vec3::ZERO,
            accel: Vec3::ZERO,
            skid: 0.0,
            blow: 9.0,
            swing: 1.0,
            using: false,
            grip: arc(9.0),
            from: arc(9.0),
            toss: 9.0,
            load: 0.0,
            heave: 9.0,
            brace: 0.0,
        }
    }
    /// 已经转过身、举起工具，可以开始喷了
    pub fn ready(&self, look_yaw: f32) -> bool {
        self.aim > 0.55 && wrap(look_yaw - self.yaw).abs() < 0.6
    }
    /// 把手里的东西扔出去的那一刻
    pub fn throw(&mut self) {
        self.toss = 0.0;
        self.pitch.v -= 2.6;
        self.beats.push(Beat::Toss { load: self.load });
    }
    /// 膝盖正弯下去多少（米），镜头跟着沉一点
    pub fn dip(&self) -> f32 {
        self.drop.x.clamp(-0.05, 0.4)
    }
    pub fn update(&mut self, a: &Act, dt: f32) {
        self.time += dt;
        let flat = vec3(a.vel.x, 0.0, a.vel.z);
        let v = flat.length();
        ease(&mut self.speed, v, 14.0, dt);
        let acc = ((flat - self.last) / dt.max(1e-3)).clamp_length_max(60.0);
        self.accel += (acc - self.accel) * (1.0 - (-14.0 * dt).exp());
        self.aim_hold = if a.using { 0.7 } else { self.aim_hold - dt };
        let aiming = self.aim_hold > 0.0;
        ease(&mut self.aim, aiming as u32 as f32, 16.0, dt);
        let holds = a.held.is_some();
        ease(&mut self.carry, holds as u32 as f32, 12.0, dt);
        if holds && self.load == 0.0 {
            self.heave = 0.0;
            self.beats.push(Beat::Lift { load: a.load });
        }
        self.heave += dt;
        self.load = if holds { a.load.max(0.1) } else { 0.0 };
        let heavy = (self.load / 70.0).min(1.0).sqrt() * self.carry;
        ease(&mut self.swim, a.swim as u32 as f32, 6.0, dt);
        let was = self.air;
        ease(&mut self.air, (!a.grounded && !a.swim) as u32 as f32, 13.0, dt);
        if a.grounded && was > 0.3 && self.fall < -2.0 {
            // 落地：身子带着下落的速度往下压，膝盖把它接住
            self.drop.v = self.drop.v.max(-self.fall * 0.95);
            self.pitch.v -= (-self.fall * 0.14).min(1.6);
            self.beats.push(Beat::Land { fall: -self.fall });
        }
        if !a.grounded && self.fall == 0.0 && a.vel.y > 3.0 && !a.swim {
            // 起跳：腿猛地伸直
            self.drop.v = -1.3;
            self.beats.push(Beat::Jump);
        }
        self.fall = if a.grounded || a.swim || a.climb { 0.0 } else { a.vel.y };

        // 用工具时面向准星，拿东西时面向东西，否则面向移动方向
        let to = a.held.map(|h| h - a.feet).filter(|d| vec2(d.x, d.z).length() > 0.5);
        let want = if let (Some(d), false) = (to, aiming) {
            // 东西在身子侧后方时先跟着视线转
            let w = (-d.x).atan2(-d.z);
            Some(a.look_yaw + wrap(w - a.look_yaw).clamp(-0.6, 0.6))
        } else if aiming || holds {
            Some(a.look_yaw)
        } else if v > 0.4 {
            Some((-flat.x).atan2(-flat.z))
        } else {
            None
        };
        let n = (dt * 240.0).ceil().max(1.0);
        for _ in 0..n as usize {
            let h = dt / n;
            let (w, z) = (14.0 - 3.0 * heavy, 0.9);
            match want {
                // 瞄准时立刻转过去，出手快慢是玩法的一部分，不能被动作拖慢
                Some(t) if aiming => self.spin = wrap(t - self.yaw) * 20.0,
                Some(t) => self.spin += (wrap(t - self.yaw) * w * w - self.spin * 2.0 * z * w) * h,
                None => self.spin *= 1.0 - 16.0 * h,
            }
            self.yaw = wrap(self.yaw + self.spin * h);
        }
        ease(&mut self.turn, self.spin.clamp(-8.0, 8.0), 14.0, dt);
        // 横着走时胯和腿朝着去的方向，上身仍对着目标；倒退时不转
        let mut off = if v > 0.5 && a.grounded { wrap((-flat.x).atan2(-flat.z) - self.yaw) } else { 0.0 };
        if off.abs() > 1.85 {
            off -= off.signum() * TAU / 2.0;
        }
        ease(&mut self.hips, (off * 0.62).clamp(-1.0, 1.0), 11.0, dt);

        // ── 重心 ──
        let inv = Quat::from_rotation_y(-self.yaw);
        let loc = inv * self.accel;
        let going = inv * flat;
        let lean = loc.z * 0.0085 + going.z * 0.034 - self.kick.x * 0.5 + heavy * 0.10;
        self.pitch.go(lean.clamp(-0.36, 0.30), 13.0, 0.55, dt);
        let bank = self.spin.clamp(-7.0, 7.0) * self.speed * 0.010 - loc.x * 0.0065 - going.x * 0.012;
        self.roll.go(bank.clamp(-0.26, 0.26), 12.0, 0.6, dt);
        // 胶囊体说停就停，身子还要往前冲一点再回来
        for (s, k) in self.drift.iter_mut().zip([loc.x, loc.z]) {
            s.go((-k * 0.0026).clamp(-0.085, 0.085) * a.grounded as u32 as f32, 13.0, 0.6, dt);
        }
        let brake = if v > 0.1 { (-self.accel.dot(flat) / v).max(0.0) } else { self.accel.length() };
        let mut low = (brake * 0.0032).min(0.09) + heavy * 0.05 + 0.035 * self.aim;
        if let Some(h) = a.held {
            // 东西在低处就弯下去够
            let bend = (a.feet.y + 0.75 - h.y).clamp(0.0, 0.5) * (1.0 - (self.heave - 0.25).clamp(0.0, 0.5) * 1.4);
            low += bend * 0.55;
        }
        if (0.0..1.3).contains(&self.blow) {
            low += body(self.blow).2;
        }
        self.drop.go(low * a.grounded as u32 as f32, 15.0, 0.62, dt);
        self.skid -= dt;
        if a.grounded && self.skid < 0.0 && brake > 17.0 && self.last.length() > 3.0 && self.speed > 3.2 {
            self.skid = 0.6;
            self.beats.push(Beat::Skid);
        }
        self.last = flat;

        // ── 手上的动作 ──
        if a.swing < self.swing - 0.2 {
            self.blow = 0.0;
            self.from = self.grip;
        }
        let old = self.blow;
        self.blow += dt * 2.6;
        if old < 0.28 && self.blow >= 0.28 {
            self.beats.push(Beat::Swing);
        }
        self.swing = a.swing;
        self.toss += dt;
        if a.using && !self.using && (2..=5).contains(&a.tool) {
            self.kick.v += if a.tool == 5 { 3.2 } else { 1.4 };
        }
        self.using = a.using;
        let push = if a.using && (2..=4).contains(&a.tool) { 0.05 } else { 0.0 };
        self.kick.go(push, 17.0, 0.5, dt);
        let brace = (self.aim > 0.3 && a.tool > 0 && !holds) as u32 as f32 * (1.0 - v / 1.2).max(0.0);
        ease(&mut self.brace, brace, 14.0, dt);

        let m = Move {
            feet: a.feet,
            vel: a.vel,
            ground: a.grounded,
            swim: a.swim,
            climb: a.climb,
            glide: a.glide,
            yaw: self.yaw + self.hips,
            size: self.look.size,
            brace: self.brace,
            load: heavy,
        };
        self.gait.update(&m, dt, &mut self.beats);
    }
    /// 拼出身体。first 为第一人称：不画头和躯干上半部
    pub fn build(&mut self, a: &Act, ground: impl Fn(f32, f32) -> f32, first: bool) -> Vec<Extra> {
        let mut b = Body { out: vec![] };
        let me = self.look.clone();
        let (hair, coat, trouser) = (me.hair, me.coat, me.trouser);
        let base = Quat::from_rotation_y(self.yaw);
        // 第一人称时身体略后移，低头能看见自己
        let feet = a.feet + if first { base * vec3(0.0, 0.0, 0.13) } else { Vec3::ZERO };
        let sp = self.speed;
        let go = (sp / 1.2).min(1.0) * (1.0 - self.air) * (1.0 - self.swim);
        let run = ((sp - 2.4) / 3.0).clamp(0.0, 1.0);
        let still = (1.0 - go) * (1.0 - self.swim);
        let breath = (self.time * 1.9).sin();
        let (g, duty) = (&self.gait, self.gait.duty);
        // 走路时踩实那一刻胯最低，跑起来是腿撑到一半时最低
        let mid = (g.phase - duty * 0.5) * 2.0 * TAU;
        let bounce = mid.cos() * mix(0.016, -0.030, run) * go;
        let hold = 1.0 - 0.7 * first as u32 as f32;
        // 站着时重心慢慢在两脚之间换
        let shift = (self.time * 0.55).sin() * 0.016 * still * (1.0 - self.aim);
        let sway = shift + ((g.phase - duty * 0.5) * TAU).cos() * 0.026 * go * (1.0 - 0.4 * run);
        let mut hip_y = 0.900 - 0.035 * go - 0.02 * run - self.drop.x.clamp(-0.05, 0.40) + bounce + breath * 0.002 - 0.02 * self.air;
        let w = |l: Vec3| feet + base * l;
        let swung = if self.blow < 1.6 && a.tool == 1 { body(self.blow) } else { (0.0, 0.0, 0.0) };
        let (hx, hz) = (sway + self.drift[0].x * hold, (self.drift[1].x + self.drop.x.max(0.0) * 0.30) * hold);
        let pelvis = base * Quat::from_rotation_y(self.hips * 0.75);

        // ── 腿 ──
        const LEG: f32 = 0.41;
        // 身体站在地形上，还是站在什么东西上面
        let land = (a.feet.y - ground(a.feet.x, a.feet.z)).abs() < 0.16;
        let soles = self.gait.feet.map(|f| {
            // 踩着地形时严丝合缝，踩着东西时用着地时量到的高度
            let h = ground(f.at.x, f.at.z);
            let air = !a.grounded || a.swim;
            let y = if air { f.at.y.max(h) } else if !f.sure && land && (f.at.y - h).abs() < 0.30 { h } else { f.at.y } + f.lift;
            feet + (vec3(f.at.x, y, f.at.z) - a.feet) / me.size
        });
        let ankle = |k: usize, pitch: f32| {
            let f = &self.gait.feet[k];
            let q = Quat::from_rotation_y(f.yaw) * Quat::from_rotation_x(pitch);
            // 脚跟先着地时整只脚绕脚跟抬起
            (soles[k] + q * vec3(0.0, 0.075, gait::BALL) + Vec3::Y * pitch.max(0.0).sin() * 0.18, q)
        };
        let top = |k: usize, y: f32| w(vec3(hx, y, hz)) + pelvis * vec3((k as f32 * 2.0 - 1.0) * 0.095, -0.02, 0.0);
        // 腿不够长：后脚先踮起来，再不够就把胯放低
        let mut heel = [0.0f32; 2];
        let mut need = 0.0f32;
        for k in 0..2 {
            let f = self.gait.feet[k];
            heel[k] = f.pitch;
            let hip = top(k, hip_y);
            let behind = (pelvis.inverse() * (soles[k] - hip)).z > 0.0;
            let most = if behind { -1.05 } else { -0.12 };
            let far = |p: f32| ankle(k, p).0.distance(hip) - LEG * 2.0 * 0.992;
            while f.down && heel[k] > most && far(heel[k]) > 0.0 {
                heel[k] -= 0.04;
            }
            if f.down {
                let p = ankle(k, heel[k]).0;
                let d = vec2(p.x - hip.x, p.z - hip.z).length();
                need = need.max(hip.y - p.y - ((LEG * 2.0 * 0.992).powi(2) - d * d).max(0.0).sqrt());
            }
        }
        self.sink = if need > self.sink { need } else { mix(self.sink, need.max(0.0), 0.16) }.min(0.24);
        hip_y -= self.sink;
        let hip = w(vec3(hx, hip_y, hz));
        for k in 0..2 {
            let s = k as f32 * 2.0 - 1.0;
            let f = self.gait.feet[k];
            let (mut foot, q) = ankle(k, heel[k]);
            let top = top(k, hip_y);
            let knee = joint(top, &mut foot, LEG, LEG, Quat::from_rotation_y(self.yaw + wrap(f.yaw - self.yaw) * 0.6) * vec3(s * 0.10, 0.0, -1.0));
            b.limb(top, knee, 0.085, 0.066, trouser, 6);
            b.limb(knee, foot, 0.070, 0.056, LEATHER, 6);
            b.put(0, foot + q * vec3(0.0, -0.035, -0.045), q, vec3(0.052, 0.040, 0.125), LEATHER, 0, 2.0);
        }

        // ── 躯干 ──
        let lean = self.pitch.x * hold + swung.1 - self.drop.x.max(0.0) * 1.25;
        let spine = base
            * Quat::from_rotation_y(self.hips * 0.25)
            * Quat::from_rotation_z(self.roll.x - shift * 0.8)
            * Quat::from_rotation_x(lean - self.swim * 0.5 - 0.02 + breath * 0.004);
        let up = |l: Vec3| hip + spine * l;
        // 肩与胯反向扭转；转身时肩膀先过去
        let two = (2..=4).contains(&a.tool) as u32 as f32;
        let wind = -g.sweep(1) * (0.10 + 0.13 * run) * go + self.turn * 0.035 - self.hips * 0.25
            + self.aim * (1.0 - self.carry) * if a.tool == 1 { 0.0 } else { 0.24 - 0.14 * two }
            + swung.0
            + self.kick.x * 0.6;
        let twist = Quat::from_rotation_y(wind);
        let chest = |l: Vec3| hip + spine * (vec3(0.0, 0.30, 0.0) + twist * l);
        let chest_q = spine * twist;
        let hem = pelvis * Quat::from_rotation_z(self.roll.x * 0.4) * Quat::from_rotation_x(lean * 0.35);
        b.put(1, hip, hem, vec3(0.165, 0.09, 0.115), trouser, 6, 1.0);
        b.put(1, hip + hem * vec3(0.0, -0.08, 0.0), hem * Quat::from_rotation_x(std::f32::consts::PI), vec3(0.165, 0.13, 0.125), coat, 6, 1.25);
        b.put(1, up(vec3(0.0, 0.075, 0.0)), spine, vec3(0.172, 0.028, 0.128), LEATHER, 0, 1.0);
        if !first {
            b.put(1, chest(vec3(0.0, -0.04, 0.0)), chest_q, vec3(0.160, 0.20, 0.115), coat, 6, 1.18);
            b.put(2, chest(vec3(0.0, 0.13, 0.0)), chest_q, vec3(0.205 + breath * 0.002, 0.11, 0.135 + breath * 0.003), coat, 6, 3.0);
            // 背包和背带
            if me.pack {
            b.put(0, chest(vec3(0.0, 0.0, 0.19)), chest_q, vec3(0.13, 0.17, 0.075), [0.45, 0.32, 0.18], 6, 2.0);
            b.put(0, chest(vec3(0.0, 0.15, 0.20)), chest_q, vec3(0.14, 0.045, 0.085), LEATHER, 0, 2.0);
            b.put(1, chest(vec3(0.0, 0.215, 0.19)), chest_q * Quat::from_rotation_z(TAU / 4.0), vec3(0.055, 0.17, 0.055), [0.55, 0.50, 0.40], 6, 1.0);
            for s in [-1.0f32, 1.0] {
                b.put(0, chest(vec3(s * 0.105, 0.03, -0.118)), chest_q * Quat::from_rotation_x(0.06), vec3(0.018, 0.15, 0.012), LEATHER, 0, 2.0);
            }
            }
            if let Some(scarf) = me.scarf {
            // 围巾，尾巴随速度飘起
            b.put(2, chest(vec3(0.0, 0.225, -0.005)), chest_q, vec3(0.105, 0.055, 0.105), scarf, 6, 3.0);
            let mut p = chest(vec3(-0.07, 0.215, 0.09));
            for k in 0..4 {
                let k = k as f32;
                let fly = (sp * 0.16 + self.air * 0.5).min(1.0);
                let wave = (self.time * (4.0 + sp) - k * 1.1).sin() * (0.05 + 0.16 * fly);
                let d = base * vec3(wave - 0.15, -1.0 + 0.9 * fly + wave * 0.5, 0.45 + fly).normalize();
                let q = p + d * 0.11;
                b.put(0, (p + q) / 2.0, base * Quat::from_rotation_arc(Vec3::NEG_Y, base.inverse() * d), vec3(0.042, 0.062, 0.010), scarf, 6, 2.0);
                p = q;
            }
            }
            // 头：转向视线方向
            let gaze = wrap(a.look_yaw - self.yaw).clamp(-1.0, 1.0) * 0.75;
            let hq = base * Quat::from_rotation_y(gaze) * Quat::from_rotation_x((a.pitch * 0.6).clamp(-0.5, 0.6) - self.drop.x.max(0.0) * 0.5);
            let neck = chest(vec3(0.0, 0.25, 0.0));
            b.limb(chest(vec3(0.0, 0.18, 0.0)), neck, 0.055, 0.050, SKIN, 0);
            let head = neck + hq * vec3(0.0, 0.135, -0.012);
            let h = |l: Vec3| head + hq * l;
            b.put(2, head, hq, vec3(0.122, 0.142, 0.130), SKIN, 0, 3.0);
            b.put(2, h(vec3(0.0, 0.040, 0.026)), hq, vec3(0.138, 0.130, 0.134), hair, 0, 3.0);
            b.put(2, h(vec3(0.0, -0.035, 0.050)), hq, vec3(0.126, 0.110, 0.100), hair, 0, 3.0);
            b.put(0, h(vec3(0.03, 0.075, -0.108)), hq * Quat::from_rotation_z(0.25), vec3(0.075, 0.026, 0.022), hair, 0, 2.0);
            b.put(2, h(vec3(0.0, -0.015, -0.132)), hq, vec3(0.017, 0.024, 0.020), SKIN, 0, 3.0);
            match me.hat.as_str() {
                "straw" => {
                    let c = [0.80, 0.66, 0.36];
                    b.put(1, h(vec3(0.0, 0.085, 0.01)), hq, vec3(0.27, 0.012, 0.27), c, 6, 0.96);
                    b.put(1, h(vec3(0.0, 0.140, 0.01)), hq, vec3(0.142, 0.055, 0.142), c, 6, 0.72);
                    b.put(1, h(vec3(0.0, 0.108, 0.01)), hq, vec3(0.146, 0.014, 0.146), [0.42, 0.20, 0.14], 6, 1.0);
                }
                "cap" => {
                    b.put(1, h(vec3(0.0, 0.120, 0.01)), hq, vec3(0.146, 0.045, 0.146), [0.13, 0.18, 0.28], 6, 1.12);
                    b.put(0, h(vec3(0.0, 0.082, -0.15)), hq, vec3(0.085, 0.008, 0.055), [0.09, 0.10, 0.13], 0, 2.0);
                }
                "band" => b.put(1, h(vec3(0.0, 0.062, 0.012)), hq, vec3(0.146, 0.020, 0.146), [0.66, 0.22, 0.16], 6, 1.0),
                _ => {}
            }
            let blink = if (self.time * 0.31).fract() < 0.03 { 0.15 } else { 1.0 };
            for s in [-1.0f32, 1.0] {
                b.put(2, h(vec3(s * 0.047, 0.010, -0.118)), hq, vec3(0.013, 0.020 * blink, 0.010), [0.08, 0.06, 0.06], 0, 3.0);
                b.put(2, h(vec3(s * 0.122, -0.010, 0.0)), hq, vec3(0.018, 0.030, 0.024), SKIN, 0, 3.0);
            }
        }

        // ── 手臂 ──
        let shoulder = |s: f32| chest(vec3(s * 0.205, 0.165, 0.0));
        let look = base * Quat::from_rotation_y(wrap(a.look_yaw - self.yaw)) * Quat::from_rotation_x(a.pitch);
        let tooled = (1..=5).contains(&a.tool) && a.held.is_none() && !a.glide && !a.climb;
        // 两肩中间，不跟着拧腰晃，抡锤和举法杖都从这里量
        let neck = hip + spine * vec3(0.0, 0.465, 0.0);
        let blow = tooled && a.tool == 1 && self.blow < 1.6;
        let mut hands = [Vec3::ZERO; 2];
        // 工具的朝向：握法先定，左手才知道扶哪里
        let easy = if first { look * vec3(-0.05, 0.75, -0.6).normalize() } else { base * Quat::from_rotation_x(self.pitch.x * 0.8 - self.drift[1].x * 2.5) * vec3(0.10, 0.93, -0.35).normalize() };
        let mut d = easy;
        for (k, s) in [(1usize, 1.0f32), (0, -1.0)] {
            // 手臂垂着，和同侧的腿反着摆；跑得越快肘弯得越紧
            let sw = -self.gait.sweep(k) * go;
            let swing = sw * (0.30 + 0.10 * sp).min(0.85) + 0.10 * run * go - self.drift[1].x * 4.0;
            let bend = 0.22 + 0.02 * breath + go * 0.18 + 1.15 * run * go + (sw * 0.45 * run).max(-0.2) + self.drop.x.max(0.0) * 1.2;
            let out = s * (0.13 + self.drop.x.max(0.0) * 0.8);
            let part = |t: f32| vec3(0.0, -t.cos(), -t.sin());
            let hang = part(swing) * 0.27 + part(swing + bend) * 0.25 + vec3(out * 0.62 - s * 0.10 * run * go * (0.5 + 0.5 * sw), 0.0, 0.0);
            let mut hand = shoulder(s) + base * hang;
            // 腾空：起跳时往上带，下落时张开找平衡
            let up_k = ((a.vel.y + 3.0) / 6.0).clamp(0.0, 1.0);
            let fly = vec3(s * 0.32, 0.02, 0.02).lerp(vec3(s * 0.17, -0.12, -0.34), up_k) + Vec3::Y * (0.06 * s * (1.0 - up_k));
            hand = hand.lerp(shoulder(s) + base * fly, self.air * 0.9);
            let ph = self.gait.phase * TAU;
            let stroke = vec3(s * (0.34 + 0.14 * ph.sin()), 1.05, -0.34 + 0.16 * ph.cos());
            hand = hand.lerp(w(stroke), self.swim);
            if a.glide {
                hand = w(vec3(s * 0.42, 1.86, -0.08));
            } else if a.climb {
                hand = w(vec3(s * 0.24, 1.44 - 0.22 * (ph + if s > 0.0 { 0.0 } else { TAU / 2.0 }).sin(), -0.36));
            }
            if tooled && s > 0.0 {
                // 工具竖在身侧，跑动时跟着手晃
                let ready = shoulder(1.0) + base * vec3(0.06, -0.36 + bounce, -0.25 - sw * 0.10 - swing.max(0.0) * 0.10);
                // 第一人称时举到视野里
                let ready = if first { shoulder(1.0) + look * vec3(0.06, -0.10 + bounce, -0.42) } else { ready };
                hand = hand.lerp(ready, 0.94);
                if a.tool == 1 {
                    if blow {
                        let (p, q) = arc(self.blow);
                        // 从手现在的位置举起来，最后回到平时的握法
                        let k = smooth(0.0, 0.22, self.blow);
                        let (p, q) = (self.from.0.lerp(p, k), self.from.1.lerp(q, k).normalize_or(q));
                        let end = smooth(1.0, 1.55, self.blow);
                        // 举锤时不管看多低，砸下去才对准
                        let aim = base * Quat::from_rotation_y(wrap(a.look_yaw - self.yaw)) * Quat::from_rotation_x(a.pitch * smooth(0.30, 0.48, self.blow).max(first as u32 as f32));
                        // 第一人称时手别贴着脸，砸下去要看得见锤头
                        let p = if first { vec3(p.x + 0.12 * (1.0 - smooth(0.35, 0.48, self.blow)), p.y + 0.27 * smooth(0.35, 0.48, self.blow), p.z.min(-0.34) - 0.08) } else { p };
                        hand = (neck + aim * p).lerp(hand, end);
                        d = (aim * q).lerp(easy, end).normalize_or(easy);
                    }
                } else {
                    // 双手端稳法杖；放电是单手往前一送
                    let shake = (self.time * 47.0).sin() * 0.004 * two * (self.using as u32 as f32);
                    let at = vec3(mix(0.23, 0.10, two), mix(-0.03, -0.12, two) + shake, mix(-0.47, -0.37, two) + self.kick.x * 0.55);
                    let at = if first { at + vec3(mix(0.0, 0.10, two), 0.0, -0.06 * two) } else { at };
                    hand = hand.lerp(neck + look * at, self.aim);
                    let point = (a.target - hand).normalize_or(look * -Vec3::Z);
                    let point = (point + Vec3::Y * (0.22 + self.kick.x * 1.2)).normalize();
                    d = easy.lerp(point, self.aim).normalize_or(easy);
                }
            } else if tooled {
                // 左手：抡锤和喷射时扶着柄尾，放电时往后甩开
                let grab = if blow { smooth(0.0, 0.14, self.blow) * (1.0 - smooth(0.95, 1.35, self.blow)) } else { self.aim * two };
                hand = hand.lerp(hands[1] - d * 0.15, grab);
                if a.tool == 5 {
                    hand = hand.lerp(shoulder(-1.0) + base * vec3(-0.30, -0.22 + self.kick.x * 0.5, 0.16), self.aim * 0.8);
                }
            }
            if let Some(h) = a.held {
                let side = look * Vec3::X * s * 0.13;
                let to = h - (h - shoulder(s)).normalize_or(Vec3::Y) * 0.16 + side;
                let to = a.grip.and_then(|g| palm(g, shoulder(s), look, s)).unwrap_or(to);
                hand = hand.lerp(to, self.carry);
            }
            if self.toss < 0.45 {
                // 两手往前一推，再垂下来
                let k = smooth(0.0, 0.07, self.toss) * (1.0 - smooth(0.16, 0.45, self.toss));
                hand = hand.lerp(shoulder(s) + look * vec3(-s * 0.06, 0.08, -0.50), k);
            }
            let sh = shoulder(s);
            let elbow = joint(sh, &mut hand, 0.27, 0.25, base * vec3(s * 0.55, -0.7, 0.55));
            b.limb(sh, elbow, 0.062, 0.052, coat, 6);
            b.limb(elbow, hand, 0.052, 0.040, coat, 6);
            b.put(1, elbow.lerp(hand, 0.86), Quat::from_rotation_arc(Vec3::Y, (hand - elbow).normalize_or(Vec3::Y)), vec3(0.047, 0.024, 0.047), LEATHER, 0, 1.0);
            b.ball(hand + (hand - elbow).normalize_or(Vec3::Y) * 0.025, 0.048, SKIN, 0);
            hands[k] = hand + (hand - elbow).normalize_or(Vec3::Y) * 0.03;
        }
        self.grip = (look.inverse() * (hands[1] - neck), look.inverse() * d);

        // ── 滑翔布 ──
        if a.glide {
            let flap = (self.time * 5.0).sin() * 0.02;
            for s in [-1.0f32, 1.0] {
                for (k, x) in [0.42f32, 1.18].into_iter().enumerate() {
                    let q = base * Quat::from_rotation_z(-s * (0.10 + 0.22 * k as f32 + flap)) * Quat::from_rotation_x(0.10);
                    b.put(0, w(vec3(s * x, 2.10 - 0.13 * k as f32, 0.0)), q, vec3(0.42, 0.012, 0.52 - 0.14 * k as f32), if k == 0 { SCARF } else { [0.88, 0.80, 0.62] }, 6, 1.0);
                }
                b.limb(w(vec3(s * 0.42, 1.86, -0.08)), w(vec3(s * 0.42, 2.08, -0.08)), 0.016, 0.016, LEATHER, 0);
            }
            b.limb(w(vec3(-0.5, 1.88, -0.08)), w(vec3(0.5, 1.88, -0.08)), 0.018, 0.018, LEATHER, 0);
        }

        // ── 右手里的工具 ──
        self.tip = hands[1];
        if tooled {
            let hand = hands[1];
            let q = Quat::from_rotation_arc(Vec3::Y, d);
            let wood = [0.42, 0.27, 0.15];
            if a.tool == 1 {
                b.put(1, hand + d * 0.12, q, vec3(0.018, 0.36, 0.018), wood, 1, 1.0);
                let side = d.cross(look * Vec3::X).normalize_or(Vec3::Z);
                let hq = Quat::from_mat3(&Mat3::from_cols(side.cross(d).normalize_or(Vec3::X), d, side));
                let hq = if hq.is_finite() { hq.normalize() } else { q };
                b.put(0, hand + d * 0.47, hq, vec3(0.055, 0.055, 0.115), [0.42, 0.43, 0.45], 3, 2.0);
                self.tip = hand + d * 0.47;
            } else {
                let (c, g) = [([1.0, 0.42, 0.10], 0.9), ([0.20, 0.55, 0.95], 0.25), ([0.70, 0.92, 1.0], 0.4), ([0.55, 0.65, 1.0], 0.6)]
                    [a.tool - 2];
                b.put(1, hand + d * 0.07, q, vec3(0.016, 0.30, 0.016), wood, 1, 1.0);
                b.put(1, hand + d * 0.36, q, vec3(0.026, 0.025, 0.026), [0.72, 0.52, 0.24], 3, 1.3);
                b.put(2, hand + d * 0.42, q, vec3(0.036, 0.050, 0.036), c, 0, 3.0);
                b.out.last_mut().unwrap().glow = g;
                self.tip = hand + d * 0.45;
            }
        }
        if me.size != 1.0 {
            for e in &mut b.out {
                e.pos = feet + (e.pos - feet) * me.size;
                e.size *= me.size;
            }
        }
        b.out
    }
    /// 四条腿的步子
    pub fn pace(&mut self, vel: Vec3, dt: f32) {
        self.time += dt;
        ease(&mut self.speed, vel.length(), 8.0, dt);
        self.phase += self.speed * dt * 0.9;
    }
    pub fn sheep(&self, feet: Vec3, yaw: f32, alert: bool) -> Vec<Extra> {
        let mut b = Body { out: vec![] };
        let q = Quat::from_rotation_y(yaw);
        let w = |x: f32, y: f32, z: f32| feet + q * vec3(x, y, z);
        let (wool, face) = ([0.86, 0.83, 0.74], [0.20, 0.17, 0.15]);
        let go = (self.speed / 0.8).min(1.0);
        let ph = self.phase * TAU;
        let bob = (ph * 2.0).cos() * 0.012 * go;
        for (k, (x, z)) in [(-0.14, -0.24), (0.14, -0.24), (-0.14, 0.24), (0.14, 0.24)].into_iter().enumerate() {
            let p = ph + if k == 0 || k == 3 { 0.0 } else { TAU / 2.0 };
            let foot = w(x, 0.03 + p.cos().max(0.0) * 0.07 * go, z + p.sin() * 0.13 * go);
            b.limb(w(x, 0.40, z), foot, 0.045, 0.034, face, 0);
        }
        b.put(2, w(0.0, 0.56 + bob, 0.02), q, vec3(0.29, 0.27, 0.42), wool, 8, 3.0);
        b.put(2, w(0.0, 0.64 + bob, -0.26), q, vec3(0.20, 0.20, 0.20), wool, 8, 3.0);
        b.put(2, w(0.0, 0.56 + bob, 0.44), q, vec3(0.07, 0.08, 0.07), wool, 8, 3.0);
        // 平时低头吃草，警觉时抬头
        let graze = if alert || go > 0.3 { 0.0 } else { (self.time * 0.35 + yaw).sin().max(0.0).sqrt() };
        let hy = 0.74 - 0.46 * graze + bob;
        let hz = -0.50 - 0.05 * graze;
        let hq = q * Quat::from_rotation_x(-0.45 - 0.65 * graze);
        b.limb(w(0.0, 0.64 + bob, -0.32), w(0.0, hy, hz + 0.05), 0.10, 0.075, wool, 8);
        b.put(2, w(0.0, hy, hz - 0.03), hq, vec3(0.075, 0.085, 0.135), face, 0, 3.0);
        b.put(2, w(0.0, hy + 0.07, hz + 0.05), hq, vec3(0.085, 0.06, 0.08), wool, 8, 3.0);
        for s in [-1.0f32, 1.0] {
            b.put(2, w(s * 0.105, hy + 0.03, hz + 0.05), q * Quat::from_rotation_z(s * 0.5), vec3(0.055, 0.020, 0.030), face, 0, 3.0);
            b.put(2, w(s * 0.060, hy + 0.025, hz - 0.06), hq, vec3(0.012, 0.016, 0.014), [0.85, 0.75, 0.45], 0, 3.0);
        }
        b.out
    }
}
/// 野兽的长相
pub struct Shape {
    pub coat: [f32; 3],
    pub pale: [f32; 3],
    pub size: f32,
    pub legs: f32,
    pub neck: f32,
    pub horn: bool,
    pub ear: f32,
    pub tail: f32,
}
/// 四条腿的野兽。head 为 1 时抬头，0 时低头贴地；far 时省掉细节
#[allow(clippy::too_many_arguments)]
pub fn beast(k: &Shape, feet: Vec3, yaw: f32, phase: f32, speed: f32, head: f32, tilt: f32, far: bool, out: &mut Vec<Extra>) {
    let mut b = Body { out: std::mem::take(out) };
    let q = Quat::from_rotation_y(yaw);
    let z = k.size;
    let w = |x: f32, y: f32, d: f32| feet + q * (vec3(x, y + d * -tilt, d) * z);
    let go = (speed / 1.2).min(1.0);
    let run = ((speed - 2.5) / 3.0).clamp(0.0, 1.0);
    let ph = phase * TAU;
    let bob = (ph * if run > 0.5 { 1.0 } else { 2.0 }).sin() * (0.012 + 0.05 * run) * go;
    let back = k.legs + 0.16 + bob;
    let dark = k.coat.map(|c| c * 0.6);
    for (n, (x, d)) in [(-0.12, -0.30), (0.12, -0.30), (-0.12, 0.32), (0.12, 0.32)].into_iter().enumerate() {
        // 走是对角步，跑起来前后腿各成一对
        let walk = if n == 0 || n == 3 { 0.0 } else { TAU / 2.0 };
        let gallop = if n < 2 { 0.3 * n as f32 } else { TAU / 2.0 + 0.3 * n as f32 };
        let p = ph + walk + (gallop - walk) * run;
        let foot = w(x, 0.03 + p.cos().max(0.0) * (0.10 + 0.14 * run) * go, d + p.sin() * (0.15 + 0.22 * run) * go);
        let top = w(x, k.legs + 0.04 + bob, d);
        if far {
            b.put(1, (top + foot) / 2.0, Quat::from_rotation_arc(Vec3::Y, (foot - top).normalize_or(Vec3::Y)), vec3(0.04 * z, (foot - top).length() / 2.0, 0.04 * z), dark, 0, 0.7);
            continue;
        }
        let mut f = foot;
        let knee = joint(top, &mut f, k.legs * 0.52 * z, k.legs * 0.56 * z, q * vec3(0.0, 0.0, if n < 2 { -1.0 } else { 1.0 }));
        b.limb(top, knee, 0.062 * z, 0.040 * z, k.coat, 0);
        b.limb(knee, f, 0.036 * z, 0.026 * z, dark, 0);
    }
    let lean = q * Quat::from_rotation_x(tilt.atan());
    b.put(2, w(0.0, back, 0.0), lean, vec3(0.185, 0.20, 0.47) * z, k.coat, 0, 3.0);
    b.put(2, w(0.0, back + 0.01, -0.26), lean, vec3(0.175, 0.21, 0.23) * z, k.coat, 0, 3.0);
    b.put(2, w(0.0, back - 0.07, 0.02), lean, vec3(0.155, 0.15, 0.36) * z, k.pale, 0, 3.0);
    // 脖子和头
    let base = w(0.0, back + 0.08, -0.38);
    let low = (0.12 - back).max(-k.neck - 0.3);
    let up = low + (k.neck - low) * head;
    let out_z = -0.44 - (k.neck * 0.45 + 0.10 * (1.0 - head));
    let skull = w(0.0, back + 0.06 + up, out_z);
    b.limb(base, skull, 0.105 * z, 0.070 * z, k.coat, 0);
    let hq = lean * Quat::from_rotation_x(-0.25 - 0.9 * (1.0 - head));
    let h = |v: Vec3| skull + hq * (v * z);
    b.put(2, h(vec3(0.0, 0.01, -0.03)), hq, vec3(0.080, 0.085, 0.110) * z, k.coat, 0, 3.0);
    b.put(1, h(vec3(0.0, -0.02, -0.15)), hq * Quat::from_rotation_x(-TAU / 4.0), vec3(0.055, 0.075, 0.050) * z, k.pale, 0, 0.75);
    b.ball(h(vec3(0.0, -0.012, -0.225)), 0.024 * z, [0.06, 0.05, 0.05], 0);
    for s in [-1.0f32, 1.0] {
        let e = 0.075 * k.ear;
        b.put(2, h(vec3(s * (0.055 + e * 0.3), 0.08 + e * 0.7, 0.03)), hq * Quat::from_rotation_z(-s * 0.35), vec3(0.026, e, 0.018) * z, k.coat, 0, 3.0);
        if far {
            continue;
        }
        b.ball(h(vec3(s * 0.064, 0.025, -0.075)), 0.014 * z, [0.05, 0.04, 0.03], 0);
        if k.horn {
            let c = [0.62, 0.52, 0.38];
            let (r, m, t) = (h(vec3(s * 0.04, 0.09, 0.0)), h(vec3(s * 0.17, 0.27, 0.07)), h(vec3(s * 0.20, 0.47, -0.03)));
            b.limb(r, m, 0.016 * z, 0.013 * z, c, 0);
            b.limb(m, t, 0.013 * z, 0.006 * z, c, 0);
            b.limb(m, h(vec3(s * 0.14, 0.36, -0.10)), 0.011 * z, 0.006 * z, c, 0);
        }
    }
    // 尾巴
    let root = w(0.0, back + 0.06, 0.45);
    if k.tail > 0.2 {
        b.limb(root, w(0.0, back - 0.06 + 0.12 * run, 0.45 + k.tail), 0.055 * z, 0.030 * z, k.coat, 0);
    } else {
        b.put(2, root, lean, Vec3::splat(k.tail.max(0.04) * z), k.pale, 8, 3.0);
    }
    *out = b.out;
}
/// 手掌贴在物体的哪里；够不着就是 None
fn palm((mid, rot, half): (Vec3, Quat, Vec3), shoulder: Vec3, look: Quat, s: f32) -> Option<Vec3> {
    // 从胸前两侧稍低的地方去找最近的表面；细长的东西两手一前一后
    let thin = half.min_element() < 0.12 && half.max_element() > 0.6;
    let from = shoulder + look * vec3(s * 0.05, -0.18, if thin { -0.26 - s * 0.11 } else { -0.05 });
    let l = rot.inverse() * (from - mid);
    let on = l.clamp(-half, half);
    let mut at = mid + rot * on;
    // 手掌有厚度，停在表面外面一点
    at += (from - at).clamp_length(0.05, 0.05) * (from.distance(at) > 0.05) as u32 as f32;
    (at.distance(shoulder) < 0.53).then_some(at)
}
fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}
/// 抡锤的关键姿势。0.48 是砸中的时刻，由玩法定；之后锤头停住，再慢慢收回来
fn beat(s: f32) -> (usize, f32) {
    const T: [f32; 7] = [0.0, 0.20, 0.27, 0.48, 0.58, 0.88, 1.6];
    let i = (0..6).find(|i| s < T[i + 1]).unwrap_or(5);
    let k = ((s - T[i]) / (T[i + 1] - T[i])).clamp(0.0, 1.0);
    let k = match i {
        // 举起来先快后慢，砸下去越来越快，砸中后一下顿住
        0 => 1.0 - (1.0 - k) * (1.0 - k),
        2 => k.powf(1.5),
        3 => 1.0 - (1.0 - k).powi(3),
        _ => k * k * (3.0 - 2.0 * k),
    };
    (i, k)
}
/// 右手的位置和锤柄朝向（视线坐标，相对两肩中间）
fn arc(s: f32) -> (Vec3, Vec3) {
    const REST: (Vec3, Vec3) = (vec3(0.21, -0.34, -0.27), vec3(0.10, 0.93, -0.35));
    const KEYS: [(Vec3, Vec3); 7] = [
        REST,
        (vec3(0.17, 0.27, 0.02), vec3(0.10, 0.70, 0.72)),
        (vec3(0.16, 0.31, 0.06), vec3(0.12, 0.28, 0.95)),
        (vec3(0.06, -0.05, -0.45), vec3(-0.06, 0.06, -1.0)),
        (vec3(0.03, -0.24, -0.41), vec3(-0.10, -0.36, -0.93)),
        (vec3(0.05, -0.29, -0.36), vec3(-0.08, -0.38, -0.92)),
        REST,
    ];
    let (i, k) = beat(s);
    let (a, b) = (KEYS[i], KEYS[i + 1]);
    // 手走弧线，不走直线
    let bow = if i == 2 { vec3(0.0, 0.16, -0.10) * (k * (1.0 - k) * 4.0) } else { Vec3::ZERO };
    let q = Quat::from_rotation_arc(a.1.normalize(), b.1.normalize());
    (a.0.lerp(b.0, k) + bow, Quat::IDENTITY.slerp(q, k) * a.1.normalize())
}
/// 抡锤时的身子：拧腰、前后仰、下沉
fn body(s: f32) -> (f32, f32, f32) {
    const KEYS: [(f32, f32, f32); 7] = [
        (0.0, 0.0, 0.0),
        (-0.42, 0.13, -0.01),
        (-0.50, 0.15, 0.02),
        (0.20, -0.24, 0.09),
        (0.30, -0.34, 0.13),
        (0.26, -0.28, 0.10),
        (0.0, 0.0, 0.0),
    ];
    let (i, k) = beat(s);
    let (a, b) = (KEYS[i], KEYS[i + 1]);
    (mix(a.0, b.0, k), mix(a.1, b.1, k), mix(a.2, b.2, k))
}
/// 船的位置、朝向交给剧情，这里只管搭出来
pub fn ship(at: Vec3, yaw: f32, time: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw) * Quat::from_rotation_z((time * 0.7).sin() * 0.05) * Quat::from_rotation_x((time * 0.9).sin() * 0.03);
    b.ship(at + Vec3::Y * (time * 0.8).sin() * 0.12, q);
    b.out
}
