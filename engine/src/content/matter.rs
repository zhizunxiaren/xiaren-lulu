//! 材料与反应的数据表。单位：kg、m、s、℃、kJ。
use crate::content::lang::Val;
use std::collections::HashMap;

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
/// 由什么构成，各占几成。加起来不到 1，剩下的是孔隙和杂质；全是 0 就是没写，当作不知道
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Made {
    pub water: f32,
    pub fat: f32,
    pub protein: f32,
    /// 纤维：木头、草、布、纸
    pub fiber: f32,
    /// 糖和淀粉
    pub sugar: f32,
    pub salt: f32,
    /// 石灰质：石灰石、骨头、贝壳
    pub lime: f32,
    /// 其他矿物
    pub rock: f32,
    pub metal: f32,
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
    pub bounce: f32,
    pub brk: Break,
    pub conducts: bool,
    /// 电阻率（微欧米）：越大，通电越烫
    pub ohm: f32,
    pub made: Made,
    /// 开始变软的温度 ℃
    pub soften: f32,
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
    /// 0 普通 1 木纹 2 石 3 金属 4 玻璃 5 叶 6 布 7 砖 8 颗粒 9 冰
    pub look: u32,
    /// 不参与碰撞（树叶）
    pub soft: bool,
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
impl Material {
    /// t 度时软到几成：0 是硬的，1 是完全化开
    pub fn give(&self, t: f32) -> f32 {
        if !self.soften.is_finite() {
            return if self.melt.is_finite() && t >= self.melt { 1.0 } else { 0.0 };
        }
        let end = if self.melt.is_finite() { self.melt } else { self.soften + 60.0 };
        ((t - self.soften) / (end - self.soften).max(1.0)).clamp(0.0, 1.0)
    }
    /// t 度时冻脆到几成：含水含油越多越明显
    pub fn brittle(&self, t: f32) -> f32 {
        let k = (self.made.water * 1.6 + self.made.fat * 0.8).min(1.0);
        k * ((-2.0 - t) / 16.0).clamp(0.0, 1.0)
    }
}
#[derive(Default)]
pub struct Matter {
    pub mats: Vec<Material>,
    pub reactions: Vec<Reaction>,
    names: HashMap<String, MatId>,
    pub air: MatId,
    /// 材料单独即可进行的反应（燃烧、分解、爆炸）
    pub solo: HashMap<MatId, usize>,
    /// 两种材料接触的反应
    pub pair: HashMap<(MatId, MatId), usize>,
}

impl Matter {
    pub fn find(&self, n: &str) -> Option<MatId> {
        self.names.get(n).copied()
    }
    pub fn get(&self, m: MatId) -> &Material {
        &self.mats[m.0 as usize]
    }
    /// 溶液本来是哪种液体；别的就是它自己
    pub fn base(&self, m: MatId) -> MatId {
        self.get(m).base.unwrap_or(m)
    }
    pub fn add(&mut self, name: &str, title: &str) -> MatId {
        let id = MatId(self.mats.len() as u16);
        self.names.insert(name.into(), id);
        self.mats.push(Material {
            name: name.into(),
            title: title.into(),
            color: [0.6; 3],
            phase: if name == "air" { Phase::Gas } else { Phase::Solid },
            density: 1000.0,
            cp: 1.0,
            k: 0.2,
            absorb: 0.0,
            tough: 50.0,
            hard: 0.3,
            friction: 0.7,
            bounce: 0.05,
            brk: Break::Crumble,
            conducts: false,
            ohm: 0.5,
            made: Made::default(),
            soften: f32::INFINITY,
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
            look: 0,
            soft: false,
        });
        id
    }
    pub fn set(&mut self, id: MatId, key: &str, v: &Val) -> Result<(), String> {
        let refer = |v: &Val| match v {
            Val::Str(s) => self.names.get(&**s).copied().ok_or(format!("没有材料 `{s}`")),
            _ => Err(format!("`{key}` 要写材料名")),
        };
        let target = matches!(key, "melts" | "boils" | "freezes" | "crush" | "seeps" | "base" | "leaves").then(|| refer(v)).transpose()?;
        let m = &mut self.mats[id.0 as usize];
        let num = || v.num().map(|x| x as f32).ok_or(format!("`{key}` 要写数字"));
        let word = || match v {
            Val::Str(s) => Ok(s.to_string()),
            _ => Err(format!("`{key}` 要写一个词")),
        };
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
            "k" => m.k = num()?,
            "absorb" => m.absorb = num()?,
            "tough" => m.tough = num()?,
            "hard" => m.hard = num()?,
            "friction" => m.friction = num()?,
            "bounce" => m.bounce = num()?,
            "conducts" => m.conducts = num()? != 0.0,
            "ohm" => {
                m.ohm = num()?;
                if m.ohm <= 0.0 {
                    return Err("电阻率必须大于 0".into());
                }
            }
            "soft" => m.soft = num()? != 0.0,
            "water" => m.made.water = num()?,
            "fat" => m.made.fat = num()?,
            "protein" => m.made.protein = num()?,
            "fiber" => m.made.fiber = num()?,
            "sugar" => m.made.sugar = num()?,
            "salt" => m.made.salt = num()?,
            "lime" => m.made.lime = num()?,
            "rock" => m.made.rock = num()?,
            "metal" => m.made.metal = num()?,
            "soften" => m.soften = num()?,
            "melt" => m.melt = num()?,
            "boil" => m.boil = num()?,
            "freeze" => m.freeze = num()?,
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
            _ => return Err(format!("材料没有属性 `{key}`")),
        }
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
        let id = self.reactions.len();
        match r.input[..] {
            [(a, _)] => {
                self.solo.insert(a, id);
            }
            [(a, _), (b, _)] => {
                self.pair.insert((a, b), id);
                self.pair.insert((b, a), id);
            }
            _ => {}
        }
        self.reactions.push(r);
        Ok(())
    }
}
