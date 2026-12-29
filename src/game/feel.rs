//! 手感的数值都集中在这里：走、爬、镜头、飞。用到的地方现读，不另存一份，改了马上生效。
//! 每组一个结构体，字段只用 f32 和 [f32; N]。
//! 平时用的是 content/feel.lulu 里写的（怎么读见 tune.rs），那里没写的才用 `Default`。
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Feel {
    pub walk: Walk,
    pub climb: Climb,
    pub camera: Camera,
    pub fly: Fly,
    pub pad: Pad,
    pub hand: Hand,
}
/// 走、跑、跳、游。速度都是米每秒
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Walk {
    /// 平常走多快（米/秒）
    pub speed: f32,
    /// 按住冲刺键跑多快（米/秒）
    pub run: f32,
    /// 冲刺起步以后再快多少（米/秒）
    pub sprint: f32,
    /// 比这快时往回跑，要先刹住再转身（米/秒）。大了就很少刹步
    pub rush: f32,
    /// 刹步每秒减多少速度。大了刹得短
    pub brake: f32,
    /// 起步多跟手。大了一按就到全速
    pub start: f32,
    /// 松手停多快。大了不打滑
    pub stop: f32,
    /// 半空里多跟手。大了跳起来还能随意改方向
    pub air: f32,
    /// 起跳往上多快（米/秒）。大了跳得高
    pub jump: f32,
    /// 三个重力（米/秒²）：按住空格往上时、松开空格往上时、往下落时。大了落得快、跳得矮
    pub gravity: [f32; 3],
    /// 走出边缘以后多少秒内还能跳
    pub late: f32,
    /// 落地前多少秒内按的跳也算数
    pub early: f32,
    /// 一口气能冲刺多少秒
    pub wind: f32,
    /// 一口气能在水里猛划多少秒
    pub stroke: f32,
    /// 站稳以后几秒缓满体力。大了缓得慢
    pub rest: f32,
    /// 平常游多快（米/秒）
    pub swim: f32,
    /// 按住冲刺键游多快（米/秒）
    pub dash: f32,
    /// 累垮以后走路剩几成速度，1 是不变慢
    pub spent: f32,
}
impl Default for Walk {
    fn default() -> Walk {
        Walk {
            speed: 4.2,
            run: 7.0,
            sprint: 1.4,
            rush: 5.0,
            brake: 45.0,
            start: 11.0,
            stop: 16.0,
            air: 4.5,
            jump: 5.2,
            gravity: [13.0, 24.0, 18.0],
            late: 0.12,
            early: 0.13,
            wind: 14.0,
            stroke: 7.0,
            rest: 2.5,
            swim: 2.0,
            dash: 3.6,
            spent: 0.8,
        }
    }
}
/// 贴着墙爬
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Climb {
    /// 往上往下爬多快（米/秒）
    pub speed: f32,
    /// 往两旁爬多快（米/秒）
    pub side: f32,
    /// 一口气能爬多少秒。挂着不动不算
    pub wind: f32,
    /// 吃饱了一口气能爬多少秒
    pub fed: f32,
    /// 走着顶住墙多少秒就贴上去。大了不容易误贴，也更迟钝
    pub touch: f32,
    /// 按空格蹿出去多快（米/秒）。大了蹿得远
    pub leap: f32,
    /// 蹿一下持续多少秒
    pub hop: f32,
    /// 蹿一下花掉几成体力，1 是全部
    pub cost: f32,
    /// 蹬开墙往后跳：往外多快、往上多快（米/秒）
    pub kick: [f32; 2],
    /// 翻上墙头：往上多快、往前多快（米/秒）
    pub over: [f32; 2],
    /// 身体中心离墙多远（米）。小了会陷进墙里
    pub gap: f32,
    /// 松手以后多少秒内不再贴上去
    pub again: f32,
    /// 下雨时爬多少秒打一次滑。大了不容易滑
    pub slick: f32,
    /// 打滑一次：滑多少秒、往下多快（米/秒）
    pub slide: [f32; 2],
    /// 往下掉时抓住墙：每秒刹掉多快（米/秒），每刹掉一米/秒花掉几成体力
    pub catch: [f32; 2],
}
impl Default for Climb {
    fn default() -> Climb {
        Climb {
            speed: 2.1,
            side: 1.8,
            wind: 7.0,
            fed: 16.0,
            touch: 0.18,
            leap: 5.0,
            hop: 0.42,
            cost: 0.13,
            kick: [3.6, 3.2],
            over: [2.9, 2.2],
            gap: 0.40,
            again: 0.45,
            slick: 2.4,
            slide: [0.30, 2.6],
            catch: [60.0, 0.016],
        }
    }
}
/// 镜头。平常离人多远由玩家用滚轮选
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camera {
    /// 用工具、拿东西、说话时镜头靠到离人多近（米）
    pub near: f32,
    /// 镜头绕着头顶上方多高的一点转（米）
    pub head: f32,
    /// 镜头再往上让开多少（米）。大了人在画面里偏下
    pub lift: f32,
    /// 镜头往肩膀旁边让开多少（米）。0 是正背后
    pub side: f32,
    /// 不碰鼠标时视线放平到这个俯角（弧度），负的是往下看
    pub rest: f32,
    /// 横着走时镜头自己往身后转，最快每秒多少弧度。0 是不转
    pub turn: f32,
    /// 爬墙时镜头往墙那面转，最快每秒多少弧度。0 是不转
    pub wall: f32,
    /// 一键转回身后要多少秒
    pub center: f32,
    /// 冲刺时镜头退远到几倍，1 是不退
    pub run: f32,
    /// 爬墙时镜头退远到几倍，1 是不退
    pub climb: f32,
    /// 用隔空手时退远到几倍，往肩膀旁边让开多少（米）。大了看得清抓着的东西
    pub hand: [f32; 2],
    /// 看得多宽（度）：平常、冲刺时。大了显得快，边上会变形
    pub fov: [f32; 2],
    /// 张着布飞时镜头退远到几倍
    pub fly: f32,
    /// 飞到三十米高时再退远几倍
    pub high: f32,
    /// 飞得快时再退远几倍
    pub fast: f32,
    /// 有热气托着时再退远几倍
    pub rise: f32,
    /// 镜头被墙挡住时每秒最多收近多少米。大了收得急
    pub pull: f32,
}
impl Default for Camera {
    fn default() -> Camera {
        Camera {
            near: 2.7,
            head: 0.50,
            lift: 0.45,
            side: 0.55,
            rest: -0.20,
            turn: 0.52,
            wall: 1.6,
            center: 0.22,
            run: 1.14,
            climb: 1.22,
            hand: [1.30, 1.15],
            fov: [60.0, 66.0],
            fly: 1.75,
            high: 0.55,
            fast: 0.25,
            rise: 0.35,
            pull: 12.0,
        }
    }
}
/// 张着布飞
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fly {
    /// 按着方向时飞多快（米/秒）
    pub cruise: f32,
    /// 不按方向时飘多快（米/秒）
    pub drift: f32,
    /// 寻常每秒往下落多少米。小了飞得远
    pub sink: f32,
    /// 顶风：迎面的风超过多少就压着加快，最多加多少（米/秒）
    pub head: [f32; 2],
    /// 离地多少米以内自己抬前沿减速
    pub low: f32,
    /// 快劲换成高：比空气快过多少（米/秒）以后开始，每快一米升多少，最多升多快（米/秒）
    pub surge: [f32; 3],
    /// 快慢和高低怎么换：每快一米往上带多少（米/秒）
    pub trade: f32,
    /// 多少秒追上想要的速度。小了转向灵，也更生硬
    pub brisk: f32,
    /// 两只手最多吃得住多大劲（米/秒²）。大了急转弯更猛
    pub grip: f32,
    /// 四周热气偏向一边时，靠过去多快。大了自己往热气里钻
    pub pull: f32,
    /// 掉得比这还快时布先不全张开（米/秒）
    pub reef: f32,
    /// 布抵得上几倍大的平布。大了托得更稳
    pub loft: f32,
    /// 一口气能飞多少秒
    pub wind: f32,
    /// 吃饱了一口气能飞多少秒
    pub fed: f32,
}
impl Default for Fly {
    fn default() -> Fly {
        Fly {
            cruise: 8.0,
            drift: 4.2,
            sink: 1.5,
            head: [4.5, 9.0],
            low: 2.6,
            surge: [9.0, 0.5, 4.5],
            trade: 0.45,
            brisk: 0.22,
            grip: 34.0,
            pull: 0.6,
            reef: 7.5,
            loft: 4.6,
            wind: 40.0,
            fed: 80.0,
        }
    }
}
/// 手柄
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pad {
    /// 右摇杆推到底，镜头每秒左右、上下各转多少弧度
    pub turn: [f32; 2],
    /// 轻推时转得多细，1 是推多少转多少，大了轻推更细
    pub curve: f32,
    /// 左、右摇杆松着时的晃动，小于这个就不算。大了要推深一点才动
    pub dead: [f32; 2],
    /// 扳机按下去几成算按了
    pub pull: f32,
    /// 打开页面时，摇杆推到底光标每秒走屏幕高的几倍
    pub cursor: f32,
}
impl Default for Pad {
    fn default() -> Pad {
        Pad {
            turn: [3.0, 1.9],
            curve: 1.8,
            dead: [0.16, 0.12],
            pull: 0.35,
            cursor: 0.9,
        }
    }
}
/// 隔空手
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hand {
    /// 最远抓得着多远的东西（米）
    pub reach: f32,
    /// 抓着的东西离人最近、最远多少米
    pub far: [f32; 2],
    /// 滚轮一格推远拉近多少米
    pub wheel: f32,
    /// 跟手：每米差多快去追（每秒），最快多少（米/秒）。大了甩得猛
    pub quick: [f32; 2],
    /// 使得出多大的力（牛）。大了重东西也跟得紧
    pub force: f32,
    /// 最多抓得动多少公斤
    pub heavy: f32,
    /// 转过去多跟手，最快每秒多少弧度
    pub spin: [f32; 2],
    /// 按一下转多少度
    pub step: f32,
    /// 离别的东西多少米以内就能粘上
    pub near: f32,
    /// 左右晃开：每个来回至少转多少弧度，几下要在多少秒里做完
    pub shake: [f32; 2],
}
impl Default for Hand {
    fn default() -> Hand {
        Hand {
            reach: 14.0,
            far: [2.2, 12.0],
            wheel: 0.6,
            quick: [7.0, 6.0],
            force: 60000.0,
            heavy: 2500.0,
            spin: [9.0, 6.0],
            step: 45.0,
            near: 0.45,
            shake: [0.22, 0.9],
        }
    }
}
