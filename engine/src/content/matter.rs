//! 材料与反应的数据表。单位：kg、m、s、℃、kJ。
use crate::content::lang::Val;
use std::collections::HashMap;
pub use super::made::Made;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct MatId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Solid,
    Powder,
    Liquid,
    Gas,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Break {
    Splinter,
    Shatter,
    Crumble,
    Ductile,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    pub title: String,
    pub color: [f32; 3],
    pub phase: Phase,
    /// kg/m³
    pub density: f32,
    /// kJ/(kg·K)
    pub cp: f32,
    /// 接触导热 kW/(m²·K)
    pub k: f32,
    /// 每公斤最多吸水 kg
    pub absorb: f32,
    /// 打碎每公斤需要的能量 J
    pub tough: f32,
    /// 有多硬 0..1：硬的敲得动软的，软的敲不动硬的
    pub hard: f32,
    pub friction: f32,
    /// 弹回来的速度是撞上去的几成。这一项和下面六项没写的，由 firm.rs 按成分推
    pub bounce: f32,
    /// 压同样一下要多大的劲（杨氏模量，兆帕）
    pub stiff: f32,
    /// 压到多大的劲就回不去了（兆帕）
    pub yields: f32,
    /// 热一度长百万分之几
    pub swell: f32,
    /// 能被磁化多强，铁是 1
    pub magnetic: f32,
    /// 永磁体的剩磁（特斯拉）
    pub magnet: f32,
    /// 热过几度没了磁性
    pub curie: f32,
    pub brk: Break,
    pub conducts: bool,
    /// 电阻率（微欧米）：越大，通电越烫
    pub ohm: f32,
    pub melt: f32,
    pub melts: Option<MatId>,
    pub boil: f32,
    pub boils: Option<MatId>,
    pub freeze: f32,
    pub freezes: Option<MatId>,
    /// 敲碎以后变成哪种粉末（矿石）
    pub crush: Option<MatId>,
    /// 自己往外冒的气，和每平方米每秒冒多少公斤（沼泽里的烂泥）
    pub seeps: Option<MatId>,
    pub seep: f32,
    /// 溶液：本来是哪种液体，水分走光以后剩下什么、占几成（盐水）
    pub base: Option<MatId>,
    pub leaves: Option<MatId>,
    pub leave: f32,
    /// 相变潜热 kJ/kg（熔化、沸腾）
    pub latent: f32,
    pub latent_boil: f32,
    /// 由什么做成，见 made.rs。没写的是全零
    pub made: Made,
    /// 化学性格：酸碱、活泼不活泼，见 nature.rs
    pub nature: super::nature::Nature,
    /// 几度开始变软
    pub soften: f32,
    /// 液体有多稠：0 像水，1 几乎不流。没写的按成分算
    pub thick: f32,
    /// 写了零也算写过，化开的液体和跑出来的气都得记住
    pub(super) thick_given: bool,
    pub(super) burn_given: bool,
    /// 塑料、橡胶几度开始冻脆
    pub snap: f32,
    /// 写了多硬、没写怎么碎：软的就当挨打会扁
    pub pliant: bool,
    /// 溶进水里。糖盐满八成默认溶
    pub dissolves: bool,
    /// 垫在两件东西中间就把它们粘住（隔空手用的胶），见 glue.rs
    pub binds: bool,
    /// 几度着火；没写的按成分算
    pub ignite: f32,
    /// 每平方米每秒烧掉几公斤；没写的按成分算，气体按 1 算
    pub burn: f32,
    /// 0 普通 1 木纹 2 石 3 金属 4 玻璃 5 叶 6 布 7 砖 8 颗粒 9 冰
    pub look: u32,
    /// 气：每立方米有多少公斤就呛得受不了。没写的不呛人
    pub chokes: f32,
    /// 气：聚在一起能把火闷灭
    pub stifles: bool,
    /// 液体：沾上就蚀皮肉
    pub corrodes: bool,
    /// 不参与碰撞（树叶）
    pub soft: bool,
    /// 熔在一起的：原料各是什么，占几成。不是混合物的空着。见 blend.rs
    pub blend: Vec<(MatId, f32)>,
    /// 没混匀就凝住了，看得出一道道花纹
    pub veined: bool,
    /// 掺了不能吃的
    pub barred: bool,
}
#[derive(Debug, Clone)]
pub struct Reaction {
    pub name: String,
    pub title: String,
    pub input: Vec<(MatId, f32)>,
    pub out: Vec<(MatId, f32)>,
    pub air: f32,
    /// 起始温度 ℃
    pub at: f32,
    /// 每公斤反应物（不含空气）放热 kJ，吸热为负
    pub heat: f32,
    /// 表面反应：kg/(m²·s)；容器内混合：每秒反应的比例
    pub rate: f32,
    pub flame: f32,
    pub blast: bool,
}
/// 放久了自己慢慢变的：糖水成酒、牛奶结块、肉烂掉
#[derive(Debug, Clone)]
pub struct Slow {
    pub name: String,
    /// 变成什么，各占几成，加起来是 1。头一样是主要的
    pub out: Vec<(MatId, f32)>,
    /// 每秒变掉几成
    pub rate: f32,
    /// 多冷就停，多热就死
    pub low: f32,
    pub high: f32,
}
/// 每立方米不到这么多公斤就呛死人的，才算毒气
pub const TOXIC: f32 = 0.01;
#[derive(Default, Clone)]
pub struct Matter {
    pub mats: Vec<Material>,
    pub reactions: Vec<Reaction>,
    names: HashMap<String, MatId>,
    pub air: MatId,
    /// 水汽，地上烧开水时一格格地问，先记下
    pub steam: Option<MatId>,
    /// 碰着水就化进去的气，多半一种也没有
    pub soluble: Vec<MatId>,
    /// 烫了和四周的气反应的固体：镁夺二氧化碳里的氧，铁锈被氢气还原，铁在氯气里烧
    pub airs: Vec<MatId>,
    /// 碰到一起就反应的几种气
    pub mingle: Vec<MatId>,
    pub oxygen: Option<MatId>,
    /// 凉着碰到别的粉就反应的粉
    pub eager: Vec<MatId>,
    /// 材料单独即可进行的反应（燃烧、分解、爆炸）
    pub solo: HashMap<MatId, usize>,
    /// 两种材料接触的反应
    pub pair: HashMap<(MatId, MatId), usize>,
    /// 放久了会变的
    pub slow: HashMap<MatId, Slow>,
    /// 三样以上凑齐了才有的反应（配火药）
    pub(super) many: Vec<usize>,
    /// 每种材料自己写明了哪几项
    pub(super) given: HashMap<MatId, Vec<String>>,
    /// 还没往下推时的样子：玩到一半要添混合物，从这里接着写。见 blend.rs
    pub(super) raw: Option<std::sync::Arc<Matter>>,
}

