//! 积木小人的零件：方身体、圆柱头、销子一样的关节、夹子手，还有发型、帽子和衣服上的图案。
//! 这里只管长什么样，零件摆在哪由动作决定。
//!
//! 加一个新角色只改内容文件：在 npc 里写颜色 coat、hair，帽子 hat，个头 size，和 wear 里用空格隔开的几个词。
//! 能用的词都在 WEAR 和 HATS 里。词写错了 tests/motion.rs 会指出来。
//! 加一种新发型、衣服或帽子：在 hair、trunk、hat 里加一个分支，再把词登记到 WEAR 或 HATS。
//! 看效果：shot "island; at 0 58; cam 1; face 180 0; wait 0.4; folk 图.png 25 3"
use super::mien::Face;
use super::{Body, Look, LEATHER, TAU};
use engine::base::math::*;

/// 发型、胡子、脸、衣服
pub const WEAR: &[&str] = &[
    "crop", "bald", "swept", "tuft", "short", "bun", "braid", "long", // 发型
    "mustache", "whisker", "beard", "glasses", "blush", "tan", // 胡子和脸，tan 是晒黑的皮肤
    "jacket", "stripe", "check", "button", "apron", "overalls", "vest", "shawl", "poncho", "fur", "greatcoat", // 上衣
    "robe", // 裤子和上衣同色
];
pub const HATS: &[&str] = &["none", "straw", "cap", "band", "fur", "tricorn"];
/// 光面塑料，见 scene.wgsl 的 surface
pub(super) const PLASTIC: u32 = 11;
/// 大腿和小腿各多长
pub(super) const LEG: f32 = 0.336;
/// 胯离地多高
pub(super) const HIP: f32 = 0.744;
/// 胸口在胯上面多高
pub(super) const CHEST: f32 = 0.33;
/// 胸口往上多少是肩膀，往旁边多少
pub(super) const SHOULDER: Vec3 = vec3(0.238, 0.135, 0.0);
/// 靴子的半长；前脚掌在靴子中心的哪里
pub const BOOT: Vec3 = vec3(0.080, 0.045, 0.135);
pub const SOLE: Vec3 = vec3(0.0, -0.045, -0.050);
/// 夹子手的背板，检查脚本靠它认出手
pub const PALM: Vec3 = vec3(0.049, 0.041, 0.017);

const TORSO: Vec3 = vec3(0.185, 0.225, 0.112);
const HEAD: (f32, f32) = (0.150, 0.142);
/// 头连同头发帽子一起放大多少：大头才像玩具
const BIG: f32 = 1.14;
pub(super) const INK: [f32; 3] = [0.07, 0.05, 0.06];
const CREAM: [f32; 3] = [0.88, 0.82, 0.68];

