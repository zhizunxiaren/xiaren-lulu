//! 化学性格：一种材料在化学上爱干什么。只有几个数，照课本：金属活动性顺序、抢氧的力气、酸碱有多少。
//! 反应的配比按“份”（当量）来：一份酸对一份碱，一份金属换一份氢，一份氧原子的一半是八克。
//! 由它推出哪些反应，见 laws.rs。
use super::ions::{Ion, MINUS, PLUS};
use super::lang::Val;
use super::matter::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nature {
    /// 金属有多活泼（伏，电极电势反过来）：钠 2.71，铝 1.66，铁 0.44，铜 -0.34，金 -1.5。不是金属的没有
    pub active: Option<f32>,
    /// 金属一份有多少克：原子量除以化合价
    pub share: f32,
    /// 抓住一份氧放多少热（千焦）。没写的按活泼度估
    pub grip: Option<f32>,
    /// 是哪种金属的氧化物，氧占几成
    pub ore_of: Option<MatId>,
    pub bound: f32,
    /// 每公斤有多少份酸、多少份碱
    pub sour: f32,
    pub alkali: f32,
    /// 酸碱有多强 0..1：醋、小苏打弱
    pub strong: f32,
    /// 遇酸冒多少二氧化碳（每公斤）。石灰质不用写
    pub fizz: f32,
    /// 冒的是哪种气，不写是二氧化碳：漂白粉冒氯气
    pub fizzes: Option<MatId>,
    /// 见了水就冒气，不用酸：电石
    pub hydrolyzes: bool,
    /// 粉和水调了会凝成块，一公斤粉要几公斤水：水泥、石膏
    pub sets: f32,
    /// 盐、酸、碱在水里拆成哪两半，每公斤多少份。见 ions.rs
    pub plus: Option<Ion>,
    pub minus: Option<Ion>,
    pub eq: f32,
    /// 几度分解：自己带的氧、二氧化碳、氨都跑出来
    pub splits: f32,
    /// 让哪一样在常温就分解，自己不少：二氧化锰之于双氧水
    pub catalyzes: Option<MatId>,
    /// 夺电子的单质，一份几克：氯 35.5，碘 127。硫不用写
    pub takes: f32,
    /// 不化，直接跑成气：樟脑、碘
    pub sublimes: bool,
    /// 夺水的浓酸：把糖、木头、棉花变成炭
    pub dehydrates: bool,
    /// 自己带着多少氧（每公斤），挨着可燃的一烧就放出来：硝石
    pub gives: f32,
    /// 是哪种金属的盐，每公斤里有多少这种金属：蓝矾里的铜
    pub salt_of: Option<MatId>,
    pub held: f32,
    /// 化进水里放多少热（每公斤，千焦），吸热为负
    pub solve: f32,
    /// 单质烧成什么：硫烧成二氧化硫，氢烧成水汽。用多少氧、放多少热由 share 和 grip 定
    pub burns_to: Option<MatId>,
    /// 火焰有多烫
    pub flame: f32,
    /// 掺着几成硫：烟煤、硫化过的橡胶。烧起来冒二氧化硫
    pub sulfide: f32,
}
impl Default for Nature {
    fn default() -> Nature {
        Nature { active: None, share: 28.0, grip: None, ore_of: None, bound: 0.3, sour: 0.0, alkali: 0.0, strong: 1.0, fizz: 0.0, fizzes: None, hydrolyzes: false, sets: 0.0, plus: None, minus: None, eq: 0.0, splits: 0.0, catalyzes: None, takes: 0.0, sublimes: false, dehydrates: false, gives: 0.0, salt_of: None, held: 0.25, solve: 0.0, burns_to: None, flame: 900.0, sulfide: 0.0 }
    }
}
impl Nature {
    /// 化进水里，一公斤溶液里只有 k 公斤它：酸、碱、金属都跟着稀
    pub(super) fn thinned(&self, k: f32) -> Nature {
        Nature { sour: self.sour * k, alkali: self.alkali * k, fizz: self.fizz * k, fizzes: self.fizzes, held: self.held * k, strong: self.strong, plus: self.plus, minus: self.minus, eq: self.eq * k, gives: 0.0, salt_of: self.salt_of, ..Nature::default() }
    }
    /// 抢氧的力气
    pub fn pull(&self) -> f32 {
        self.grip.unwrap_or(110.0 + 100.0 * self.active.unwrap_or(0.0))
    }
    /// 认得这一项就填上
    pub(super) fn set(&mut self, key: &str, v: &Val, target: Option<MatId>) -> Option<Result<(), String>> {
        let (slot, lo, hi) = match key {
            "ore_of" => {
                self.ore_of = target;
                return Some(Ok(()));
            }
            "salt_of" => {
                self.salt_of = target;
                return Some(Ok(()));
            }
            "burns_to" => {
                self.burns_to = target;
                return Some(Ok(()));
            }
            "fizzes" => {
                self.fizzes = target;
                return Some(Ok(()));
            }
            "hydrolyzes" => {
                self.hydrolyzes = v.num().is_some_and(|x| x != 0.0);
                return Some(Ok(()));
            }
            "catalyzes" => {
                self.catalyzes = target;
                return Some(Ok(()));
            }
            "sublimes" | "dehydrates" => {
                let on = v.num().is_some_and(|x| x != 0.0);
                *(if key == "sublimes" { &mut self.sublimes } else { &mut self.dehydrates }) = on;
                return Some(Ok(()));
            }
            "cation" | "anion" => {
                let list: &[Ion] = if key == "cation" { &PLUS } else { &MINUS };
                let word = if let Val::Str(s) = v { s.to_string() } else { String::new() };
                let one = list.iter().find(|x| x.sign == word).copied();
                let all: Vec<&str> = list.iter().map(|x| x.sign).collect();
                *(if key == "cation" { &mut self.plus } else { &mut self.minus }) = one;
                return Some(if one.is_some() { Ok(()) } else { Err(format!("`{key}` 能写 {}", all.join(" "))) });
            }
            "active" => (self.active.insert(0.0), -3.0, 3.5),
            "share" => (&mut self.share, 1.0, 200.0),
            "grip" => (self.grip.insert(0.0), 0.0, 400.0),
            "bound" => (&mut self.bound, 0.02, 0.9),
            "sour" => (&mut self.sour, 0.0, 60.0),
            "alkali" => (&mut self.alkali, 0.0, 60.0),
            "strong" => (&mut self.strong, 0.0, 1.0),
            "fizz" => (&mut self.fizz, 0.0, 0.6),
            "sets" => (&mut self.sets, 0.05, 2.0),
            "splits" => (&mut self.splits, 20.0, 1500.0),
            "takes" => (&mut self.takes, 5.0, 130.0),
            "gives" => (&mut self.gives, 0.0, 0.95),
            "held" => (&mut self.held, 0.01, 0.9),
            "sulfide" => (&mut self.sulfide, 0.0, 0.6),
            "flame" => (&mut self.flame, 100.0, 4000.0),
            "solve" => (&mut self.solve, -1000.0, 1000.0),
            _ => return None,
        };
        Some(match v.num().map(|x| x as f32) {
            Some(x) if (lo..=hi).contains(&x) => {
                *slot = x;
                Ok(())
            }
            Some(_) => Err(format!("`{key}` 要在 {lo} 到 {hi} 之间")),
            None => Err(format!("`{key}` 要写数字")),
        })
    }
}
