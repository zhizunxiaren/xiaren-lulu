//! 玩家角色：身体由基本体拼成，动作全部按速度、瞄准方向和手里的东西实时算出。
use engine::base::math::*;
use engine::view::render::Extra;

pub mod ail;
pub mod animal;
pub mod boat;
pub mod brick;
pub mod cargo;
pub mod clip;
pub mod deed;
pub mod gait;
pub mod heft;
pub mod mien;
pub mod sail;
use ail::Ail;
use deed::Doing;
pub use animal::{beast, Shape};
use brick::{CHEST, HIP, LEG, PLASTIC, SHOULDER};
use gait::{Gait, Move};
use heft::Heft;
pub use mien::Mien;
use mien::Mood;

const TAU: f32 = std::f32::consts::TAU;
/// 长相和衣着
#[derive(Clone)]
pub struct Look {
    pub hair: [f32; 3],
    pub coat: [f32; 3],
    pub trouser: [f32; 3],
    pub scarf: Option<[f32; 3]>,
    pub pack: bool,
    /// 见 brick.rs 的 HATS
    pub hat: String,
    pub skin: [f32; 3],
    /// 发型、胡子和衣服的样子，用空格隔开，见 brick.rs
    pub wear: String,
    pub size: f32,
}
impl Act {
    /// 空着手站着或走着
    pub fn plain(feet: Vec3, vel: Vec3, yaw: f32) -> Act {
        Act {
            feet,
            vel,
            grounded: true,
            swim: false,
            look_yaw: yaw,
            pitch: 0.0,
            tool: 0,
            using: false,
            swing: 1.0,
            held: None,
            grip: None,
            wield: false,
            load: 0.0,
            target: feet,
            glide: false,
            climb: false,
            wall: None,
            brake: None,
            push: None,
            plight: Plight::default(),
            deed: None,
        }
    }
}
impl Look {
    pub fn hero() -> Look {
        Look { hair: HAIR, coat: COAT, trouser: TROUSER, scarf: Some(SCARF), pack: true, hat: "none".into(), skin: SKIN, wear: "swept jacket".into(), size: 1.0 }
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
            skin: if d.str("wear").contains("tan") { [0.66, 0.44, 0.30] } else { SKIN },
            wear: d.str("wear").into(),
            size: d.num("size", 1.0),
        }
    }
    pub fn has(&self, what: &str) -> bool {
        self.wear.split_whitespace().any(|w| w == what)
    }
}
const SKIN: [f32; 3] = [0.80, 0.60, 0.46];
const HAIR: [f32; 3] = [0.22, 0.14, 0.10];
const COAT: [f32; 3] = [0.16, 0.38, 0.42];
const TROUSER: [f32; 3] = [0.34, 0.28, 0.22];
const LEATHER: [f32; 3] = [0.33, 0.20, 0.12];
const SCARF: [f32; 3] = [0.78, 0.26, 0.16];