pub(super) fn tone(c: [f32; 3], k: f32, up: f32) -> [f32; 3] {
    c.map(|x| (x * k + up).min(0.95))
}
/// y 朝着 dir，x 尽量朝着 side 的朝向
pub(super) fn frame(dir: Vec3, side: Vec3) -> Quat {
    let y = dir.normalize_or(Vec3::Y);
    let x = (side - y * side.dot(y)).normalize_or(y.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize()
}
impl Body {
    pub(super) fn block(&mut self, p: Vec3, q: Quat, half: Vec3, c: [f32; 3]) {
        self.put(0, p, q, half, c, PLASTIC, 2.0);
    }
    pub(super) fn drum(&mut self, p: Vec3, q: Quat, r: f32, half: f32, c: [f32; 3], taper: f32) {
        self.put(1, p, q, vec3(r, half, r), c, PLASTIC, taper);
    }
    /// 横着的销子，half 是半宽
    pub(super) fn pin(&mut self, p: Vec3, q: Quat, r: f32, half: f32, c: [f32; 3]) {
        self.drum(p, q * Quat::from_rotation_z(TAU / 4.0), r, half, c, 1.0);
    }
    /// 一条腿：两段方块，胯和膝盖各一根同样厚的销子，弯起来没有缝也不露角
    pub(super) fn leg(&mut self, top: Vec3, knee: Vec3, foot: Vec3, side: Vec3, sole: Quat, thigh: [f32; 3], shin: [f32; 3]) {
        let (a, b) = (frame(knee - top, side), frame(foot - knee, side));
        self.pin(top, a, 0.088, 0.078, thigh);
        self.block((top + knee) / 2.0, a, vec3(0.080, top.distance(knee) / 2.0, 0.087), thigh);
        self.pin(knee, b, 0.082, 0.077, thigh);
        self.block((knee + foot) / 2.0, b, vec3(0.076, knee.distance(foot) / 2.0, 0.078), shin);
        self.pin(foot, b, 0.070, 0.074, LEATHER);
        self.block(foot + sole * vec3(0.0, -0.030, -0.050), sole, BOOT, LEATHER);
    }
    /// 一条胳膊，末端是夹子手。hold 是夹着的东西的长轴方向。返回夹子的中心
    pub(super) fn arm(&mut self, sh: Vec3, elbow: Vec3, hand: Vec3, chest: Quat, hold: Vec3, sleeve: [f32; 3], cuff: [f32; 3], skin: [f32; 3]) -> Vec3 {
        self.pin(sh, chest, 0.074, 0.050, sleeve);
        self.limb(sh, elbow, 0.056, 0.054, sleeve, PLASTIC);
        self.limb(elbow, hand.lerp(elbow, 0.22), 0.054, 0.050, sleeve, PLASTIC);
        let f = (hand - elbow).normalize_or(-Vec3::Y);
        let q = Quat::from_rotation_arc(Vec3::Y, f);
        self.drum(hand - f * 0.050, q, 0.060, 0.018, cuff, 1.0);
        self.drum(hand - f * 0.018, q, 0.030, 0.024, skin, 1.0);
        let at = hand + f * 0.042;
        // 夹口朝前臂的方向，两片夹爪分在柄的两边
        let d = (hold - f * hold.dot(f)).normalize_or(f.any_orthonormal_vector());
        let q = Quat::from_mat3(&Mat3::from_cols(d.cross(f).normalize(), d, d.cross(f).normalize().cross(d))).normalize();
        let g = if (q * Vec3::Z).dot(f) < 0.0 { -1.0 } else { 1.0 };
        self.block(at - f * 0.036, q, PALM, skin);
        for s in [-1.0f32, 1.0] {
            self.block(at + q * vec3(s * 0.037, 0.0, g * 0.007), q, vec3(0.012, 0.041, 0.043), skin);
            // 爪尖往里收
            self.block(at + q * vec3(s * 0.031, 0.0, g * 0.046), q, vec3(0.012, 0.041, 0.010), skin);
        }
        at
    }
    /// 胯和身体。chest 是胸口的位置
    pub(super) fn trunk(&mut self, hip: Vec3, hem: Quat, chest: Vec3, q: Quat, me: &Look) {
        let coat = me.coat;
        self.block(hip + hem * vec3(0.0, 0.020, 0.0), hem, vec3(0.176, 0.062, 0.100), if me.has("robe") { coat } else { me.trouser });
        // 腰里一根粗销子连着胯，皮带下面一截裤腰跟着上身，弯腰、拧腰时都不露缝
        let pants = if me.has("robe") { coat } else { me.trouser };
        self.pin(hip + hem * vec3(0.0, 0.045, 0.0), hem, 0.106, 0.174, pants);
        self.block(chest + q * vec3(0.0, -0.270, 0.0), q, vec3(0.150, 0.036, 0.100), pants);
        self.block(chest + q * vec3(0.0, -0.025, 0.0), q, TORSO, coat);
        self.block(chest + q * vec3(0.0, -0.224, 0.0), q, vec3(0.190, 0.024, 0.117), LEATHER);
        self.block(chest + q * vec3(0.0, -0.224, -0.116), q, vec3(0.034, 0.020, 0.008), [0.80, 0.62, 0.26]);
        self.drum(chest + q * vec3(0.0, 0.208, 0.0), q, 0.075, 0.020, me.skin, 1.0);
        let (pale, dark) = (tone(coat, 0.45, 0.45), tone(coat, 0.5, 0.0));
        let at = |x: f32, y: f32, z: f32| chest + q * vec3(x, y, z);
        for w in me.wear.split_whitespace() {
            match w {
                "jacket" => {
                    // 主角：斜襟短衣，胸前一枚火苗
                    self.block(at(0.0, 0.0, -0.110), q, vec3(0.012, 0.195, 0.006), pale);
                    for s in [-1.0, 1.0] {
                        self.block(at(s * 0.060, 0.165, -0.110), q * Quat::from_rotation_z(-s * 0.65), vec3(0.018, 0.062, 0.007), pale);
                        self.block(at(s * 0.115, -0.115, -0.110), q, vec3(0.045, 0.038, 0.007), dark);
                    }
                    self.block(at(0.070, 0.050, -0.111), q * Quat::from_rotation_z(TAU / 8.0), vec3(0.024, 0.024, 0.006), [0.95, 0.50, 0.12]);
                    self.block(at(0.070, 0.044, -0.113), q * Quat::from_rotation_z(TAU / 8.0), vec3(0.012, 0.012, 0.006), [0.98, 0.80, 0.30]);
                }
                "stripe" => {
                    for y in [0.13, 0.05, -0.03, -0.11] {
                        self.block(at(0.0, y, 0.0), q, vec3(0.188, 0.019, 0.115), CREAM);
                    }
                }
                "check" => {
                    for y in [0.10, -0.06] {
                        self.block(at(0.0, y, 0.0), q, vec3(0.188, 0.022, 0.115), dark);
                    }
                    for x in [-0.09, 0.09] {
                        self.block(at(x, -0.015, 0.0), q, vec3(0.022, 0.205, 0.117), dark);
                    }
                }
                "button" => {
                    self.block(at(0.0, 0.0, -0.110), q, vec3(0.008, 0.195, 0.006), dark);
                    for (n, s) in [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0), (2, -1.0), (2, 1.0)] {
                        self.drum(at(s * 0.060, 0.09 - n as f32 * 0.085, -0.113), q * Quat::from_rotation_x(TAU / 4.0), 0.016, 0.006, [0.86, 0.68, 0.28], 1.0);
                    }
                    self.drum(at(0.0, 0.202, 0.0), q, 0.105, 0.018, dark, 1.0);
                }
                "apron" => {
                    let c = if me.has("robe") { CREAM } else { [0.42, 0.26, 0.15] };
                    self.block(at(0.0, -0.050, -0.114), q, vec3(0.125, 0.150, 0.010), c);
                    self.block(at(0.0, -0.090, -0.124), q, vec3(0.065, 0.045, 0.006), tone(c, 0.8, 0.0));
                    for s in [-1.0, 1.0] {
                        self.block(at(s * 0.085, 0.145, -0.112), q, vec3(0.014, 0.055, 0.008), c);
                    }
                    self.block(at(0.0, -0.100, 0.0), q, vec3(0.189, 0.015, 0.116), c);
                }
                "overalls" => {
                    let c = me.trouser;
                    self.block(at(0.0, -0.135, 0.0), q, vec3(0.189, 0.070, 0.116), c);
                    self.block(at(0.0, -0.030, -0.113), q, vec3(0.105, 0.080, 0.008), c);
                    for s in [-1.0, 1.0] {
                        self.block(at(s * 0.090, 0.075, 0.0), q, vec3(0.018, 0.128, 0.118), c);
                        self.drum(at(s * 0.090, 0.030, -0.122), q * Quat::from_rotation_x(TAU / 4.0), 0.014, 0.005, [0.86, 0.68, 0.28], 1.0);
                    }
                }
                "vest" => {
                    let c = [0.46, 0.30, 0.18];
                    for s in [-1.0, 1.0] {
                        self.block(at(s * 0.120, 0.0, -0.108), q, vec3(0.069, 0.198, 0.012), c);
                    }
                    self.block(at(0.0, 0.0, 0.108), q, vec3(0.189, 0.198, 0.012), c);
                    self.block(at(0.120, 0.060, -0.121), q, vec3(0.034, 0.028, 0.004), tone(c, 0.7, 0.0));
                }
                "shawl" => {
                    self.block(at(0.0, 0.150, 0.0), q, vec3(0.190, 0.055, 0.122), pale);
                    self.block(at(0.0, 0.085, -0.114), q * Quat::from_rotation_z(TAU / 8.0), vec3(0.078, 0.078, 0.009), pale);
                    self.drum(at(0.0, 0.120, -0.128), q * Quat::from_rotation_x(TAU / 4.0), 0.020, 0.008, [0.72, 0.24, 0.26], 1.0);
                }
                "poncho" => {
                    self.block(at(0.0, 0.050, 0.0), q, vec3(0.190, 0.155, 0.126), coat);
                    self.block(at(0.0, -0.090, 0.0), q, vec3(0.191, 0.016, 0.128), CREAM);
                    for (x, c) in [(-0.12, dark), (0.0, [0.74, 0.26, 0.16]), (0.12, dark)] {
                        self.block(at(x, 0.020, -0.124), q * Quat::from_rotation_z(TAU / 8.0), vec3(0.036, 0.036, 0.006), c);
                    }
                }
                "greatcoat" => {
                    // 船长的长大衣：翻领、两排铜扣、肩章，下摆一直垂到膝盖
                    let gold = [0.86, 0.68, 0.28];
                    self.block(at(0.0, -0.020, -0.111), q, vec3(0.060, 0.190, 0.008), CREAM);
                    for s in [-1.0f32, 1.0] {
                        self.block(at(s * 0.088, 0.110, -0.116), q * Quat::from_rotation_z(-s * 0.30), vec3(0.036, 0.092, 0.010), dark);
                        self.block(at(s * 0.215, 0.196, 0.0), q, vec3(0.056, 0.016, 0.085), gold);
                        for y in [0.0, -0.075, -0.150] {
                            self.drum(at(s * 0.092, y, -0.117), q * Quat::from_rotation_x(TAU / 4.0), 0.015, 0.006, gold, 1.0);
                        }
                        // 下摆前面敞开，两边和后面垂着
                        self.block(hip + hem * vec3(s * 0.186, -0.105, 0.022), hem * Quat::from_rotation_z(s * 0.10), vec3(0.014, 0.165, 0.112), coat);
                        self.block(hip + hem * vec3(s * 0.096, -0.120, 0.132), hem * Quat::from_rotation_x(-0.12) * Quat::from_rotation_z(s * 0.03), vec3(0.092, 0.185, 0.013), coat);
                        self.block(hip + hem * vec3(s * 0.096, -0.290, 0.154), hem * Quat::from_rotation_x(-0.12) * Quat::from_rotation_z(s * 0.03), vec3(0.092, 0.012, 0.015), gold);
                    }
                    self.drum(at(0.0, 0.200, 0.010), q, 0.118, 0.026, dark, 1.10);
                }
                "fur" => {
                    self.drum(at(0.0, 0.195, 0.0), q, 0.165, 0.034, CREAM, 0.94);
                    self.block(at(0.0, -0.010, -0.112), q, vec3(0.028, 0.175, 0.012), CREAM);
                    self.block(at(0.0, -0.170, 0.0), q, vec3(0.190, 0.020, 0.122), CREAM);
                }
                _ => {}
            }
        }
    }
    /// 头、脸、头发和帽子。at 是头的中心；frown 大于 0 时压低眉毛使劲
    /// 脸上贴一个十字胶布，big 是贴上了几成
    pub(super) fn plaster(&mut self, at: Vec3, q: Quat, big: f32) {
        if big <= 0.0 {
            return;
        }
        let r = HEAD.0 * BIG + 0.003;
        let a = 0.62f32;
        let p = at + q * vec3(a.sin() * r, -0.050, -a.cos() * r);
        for turn in [0.6f32, 0.6 + TAU / 4.0] {
            self.block(p, q * Quat::from_rotation_y(-a) * Quat::from_rotation_z(turn), vec3(0.036, 0.011, 0.005) * big, [0.94, 0.86, 0.70]);
        }
    }
    pub(super) fn head(&mut self, at: Vec3, q: Quat, me: &Look, face: &Face) {
        let (blink, frown) = (face.eye, face.frown);
        let (r, tall) = HEAD;
        let first = self.out.len();
        let h = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
        self.drum(h(0.0, 0.0, 0.0), q, r, tall - 0.012, me.skin, 1.0);
        self.drum(h(0.0, -tall + 0.004, 0.0), q, 0.122, 0.018, me.skin, 1.2);
        self.drum(h(0.0, tall - 0.004, 0.0), q, 0.148, 0.018, me.skin, 0.82);
        // 贴在圆柱面上的一小片：angle 是离正前方的角度
        let on = |angle: f32, y: f32, out: f32| (h(angle.sin() * (r + out), y, -angle.cos() * (r + out)), q * Quat::from_rotation_y(-angle));
        let flat = Quat::from_rotation_x(TAU / 4.0);
        let old = me.has("beard") || me.has("whisker");
        for s in [-1.0f32, 1.0] {
            if me.has("glasses") {
                let (p, t) = on(s * 0.36, 0.012, 0.0);
                self.put(1, p, t * flat, vec3(0.043, 0.006, 0.043), [0.76, 0.58, 0.26], PLASTIC, 1.0);
                self.put(1, p, t * flat, vec3(0.035, 0.008, 0.035), tone(me.skin, 0.9, 0.1), PLASTIC, 1.0);
            }
            let (p, t) = on(s * 0.36, 0.012, 0.004);
            self.put(1, p, t * flat, vec3(0.017, 0.006, 0.027 * blink), INK, PLASTIC, 1.0);
            if blink > 0.5 {
                let (p, t) = on(s * 0.36 + 0.035, 0.022, 0.010);
                self.put(1, p, t * flat, vec3(0.005, 0.003, 0.006), [0.95; 3], PLASTIC, 1.0);
            }
            let (p, t) = on(s * (0.36 - 0.03 * face.plead), 0.062 - 0.012 * frown + 0.020 * face.brow, 0.002);
            self.block(p, t * Quat::from_rotation_z(s * (0.32 * frown - 0.12 - 0.34 * face.plead)), vec3(0.027, if old { 0.010 } else { 0.0065 }, 0.006), tone(me.hair, 0.85, 0.0));
            if me.has("blush") {
                let (p, t) = on(s * 0.66, -0.034, 0.0);
                self.put(1, p, t * flat, vec3(0.019, 0.003, 0.015), [0.88, 0.48, 0.40], PLASTIC, 1.0);
            }
        }
        // 嘴：一条弯线，笑时两头翘，难过时两头往下；使劲时抿直；张开时是一个深色的口子
        let bend = face.smile * (1.0 - frown);
        let open = face.open;
        if open > 0.08 {
            let (p, t) = on(0.0, -0.070 - 0.010 * open, -0.002);
            let wide = 0.024 + 0.014 * face.smile.max(0.0);
            self.put(1, p, t * flat, vec3(wide, 0.006, 0.007 + 0.021 * open), [0.30, 0.09, 0.08], PLASTIC, 1.0);
            if open > 0.3 && face.smile > 0.3 {
                // 笑开了露出一排牙
                let (p, t) = on(0.0, -0.062 + 0.006 * open, 0.003);
                self.block(p, t, vec3(wide * 0.62, 0.005, 0.003), [0.95, 0.94, 0.90]);
            }
        } else {
            for k in -2..=2 {
                let k = k as f32;
                let (p, t) = on(k * 0.080, -0.066 + (k * k - 1.6 * (bend < 0.0) as u32 as f32) * 0.0084 * bend, 0.0);
                self.block(p, t * Quat::from_rotation_z(k * 0.60 * bend), vec3(0.0080, 0.0050, 0.004), [0.36, 0.13, 0.11]);
            }
        }
        let hair = me.hair;
        if me.has("mustache") || me.has("whisker") || me.has("beard") {
            for s in [-1.0f32, 1.0] {
                let (p, t) = on(s * 0.17, -0.040, 0.004);
                self.block(p, t * Quat::from_rotation_z(-s * 0.32), vec3(0.030, 0.012, 0.010), hair);
            }
        }
        if old {
            self.drum(h(0.0, -0.112, -0.006), q, 0.157, 0.030, hair, 1.0);
        }
        if me.has("beard") {
            self.block(h(0.0, -0.150, -0.138), q, vec3(0.074, 0.050, 0.026), hair);
            self.block(h(0.0, -0.205, -0.138), q, vec3(0.046, 0.030, 0.022), hair);
        }
        self.hair(&h, &on, q, me);
        self.hat(&h, q, me);
        let foot = h(0.0, -tall, 0.0);
        for e in &mut self.out[first..] {
            e.pos = foot + (e.pos - foot) * BIG;
            e.size *= BIG;
        }
    }
    fn hair(&mut self, h: &dyn Fn(f32, f32, f32) -> Vec3, on: &dyn Fn(f32, f32, f32) -> (Vec3, Quat), q: Quat, me: &Look) {
        let c = me.hair;
        // 后脑壳：同样粗的圆筒往后挪一点，只露出两侧和后面
        let (lo, hi) = if me.has("bald") { (-0.09, 0.02) } else if me.has("crop") { (-0.05, 0.13) } else { (-0.095, 0.13) };
        self.drum(h(0.0, (lo + hi) / 2.0, 0.026), q, 0.156, (hi - lo) / 2.0, c, 1.0);
        let hat = matches!(me.hat.as_str(), "straw" | "cap" | "fur" | "tricorn");
        if !me.has("bald") && !hat {
            self.drum(h(0.0, 0.142, 0.008), q, 0.159, 0.026, c, 1.0);
            self.drum(h(0.0, 0.184, 0.008), q, 0.159, 0.018, c, 0.86);
        }
        // 额前几块高低不一的刘海
        let fringe: &[f32] = if me.has("bald") || me.has("crop") {
            &[]
        } else if me.has("bun") || me.has("braid") {
            &[0.046, 0.026, 0.012, 0.012, 0.026, 0.046]
        } else if me.has("tuft") {
            &[0.018, 0.038, 0.020, 0.040, 0.022, 0.034]
        } else {
            &[0.018, 0.020, 0.026, 0.034, 0.042, 0.050]
        };
        for (k, l) in fringe.iter().enumerate() {
            let (p, t) = on((k as f32 - 2.5) * 0.31, 0.120 - l, 0.001);
            self.block(p, t, vec3(0.026, *l, 0.012), c);
        }
        for w in me.wear.split_whitespace() {
            match w {
                "crop" if !hat => self.block(h(0.0, 0.205, 0.004), q, vec3(0.112, 0.018, 0.112), c),
                "swept" => {
                    // 主角：头顶一簇往后倒的硬发
                    for (x, y, z, a) in [(0.02, 0.205, -0.060, 0.45), (-0.03, 0.212, 0.020, 0.55), (0.03, 0.200, 0.095, 0.75)] {
                        self.block(h(x, y, z), q * Quat::from_rotation_x(a), vec3(0.074, 0.020, 0.052), c);
                    }
                }
                "tuft" if !hat => {
                    for (x, z, a) in [(-0.06, 0.0, 0.5), (0.0, -0.03, -0.1), (0.055, 0.02, -0.6)] {
                        self.block(h(x, 0.215, z), q * Quat::from_rotation_z(a), vec3(0.022, 0.042, 0.022), c);
                    }
                }
                "bun" => {
                    let t = q * Quat::from_rotation_x(0.9);
                    let low = if hat { 0.09 } else { 0.0 };
                    self.drum(h(0.0, 0.125 - low, 0.190), t, 0.066, 0.038, c, 0.8);
                    self.drum(h(0.0, 0.100 - low, 0.165), t, 0.056, 0.012, [0.72, 0.24, 0.26], 1.0);
                }
                "braid" => {
                    for s in [-1.0f32, 1.0] {
                        for (k, y) in [-0.115f32, -0.170, -0.225].into_iter().enumerate() {
                            self.block(h(s * 0.128, y, -0.118), q * Quat::from_rotation_z(if k % 2 == 0 { 0.12 } else { -0.12 }), vec3(0.027, 0.025, 0.025), c);
                        }
                        self.block(h(s * 0.128, -0.258, -0.118), q, vec3(0.020, 0.010, 0.020), [0.80, 0.30, 0.22]);
                    }
                }
                "long" => {
                    self.block(h(0.0, -0.140, 0.140), q, vec3(0.128, 0.090, 0.028), c);
                }
                _ => {}
            }
        }
    }
    fn hat(&mut self, h: &dyn Fn(f32, f32, f32) -> Vec3, q: Quat, me: &Look) {
        match me.hat.as_str() {
            "straw" => {
                let c = [0.86, 0.68, 0.32];
                self.drum(h(0.0, 0.128, 0.006), q, 0.275, 0.012, c, 0.94);
                self.drum(h(0.0, 0.180, 0.006), q, 0.176, 0.046, c, 0.80);
                self.drum(h(0.0, 0.152, 0.006), q, 0.179, 0.016, [0.62, 0.22, 0.16], 0.96);
            }
            "cap" => {
                let c = [0.13, 0.20, 0.34];
                self.drum(h(0.0, 0.138, 0.008), q, 0.176, 0.024, [0.09, 0.12, 0.20], 1.0);
                self.drum(h(0.0, 0.186, 0.008), q, 0.178, 0.030, c, 1.12);
                self.block(h(0.0, 0.118, -0.190), q * Quat::from_rotation_x(-0.18), vec3(0.105, 0.009, 0.062), [0.07, 0.08, 0.12]);
                self.drum(h(0.0, 0.142, -0.168), q * Quat::from_rotation_x(TAU / 4.0), 0.020, 0.008, [0.86, 0.68, 0.28], 1.0);
            }
            "fur" => {
                // 毛皮帽：一圈厚毛边，两边垂着护耳
                self.drum(h(0.0, 0.182, 0.006), q, 0.166, 0.044, tone(me.coat, 0.8, 0.0), 0.84);
                self.drum(h(0.0, 0.132, 0.006), q, 0.190, 0.030, CREAM, 0.96);
                for s in [-1.0f32, 1.0] {
                    self.block(h(s * 0.168, 0.030, 0.020), q, vec3(0.017, 0.085, 0.060), CREAM);
                }
            }
            "tricorn" => {
                // 三角帽：帽檐三面翻起来，镶一道金边
                let (c, gold) = ([0.12, 0.10, 0.12], [0.86, 0.68, 0.28]);
                self.drum(h(0.0, 0.130, 0.006), q, 0.215, 0.012, c, 1.0);
                self.drum(h(0.0, 0.185, 0.006), q, 0.166, 0.050, c, 0.86);
                for k in 0..3 {
                    let a = q * Quat::from_rotation_y(k as f32 * TAU / 3.0);
                    let m = h(0.0, 0.0, 0.006);
                    self.block(m + a * vec3(0.0, 0.185, 0.155), a * Quat::from_rotation_x(0.28), vec3(0.178, 0.058, 0.012), c);
                    self.block(m + a * vec3(0.0, 0.243, 0.172), a * Quat::from_rotation_x(0.28), vec3(0.178, 0.009, 0.015), gold);
                }
                self.block(h(0.105, 0.225, -0.120), q * Quat::from_rotation_y(-0.9) * Quat::from_rotation_z(0.35), vec3(0.016, 0.070, 0.010), [0.86, 0.36, 0.20]);
            }
            "band" => {
                self.drum(h(0.0, 0.092, 0.010), q, 0.182, 0.020, [0.78, 0.24, 0.16], 1.0);
                self.block(h(0.050, 0.075, 0.194), q * Quat::from_rotation_z(0.5), vec3(0.018, 0.048, 0.008), [0.78, 0.24, 0.16]);
            }
            _ => {}
        }
    }
}
