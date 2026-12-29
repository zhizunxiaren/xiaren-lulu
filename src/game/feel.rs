//! 手感的数值都集中在这里：走、爬、镜头、飞。用到的地方现读，不另存一份，改了马上生效。
//! 每组一个结构体，字段只用 f32 和 [f32; N]，`Default` 里是现在的数值。

#[derive(Debug, Clone, Default)]
pub struct Feel {
    pub walk: Walk,
    pub climb: Climb,
}
/// 走、跑、跳、游。速度都是米每秒
#[derive(Debug, Clone)]
pub struct Walk {
    /// 平常走多快，按住 Shift 冲刺多快，起步以后再加多少
    pub speed: f32,
    pub run: f32,
    pub sprint: f32,
    /// 比这快时往回跑，要先刹住再转身；刹步每秒减多少速度
    pub rush: f32,
    pub brake: f32,
    /// 起步、收步、半空里有多跟手，越大越干脆
    pub start: f32,
    pub stop: f32,
    pub air: f32,
    /// 起跳多快；往上时按住和松开空格、往下落时各有多重（米每秒平方）
    pub jump: f32,
    pub gravity: [f32; 3],
    /// 离开边缘以后多久还能跳；落地前多久按的跳也算数（秒）
    pub late: f32,
    pub early: f32,
    /// 一口气能冲刺、在水里猛划多少秒；站稳以后几秒缓满
    pub wind: f32,
    pub stroke: f32,
    pub rest: f32,
    /// 平常游多快，猛划多快
    pub swim: f32,
    pub dash: f32,
    /// 累垮了走得慢到几成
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
#[derive(Debug, Clone)]
pub struct Climb {
    /// 往上下、往两旁多快（米每秒）
    pub speed: f32,
    pub side: f32,
    /// 一口气能爬多少秒，吃饱了多少秒。挂着不动不费力
    pub wind: f32,
    pub fed: f32,
    /// 走着顶住墙多久就贴上去（秒）
    pub touch: f32,
    /// 按空格往上蹿：多快、多久、花掉几成体力
    pub leap: f32,
    pub hop: f32,
    pub cost: f32,
    /// 蹬开墙往后跳：往外、往上多快
    pub kick: [f32; 2],
    /// 翻上墙头：往上、往前多快
    pub over: [f32; 2],
    /// 身子离墙多远
    pub gap: f32,
    /// 松手以后多久才会再贴上去（秒）
    pub again: f32,
    /// 下雨时爬多少秒滑一次，一次滑多久、多快
    pub slick: f32,
    pub slide: [f32; 2],
}
impl Default for Climb {
    fn default() -> Climb {
        Climb {
            speed: 2.1,
            side: 1.8,
            wind: 8.0,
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
        }
    }
}