impl Matter {
    pub fn find(&self, n: &str) -> Option<MatId> {
        self.names.get(n).copied()
    }
    pub fn get(&self, m: MatId) -> &Material {
        &self.mats[m.0 as usize]
    }
    /// 着得起来的：怎么烧。会爆的、不用气的分解不算
    pub fn burns(&self, m: MatId) -> Option<&Reaction> {
        self.solo.get(&m).map(|r| &self.reactions[*r]).filter(|r| r.air > 0.0 && !r.blast)
    }
    /// 烧掉一公斤 m，冒出来的毒气能把多少立方米空气弄得呛死人。烧得干净的只有水汽和二氧化碳，算 0
    pub fn foul(&self, m: MatId) -> f32 {
        self.burns(m).map_or(0.0, |r| r.out.iter().map(|o| (o.1, self.get(o.0).chokes)).filter(|o| o.1 < TOXIC).map(|o| o.0 / o.1).sum())
    }
    /// 溶液本来是哪种液体；别的就是它自己
    pub fn base(&self, m: MatId) -> MatId {
        self.get(m).base.unwrap_or(m)
    }
    /// 多半是水的液体：清水、盐水、牛奶。浸得湿东西，压得灭火
    pub fn aqueous(&self, m: MatId) -> bool {
        let l = self.get(m);
        l.phase == Phase::Liquid && (l.made.water >= 0.5 || self.find("water") == Some(self.base(m)))
    }
    /// 冻成的东西比自己轻一点，浮在面上：水、牛奶、酒从面上往下一层层结冰。别的一凉就缩，沉在底下，从底往上凝
    pub fn crusts(&self, m: MatId) -> bool {
        let l = self.get(m);
        l.phase == Phase::Liquid && !l.congeals() && l.freezes.is_some_and(|s| self.get(s).density < l.density)
    }
    pub fn add(&mut self, name: &str, title: &str) -> MatId {
        let id = MatId(self.mats.len() as u16);
        self.names.insert(name.into(), id);
        let own = Material { name: name.into(), title: title.into(), phase: if name == "air" { Phase::Gas } else { Phase::Solid }, ..self.blank() };
        self.mats.push(own);
        id
    }
    /// 什么都没写的材料
    pub(super) fn blank(&self) -> Material {
        Material {
            name: String::new(),
            title: String::new(),
            color: [0.6; 3],
            phase: Phase::Solid,
            density: 1000.0,
            cp: 1.0,
            k: 0.2,
            absorb: 0.0,
            tough: 50.0,
            hard: 0.3,
            friction: 0.7,
            bounce: 0.05,
            stiff: 0.0,
            yields: 0.0,
            swell: 0.0,
            magnetic: 0.0,
            magnet: 0.0,
            curie: 770.0,
            brk: Break::Crumble,
            conducts: false,
            ohm: 0.5,
            melt: f32::INFINITY,
            melts: None,
            boil: f32::INFINITY,
            boils: None,
            freeze: f32::NEG_INFINITY,
            freezes: None,
            crush: None,
            seeps: None,
            seep: 0.0,
            base: None,
            leaves: None,
            leave: 0.0,
            latent: 300.0,
            latent_boil: 2257.0,
            made: Made::default(),
            nature: Default::default(),
            soften: f32::INFINITY,
            snap: f32::NEG_INFINITY,
            pliant: false,
            thick: 0.0,
            thick_given: false,
            burn_given: false,
            dissolves: false,
            binds: false,
            ignite: f32::INFINITY,
            burn: 0.0,
            look: 0,
            chokes: f32::INFINITY,
            stifles: false,
            corrodes: false,
            soft: false,
            blend: vec![],
            veined: false,
            barred: false,
        }
    }
    pub fn set(&mut self, id: MatId, key: &str, v: &Val) -> Result<(), String> {
        let refer = |v: &Val| match v {
            Val::Str(s) => self.names.get(&**s).copied().ok_or(format!("没有材料 `{s}`")),
            _ => Err(format!("`{key}` 要写材料名")),
        };
        let target = matches!(key, "melts" | "boils" | "freezes" | "crush" | "seeps" | "base" | "leaves" | "ore_of" | "salt_of" | "burns_to" | "fizzes" | "catalyzes").then(|| refer(v)).transpose()?;
        let m = &mut self.mats[id.0 as usize];
        let num = || v.num().map(|x| x as f32).ok_or(format!("`{key}` 要写数字"));
        let word = || match v {
            Val::Str(s) => Ok(s.to_string()),
            _ => Err(format!("`{key}` 要写一个词")),
        };
        let share = || num().and_then(|x| if (0.0..=1.0).contains(&x) { Ok(x) } else { Err(format!("`{key}` 是占几成，要在 0 到 1 之间")) });
        let above = || num().and_then(|x| if x > 0.0 { Ok(x) } else { Err(format!("`{key}` 必须大于 0")) });
        let least = || num().and_then(|x| if x >= 0.0 { Ok(x) } else { Err(format!("`{key}` 不能小于 0")) });
        match key {
            "color" => {
                let Val::List(l) = v else { return Err("color 要写 [r,g,b]".into()) };
                for i in 0..3 {
                    m.color[i] = l.get(i).and_then(|x| x.num()).ok_or("color 要写 [r,g,b]")? as f32;
                }
            }
            "density" => {
                m.density = num()?;
                if m.density <= 0.0 {
                    return Err("密度必须大于 0".into());
                }
            }
            "cp" => {
                m.cp = num()?;
                if m.cp <= 0.0 {
                    return Err("比热必须大于 0".into());
                }
            }
            "k" => m.k = least()?,
            "absorb" => m.absorb = least()?,
            "tough" => m.tough = least()?,
            "hard" => m.hard = least()?,
            "friction" => m.friction = least()?,
            "bounce" => m.bounce = share()?,
            "stiff" => m.stiff = above()?,
            "yields" => m.yields = above()?,
            "swell" => {
                m.swell = num()?;
                if !(0.0..=1000.0).contains(&m.swell) {
                    return Err("swell 是热一度长百万分之几，要在 0 到 1000 之间".into());
                }
            }
            "magnetic" => m.magnetic = share()?,
            "magnet" => {
                m.magnet = num()?;
                if !(0.0..=2.0).contains(&m.magnet) {
                    return Err("magnet 是剩磁，要在 0 到 2 特斯拉之间".into());
                }
            }
            "curie" => m.curie = num()?,
            "conducts" => m.conducts = num()? != 0.0,
            "ohm" => {
                m.ohm = num()?;
                if m.ohm <= 0.0 {
                    return Err("电阻率必须大于 0".into());
                }
            }
            "soft" => m.soft = num()? != 0.0,
            "chokes" => m.chokes = num()?,
            "stifles" => m.stifles = num()? != 0.0,
            "corrodes" => m.corrodes = num()? != 0.0,
            "melt" => m.melt = num()?,
            "boil" => m.boil = num()?,
            "freeze" => m.freeze = num()?,
            "water" => m.made.water = share()?,
            "fat" => m.made.fat = share()?,
            "protein" => m.made.protein = share()?,
            "fiber" => m.made.fiber = share()?,
            "sugar" => m.made.sugar = share()?,
            "salt" => m.made.salt = share()?,
            "lime" => m.made.lime = share()?,
            "rock" => m.made.rock = share()?,
            "metal" => m.made.metal = share()?,
            "soften" => m.soften = num()?,
            "carbon" => m.made.carbon = share()?,
            "resin" => m.made.resin = share()?,
            "spirit" => m.made.spirit = share()?,
            "thick" => {
                m.thick = share()?;
                m.thick_given = true;
            }
            "snap" => m.snap = num()?,
            "dissolves" => m.dissolves = num()? != 0.0,
            "binds" => m.binds = num()? != 0.0,
            "ignite" => m.ignite = num()?,
            "burn" => {
                m.burn = num()?;
                m.burn_given = true;
            }
            "latent" => m.latent = num()?,
            "latent_boil" => m.latent_boil = num()?,
            "melts" => m.melts = target,
            "boils" => m.boils = target,
            "freezes" => m.freezes = target,
            "crush" => m.crush = target,
            "seeps" => m.seeps = target,
            "seep" => m.seep = num()?,
            "base" => m.base = target,
            "leaves" => m.leaves = target,
            "leave" => m.leave = num()?,
            "phase" => {
                m.phase = match word()?.as_str() {
                    "solid" => Phase::Solid,
                    "powder" => Phase::Powder,
                    "liquid" => Phase::Liquid,
                    "gas" => Phase::Gas,
                    w => return Err(format!("phase 不能是 `{w}`")),
                }
            }
            "break" => {
                m.brk = match word()?.as_str() {
                    "splinter" => Break::Splinter,
                    "shatter" => Break::Shatter,
                    "crumble" => Break::Crumble,
                    "ductile" => Break::Ductile,
                    w => return Err(format!("break 不能是 `{w}`")),
                }
            }
            "look" => {
                let w = word()?;
                m.look = ["plain", "wood_look", "stone_look", "metal", "glassy", "leafy", "cloth", "brick", "grain", "icy"]
                    .iter()
                    .position(|x| *x == w)
                    .ok_or(format!("look 不能是 `{w}`"))? as u32;
            }
            _ => m.nature.set(key, v, target).unwrap_or_else(|| Err(format!("材料没有属性 `{key}`")))?,
        }
        self.given.entry(id).or_default().push(key.into());
        Ok(())
    }
    pub fn add_reaction(
        &mut self,
        name: &str,
        title: &str,
        i: &[(String, f64)],
        o: &[(String, f64)],
        fields: &[(String, Val)],
    ) -> Result<(), String> {
        let mut r = Reaction {
            name: name.into(),
            title: title.into(),
            input: vec![],
            out: vec![],
            air: 0.0,
            at: -273.0,
            heat: 0.0,
            rate: 0.1,
            flame: 900.0,
            blast: false,
        };
        let (si, so): (f64, f64) = (i.iter().map(|x| x.1).sum(), o.iter().map(|x| x.1).sum());
        if (si - so).abs() > 1e-3 * si.max(so) {
            return Err(format!("反应 `{title}` 质量不守恒：反应前 {si:.3}，反应后 {so:.3}"));
        }
        for (n, k) in i {
            let m = self.find(n).ok_or(format!("没有材料 `{n}`"))?;
            if m == self.air {
                r.air = *k as f32;
            } else {
                r.input.push((m, *k as f32));
            }
        }
        for (n, k) in o {
            r.out.push((self.find(n).ok_or(format!("没有材料 `{n}`"))?, *k as f32));
        }
        // 归一化为“每 1 kg 反应物（不含空气）”
        let s: f32 = r.input.iter().map(|x| x.1).sum();
        if s <= 0.0 {
            return Err("反应至少要有一种非空气的反应物".into());
        }
        r.input.iter_mut().chain(r.out.iter_mut()).for_each(|x| x.1 /= s);
        r.air /= s;
        for (k, v) in fields {
            let x = v.num().ok_or(format!("`{k}` 要写数字"))? as f32;
            match k.as_str() {
                "at" => r.at = x,
                "heat" => r.heat = x,
                "rate" => r.rate = x,
                "flame" => r.flame = x,
                "blast" => r.blast = x != 0.0,
                _ => return Err(format!("反应没有属性 `{k}`")),
            }
        }
        self.react(r);
        Ok(())
    }
    /// 登记一个反应
    pub(super) fn react(&mut self, r: Reaction) {
        let id = self.reactions.len();
        match r.input[..] {
            [(a, _)] => {
                self.solo.insert(a, id);
            }
            [(a, _), (b, _)] => {
                self.pair.insert((a, b), id);
                self.pair.insert((b, a), id);
            }
            _ => self.many.push(id),
        }
        self.reactions.push(r);
    }
}