/// 四根法杖头上的宝石：颜色、多亮
const GEMS: [([f32; 3], f32); 4] = [([1.0, 0.42, 0.10], 0.9), ([0.20, 0.55, 0.95], 0.25), ([0.70, 0.92, 1.0], 0.4), ([0.55, 0.65, 1.0], 0.6)];
/// 站久了的小动作（moves.lulu 里写了 when 的那些）隔多少秒做一个，再多等零到几秒
const IDLE: (f32, f32) = (8.0, 9.0);
/// 本帧的动作依据
#[derive(Clone, Copy)]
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
    /// 手里的东西当工具拿着：单手握住柄，像锤子那样按 swing 挥。东西画在 `Hero::hilt`
    pub wield: bool,
    /// 工具瞄准点
    pub target: Vec3,
    /// 张着滑翔布、贴着石壁攀爬
    pub glide: bool,
    pub climb: bool,
    /// 贴着的墙朝外的方向
    pub wall: Option<Vec3>,
    /// 高速掉头正在刹步：0 是刚蹬住，1 是刹停。这时 vel 仍沿原方向，刹停后才朝新方向加速
    pub brake: Option<f32>,
    /// 正推着沉东西。推不动时 vel 接近 0、hard 是 1
    pub push: Option<Push>,
    /// 身上怎么样了：着火、湿透、发冷、触电
    pub plight: Plight,
    /// 手上正做着什么
    pub deed: Option<(Deed, f32)>,
}
/// 正推着的东西
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    /// 使了几成劲 0..1。推不动时是 1
    pub hard: f32,
    /// 推的那一面上，离胸口最近的一点
    pub at: Vec3,
    /// 那一面朝人的水平方向，长度 1
    pub out: Vec3,
}
impl Act {
    /// 自制工具照锤子那样拿，不算端着东西
    fn own(&self) -> Act {
        if self.wield { Act { tool: 1, held: None, grip: None, ..*self } } else { *self }
    }
}
/// 身上的状况，都是 0..1，0 是没事
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plight {
    /// 身上着了多大的火
    pub burn: f32,
    pub wet: f32,
    /// 冷得发抖
    pub cold: f32,
    /// 热得难受、被烤着
    pub hot: f32,
    /// 被电得僵住
    pub shock: f32,
    /// 被烟呛着
    pub choke: f32,
    /// 伤得多重。1 是撑不住倒下了
    pub hurt: f32,
}
/// 正在用手做的一件事，带着做到了几成 0..1
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    /// 弯腰捡起来、摘下来
    Pick,
    /// 放进背包、从背包里拿出来
    Bag,
    /// 把两件东西绑到一起
    Lash,
    Eat,
    Drink,
    /// 坐下歇着，火边或床上
    Rest,
    /// 说话时打手势
    Talk,
    /// 举起手来招呼人
    Wave,
    /// 看见灯亮了，两只手举起来欢呼
    Cheer,
}
/// 动作里值得出声、扬尘的瞬间
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beat {
    /// 一只脚踩实了。0 是左脚
    Step { foot: usize, speed: f32 },
    /// 落地时的下落速度
    Land { fall: f32 },
    /// 背上的滑翔布甩开、收回
    Unfurl,
    Fold,
    /// 掉得很快时布猛地绷住，把人一把拽住
    Caught { hard: f32 },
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
    /// 推不动，脚底蹬滑了一下
    Slip { foot: usize },
    /// 使劲推时憋着的一声
    Strain { hard: f32 },
    /// 身上着了火叫一声；火灭了，嘶地冒一股白汽
    Ouch,
    Doused,
    /// 咳一下
    Cough { hard: f32 },
    /// 冷得磕牙
    Shiver { cold: f32 },
    /// 湿衣服上掉下一滴水
    Drip,
    /// 电在身上噼啪一下
    Zap { hard: f32 },
    /// 热得喘
    Pant { hot: f32 },
    /// 挨了一下，疼得抽气
    Wince { hard: f32 },
    /// 伤重时自己的心跳
    Heart { hard: f32 },
    /// 昏过去，身子着地；醒过来喘一口气
    Fall,
    Wake,
    /// 手上的事做到该出声的地方。part 是第几处，见 deed.rs
    Chore { deed: Deed, part: usize },
}
impl Beat {
    /// 是不是身上的状况带来的。村民只有这些听得见
    pub fn ailing(&self) -> bool {
        matches!(self, Beat::Ouch | Beat::Doused | Beat::Cough { .. } | Beat::Shiver { .. } | Beat::Drip | Beat::Zap { .. } | Beat::Pant { .. } | Beat::Wince { .. } | Beat::Heart { .. } | Beat::Fall | Beat::Wake | Beat::Chore { .. })
    }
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
/// 第一层，腿：步子带着胯怎么动。只看走得多快、迈到哪了，不管手上在做什么
struct Lower {
    /// 在走动的程度，在跑的程度，站着的程度
    go: f32,
    run: f32,
    still: f32,
    /// 右腿往前摆的程度，-1..1
    stride: f32,
    /// 胯往哪边斜、左右摆、上下颠
    tip: f32,
    sway: f32,
    bounce: f32,
    /// 站着时重心在哪只脚
    shift: f32,
}
/// 第二层，上身：手上的活要身子怎么配合。不管腿在做什么
struct Upper {
    /// 手上多忙：越忙，上身越不跟着步子扭，手越稳
    work: f32,
    /// 拧腰、前后仰
    twist: f32,
    lean: f32,
    /// 双手握着
    two: f32,
    tooled: bool,
    /// 正在抡锤
    blow: bool,
}
/// 第三层，附加：速度变化、出手和落地带来的倾斜，叠在前两层上面
struct Over {
    lean: f32,
    roll: f32,
    twist: f32,
    /// 腾空时往上、往下的程度
    rise: f32,
    drop: f32,
    /// 起跳前沉下去多少
    coil: f32,
    breath: f32,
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
    /// 抡得多快，每秒走多少
    rate: f32,
    /// 手里那件自制工具的柄握在哪：+Y 指向头，-Z 是砸下去的方向。没握着就是 None
    pub hilt: Option<(Vec3, Quat)>,
    /// 双手举着的大布，玩法在画人之前写
    pub sail: Option<sail::Sail>,
    rig: sail::Rig,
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
    /// 起跳多久了：先蹲再蹬。只是样子，身体的位置早就在往上走
    leap: f32,
    /// 跑着突然往回走多久了：先刹住，再拧身
    pivot: f32,
    /// 急停的架势还剩多少
    stop: f32,
    /// 上一帧在刹步
    braked: bool,
    /// 手上多忙，见 Upper
    work: f32,
    /// 站着不动多久了
    calm: f32,
    /// 上一帧看哪，眼睛离开那里多久了
    seen: f32,
    /// 脚正在跟着视线转
    follow: bool,
    /// 上身和头比胯多转过去多少
    peek: [f32; 2],
    /// 第四层：身上的状况
    pub ail: Ail,
    /// 嘴在哪、朝哪，咳嗽和哈气从这里出来
    pub mouth: (Vec3, Vec3),
    /// 上一帧瘸得多厉害，坐下、躺下的程度
    limp: f32,
    sit: (f32, f32),
    /// 疼的那只脚正吃着力
    sore: f32,
    /// 手上做的事
    pub doing: Doing,
    /// 坐着歇
    seated: bool,
    /// 在推东西的程度，正使着几成劲，上一次推的是哪一面（从脚底量）
    shove: f32,
    hard: f32,
    face: (Vec3, Vec3),
    /// 使劲多久了，到点哼一声
    strain: f32,
    /// 上一帧手里是哪样工具
    tool: usize,
    /// 手里东西的分量
    pub heft: Heft,
    /// 脸上的神气
    pub mood: Mood,
    /// 正在放的动作片段，叠在实时动作上
    pub clips: clip::Playing,
    /// 站久了会不会自己做点小动作；拍片子、摆姿势时不要
    pub lively: bool,
    /// 正听人说话
    pub heed: bool,
    /// 周围是什么样，闲下来的小动作看着它挑
    pub around: clip::Around,
    /// 站久了的小动作：下一回等到几时，做到第几个了
    idle: (f32, usize),
    /// 连着抡时，上一下收到一半的身子
    left: (f32, f32, f32),
    /// 吃的东西是什么颜色
    pub food: [f32; 3],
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
        self.out.push(Extra { kind, pos, rot, size, color, look, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper });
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
        for s in [-1.0f32, 1.0] {
            self.block(w(s * 0.09, 1.65, -3.6), q, vec3(0.08, 0.20, 0.09), TROUSER);
        }
        self.block(w(0.0, 2.08, -3.6), q, vec3(0.19, 0.22, 0.11), [0.20, 0.34, 0.42]);
        self.drum(w(0.0, 2.45, -3.6), q, 0.15, 0.14, SKIN, 1.0);
        self.drum(w(0.0, 2.62, -3.6), q, 0.17, 0.05, [0.72, 0.24, 0.18], 1.0);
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
            rate: 2.6,
            hilt: None,
            sail: None,
            rig: Default::default(),
            using: false,
            grip: arc(9.0),
            from: arc(9.0),
            toss: 9.0,
            load: 0.0,
            heave: 9.0,
            brace: 0.0,
            leap: 9.0,
            pivot: 9.0,
            stop: 0.0,
            braked: false,
            work: 0.0,
            calm: 0.0,
            seen: 0.0,
            follow: false,
            peek: [0.0; 2],
            ail: Ail::new(),
            mouth: (Vec3::ZERO, Vec3::NEG_Z),
            limp: 0.0,
            sit: (0.0, 0.0),
            sore: 0.0,
            doing: Doing::new(),
            seated: false,
            shove: 0.0,
            hard: 0.0,
            face: (Vec3::ZERO, Vec3::Z),
            strain: 0.0,
            tool: 0,
            heft: Heft::new(),
            mood: Mood::new(),
            clips: Default::default(),
            lively: false,
            heed: false,
            around: Default::default(),
            idle: (IDLE.0, 0),
            left: (0.0, 0.0, 0.0),
            food: [0.72, 0.45, 0.20],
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
        self.heft.throw(self.load);
        self.beats.push(Beat::Toss { load: self.load });
    }
    /// 膝盖正弯下去多少（米），镜头跟着沉一点
    pub fn dip(&self) -> f32 {
        self.drop.x.clamp(-0.05, 0.4)
    }
    /// 举在头上的大布另有一套姿势，不当成抱在怀里的东西
    fn bare(&self, a: &Act) -> Act {
        if self.sail.is_some() { Act { held: None, grip: None, load: 0.0, push: None, deed: None, ..*a } } else { *a }
    }
    /// 举着的布；背上那块刚松手、还没收完时也算
    fn rigged(&self) -> Option<sail::Sail> {
        self.sail.or_else(|| self.rig.ghost())
    }
    /// 背上那块滑翔布张开时的样子
    pub fn canopy(&self) -> Vec<engine::world::soft::Sheet> {
        self.rigged().filter(|_| self.rig.open > 0.02).map_or(vec![], |s| sail::canopy(&s, &self.rig.cloth(self.time)))
    }
    pub fn update(&mut self, a: &Act, dt: f32) {
        let a = &self.bare(&a.own());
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
        // 手上另有事、脚没着地时不算在推
        let shoving = a.push.filter(|_| a.grounded && !a.swim && !a.climb && !aiming && !holds);
        ease(&mut self.shove, shoving.is_some() as u32 as f32, if shoving.is_some() { 11.0 } else { 9.0 }, dt);
        if let Some(p) = shoving {
            // 刚碰到时直接贴上去，之后手跟着那一面走，换面时滑过去
            let k = if self.shove < 0.15 { 1.0 } else { 1.0 - (-16.0 * dt).exp() };
            self.face = (self.face.0.lerp(p.at - a.feet, k), self.face.1.lerp(p.out, k).normalize_or(p.out));
            ease(&mut self.hard, p.hard.clamp(0.0, 1.0), 7.0, dt);
            self.strain += dt * self.hard;
            if self.hard > 0.55 && self.strain > 1.5 {
                self.strain = 0.0;
                self.beats.push(Beat::Strain { hard: self.hard });
            }
        } else {
            self.strain = 1.1;
        }
        ease(&mut self.swim, a.swim as u32 as f32, 6.0, dt);
        let was = self.air;
        ease(&mut self.air, (!a.grounded && !a.swim) as u32 as f32, 13.0, dt);
        if a.grounded && was > 0.3 && self.fall < -2.0 {
            // 落地：身子带着下落的速度往下压，膝盖把它接住
            self.drop.v = self.drop.v.max(-self.fall * 0.95).max(2.2 * self.rig.fly);
            self.pitch.v -= (-self.fall * 0.14).min(1.6);
            self.beats.push(Beat::Land { fall: -self.fall });
        }
        if !a.grounded && self.fall == 0.0 && a.vel.y > 3.0 && !a.swim {
            // 起跳：先沉一下，腿再猛地伸直
            self.leap = 0.0;
            self.drop.v = -1.3;
            self.beats.push(Beat::Jump);
        }
        self.leap += dt;
        self.fall = if a.grounded || a.swim || a.climb { 0.0 } else { a.vel.y };

        // 用工具时面向准星，拿东西时面向东西，否则面向移动方向
        let to = a.held.map(|h| h - a.feet).filter(|d| vec2(d.x, d.z).length() > 0.5);
        let want = if let Some(s) = &self.sail {
            // 布朝哪边人就朝哪边，被风吹着倒退时也不转身
            Some(s.yaw())
        } else if let Some(n) = a.wall {
            Some(n.x.atan2(n.z))
        } else if let Some(p) = shoving {
            Some(p.out.x.atan2(p.out.z))
        } else if let (Some(d), false) = (to, aiming) {
            // 东西在身子侧后方时先跟着视线转
            let w = (-d.x).atan2(-d.z);
            Some(a.look_yaw + wrap(w - a.look_yaw).clamp(-0.6, 0.6))
        } else if aiming || holds {
            Some(a.look_yaw)
        } else if v > 0.4 {
            Some((-flat.x).atan2(-flat.z))
        } else if self.follow && a.grounded {
            Some(a.look_yaw)
        } else {
            None
        };
        // 站着转视线：头和上身先过去，转得太多脚才跟上。只有主角这样，别人朝哪站由玩法定
        let gap = wrap(a.look_yaw - self.yaw);
        self.calm = if v < 0.3 && a.grounded && !aiming && !holds { self.calm + dt } else { 0.0 };
        // 坐着躺着时只转头，不挪脚
        let seated = self.ail.down() || self.doing.sat() > 0.0;
        self.follow = self.look.pack && !seated && self.calm > 0.15 && gap.abs() > if self.follow { 0.12 } else { 1.5 };
        if wrap(a.look_yaw - self.seen).abs() > 0.002 || self.calm == 0.0 {
            self.seen = a.look_yaw;
            self.calm = self.calm.min(0.5);
        }
        // 跑着往回拉：先蹬住刹一下，再拧过去
        self.pivot += dt;
        if let (Some(t), true) = (want, a.grounded && !aiming && !holds) {
            if wrap(t - self.yaw).abs() > 2.0 && self.speed > 2.5 && self.pivot > 0.45 {
                self.pivot = 0.0;
            }
        }
        // 玩法说了在刹步的，刹完就转，不再另外停一下
        if self.braked && a.brake.is_none() {
            self.pivot = 0.08;
        }
        self.braked = a.brake.is_some();
        let plant = self.pivot < 0.08 && a.grounded && !aiming;
        let n = (dt * 240.0).ceil().max(1.0);
        for _ in 0..n as usize {
            let h = dt / n;
            let (w, z) = if self.pivot < 0.45 { (19.0, 0.85) } else if self.follow { (8.0, 1.0) } else { (14.0 - 3.0 * heavy, 0.9) };
            match want {
                _ if plant => self.spin *= 1.0 - 16.0 * h,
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

        let was = self.rig.open;
        self.rig.update(self.sail.as_ref(), a, self.yaw, dt);
        match self.rig.open {
            k if was == 0.0 && k > 0.0 => self.beats.push(Beat::Unfurl),
            k if was == 1.0 && k < 1.0 => self.beats.push(Beat::Fold),
            _ => {}
        }
        if let Some(hard) = self.rig.caught() {
            self.beats.push(Beat::Caught { hard });
        }

        // ── 重心 ──
        let inv = Quat::from_rotation_y(-self.yaw);
        let loc = inv * self.accel;
        let going = inv * flat;
        let fast = ((v - 3.0) / 3.0).clamp(0.0, 1.0);
        let lean = loc.z * 0.0085 + going.z * (0.022 + 0.036 * fast) * (1.0 - 1.1 * self.carry) + 0.05 * self.carry * fast - self.kick.x * 0.5 + heavy * 0.10;
        // 刹步很短，身子要立刻往后坐
        let (lean, quick) = if a.brake.is_some() { (0.30, 24.0) } else { (lean, 13.0) };
        self.pitch.go(lean.clamp(-0.46, 0.34), quick, 0.55, dt);
        let bank = self.spin.clamp(-7.0, 7.0) * self.speed * 0.013 - loc.x * 0.0085 - going.x * 0.012;
        self.roll.go(bank.clamp(-0.36, 0.36), 12.0, 0.6, dt);
        // 胶囊体说停就停，身子还要往前冲一点再回来
        for (s, k) in self.drift.iter_mut().zip([loc.x, loc.z]) {
            s.go((-k * 0.0026).clamp(-0.085, 0.085) * (1.0 - 0.7 * self.stop) * a.grounded as u32 as f32, 13.0, 0.6, dt);
        }
        let brake = if v > 0.1 { (-self.accel.dot(flat) / v).max(0.0) } else { self.accel.length() };
        // 急停和掉头：身子坐下去，两脚叉开顶住
        let halt = plant || a.grounded && (a.brake.is_some() || brake > 17.0 && self.speed > 3.2);
        ease(&mut self.stop, halt as u32 as f32, if halt { 30.0 } else { 16.0 }, dt);
        let mut low = (brake * 0.0032).min(0.07) + self.stop * 0.06 + heavy * 0.05 + 0.035 * self.aim;
        if let Some(h) = a.held {
            // 东西在低处就弯下去够
            let bend = (a.feet.y + 0.75 - h.y).clamp(0.0, 0.5) * (1.0 - (self.heave - 0.25).clamp(0.0, 0.5) * 1.4);
            low += bend * 0.55;
        }
        if (0.0..1.3).contains(&self.blow) {
            // 跑着抡锤时腿顾着迈步，不蹲下去
            low += self.torso().2 * (1.0 - 0.8 * (v / 3.0).min(1.0));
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
            self.left = self.torso();
            self.blow = 0.0;
            self.from = self.grip;
        } else if a.swing > self.swing {
            // 重的抡得慢，跟着 swing 的快慢走
            self.rate = ((a.swing - self.swing) / dt.max(1e-4)).clamp(0.6, 2.6);
        }
        let old = self.blow;
        // 砸中时玩法让锤子顿一下，身子也顿住
        let stuck = a.swing == self.swing && a.swing < 0.999 && self.blow >= 0.44;
        self.blow += if stuck { 0.0 } else { dt * self.rate };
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
        self.glance(a, gap, dt);
        let work = if holds || shoving.is_some() {
            0.9
        } else if self.blow < 1.2 && a.tool == 1 {
            0.85
        } else if aiming {
            1.0
        } else {
            0.4 * (1..=5).contains(&a.tool) as u32 as f32
        };
        ease(&mut self.work, work, 14.0, dt);
        // 还要滑多远才停：刹步是匀减速，松手是越来越慢
        let slide = if a.brake.is_some() { Some(v * v / 90.0) } else { (halt && !plant && brake > 17.0).then_some(v / 16.0) };

        let m = Move {
            feet: a.feet,
            vel: a.vel,
            ground: a.grounded,
            swim: a.swim,
            climb: a.climb,
            glide: a.glide,
            hang: self.rig.legs(),
            yaw: self.yaw + self.hips,
            size: self.look.size,
            brace: self.brace.max(self.stop * 0.8),
            load: heavy.max(self.shove * (0.55 + 1.2 * self.hard)),
            slip: if shoving.is_some() { self.hard * smooth(0.45, 0.15, v) } else { 0.0 },
            back: self.shove * (0.10 + 0.36 * self.hard),
            leap: self.leap,
            halt: slide,
            limp: self.limp,
            sit: self.sit.0,
        };
        self.gait.update(&m, dt, &mut self.beats);
        self.ail.update(&a.plight, dt, &mut self.beats);
        // 左脚踩实的那一段：身子往疼的一边一歪，胯往下一沉
        let p = self.gait.at(0) / self.gait.duty;
        let go = (self.speed / 1.2).min(1.0) * (1.0 - self.air);
        ease(&mut self.sore, if p < 1.0 { (p * TAU / 2.0).sin() * self.limp * go } else { 0.0 }, 20.0, dt);
        self.doing.update(a.deed, dt, &mut self.beats);
        self.tool = a.tool;
        let stride = self.gait.sweep(1) * go;
        self.heft.update(a.grip, self.load, self.heave, a.feet, stride, dt);
        if self.mood.update(dt, self.time) {
            self.clips.play("startle");
        }
        // 用片段做的几件事。坐下和起身各放一遍，坐着的时候隔一会儿烤烤手
        let (now, sat) = (a.deed.map(|d| d.0).or(self.doing.force.map(|f| f.0)), self.doing.sat());
        self.clips.hold("wave", now == Some(Deed::Wave));
        let what = match now {
            Some(Deed::Talk) => Some("talk"),
            Some(Deed::Cheer) => Some("cheer"),
            Some(Deed::Rest) => Some("sit"),
            _ => self.heed.then_some("listen"),
        };
        // 一群人不会一齐做同一个
        let first = if self.lively { (self.own() * 97.0) as usize } else { 0 };
        self.clips.act(what, first, dt);
        self.clips.hold("warm", now == Some(Deed::Rest) && (5.0..8.0).contains(&self.doing.span().rem_euclid(9.0)));
        if (now == Some(Deed::Rest)) != self.seated {
            self.seated = !self.seated;
            if self.seated {
                self.clips.play("sit");
            } else if sat > 0.5 {
                self.clips.play("rise");
            }
        }
        self.fidget(a, dt);
        self.clips.update(dt);
    }
    /// 每个人自己的一个数，0 到 1，按长相来
    fn own(&self) -> f32 {
        (self.look.coat[0] * 7.3 + self.look.hair[1] * 11.9 + self.look.size * 5.1).fract()
    }
    /// 站久了伸个懒腰、挠挠头、往两边看看。一有事就收住
    fn fidget(&mut self, a: &Act, dt: f32) {
        if !self.lively {
            return;
        }
        let hands = a.deed.is_some() || self.doing.on > 0.0 || a.using || a.held.is_some() || a.swing < 1.0 || self.aim > 0.05 || self.shove > 0.05;
        // 站在地上的人也带着一点往下压的速度，只看水平的
        let body = a.vel.x.hypot(a.vel.z) > 0.1 || !a.grounded || a.swim || a.climb || self.heed || self.ail.busy() || self.mood.mien != Mien::Calm;
        if hands || body {
            // 每个人等的长短不一样，不会一起伸懒腰
            self.idle.0 = IDLE.0 + IDLE.1 * self.own();
            return self.clips.rest();
        }
        self.idle.0 -= dt;
        if self.idle.0 > 0.0 {
            return;
        }
        // 主角本来就会往两边看，见 glance
        self.clips.spare(&self.around, self.idle.1, self.look.pack, a.tool > 0);
        self.idle = (IDLE.0 + IDLE.1 * (self.time * 0.618).fract(), self.idle.1 + 1);
    }
    /// 抡锤时的身子。连着抡时从上一下没收完的地方接着来
    fn torso(&self) -> (f32, f32, f32) {
        let (a, b, k) = (self.left, body(self.blow), smooth(0.0, 0.20, self.blow));
        (mix(a.0, b.0, k), mix(a.1, b.1, k), mix(a.2, b.2, k))
    }
    /// 上身和头往哪边转：跟着视线走，站久了自己四处看看
    fn glance(&mut self, a: &Act, gap: f32, dt: f32) {
        let mut to = [0.0, gap.clamp(-1.0, 1.0) * 0.75];
        if self.look.pack && self.calm > 0.0 {
            to = [(gap * 0.42).clamp(-0.50, 0.50), gap.clamp(-1.25, 1.25)];
            if self.calm > 3.0 && !self.clips.sparing() {
                // 每五秒多挑一个方向看一会儿，再转回来
                let n = ((self.calm - 3.0) / 5.3).floor();
                let t = (self.calm - 3.0) / 5.3 - n;
                let k = smooth(0.0, 0.10, t) * (1.0 - smooth(0.42, 0.54, t));
                let way = ((n * 2.4 + 0.7).sin() * 1.6).clamp(-1.15, 1.15) * k * (1.0 - self.aim);
                to = [to[0] + way * 0.38, (to[1] + way).clamp(-1.3, 1.3)];
            }
        }
        for (p, (t, k)) in self.peek.iter_mut().zip(to.into_iter().zip([7.0, 15.0])) {
            ease(p, t * a.grounded.max(!self.look.pack) as u32 as f32, k, dt);
        }
    }
    /// 两只手都占着，或者坐着躺着：工具先别在背包上
    fn stowed(&self) -> bool {
        self.doing.both() || self.ail.down() || self.shove > 0.3
    }
    fn lower(&self) -> Lower {
        let (g, duty, sp) = (&self.gait, self.gait.duty, self.speed);
        let go = (sp / 1.2).min(1.0) * (1.0 - self.air) * (1.0 - self.swim);
        let run = ((sp - 2.4) / 3.0).clamp(0.0, 1.0);
        let still = (1.0 - go) * (1.0 - self.swim);
        // 走路时踩实那一刻胯最低，跑起来是腿撑到一半时最低
        let mid = (g.phase - duty * 0.5) * TAU;
        // 站着时重心慢慢在两脚之间换
        let shift = ((self.time * 0.55).sin() * 1.8).clamp(-1.0, 1.0) * 0.042 * still * (1.0 - self.aim);
        Lower {
            go,
            run,
            still,
            stride: g.sweep(1) * go,
            tip: mid.cos() * go * mix(0.045, 0.11, run) - shift * 2.2,
            sway: shift + mid.cos() * 0.026 * go * (1.0 - 0.4 * run),
            bounce: (mid * 2.0).cos() * mix(0.018, -0.058, run) * go,
            shift,
        }
    }
    fn upper(&self, a: &Act) -> Upper {
        let tooled = (1..=5).contains(&a.tool) && a.held.is_none() && !a.glide && !self.rig.folding() && !a.climb && !self.stowed();
        let blow = tooled && a.tool == 1 && self.blow < 1.6;
        let two = (2..=4).contains(&a.tool) as u32 as f32;
        let swung = if blow { self.torso() } else { (0.0, 0.0, 0.0) };
        // 侧着身子举杖；跑着抡锤时身子本来就往前倾，少弯一点腰
        let side = self.aim * (1.0 - self.carry) * if a.tool == 1 { 0.0 } else { 0.24 - 0.14 * two };
        Upper { work: self.work, twist: side + swung.0, lean: swung.1 * (1.0 - 0.5 * (self.speed / 4.0).min(1.0)), two, tooled, blow }
    }
    fn over(&self, a: &Act, first: bool) -> Over {
        let hold = 1.0 - 0.7 * first as u32 as f32;
        // 腾空：蹬出去时挺胸，落下来时俯身找地
        let rise = smooth(0.5, 4.5, a.vel.y) * self.air;
        let drop = smooth(0.5, -4.5, a.vel.y) * self.air;
        let fast = (self.speed / 6.0).min(1.0);
        // 起跳的头几帧胯还沉着，脚蹬在地上，然后一下子挺直
        let coil = smooth(0.0, 0.018, self.leap) * (1.0 - smooth(0.040, 0.12, self.leap)) * 0.24 * hold;
        // 吊在布底下时另算：身子是荡开的，不是自己俯下去的
        let own = 1.0 - self.rig.fly;
        let (rise, drop) = (rise * own, drop * own);
        let arch = 0.10 * rise - 0.17 * drop - 0.12 * fast * self.air * own - coil * 1.6 + self.rig.fore() * 0.22 - 0.10 * self.rig.land - 0.22 * self.rig.sag();
        // 举着跑：迎着风往前顶
        let arch = arch - 0.10 * fast * self.rig.on * own;
        Over {
            lean: (self.pitch.x + arch + self.stop * 0.20) * hold - self.drop.x.max(0.0) * 1.25 - self.swim * 0.5 - 0.02,
            roll: self.roll.x,
            // 转身时肩膀先过去；后坐力把肩膀往后带
            twist: self.turn * 0.035 + self.peek[0] * hold - self.hips * 0.25 + self.kick.x * 0.6 + self.rig.lead(),
            rise,
            drop,
            coil,
            breath: (self.time * 1.9).sin(),
        }
    }
    /// 拼出身体。first 为第一人称：不画头和躯干上半部
    pub fn build(&mut self, a: &Act, ground: impl Fn(f32, f32) -> f32, first: bool) -> Vec<Extra> {
        let mut b = Body { out: vec![] };
        let own = a.wield;
        let a = &self.bare(&a.own());
        self.hilt = None;
        let me = self.look.clone();
        let (coat, trouser) = (me.coat, me.trouser);
        let base = Quat::from_rotation_y(self.yaw);
        // 第一人称时身体略后移，低头能看见自己
        let feet = a.feet + if first { base * vec3(0.0, 0.0, 0.13) } else { Vec3::ZERO };
        let sp = self.speed;
        // 四层各算各的，在这里合到一起
        let (low, up, over) = (self.lower(), self.upper(a), self.over(a, first));
        // 手上越忙，身上的状况越不许动手
        let free = (1.0 - smooth(0.42, 0.85, self.work)) * (1.0 - self.carry) * (1.0 - self.swim) * !(a.glide || a.climb) as u32 as f32;
        let ail = self.ail.pose(free * (1.0 - self.doing.on), low.still);
        // 准星没指着手边的东西时，捡和喝当作在地上，绑当作拿在手里
        let d = a.target - a.feet;
        let high = if vec2(d.x, d.z).length() < 1.4 { d.y } else if self.doing.what == Deed::Lash { 1.2 } else { 0.0 };
        let mut job = self.doing.pose(high, low.go);
        if first {
            // 眼睛不跟着弯腰，身子也就不弯
            (job.lean, job.sink, job.bend) = (0.0, 0.0, 0.0);
        }
        // 推东西：越使劲身子越平，屁股往后撤，脚蹬在后面；东西矮就弯下去够
        let shove = self.shove * (1.0 - self.carry);
        let reach = smooth(1.15, 0.45, self.face.0.y);
        // 使着大劲时身子微微打颤
        let shake = (self.time * 31.0).sin() * 0.006 * shove * smooth(0.6, 1.0, self.hard);
        if !first {
            job.lean -= shove * (0.27 + 0.47 * self.hard + 0.42 * reach) + shake;
            job.sink += shove * (0.01 + 0.05 * self.hard + 0.17 * reach);
            job.nod -= shove * (0.10 + 0.22 * self.hard);
        }
        // 分量：弯腰拿、慢慢起、往后仰着抱、扔出去收势
        let toil = if first { heft::Toil::default() } else { self.heft.pose(self.carry, self.time) };
        // 受惊：抱着头蹲低。跑着的时候只举着手
        let afraid = self.mood.afraid() * (1.0 - low.go);
        job.lean += toil.lean - 0.42 * afraid;
        job.sink += toil.sink + 0.17 * afraid;
        job.twist += toil.twist;
        job.nod += toil.nod + 0.35 * afraid;
        // 动作片段：第一人称时只有手跟着动，眼睛不晃
        let clip = self.clips.pose(up.tooled);
        if !first {
            job.lean -= clip.chest.x;
            job.twist += clip.chest.y;
            job.nod += clip.head.x;
            job.sink -= clip.hips.y * LEG * 2.0;
        }
        let set = if first { Vec3::ZERO } else { clip.hips * LEG * 2.0 };
        let (sit, lie) = (job.sit.max(ail.sit), ail.lie);
        (self.limp, self.sit) = (ail.limp, (sit, lie));
        let sore = self.sore;
        let Lower { go, run, still, stride, tip, sway, bounce, shift } = low;
        let Over { rise, drop, coil, breath, .. } = over;
        let hold = 1.0 - 0.7 * first as u32 as f32;
        let mut hip_y = HIP - coil - 0.035 * go - 0.02 * run - self.drop.x.clamp(-0.05, 0.40) + bounce + breath * 0.003 * still - ail.sink - job.sink - 0.040 * sore;
        let w = |l: Vec3| feet + base * l;
        let (hx, hz) = (sway + self.drift[0].x * hold + set.x, -set.z + (self.drift[1].x + self.drop.x.max(0.0) * 0.30) * hold + 0.20 * sit + 0.12 * job.bend + toil.back + 0.10 * afraid + shove * (0.17 + 0.23 * self.hard + 0.08 * reach) * hold);
        // 坐着、躺着时量屁股和头底下的地
        let flat = (a.feet.y - ground(a.feet.x, a.feet.z)).abs() < 0.16;
        let under = |z: f32| if flat { let p = w(vec3(0.0, 0.0, z)); (ground(p.x, p.z) - a.feet.y).clamp(-0.3, 0.3) } else { 0.0 };
        let (seat, pillow) = if sit > 0.0 { (under(hz), under(hz + 0.65)) } else { (0.0, 0.0) };
        // 弯腰去够手里的东西时蹲得再低，屁股也不坐到地上
        if !first {
            hip_y = mix(hip_y, hip_y.max(0.44), self.carry);
        }
        hip_y = mix(hip_y, 0.125 + seat + breath * 0.002, sit);
        // 迈哪条腿，哪边的胯就往前送；悬空的那边往下掉
        let pelvis = base * Quat::from_rotation_y(self.hips * 0.75 + stride * mix(0.10, 0.17, run)) * Quat::from_rotation_z(tip);

        // ── 腿 ──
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
        let top = |k: usize, y: f32| w(vec3(hx, y, hz)) + pelvis * vec3((k as f32 * 2.0 - 1.0) * 0.092, -0.01, 0.0);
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
        let mut knees = [Vec3::ZERO; 2];
        for k in 0..2 {
            let s = k as f32 * 2.0 - 1.0;
            let f = self.gait.feet[k];
            let (mut foot, q) = ankle(k, heel[k]);
            let top = top(k, hip_y);
            // 坐着时膝盖朝上支着
            let pole = vec3(s * 0.10, 0.0, -1.0).lerp(vec3(s * 0.22, 1.0, -0.1), sit);
            let knee = joint(top, &mut foot, LEG, LEG, Quat::from_rotation_y(self.yaw + wrap(f.yaw - self.yaw) * 0.6) * pole);
            knees[k] = knee;
            let side = Quat::from_rotation_y(self.yaw + wrap(f.yaw - self.yaw) * 0.6) * Vec3::X;
            let thigh = if me.has("robe") { coat } else { trouser };
            b.leg(top, knee, foot, side, q, thigh, if me.pack { LEATHER } else { trouser });
        }

        // ── 躯干 ──
        let flop = 1.52 - ((pillow - seat) / 0.65).atan();
        let lean = mix((up.lean + over.lean) * mix(1.0, 0.25, sit) + (ail.lean + job.lean) * hold - 0.10 * job.sit * (1.0 - lie), flop, lie);
        let spine = base
            * Quat::from_rotation_y(self.hips * 0.25)
            * Quat::from_rotation_z(over.roll + shift * 1.3 - tip * mix(0.75, 1.0, up.work) * go + (ail.roll + 0.13 * sore + toil.roll - clip.chest.z) * hold)
            * Quat::from_rotation_x(lean + breath * 0.014 * still);
        // 肩与胯反向扭转；手上有活时上身稳住，只有胯在扭
        let wind = -stride * mix(0.16, 0.56, run) * (1.0 - 0.8 * up.work) + (up.twist + over.twist) * (1.0 - lie) + (ail.twist + job.twist) * hold;
        let twist = Quat::from_rotation_y(wind);
        let chest = |l: Vec3| hip + spine * (vec3(0.0, CHEST, 0.0) + twist * l);
        let chest_q = spine * twist;
        let mut crown = (chest(vec3(0.0, 0.5, 0.0)), chest_q);
        let mut pack = None;
        let hem = pelvis * Quat::from_rotation_z(self.roll.x * 0.4) * Quat::from_rotation_x(lean * 0.35);
        if first {
            b.block(hip + hem * vec3(0.0, 0.020, 0.0), hem, vec3(0.176, 0.062, 0.100), trouser);
        } else {
            b.trunk(hip, hem, chest(Vec3::ZERO), chest_q, &me);
            if me.pack {
                // 背包、铺盖卷和背带
                let gold = [0.80, 0.62, 0.26];
                // 坐下、昏倒时背包滑到身边靠着
                let off = smooth(0.35, 0.95, sit);
                let rest = w(vec3(-0.46, 0.245 + under(0.30), 0.30));
                let (at, pq) = (chest(vec3(0.0, 0.020, 0.186)).lerp(rest + base * vec3(0.0, 0.10, 0.0) * (off * (1.0 - off)), off), chest_q.slerp(base * Quat::from_rotation_y(0.5), off));
                let p = |x: f32, y: f32, z: f32| at + pq * vec3(x, y, z);
                b.block(at, pq, vec3(0.135, 0.150, 0.070), [0.62, 0.42, 0.20]);
                b.block(p(0.0, 0.110, 0.008), pq, vec3(0.142, 0.045, 0.078), LEATHER);
                b.block(p(0.0, 0.050, 0.082), pq, vec3(0.022, 0.036, 0.008), gold);
                // 滑翔布平时卷成铺盖卷，张开时背上就没有它了
                if self.rig.open < 0.12 {
                    b.pin(p(0.0, -0.202, -0.010), pq, 0.052, 0.165, [0.80, 0.74, 0.58]);
                }
                for s in [-1.0f32, 1.0] {
                    b.block(p(s * 0.090, -0.202, -0.010), pq, vec3(0.012, 0.055, 0.055), LEATHER);
                    if off < 0.05 {
                        b.block(chest(vec3(s * 0.135, 0.030, -0.114)), chest_q, vec3(0.016, 0.168, 0.008), LEATHER);
                        b.block(chest(vec3(s * 0.135, 0.203, 0.0)), chest_q, vec3(0.016, 0.008, 0.118), LEATHER);
                    }
                }
                pack = Some((at, pq));
            }
            if let Some(scarf) = me.scarf {
                // 围巾，尾巴随速度飘起
                b.put(1, chest(vec3(0.0, 0.214, 0.0)), chest_q, vec3(0.142, 0.026, 0.126), scarf, PLASTIC, 0.92);
                let mut p = chest(vec3(-0.158, 0.205, 0.085));
                for k in 0..3 {
                    let fly = (sp * 0.16 + self.air * 0.5).min(1.0);
                    let wave = (self.time * (4.0 + sp) - k as f32 * 1.1).sin() * (0.05 + 0.16 * fly);
                    let d = base * vec3(wave - 0.10, -1.0 + 0.9 * fly + wave * 0.5, 0.30 + fly).normalize();
                    // 躺着时摊在地上
                    let d = d.lerp(base * vec3(-0.95, 0.0, 0.3), lie).normalize_or(d);
                    let q = p + d * 0.125;
                    b.block((p + q) / 2.0, base * Quat::from_rotation_arc(Vec3::NEG_Y, base.inverse() * d), vec3(0.042, 0.066, 0.013), scarf);
                    p = q;
                }
            }
            // 头：转向视线方向
            let gaze = self.peek[1] + self.rig.lead() * 1.4;
            let hq = base * Quat::from_rotation_y(gaze) * Quat::from_rotation_z(self.roll.x * 0.35) * Quat::from_rotation_x((a.pitch * 0.6 + self.rig.fore() * 0.9).clamp(-0.4, 0.8) - self.drop.x.max(0.0) * 0.5 - self.rig.sag() * 0.45 - ail.nod - job.nod) * Quat::from_rotation_y(ail.shake + clip.head.y) * Quat::from_rotation_z(-clip.head.z);
            // 躺着时头枕在地上，跟着身子
            let hq = hq.slerp(chest_q * Quat::from_rotation_z(0.18), lie);
            let shut = ail.shut.max(if job.sit > 0.9 { 0.35 } else { 0.0 });
            let blink = if (self.time * 0.31).fract() < 0.03 && ail.wide < 0.5 { 0.15 } else { 1.0 + 0.45 * ail.wide - 0.45 * ail.frown * (1.0 - ail.wide) };
            let blink = mix(blink, 0.12, shut);
            // 抡锤、瞄准、搬重物时压低眉毛
            let effort = if self.blow < 0.7 && a.tool == 1 { 1.0 } else { (self.aim * 0.7).max((self.load / 60.0).min(1.0) * self.carry).max(shove * self.hard) };
            let effort = effort.max(ail.frown * 0.8);
            let mid = chest(vec3(0.0, 0.215, 0.0)) + hq * vec3(0.0, 0.152, -0.004);
            self.mouth = (feet + (mid + hq * vec3(0.0, -0.075, -0.19) - feet) * me.size, hq * Vec3::NEG_Z);
            crown = (mid + hq * vec3(0.0, 0.17, 0.02), hq);
            let mut face = self.mood.face;
            // 身上难受的时候，那边说了算
            let pain = ail.frown.max(ail.wide).max(ail.shut);
            face.eye = mix(face.eye * if blink < 0.5 { blink } else { 1.0 }, blink, pain.max((blink < 0.5) as u32 as f32));
            face.frown = face.frown.max(effort * (1.0 - ail.shut));
            face.smile = mix(face.smile, -0.4, pain.max(effort * 0.8));
            face.open = face.open.max(ail.wide * 0.7) * (1.0 - ail.shut);
            face.brow = face.brow.max(ail.wide);
            (face.eye, face.brow, face.open) = (face.eye + clip.face.x, (face.brow + clip.face.y).min(1.2), (face.open + clip.face.z).min(1.0));
            b.head(mid, hq, &me, &face);
            b.plaster(mid, hq, smooth(0.36, 0.46, self.ail.now.hurt));
        }

        // ── 手臂 ──
        // 吊着时整个身子绕握把荡开。第一人称少荡一点，低头看见的腿不乱跑
        let sail = self.rigged();
        let grip = sail.map_or(feet, |s| s.grip());
        let tilt = if sail.is_some() { Quat::IDENTITY.slerp(self.rig.tilt(self.yaw), if first { 0.5 } else { 1.0 }) } else { Quat::IDENTITY };
        let look = base * Quat::from_rotation_y(wrap(a.look_yaw - self.yaw)) * Quat::from_rotation_x(a.pitch);
        // 第一人称做事时两只胳膊往前上方挪，手才进得了画面。肩膀反正看不见
        let mut near = if first { (look * vec3(0.0, 0.0, -0.20) + Vec3::Y * 0.19) * job.on * (1.0 - job.sit) } else { Vec3::ZERO };
        if first && shove > 0.0 {
            // 身子不弯，矮东西够不着，肩膀就往那边挪到够得着
            let d = a.feet + self.face.0 - chest(SHOULDER.with_x(0.0));
            near += d * (1.0 - 0.44 / d.length().max(0.44)) * shove;
        }
        if let (true, Some(h)) = (first, a.held) {
            // 抱着东西也一样，肩膀挪到两只手扶得住它的地方
            let d = h - chest(SHOULDER.with_x(0.0));
            near += d * (1.0 - 0.52 / d.length().max(0.52)) * self.carry;
        }
        // 握着工具时整条胳膊往前送，手和袖口都在画面里
        let fore = if first && up.tooled { look * vec3(-0.08, 0.13, -0.30) } else { Vec3::ZERO };
        let near = near + fore * (1.0 - job.on.max(shove).max(self.carry).min(1.0));
        let shoulder = |s: f32| chest(vec3(s * SHOULDER.x, SHOULDER.y + breath * 0.005 * still, SHOULDER.z)) + if up.tooled && s > 0.0 { fore } else { near };
        // 吊着时胳膊够不着，整个人就被提上去一点，手不离握把
        let hoist = sail.map_or(Vec3::ZERO, |l| {
            [-1.0f32, 1.0].iter().zip(l.hold).map(|(s, p)| {
                let d = grip + tilt.inverse() * (p - grip) - shoulder(*s);
                d * (1.0 - 0.545 / d.length().max(0.545))
            }).sum::<Vec3>() * 0.75 * self.rig.fly
        });
        let Upper { work, two, tooled, blow, .. } = up;
        let fast = (sp / 6.0).min(1.0);
        // 两肩中间，不跟着拧腰晃，抡锤和举法杖都从这里量
        // 第一人称时抬高一点，工具才留在视野里
        let raise = Vec3::Y * 0.07 * first as u32 as f32;
        // 身子一颠一颠，胳膊把它吸收掉，手里的东西走得平
        let neck = hip + spine * vec3(0.0, CHEST + SHOULDER.y, 0.0) + raise - Vec3::Y * bounce * 0.7 * work * hold + fore;
        let mut hands = [Vec3::ZERO; 2];
        // 工具的朝向：握法先定，左手才知道扶哪里
        let beat = -self.gait.sweep(1) * go;
        let easy = if first { look * vec3(-0.05, 0.75, -0.6).normalize() } else { base * Quat::from_rotation_x(self.pitch.x * 0.8 - self.drift[1].x * 2.5 - beat * 0.22 * run) * vec3(0.10, 0.93, -0.35).normalize() };
        let mut d = easy;
        for (k, s) in [(1usize, 1.0f32), (0, -1.0)] {
            // 手臂垂着，和同侧的腿反着摆；跑得越快肘弯得越紧
            let sw = -self.gait.sweep(k) * go;
            let swing = sw * mix(0.16 + 0.10 * sp, 1.05, run) + 0.10 * run * go - self.drift[1].x * 5.0 + self.stop * 0.35;
            let bend = 0.22 + 0.02 * breath + go * 0.18 + 1.15 * run * go + (sw * 0.45 * run).max(-0.2) + self.drop.x.max(0.0) * 1.2;
            let out = s * (0.13 + self.drop.x.max(0.0) * 0.8 + 0.10 * run * go + 0.16 * self.stop);
            let part = |t: f32| vec3(0.0, -t.cos(), -t.sin());
            let hang = part(swing) * 0.27 + part(swing + bend) * 0.25 + vec3(out * 0.62 - s * 0.13 * run * go * (0.5 + 0.5 * sw), 0.0, 0.0);
            let mut hand = shoulder(s) + base * hang;
            // 腾空：蹲的时候手甩在身后，蹬起来往上带，最高点张开，落下时撑在两边找平衡。
            // 跑着跳时手和腿相反，一前一后
            let lead = if self.gait.lead() == k { 1.0 } else { -1.0 };
            let back = vec3(s * 0.16, -0.36, 0.26);
            let up = vec3(s * 0.20, 0.16, -0.38);
            let open = vec3(s * 0.43, 0.10, -0.06);
            let brace = vec3(s * 0.40, -0.10 + 0.05 * s, -0.16);
            let split = vec3(s * 0.26, -0.10 - 0.06 * lead, 0.34 * lead);
            let fly = open.lerp(up, rise).lerp(brace, drop);
            let fly = fly.lerp(split, fast * (1.0 - 0.75 * drop)).lerp(back, 1.0 - smooth(0.03, 0.12, self.leap));
            let k_air = self.air.max((1.0 - smooth(0.0, 0.10, self.leap)) * !a.grounded as u32 as f32);
            hand = hand.lerp(shoulder(s) + base * fly, k_air * 0.95);
            let ph = self.gait.phase * TAU;
            let stroke = vec3(s * (0.34 + 0.14 * ph.sin()), 1.00, -0.34 + 0.16 * ph.cos());
            hand = hand.lerp(w(stroke), self.swim);
            if a.climb {
                hand = w(vec3(s * 0.25, 1.35 - 0.22 * (ph + if s > 0.0 { 0.0 } else { TAU / 2.0 }).sin(), -0.36));
            }
            if tooled && s > 0.0 {
                // 工具竖在身侧，跑动时跟着手晃
                let ready = shoulder(1.0) + base * vec3(mix(0.06, 0.09, run), mix(-0.36, -0.31, run) + bounce + 0.05 * sw * run, mix(-0.25, -0.17, run) - sw * mix(0.10, 0.15, run)) + base * vec3(0.05, 0.10 * rise, 0.06) * self.air;
                // 第一人称时举到视野里
                let ready = if first { shoulder(1.0) + raise + look * vec3(0.06, -0.10 + bounce, -0.42) } else { ready };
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
            if self.ail.any() && !(tooled && s > 0.0) {
                hand = ailing(hand, &ail, s, tooled, (chest, chest_q, crown, first));
            }
            if job.on > 0.0 || sit > 0.0 {
                hand = if first && job.on > 0.0 && job.sit == 0.0 {
                    // 第一人称时在眼前做，看得见手
                    self.doing.close(s, tooled).map_or(hand, |p| hand.lerp(neck - fore + near + look * p, job.on))
                } else {
                    self.chore(hand, &job, s, tooled, a.target, (chest, w, crown, shoulder(s)))
                };
            }
            hand = feet + base * self.doing.ease_hand(k, base.inverse() * (hand - feet));
            if clip.moves(k) {
                // 第一人称时只有坐着才照片段摆手，别的动作在眼前另有一套
                let most = if first { job.sit } else { 1.0 } * (1.0 - self.carry);
                let arm = (shoulder(s), chest_q, 0.52);
                hand = clip.hand(k, hand, most, &[arm, (crown.0, crown.1, 0.52), (knees[k], base, 0.52)]);
            }
            if sit > 0.0 {
                // 昏着：两只手摊在身子两边
                hand = hand.lerp(chest(vec3(s * 0.46, -0.16, 0.02)), if self.ail.down() { sit.max(lie) } else { 0.0 });
            }
            hand += base * ail.shiver * if s > 0.0 { 1.0 } else { -1.0 };
            if let Some(h) = a.held {
                let side = look * Vec3::X * s * 0.13;
                let to = h - (h - shoulder(s)).normalize_or(Vec3::Y) * 0.16 + side;
                let grip = a.grip.and_then(|g| if first { flank(g, shoulder(s), look, s) } else { None }.or_else(|| palm(g, shoulder(s), look, s)));
                let to = grip.unwrap_or(to);
                hand = hand.lerp(to, self.carry);
            }
            if self.heft.tend > 0.01 && a.held.is_none() {
                // 放下去的东西，两只手扶着送到地上
                let g = self.heft.rest;
                let near = palm(g, shoulder(s), look, s).unwrap_or(g.0 - (g.0 - shoulder(s)).normalize_or(Vec3::Y) * 0.16 + look * Vec3::X * s * 0.13);
                hand = hand.lerp(near, self.heft.tend * (1.0 - self.carry));
            }
            // 受惊：蹲着抱头；跑着时手举在头两边乱摆
            let mood = self.mood.afraid() * !tooled as u32 as f32;
            if mood > 0.01 && !first {
                let run = chest(vec3(s * (0.26 + 0.07 * (self.time * 13.0 + s).sin()), 0.50 + 0.05 * (self.time * 17.0 + s * 2.0).sin(), -0.10));
                hand = hand.lerp((crown.0 + crown.1 * vec3(s * 0.20, 0.06, -0.10)).lerp(run, low.go), mood);
            }
            if shove > 0.0 {
                // 手掌平贴在那一面上，比肩低一点；东西矮就按在上沿
                let (at, out) = (a.feet + self.face.0, self.face.1);
                let across = Vec3::Y.cross(out) * s * 0.17;
                let y = at.y.min(shoulder(s).y - 0.10);
                hand = hand.lerp(vec3(at.x, y, at.z) + across + out * 0.045, smooth(0.0, 0.9, shove));
            }
            if self.toss < self.heft.follow() {
                // 两手往前一推，再垂下来；轻的是右手甩出去，左手往后带
                let one = heft::light(self.heft.thrown);
                let end = mix(0.45, self.heft.follow(), 1.0 - one);
                let k = smooth(0.0, 0.07, self.toss) * (1.0 - smooth(end * 0.36, end, self.toss));
                let both = shoulder(s) + look * vec3(-s * 0.06, 0.08, -0.50);
                let (at, on) = heft::fling(self.toss, self.heft.follow());
                let (at, on) = if s > 0.0 { (neck + near + look * at, on) } else { (shoulder(s) + base * vec3(-0.20, -0.30, 0.22), on * 0.8) };
                hand = hand.lerp(both, k * (1.0 - one)).lerp(at, on * one);
            }
            if let Some(l) = &sail {
                // 握把在世界里不动，身子绕着它荡，所以先往回转
                let bar = grip + tilt.inverse() * (l.hold[k] - grip) - hoist;
                // 从背上抽出来、往背上塞的时候，手从身侧后方绕过去
                let t = if self.rig.open > 0.0 { smooth(0.1, 0.8, self.rig.open) } else { 1.0 };
                let bar = (shoulder(s) + base * vec3(s * 0.26, 0.04, 0.20)).lerp(bar, t) + base * vec3(s * 0.22, 0.0, 0.0) * (t * TAU / 2.0).sin();
                // 掌心比手腕往前四厘米，杆要落在掌心里
                hand = hand.lerp(bar - (bar - shoulder(s)).normalize_or(Vec3::Y) * 0.042, smooth(0.0, 0.9, self.rig.on));
            }
            let sh = shoulder(s);
            let elbow = joint(sh, &mut hand, 0.27, 0.25, base * vec3(s * 0.55, -0.7, 0.55).lerp(vec3(s * 0.7, 0.8, 0.5), lie));
            // 有柄就夹住柄，没有就让夹口朝前
            let hold = if tooled && (s > 0.0 || hand.distance(hands[1] - d * 0.15) < 0.10) {
                d
            } else if shove > 0.4 {
                Vec3::Y - self.face.1 * 0.3
            } else if let Some(l) = &sail {
                tilt.inverse() * (l.turn * Vec3::X)
            } else {
                base * vec3(0.0, 0.25, -1.0)
            };
            hands[k] = b.arm(sh, elbow, hand, chest_q, hold, coat, if me.pack { LEATHER } else { trouser }, me.skin);
        }
        self.grip = (look.inverse() * (hands[1] - neck), look.inverse() * d);
        self.doing.joined();

        // 到这里都是身体，后面是手里的东西
        let flesh = b.out.len();
        self.stuff(&mut b, &job, tooled, hands, pack, own);
        if let (Some((at, q)), true, true) = (pack, self.stowed(), own) {
            let q = q * Quat::from_rotation_z(-0.32);
            self.hilt = Some((at + q * vec3(0.10, -0.34, 0.095), q));
        }
        // ── 右手里的工具 ──
        self.tip = hands[1];
        if tooled {
            let hand = hands[1];
            let q = Quat::from_rotation_arc(Vec3::Y, d);
            let wood = [0.42, 0.27, 0.15];
            let side = (look * Vec3::X).cross(d).normalize_or(Vec3::Z);
            let hq = Quat::from_mat3(&Mat3::from_cols(d.cross(side), d, side));
            let hq = if hq.is_finite() { hq.normalize() } else { q };
            if own {
                self.hilt = Some((hand, hq));
                self.tip = hand + d * 0.47;
            } else if a.tool == 1 {
                b.put(1, hand + d * 0.12, q, vec3(0.018, 0.36, 0.018), wood, PLASTIC, 1.0);
                b.put(0, hand + d * 0.47, hq, vec3(0.055, 0.055, 0.115), [0.42, 0.43, 0.45], 3, 2.0);
                self.tip = hand + d * 0.47;
            } else {
                let (c, g) = GEMS[a.tool - 2];
                b.put(1, hand + d * 0.07, q, vec3(0.016, 0.30, 0.016), wood, PLASTIC, 1.0);
                b.put(1, hand + d * 0.36, q, vec3(0.026, 0.025, 0.026), [0.72, 0.52, 0.24], 3, 1.3);
                b.put(2, hand + d * 0.42, q, vec3(0.036, 0.050, 0.036), c, 0, 3.0);
                b.out.last_mut().unwrap().glow = g;
                self.tip = hand + d * 0.45;
            }
        }
        if self.ail.any() {
            // 火苗长在肩上、背上、头顶、两只小臂和腰侧。第一人称只留手臂和腰上的，不挡眼睛
            let back = if me.pack { 0.255 } else { 0.115 };
            let c = |x: f32, y: f32, z: f32| chest(vec3(x, y, z));
            let (l, r) = (chest_q * Vec3::NEG_X, chest_q * Vec3::X);
            // 第一人称时火苗靠近手，举着工具也看得见自己着火
            let up = if first { 0.10 } else { 0.35 };
            let mut spots = vec![(hands[0].lerp(shoulder(-1.0), up) + Vec3::Y * 0.04, l, 0.10), (hip + hem * vec3(0.175, 0.0, 0.02), r, 0.12), (hands[1].lerp(shoulder(1.0), up) + Vec3::Y * 0.04, r, 0.10), (hip + hem * vec3(-0.175, 0.03, 0.02), l, 0.12)];
            if !first {
                let b = chest_q * Vec3::Z;
                spots.splice(0..0, [(c(0.17, 0.19, 0.02), r, 0.15), (c(-0.05, 0.05, back), b, 0.17), (c(-0.18, 0.19, -0.01), l, 0.14)]);
                spots.extend([(crown.0 + crown.1 * vec3(0.03, 0.02, 0.0), Vec3::ZERO, 0.17), (c(0.09, -0.12, back), b, 0.14), (c(0.10, 0.02, -0.11), -b, 0.12), (crown.0 + crown.1 * vec3(-0.07, -0.02, 0.05), l, 0.12)]);
            }
            // 冰柱挂在袖口、背包底下和帽檐前
            let mut hang = vec![hands[0].lerp(shoulder(-1.0), 0.30) - Vec3::Y * 0.045, hands[1].lerp(shoulder(1.0), 0.30) - Vec3::Y * 0.045, hip + hem * vec3(0.12, -0.05, -0.09), hip + hem * vec3(-0.09, -0.05, -0.095)];
            if !first {
                hang.extend([-0.10, -0.03, 0.09].map(|x| crown.0 + crown.1 * vec3(x, -0.045, -0.178)));
                hang.extend([c(0.10, -0.13, back - 0.03), c(-0.07, -0.13, back - 0.03)]);
            }
            self.ail.dress(&mut b, (me.skin, flesh), (&spots, &hang), a.vel);
        }
        // 布卷平时就捆在背包底下
        let roll = (chest(vec3(0.0, -0.18, if me.pack { 0.176 } else { 0.12 })), chest_q);
        self.rig.back = (roll.0 - feet, roll.1);
        if let Some(s) = &sail {
            let turn = |p: Vec3| grip + tilt * (p + hoist - grip);
            for e in &mut b.out {
                // 胯以下另外荡开一点，越往下越多
                let k = ((hip.y - e.pos.y) / 0.75).clamp(0.0, 1.0);
                if k > 0.0 {
                    let q = self.rig.bend(self.yaw, k);
                    (e.pos, e.rot) = (hip + q * (e.pos - hip), q * e.rot);
                }
                (e.pos, e.rot) = (turn(e.pos), tilt * e.rot);
            }
            self.mouth = (turn(self.mouth.0), tilt * self.mouth.1);
            self.rig.back = (turn(roll.0) - feet, tilt * roll.1);
            if self.rig.open > 0.02 {
                for (p, q, r) in sail::struts(s, &self.rig.cloth(self.time)) {
                    b.limb(p, q, r, r, LEATHER, 0);
                }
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
    /// 手上的事让手去哪。拿着工具时用左手做；绑东西两只手一起
    #[allow(clippy::type_complexity)]
    fn chore(&self, hand: Vec3, job: &deed::Chore, s: f32, tooled: bool, target: Vec3, (chest, w, crown, shoulder): (impl Fn(Vec3) -> Vec3, impl Fn(Vec3) -> Vec3, (Vec3, Quat), Vec3)) -> Vec3 {
        let k = self.doing.k;
        let busy = if tooled { s < 0.0 } else { s > 0.0 };
        // 够得着就伸向准星指的东西，够不着就在身前做个样子
        let near = |p: Vec3| {
            let d = target - p;
            if vec2(d.x, d.z).length() < 0.9 && d.length() < 1.3 { target } else { p }
        };
        let side = Vec3::X * s;
        let to = match self.doing.what {
            Deed::Pick if busy => {
                let reach = smooth(0.0, 0.42, k) * (1.0 - smooth(0.52, 0.75, k));
                let up = chest(side * 0.10 + vec3(0.0, -0.10, -0.32));
                Some(up.lerp(near(w(side * 0.10 + vec3(0.0, 0.10, -0.52))), reach))
            }
            Deed::Bag if busy => {
                let back = smooth(0.18, 0.52, k) * (1.0 - smooth(0.74, 1.0, k));
                // 从肩膀外侧绕到身后，不穿过身子
                let (a, m, c) = (chest(side * 0.12 + vec3(0.0, -0.10, -0.34)), shoulder + (chest(side * 0.9) - chest(Vec3::ZERO)) * 0.20 + Vec3::Y * 0.22, chest(side * 0.17 + vec3(0.0, 0.27, 0.20)));
                Some(a.lerp(m, back).lerp(m.lerp(c, back), back))
            }
            Deed::Lash => {
                let (turn, tug) = self.doing.wind();
                let mid = chest(vec3(0.0, -0.10, -0.33));
                let mid = mid.lerp(near(mid), 0.35);
                // 一只手攥住，另一只绕着它转；最后往两边一勒
                let round = if s > 0.0 { vec3(0.05 + 0.055 * turn.cos(), 0.075 * turn.sin(), 0.055 * turn.cos()) } else { vec3(-0.075, -0.01, 0.0) };
                let pull = vec3(s * 0.21, 0.05, 0.05);
                Some(mid + chest(round.lerp(pull, tug)) - chest(Vec3::ZERO))
            }
            Deed::Eat if busy => {
                let mouth = crown.0 + crown.1 * vec3(s * 0.02, -0.285, -0.235);
                Some(chest(side * 0.13 + vec3(0.0, -0.09, -0.32)).lerp(mouth, self.doing.sip()))
            }
            Deed::Drink => {
                let dip = smooth(0.0, 0.20, k) * (1.0 - smooth(0.28, 0.42, k));
                let mouth = crown.0 + crown.1 * vec3(s * 0.055, -0.30, -0.225);
                let rest = chest(side * 0.055 + vec3(0.0, -0.08, -0.34));
                (busy || !tooled).then(|| rest.lerp(near(w(side * 0.055 + vec3(0.0, 0.10, -0.50))) + chest(side * 0.055) - chest(Vec3::ZERO), dip).lerp(mouth, self.doing.sip()))
            }
            _ => None,
        };
        to.map_or(hand, |t| hand.lerp(t, job.on))
    }
    /// 做事时手里冒出来的东西：绳圈、吃的、捧着的水；收起来的工具别在背包上
    fn stuff(&self, b: &mut Body, job: &deed::Chore, tooled: bool, hands: [Vec3; 2], pack: Option<(Vec3, Quat)>, own: bool) {
        let (k, mid) = (self.doing.k, (hands[0] + hands[1]) / 2.0);
        let q = Quat::from_rotation_arc(Vec3::X, (hands[1] - hands[0]).normalize_or(Vec3::X));
        if job.on > 0.5 {
            match self.doing.what {
                Deed::Lash => {
                    let c = [0.72, 0.58, 0.36];
                    let (_, tug) = self.doing.wind();
                    // 越绕越厚的几圈绳子，勒紧时缩小
                    let n = 1 + (k * 4.0) as usize;
                    for i in 0..n.min(4) {
                        b.pin(mid + q * Vec3::X * (i as f32 - 1.5) * 0.022, q, (0.046 + 0.004 * (i % 2) as f32) * (1.0 - 0.25 * tug), 0.010, c);
                    }
                    b.limb(hands[0], mid, 0.009, 0.009, c, PLASTIC);
                    b.limb(mid, hands[1], 0.009, 0.009, c, PLASTIC);
                }
                Deed::Eat => {
                    let at = hands[!tooled as usize];
                    // 咬一口少一截
                    let left = 1.0 - 0.28 * [0.24, 0.50, 0.76].iter().filter(|m| k > **m).count() as f32;
                    let up = (self.mouth.0 - at).normalize_or(Vec3::Y);
                    let q = Quat::from_rotation_arc(Vec3::Y, up);
                    b.block(at + up * 0.055 * left, q, vec3(0.042, 0.055 * left, 0.036), self.food);
                    b.block(at + up * 0.105 * left, q, vec3(0.036, 0.008, 0.031), brick::tone(self.food, 1.25, 0.10));
                }
                Deed::Drink if (0.24..0.84).contains(&k) => {
                    let at = if tooled { hands[0] } else { mid };
                    let full = 1.0 - smooth(0.46, 0.84, k);
                    b.drum(at + Vec3::Y * 0.035, Quat::IDENTITY, 0.030 + 0.022 * full, 0.010 + 0.008 * full, [0.36, 0.66, 0.88], 1.1);
                }
                _ => {}
            }
        }
        if let (Some((at, q)), true, true) = (pack, self.stowed(), !own && (1..=5).contains(&self.tool)) {
            let q = q * Quat::from_rotation_z(-0.32);
            let p = |y: f32| at + q * vec3(0.10, y, 0.095);
            b.put(1, p(0.02), q, vec3(0.017, 0.33, 0.017), [0.42, 0.27, 0.15], PLASTIC, 1.0);
            if self.tool == 1 {
                b.put(0, p(0.35), q, vec3(0.115, 0.055, 0.055), [0.42, 0.43, 0.45], 3, 2.0);
            } else {
                b.put(2, p(0.38), q, vec3(0.036, 0.050, 0.036), GEMS[self.tool - 2].0, 0, 3.0);
            }
        }
    }
    /// 上一帧抡到几成
    pub fn last_swing(&self) -> f32 {
        self.swing
    }
    /// 一开始就躺在地上，之后照 `Act::plight` 自己醒来
    pub fn lay(&mut self) {
        self.ail.lay();
    }
    /// 四条腿的步子
    pub fn pace(&mut self, vel: Vec3, dt: f32) {
        self.time += dt;
        ease(&mut self.speed, vel.length(), 8.0, dt);
        self.phase += self.speed * dt / animal::Steps::of(self.speed, animal::SHEEP).stride;
        if self.mood.update(dt, self.time) {
            self.clips.play("startle");
        }
        self.clips.update(dt);
    }
}
/// 身上的状况让手去做什么。s 是哪边的手；拿着工具时只剩左手可用
fn ailing(hand: Vec3, p: &ail::Pose, s: f32, tooled: bool, (chest, q, crown, first): (impl Fn(Vec3) -> Vec3, Quat, (Vec3, Quat), bool)) -> Vec3 {
    let mut hand = hand;
    // 湿：架开胳膊
    hand += q * vec3(s * 0.09, 0.03, 0.0) * p.drape;
    // 受伤：左手按着腰
    if s < 0.0 && !first {
        hand = hand.lerp(chest(vec3(0.02, -0.15, -0.165)), p.hold);
    }
    // 冷：两手交叉抱住对面的胳膊，一只在上一只在下
    let hug = chest(vec3(-s * 0.13, 0.015 + 0.055 * s, -0.215 - 0.035 * s));
    hand = hand.lerp(hug, p.hug);
    // 着火：一只手拍胸口时另一只扬起来
    let k = 0.5 + 0.5 * p.beat * s;
    let pat = chest(vec3(s * 0.34, 0.22, -0.20)).lerp(chest(vec3(-s * 0.02, -0.06, -0.19)), smooth(0.15, 0.95, k));
    hand = hand.lerp(pat, p.pat);
    let one = if tooled { s < 0.0 } else { s > 0.0 };
    if one && !first {
        let at = |v: Vec3| crown.0 + crown.1 * v;
        hand = hand.lerp(at(vec3(s * 0.030, -0.315, -0.250)), p.mouth);
        // 擦汗：手背从额头一边抹到另一边
        hand = hand.lerp(at(vec3(s * 0.10, -0.075, -0.235)), p.wipe);
    }
    // 电：胳膊往两边绷直
    hand.lerp(chest(vec3(s * 0.62, -0.10, -0.10)), p.stiff)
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
/// 第一人称抱着一大块东西：两只手扶着左右两边靠上的地方，眼睛看得见。够不着就算了
fn flank((mid, rot, half): (Vec3, Quat, Vec3), shoulder: Vec3, look: Quat, s: f32) -> Option<Vec3> {
    if half.min_element() < 0.10 {
        return None;
    }
    let size = half.length();
    let from = mid + look * vec3(s * size, 0.0, 0.25 * size) + Vec3::Y * half.max_element() * 0.72;
    let at = mid + rot * (rot.inverse() * (from - mid)).clamp(-half, half);
    let at = at + look * Vec3::X * s * 0.035;
    (at.distance(shoulder) < 0.56).then_some(at)
}
fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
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
    const REST: (Vec3, Vec3) = (vec3(0.27, -0.34, -0.27), vec3(0.10, 0.93, -0.35));
    const KEYS: [(Vec3, Vec3); 7] = [
        REST,
        (vec3(0.12, 0.40, -0.08), vec3(0.06, 0.74, 0.67)),
        (vec3(0.08, 0.46, -0.06), vec3(0.04, 0.40, 0.92)),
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
/// 丢在地上的背包
pub fn sack(at: Vec3) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(at.x * 3.0 + at.z) * Quat::from_rotation_x(-0.25);
    let w = |x: f32, y: f32, z: f32| at + q * vec3(x, y, z);
    b.block(w(0.0, 0.20, 0.0), q, vec3(0.20, 0.22, 0.12), LEATHER);
    b.block(w(0.0, 0.40, 0.02), q, vec3(0.21, 0.05, 0.14), [0.30, 0.19, 0.11]);
    b.block(w(0.0, 0.16, 0.14), q, vec3(0.13, 0.10, 0.04), [0.30, 0.19, 0.11]);
    b.drum(w(0.0, 0.50, 0.0), q * Quat::from_rotation_z(TAU / 4.0), 0.07, 0.19, [0.62, 0.30, 0.24], 1.0);
    b.out
}
/// 挂在门柱上的灯笼：p 是柱顶，out 朝外，lit 是亮到几成
pub fn lantern(p: Vec3, out: Vec3, lit: f32, to: &mut Vec<Extra>) {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_arc(Vec3::Z, out);
    let iron = [0.20, 0.19, 0.20];
    let at = p + out * 0.24 - Vec3::Y * 0.52;
    b.limb(p + out * 0.05 - Vec3::Y * 0.24, at + Vec3::Y * 0.26, 0.014, 0.014, iron, PLASTIC);
    b.limb(at + Vec3::Y * 0.26, at + Vec3::Y * 0.12, 0.007, 0.007, iron, PLASTIC);
    b.block(at + Vec3::Y * 0.115, q, vec3(0.085, 0.018, 0.085), iron);
    b.block(at - Vec3::Y * 0.105, q, vec3(0.075, 0.014, 0.075), iron);
    b.block(at, q, vec3(0.058, 0.095, 0.058), [1.0, 0.74, 0.36]);
    b.out.last_mut().unwrap().glow = 0.9 * lit;
    to.extend(b.out);
}
/// 门上一串小旗，风大时飘起来
pub fn bunting(a: Vec3, b: Vec3, time: f32, wind: f32, to: &mut Vec<Extra>) {
    let mut o = Body { out: vec![] };
    let q = Quat::from_rotation_arc(Vec3::X, (b - a).normalize_or(Vec3::X));
    let at = |k: f32| a.lerp(b, k) - Vec3::Y * (0.10 + 0.13 * (1.0 - (2.0 * k - 1.0).powi(2)));
    let all = (a.distance(b) / 0.22).round().clamp(3.0, 20.0);
    for n in 0..all as usize {
        let k = n as f32 / all;
        o.limb(at(k), at(k + 1.0 / all), 0.006, 0.006, [0.72, 0.58, 0.36], PLASTIC);
        let sway = (time * 2.6 + n as f32 * 1.3).sin() * (0.06 + 0.05 * wind.min(6.0));
        let t = q * Quat::from_rotation_x(sway);
        let c = [[0.85, 0.27, 0.20], [0.96, 0.78, 0.28], [0.20, 0.55, 0.62]][n % 3];
        let m = at(k + 0.5 / all);
        o.block(m - t * Vec3::Y * 0.045, t, vec3(0.062, 0.040, 0.006), c);
        o.block(m - t * Vec3::Y * 0.105, t, vec3(0.034, 0.024, 0.005), c);
    }
    to.extend(o.out);
}
/// 灯座：打了 n 锤的样子，t 是多热。at 是铁砧面的中心
pub fn holder(at: Vec3, n: usize, t: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let (q, iron) = (Quat::IDENTITY, [0.24, 0.25, 0.28]);
    let up = |y: f32| at + Vec3::Y * y;
    match n {
        0 => b.block(up(0.055), q, vec3(0.17, 0.055, 0.06), iron),
        1 => b.block(up(0.045), Quat::from_rotation_y(0.12), vec3(0.15, 0.045, 0.085), iron),
        2 => {
            b.drum(up(0.03), q, 0.13, 0.03, iron, 1.0);
            b.drum(up(0.09), q, 0.07, 0.04, iron, 0.8);
        }
        _ => {
            b.drum(up(0.025), q, 0.15, 0.025, iron, 0.9);
            b.drum(up(0.11), q, 0.045, 0.07, iron, 0.8);
            b.drum(up(0.20), q, 0.10, 0.03, iron, 1.3);
            for k in 0..4 {
                let a = Quat::from_rotation_y(k as f32 * TAU / 4.0);
                b.block(up(0.255) + a * vec3(0.105, 0.0, 0.0), a, vec3(0.016, 0.045, 0.022), iron);
            }
        }
    }
    b.out.iter_mut().for_each(|e| (e.t, e.look) = (t, 3));
    b.out
}
pub fn ship(at: Vec3, yaw: f32, time: f32) -> Vec<Extra> {
    let mut b = Body { out: vec![] };
    let q = Quat::from_rotation_y(yaw) * Quat::from_rotation_z((time * 0.7).sin() * 0.05) * Quat::from_rotation_x((time * 0.9).sin() * 0.03);
    b.ship(at + Vec3::Y * (time * 0.8).sin() * 0.12, q);
    b.out
}
