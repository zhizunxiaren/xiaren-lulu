//! 玩家角色：身体由基本体拼成，动作全部按速度、瞄准方向和手里的东西实时算出。
use engine::base::math::*;
use engine::view::render::Extra;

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
    /// 工具瞄准点
    pub target: Vec3,
    /// 张着滑翔布、贴着石壁攀爬
    pub glide: bool,
    pub climb: bool,
}
pub struct Hero {
    pub look: Look,
    pub yaw: f32,
    /// 步态相位，一圈两步
    pub phase: f32,
    pub tip: Vec3,
    speed: f32,
    air: f32,
    aim: f32,
    aim_hold: f32,
    carry: f32,
    swim: f32,
    lean: Vec2,
    squash: f32,
    fall: f32,
    turn: f32,
    time: f32,
    last: Vec3,
    accel: Vec3,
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
        Hero {
            look: Look::hero(),
            yaw: 0.0,
            phase: 0.0,
            tip: Vec3::ZERO,
            speed: 0.0,
            air: 0.0,
            aim: 0.0,
            aim_hold: 0.0,
            carry: 0.0,
            swim: 0.0,
            lean: Vec2::ZERO,
            squash: 0.0,
            fall: 0.0,
            turn: 0.0,
            time: 0.0,
            last: Vec3::ZERO,
            accel: Vec3::ZERO,
        }
    }
    /// 已经转过身、举起工具，可以开始喷了
    pub fn ready(&self, look_yaw: f32) -> bool {
        self.aim > 0.55 && wrap(look_yaw - self.yaw).abs() < 0.6
    }
    /// 返回这一帧是否有脚落地
    pub fn update(&mut self, a: &Act, dt: f32) -> bool {
        self.time += dt;
        let flat = vec3(a.vel.x, 0.0, a.vel.z);
        let v = flat.length();
        ease(&mut self.speed, v, 14.0, dt);
        let acc = (flat - self.last) / dt.max(1e-3);
        self.last = flat;
        self.accel += (acc - self.accel) * (1.0 - (-8.0 * dt).exp());
        self.aim_hold = if a.using { 0.7 } else { self.aim_hold - dt };
        let aiming = self.aim_hold > 0.0;
        ease(&mut self.aim, aiming as u32 as f32, 16.0, dt);
        ease(&mut self.carry, a.held.is_some() as u32 as f32, 12.0, dt);
        ease(&mut self.swim, a.swim as u32 as f32, 6.0, dt);
        let was = self.air;
        ease(&mut self.air, (!a.grounded && !a.swim) as u32 as f32, 13.0, dt);
        // 落地时屈膝缓冲，落得越快蹲得越深
        if a.grounded && self.fall < -2.0 && was > 0.3 {
            self.squash = (-self.fall * 0.026).min(0.26);
        }
        self.fall = if a.grounded { 0.0 } else { a.vel.y };
        ease(&mut self.squash, 0.0, 8.0, dt);
        // 用工具或拿东西时面向准星，否则面向移动方向
        let want = if aiming || a.held.is_some() {
            Some(a.look_yaw)
        } else if v > 0.4 {
            Some((-flat.x).atan2(-flat.z))
        } else {
            None
        };
        let old = self.yaw;
        if let Some(w) = want {
            self.yaw = wrap(self.yaw + wrap(w - self.yaw) * (1.0 - (-dt * if aiming { 20.0 } else { 11.0 }).exp()));
        }
        let rate = wrap(self.yaw - old) / dt.max(1e-3);
        ease(&mut self.turn, rate.clamp(-6.0, 6.0), 8.0, dt);
        let loc = Quat::from_rotation_y(-self.yaw) * self.accel;
        let lean = vec2(
            (loc.z * 0.010 - self.speed * 0.022).clamp(-0.28, 0.22),
            (self.turn * self.speed * 0.012 - loc.x * 0.006).clamp(-0.24, 0.24),
        );
        self.lean += (lean - self.lean) * (1.0 - (-dt * 9.0).exp());
        // 跑得越快步子越大
        let old = self.phase;
        if a.grounded {
            self.phase += v * dt * steps(v) / 2.0;
        } else if a.swim {
            self.phase += dt * (0.5 + v * 0.3);
        } else if a.climb {
            self.phase += dt * 0.9;
        }
        a.grounded && (self.phase * 2.0 + 0.5).floor() != (old * 2.0 + 0.5).floor()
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
        let run = ((sp - 4.0) / 2.4).clamp(0.0, 1.0);
        let ph = self.phase * TAU;
        let breath = (self.time * 1.9).sin();
        let bounce = (ph * 2.0).cos() * (0.018 + 0.022 * run) * go;
        let hip_y = 0.84 - self.squash - 0.03 * go - 0.03 * run + bounce;
        let sway = ph.sin() * 0.022 * go;
        let w = |l: Vec3| feet + base * l;
        let spine = base * Quat::from_rotation_z(self.lean.y) * Quat::from_rotation_x(self.lean.x - self.squash * 1.2 - self.swim * 0.5);
        let hip = w(vec3(sway, hip_y, 0.0));
        let up = |l: Vec3| hip + spine * l;
        // 肩与胯反向扭转
        let twist = Quat::from_rotation_y(-ph.sin() * (0.13 + 0.12 * run) * go + 0.22 * self.aim * (1.0 - self.carry));
        let chest = |l: Vec3| hip + spine * (vec3(0.0, 0.30, 0.0) + twist * l);
        let chest_q = spine * twist;

        // ── 腿 ──
        let dir = if sp > 0.2 { (Quat::from_rotation_y(-self.yaw) * a.vel).normalize_or_zero() } else { -Vec3::Z };
        let fwd = vec3(dir.x, 0.0, dir.z);
        let level = ground(feet.x, feet.z);
        let on_land = (feet.y - level).abs() < 0.12;
        for s in [-1.0f32, 1.0] {
            let p = ph + if s > 0.0 { 0.0 } else { TAU / 2.0 };
            let reach = (0.16 + sp * 0.062).min(0.50) * go;
            let lift = p.cos().max(0.0) * (0.07 + 0.034 * sp) * go;
            let mut l = vec3(s * 0.105, 0.075 + lift, 0.0) + fwd * p.sin() * reach;
            // 腾空时一前一后收腿
            let air = vec3(s * 0.11, 0.20 + 0.10 * s, -0.14 * s - 0.04);
            l = l.lerp(air, self.air);
            let kick = vec3(s * 0.12, 0.12 + 0.08 * (p * 1.0).sin(), 0.30 + 0.18 * (p * 1.0).cos());
            l = l.lerp(kick, self.swim);
            let mut foot = w(l);
            if on_land && a.grounded {
                foot.y += (ground(foot.x, foot.z) - level).clamp(-0.22, 0.22);
            }
            let top = hip + base * vec3(s * 0.095, -0.02, 0.0);
            let knee = joint(top, &mut foot, 0.41, 0.41, base * vec3(s * 0.12, 0.0, -1.0));
            b.limb(top, knee, 0.085, 0.066, trouser, 6);
            b.limb(knee, foot, 0.070, 0.056, LEATHER, 6);
            // 脚掌：抬腿时脚尖朝下
            let toe = (-p.cos().max(0.0) * 0.5 * go + (p.sin() * 0.35).max(0.0) * go) - self.air * 0.5 - self.swim * 0.9;
            let q = base * Quat::from_rotation_x(toe);
            b.put(0, foot + q * vec3(0.0, -0.035, -0.045), q, vec3(0.052, 0.040, 0.125), LEATHER, 0, 2.0);
        }

        // ── 躯干 ──
        b.put(1, up(vec3(0.0, 0.0, 0.0)), spine, vec3(0.165, 0.09, 0.115), trouser, 6, 1.0);
        b.put(1, up(vec3(0.0, -0.08, 0.0)), spine * Quat::from_rotation_x(std::f32::consts::PI), vec3(0.165, 0.13, 0.125), coat, 6, 1.25);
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
            let hq = base * Quat::from_rotation_y(gaze) * Quat::from_rotation_x((a.pitch * 0.6).clamp(-0.5, 0.6) - self.lean.x * 0.2);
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
        let mut hands = [Vec3::ZERO; 2];
        for (k, s) in [-1.0f32, 1.0].into_iter().enumerate() {
            let p = ph + if s > 0.0 { TAU / 2.0 } else { 0.0 };
            let sw = p.sin() * (0.10 + 0.045 * sp).min(0.36) * go;
            let up_run = 0.17 * run + 0.06 * go;
            let rest = vec3(s * (0.27 + 0.01 * breath), 0.80 + up_run + sw.abs() * 0.12 - self.squash * 0.5, -0.05 - sw - 0.10 * run);
            let mut hand = w(rest);
            hand = hand.lerp(w(vec3(s * 0.50, 1.24 + 0.05 * s, -0.10)), self.air * 0.8);
            let stroke = vec3(s * (0.34 + 0.14 * ph.sin()), 1.05, -0.34 + 0.16 * ph.cos());
            hand = hand.lerp(w(stroke), self.swim);
            if a.glide {
                hand = w(vec3(s * 0.42, 1.86, -0.08));
            } else if a.climb {
                hand = w(vec3(s * 0.24, 1.42 + 0.22 * p.sin(), -0.36));
            }
            if s > 0.0 && (1..=5).contains(&a.tool) && !a.glide && !a.climb {
                // 工具竖在身侧，使用时伸向目标
                let ready = w(vec3(0.30, 0.98 + bounce, -0.24 - sw * 0.35));
                // 第一人称时举到视野里
                let ready = if first { shoulder(1.0) + look * vec3(0.06, -0.10 + bounce, -0.42) } else { ready };
                let point = shoulder(1.0) + look * vec3(0.03, -0.03, -0.47);
                hand = hand.lerp(ready, 0.92).lerp(point, self.aim);
                if a.tool == 1 && a.swing < 1.0 {
                    hand = shoulder(1.0) + look * arc(a.swing).0;
                }
            }
            if let Some(h) = a.held {
                let side = look * Vec3::X * s * 0.13;
                let to = h - (h - shoulder(s)).normalize_or(Vec3::Y) * 0.16 + side;
                hand = hand.lerp(to, self.carry);
            }
            let sh = shoulder(s);
            let elbow = joint(sh, &mut hand, 0.27, 0.25, base * vec3(s * 0.55, -0.7, 0.55));
            b.limb(sh, elbow, 0.062, 0.052, coat, 6);
            b.limb(elbow, hand, 0.052, 0.040, coat, 6);
            b.put(1, elbow.lerp(hand, 0.86), Quat::from_rotation_arc(Vec3::Y, (hand - elbow).normalize_or(Vec3::Y)), vec3(0.047, 0.024, 0.047), LEATHER, 0, 1.0);
            b.ball(hand + (hand - elbow).normalize_or(Vec3::Y) * 0.025, 0.048, SKIN, 0);
            hands[k] = hand + (hand - elbow).normalize_or(Vec3::Y) * 0.03;
        }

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
        if (1..=5).contains(&a.tool) && a.held.is_none() && !a.glide && !a.climb {
            let hand = hands[1];
            let easy = base * vec3(0.10, 0.93, -0.35).normalize();
            let point = (a.target - hand).normalize_or(look * -Vec3::Z);
            let easy = if first { look * vec3(-0.05, 0.75, -0.6).normalize() } else { easy };
            let mut d = easy.lerp((point + Vec3::Y * 0.25).normalize(), self.aim).normalize_or(easy);
            if a.tool == 1 {
                d = easy;
                if a.swing < 1.0 {
                    d = (look * arc(a.swing).1).normalize();
                }
            }
            let q = Quat::from_rotation_arc(Vec3::Y, d);
            let wood = [0.42, 0.27, 0.15];
            if a.tool == 1 {
                b.put(1, hand + d * 0.18, q, vec3(0.018, 0.30, 0.018), wood, 1, 1.0);
                let side = d.cross(look * Vec3::X).normalize_or(Vec3::Z);
                let hq = Quat::from_mat3(&Mat3::from_cols(side.cross(d).normalize_or(Vec3::X), d, side));
                let hq = if hq.is_finite() { hq.normalize() } else { q };
                b.put(0, hand + d * 0.47, hq, vec3(0.055, 0.055, 0.115), [0.42, 0.43, 0.45], 3, 2.0);
                self.tip = hand + d * 0.47;
            } else {
                let (c, g) = [([1.0, 0.42, 0.10], 0.9), ([0.20, 0.55, 0.95], 0.25), ([0.70, 0.92, 1.0], 0.4), ([0.55, 0.65, 1.0], 0.6)]
                    [a.tool - 2];
                b.put(1, hand + d * 0.12, q, vec3(0.016, 0.25, 0.016), wood, 1, 1.0);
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
/// 每米走几步
fn steps(v: f32) -> f32 {
    (1.45 - 0.13 * v).clamp(0.62, 1.4)
}
/// 挥锤轨迹（视线坐标，相对右肩）：先抬到脑后，再砸到身前。返回手的位置和锤柄朝向
fn arc(s: f32) -> (Vec3, Vec3) {
    let keys = [
        (0.0, vec3(0.05, -0.25, -0.30), vec3(0.1, 1.0, -0.2)),
        (0.34, vec3(0.08, 0.36, 0.06), vec3(0.0, 0.45, 1.0)),
        (0.50, vec3(-0.06, 0.02, -0.48), vec3(-0.12, 0.10, -1.0)),
        (0.66, vec3(-0.12, -0.22, -0.40), vec3(-0.2, -0.45, -1.0)),
        (1.0, vec3(0.05, -0.25, -0.30), vec3(0.1, 1.0, -0.2)),
    ];
    for w in keys.windows(2) {
        if s <= w[1].0 {
            let k = (s - w[0].0) / (w[1].0 - w[0].0);
            let k = k * k * (3.0 - 2.0 * k);
            return (w[0].1.lerp(w[1].1, k), w[0].2.normalize().lerp(w[1].2.normalize(), k));
        }
    }
    (keys[4].1, keys[4].2)
}
/// 船的位置、朝向交给剧情，这里只管搭出来
pub fn ship(at: Vec3, yaw: f32, time: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw) * Quat::from_rotation_z((time * 0.7).sin() * 0.05) * Quat::from_rotation_x((time * 0.9).sin() * 0.03);
    b.ship(at + Vec3::Y * (time * 0.8).sin() * 0.12, q);
    b.out
}
