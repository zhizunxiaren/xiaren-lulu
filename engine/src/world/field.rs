//! 地表场：0.5 m 一格，记录高度、液体、冰、草和温度。水会流、会冻、会蒸发，草会着火。
//! 只保存玩家周围的一个窗口；窗口移动时，离开的区块把变化交出去，新来的区块从原样加上旧变化恢复。
use crate::base::math::*;
use crate::content::matter::*;
pub use crate::world::terrain::{AMBIENT, CELL, T, TILE};
use crate::world::terrain::{Terrain, Tid, Tile};
use rayon::prelude::*;
use std::collections::BTreeMap;

mod layer;
mod lift;
mod magma;
pub use layer::{Layer, Sheet};
pub use lift::pole_mean;
pub(super) use lift::MIN_LIFT;
pub use magma::CRUST;

/// 活动窗口：玩家周围这么多格是实时计算的，窗口跟着玩家走
pub const TILES: usize = 13;
pub const N: usize = T * TILES;
pub const AREA: f32 = CELL * CELL;
/// 冰达到这个厚度（米）才能承重，液体也不再流动
pub const ICE_HOLD: f32 = 0.04;
/// 活动区块边长（格）。没有变化的区块不计算，也不重新上传给显卡
pub const B: usize = 16;
pub const NB: usize = N.div_ceil(B);
const AWAKE: u8 = 30;

/// 一轮里要逐格算的活。格子不多就一步算完，多了分四步，免得挤在同一步卡一下
#[derive(Clone, Default)]
pub(crate) struct Chore {
    cells: Vec<usize>,
    done: usize,
    each: usize,
}
impl Chore {
    /// 这么多格以内一步算完
    const BULK: usize = 6000;
    pub(crate) fn new(cells: Vec<usize>) -> Chore {
        let n = cells.len();
        Chore { cells, done: 0, each: if n > Chore::BULK { n.div_ceil(4).next_multiple_of(B * B) } else { n } }
    }
    /// 这一步该算的
    pub(crate) fn next(&mut self) -> Vec<usize> {
        let to = (self.done + self.each).min(self.cells.len());
        let v = self.cells[self.done..to].to_vec();
        self.done = to;
        v
    }
    /// 窗口挪了，没算完的跟着挪
    fn shift(&mut self, dx: i32, dz: i32) {
        let n = N as i32;
        let to = |i: usize| (i as i32 % n - dx, i as i32 / n - dz);
        let left = self.cells.drain(..).skip(self.done).map(to);
        self.cells = left.filter(|(x, z)| (0..n).contains(x) && (0..n).contains(z)).map(|(x, z)| (z * n + x) as usize).collect();
        self.done = 0;
    }
}
#[derive(Clone)]
pub struct Field {
    /// 窗口左上角的格子坐标（世界上第几格）
    pub at: (i32, i32),
    pub h: Sheet<f32>,
    /// 液体种类与各自深度（米）
    pub kinds: Vec<MatId>,
    pub liq: Vec<Layer>,
    pub t: Sheet<f32>,
    pub ice: Sheet<f32>,
    pub grass: Sheet<f32>,
    pub damp: Sheet<f32>,
    /// 液体往哪流、每秒几米，平滑过；停着的是 0
    pub flow: Vec<Vec2>,
    /// 正在算的这一步是多少秒；补流水的时候是 0，那几遍不算进流速
    tempo: f32,
    /// 这一轮地面上还没算完的格子，和其中要算的；还没看过起没起反应的格子
    chore: Chore,
    stir: Vec<bool>,
    pub(crate) react: Chore,
    pub fire: Sheet<f32>,
    pub soot: Sheet<f32>,
    /// 当地气温和地貌
    pub air: Sheet<f32>,
    pub zone: Sheet<u32>,
    /// 原来旱了几成，浇过也不变；现在还旱几成用 `thirst`
    pub arid: Sheet<f32>,
    /// 这会儿天上的风（米/秒，世界坐标 x、z）。某一处实际多大用 `wind_on`，三维的用 `Sim::wind_at`
    pub wind: Vec2,
    /// 常年刮大风的地方
    pub(crate) gales: Vec<Gale>,
    /// 雨的大小 0..1，以及全岛土壤的湿度
    pub rain: f32,
    pub soak: f32,
    pub bound: f32,
    /// 清水是第几种液体
    pub(crate) water: Option<usize>,
    /// 地形里原有的几种液体各是第几种，次序同 `Terrain::pools`
    pools: Vec<Option<usize>>,
    /// 自带热源的液体（熔岩）：第几种，多少度结壳
    fed: Vec<(usize, f32)>,
    /// 每个区块还要保持活动多少步
    pub awake: Vec<u8>,
    /// 离开期间水该流、还没补上的秒数
    owed: f32,
    /// 溶液干掉以后剩下、还没落成堆的：哪一格、什么东西、多少公斤
    dregs: BTreeMap<(usize, MatId), f32>,
    /// 各种液体本来是哪种，见 Material::base
    bases: Vec<MatId>,
    /// 稠的液体：第几种，和它的材料
    goo: Vec<(usize, Material)>,
    /// 按世界格号记磁压除以重力加速度，挪窗口时跟着地面
    lift: BTreeMap<u32, f32>,
    pub(super) magnetic: Vec<(usize, Material)>,
    /// 从面上往下结冰的液体排第几、几度结
    icy: Vec<(usize, f32)>,
    /// 补流水时上一遍哪些块的水还在动；空的表示要重新找
    hot: Vec<bool>,
    /// 每次重建地形都不同，画面据此决定是否整张重传
    pub id: u32,
    tick: u32,
}

/// 常年刮大风的一处：海崖、山口。内容里写成笔刷 ["gale", 东, 北, 半径, 每秒几米, 往哪边吹（度，0 往东、90 往北）]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gale {
    at: Vec2,
    r: f32,
    wind: Vec2,
}
/// 从中心到半径的几成都是满风，往外慢慢减
const GALE_CORE: f32 = 0.6;
impl Gale {
    fn of(terrain: &Terrain) -> Vec<Gale> {
        let all = terrain.land.iter().flat_map(|l| &l.brushes).filter(|b| b.0 == "gale" && b.1.len() > 3);
        all.map(|(_, a, _)| {
            let to = a.get(4).copied().unwrap_or(0.0).to_radians();
            Gale { at: vec2(a[0], -a[1]), r: a[2].max(1.0), wind: vec2(to.cos(), -to.sin()) * a[3] }
        }).collect()
    }
}

/// 旱地长回来以后草有多密；地湿到几成草木才肯长
const GREEN: f32 = 0.85;
const SOAKED: f32 = 0.35;

/// 一个区块里和原样不同的格子：格号，然后是高度、温度、冰、草、湿、火、焦，最后是各种液体
pub type Patch = Vec<(u16, Vec<f32>)>;

/// 二维数组整体平移，露出来的部分留着旧值，由调用者重新填
fn slide<V: Copy>(v: &mut [V], n: usize, dx: i32, dz: i32) {
    let m = n as i32;
    if dx.abs() >= m || dz.abs() >= m {
        return;
    }
    let (from, to, len) = (dx.max(0) as usize, (-dx).max(0) as usize, (m - dx.abs()) as usize);
    let mut row = |z: i32| {
        let a = (z + dz) as usize * n + from;
        v.copy_within(a..a + len, z as usize * n + to);
    };
    if dz >= 0 {
        (0..m - dz).for_each(&mut row);
    } else {
        (-dz..m).rev().for_each(&mut row);
    }
}
/// 原来什么都没有的一行
const NONE: [f32; T] = [0.0; T];
/// 一行里和原样差到 most 以上的格子记下来。多半一整行都没变，先一起看有没有，有才一格格记
fn differ(d: &mut [bool], v: &[f32], most: f32, raw: &[f32]) {
    let far = |(x, r): (&f32, &f32)| !((x - r).abs() < most);
    if v.iter().zip(raw).fold(0u32, |n, x| n | far(x) as u32) != 0 {
        d.iter_mut().zip(v.iter().zip(raw)).for_each(|(d, x)| *d |= far(x));
    }
}
/// deep 米深、at 度结冰的一格，待在 air 度的地方会冻多厚。冷的地方，水面本来就冻着
pub(crate) fn iced(air: f32, deep: f32, at: f32) -> f32 {
    if air < at - 2.0 { deep.min(0.3) } else { 0.0 }
}

/// 流速多久跟上变化（秒）
const FLOW_LAG: f32 = 0.5;
/// 补流水最多补多少秒
const OWED: f32 = 300.0;
/// 冷风每平方米每度从水面带走多少热（kW）
const FROST: f32 = 2.0;
/// 不到这么深（米）的一层，跟着空气一起冷下去
const WET: f32 = 0.005;
/// 冰下的水停在冰点附近，不会跟着空气一直冷下去
pub(crate) fn lull(air: f32, deep: f32, at: f32) -> f32 {
    if deep > WET { air.max(at - 0.6) } else { air }
}

/// 一格地皮每热一度要多少热（kJ）
const BED: f32 = 0.02 * AREA * 1500.0;
/// 冰底下、冰侧面的活水带来多少热（kW/m²/℃；侧面按每米厚、每平方米格子算）
const UNDER: f32 = 0.9;
const SIDE: f32 = 4.5;
/// 一摊化开的奶酪、蜡，散热比敞在空气里的水快这么多倍
const SINK: f32 = 45.0;
/// 只比四周热一点点的（化开的巧克力）真要凉半个钟头，热得不到这么多度的，按最多快三倍算
const MILD: f32 = 45.0;
/// 离开期间化冰每次补算多久（秒）
const THAW: f32 = 15.0;
impl Field {
    pub fn pos(&self, i: usize) -> Vec2 {
        vec2((self.at.0 + (i % N) as i32) as f32, (self.at.1 + (i / N) as i32) as f32) * CELL
    }
    pub fn cell(&self, x: f32, z: f32) -> Option<usize> {
        let (i, j) = ((x / CELL).round() as i32 - self.at.0, (z / CELL).round() as i32 - self.at.1);
        (i >= 0 && j >= 0 && i < N as i32 && j < N as i32).then(|| j as usize * N + i as usize)
    }
    /// 另添一处常年大风：中心、半径，风往哪吹（世界坐标 x、z，米/秒）。没有地形定义的实验场用它；不存档，读档以后重新添
    pub fn add_gale(&mut self, at: Vec2, r: f32, wind: Vec2) {
        self.gales.push(Gale { at, r: r.max(1.0), wind });
    }
    /// p 处地面上的风（米/秒）：天上的风，加上地形里写的常年大风。不看近旁有没有东西挡着
    pub fn wind_on(&self, p: Vec2) -> Vec2 {
        self.gales.iter().fold(self.wind, |w, g| {
            let k = 1.0 - (p.distance(g.at) / g.r - GALE_CORE) / (1.0 - GALE_CORE);
            let k = k.clamp(0.0, 1.0);
            // 那儿本来就刮得比这更大的，不往下压
            if k > 0.0 && w.length_squared() < g.wind.length_squared() { w.lerp(g.wind, k * k * (3.0 - 2.0 * k)) } else { w }
        })
    }
    /// 不随窗口移动的格子编号
    pub fn global(&self, i: usize) -> u32 {
        ((self.at.0 + (i % N) as i32 + 4096) as u32) | ((self.at.1 + (i / N) as i32 + 4096) as u32) << 16
    }
    pub fn local(&self, g: u32) -> Option<usize> {
        let (x, z) = ((g & 0xffff) as i32 - 4096 - self.at.0, (g >> 16) as i32 - 4096 - self.at.1);
        (x >= 0 && z >= 0 && x < N as i32 && z < N as i32).then(|| z as usize * N + x as usize)
    }
    pub fn new(lib: &Matter, terrain: &Terrain, corner: Tid) -> Field {
        let kinds: Vec<_> =
            (0..lib.mats.len() as u16).map(MatId).filter(|m| lib.get(*m).phase == Phase::Liquid).collect();
        let n = N * N;
        let mut f = Field {
            at: (corner.0 * T as i32, corner.1 * T as i32),
            h: Sheet::new(0.0, 0),
            liq: vec![Layer::default(); kinds.len()],
            kinds,
            t: Sheet::new(AMBIENT, 1),
            ice: Sheet::new(0.0, 2),
            grass: Sheet::new(0.0, 3),
            damp: Sheet::new(0.0, 4),
            flow: vec![Vec2::ZERO; n],
            tempo: 0.0,
            chore: Chore::default(),
            stir: vec![],
            react: Chore::default(),
            fire: Sheet::new(0.0, 5),
            soot: Sheet::new(0.0, 6),
            air: Sheet::new(AMBIENT, 7),
            zone: Sheet::new(0, 8),
            arid: Sheet::new(0.0, 9),
            wind: Vec2::ZERO,
            gales: Gale::of(terrain),
            rain: 0.0,
            soak: 0.0,
            bound: terrain.bound(),
            water: None,
            pools: vec![],
            fed: vec![],
            awake: vec![AWAKE; NB * NB],
            owed: 0.0,
            dregs: BTreeMap::new(),
            bases: vec![],
            goo: vec![],
            lift: BTreeMap::new(),
            magnetic: vec![],
            icy: vec![],
            hot: vec![],
            id: 0,
            tick: 0,
        };
        f.settle(lib, terrain);
        f.bases = f.kinds.iter().map(|m| lib.base(*m)).collect();
        f.goo = f.sticky(lib);
        f.icy = f.skins(lib);
        f
    }
    /// 换了材料表：液体可能多了几种。返回新的每一种原来排第几
    pub(crate) fn refit(&mut self, lib: &Matter, terrain: &Terrain) -> Vec<Option<usize>> {
        let kinds: Vec<MatId> = (0..lib.mats.len() as u16).map(MatId).filter(|m| lib.get(*m).phase == Phase::Liquid).collect();
        let from: Vec<Option<usize>> = kinds.iter().map(|m| self.slot(*m)).collect();
        self.liq = from.iter().map(|k| k.map_or(Layer::default(), |k| std::mem::take(&mut self.liq[k]))).collect();
        self.kinds = kinds;
        self.settle(lib, terrain);
        self.bases = self.kinds.iter().map(|m| lib.base(*m)).collect();
        self.goo = self.sticky(lib);
        self.icy = self.skins(lib);
        self.dregs.clear();
        from
    }
    /// 材料表后面添了几种：原来的几层不动，新的接在最后
    pub(crate) fn admit(&mut self, lib: &Matter, terrain: &Terrain) {
        let last = self.kinds.last().copied();
        let new = (0..lib.mats.len() as u16).map(MatId).filter(|m| Some(*m) > last && lib.get(*m).phase == Phase::Liquid);
        self.kinds.extend(new);
        self.liq.resize(self.kinds.len(), Layer::default());
        self.settle(lib, terrain);
        self.bases = self.kinds.iter().map(|m| lib.base(*m)).collect();
        self.goo = self.sticky(lib);
        self.icy = self.skins(lib);
    }
    /// 认一认清水、地形里原有的液体、自带热源的液体各是第几种
    pub(crate) fn settle(&mut self, lib: &Matter, terrain: &Terrain) {
        self.magnetic = self.kinds.iter().map(|m| lib.get(*m)).enumerate().filter(|(_, m)| m.magnetic > 0.0).map(|(k, m)| (k, m.clone())).collect();
        self.water = lib.find("water").and_then(|w| self.slot(w));
        self.pools = terrain.pools().iter().map(|p| if p.name.is_empty() { self.water } else { lib.find(&p.name).and_then(|m| self.slot(m)) }).collect();
        self.fed = self.kinds.iter().enumerate().filter_map(|(k, m)| Some((k, lib.skin(*m)?))).collect();
    }
    fn sticky(&self, lib: &Matter) -> Vec<(usize, Material)> {
        self.kinds.iter().map(|m| lib.get(*m)).enumerate().filter(|m| m.1.thick > 0.05 || m.1.congeals()).map(|(k, m)| (k, m.clone())).collect()
    }
    /// 从面上往下结冰的液体，各在几度结：水、牛奶、酒
    fn skins(&self, lib: &Matter) -> Vec<(usize, f32)> {
        self.kinds.iter().enumerate().filter(|k| lib.crusts(*k.1)).map(|(k, m)| (k, lib.get(*m).freeze)).collect()
    }
    /// 第 k 种液体是不是从面上往下结冰的
    pub(crate) fn crusts(&self, k: usize) -> bool {
        self.icy.iter().any(|x| x.0 == k)
    }
    /// 这一格面上结的是哪种液体的冰（最多的那种），几度结
    fn icing(&self, i: usize) -> Option<(usize, f32)> {
        let deep = |k: usize| self.liq[k].at(i);
        self.icy.iter().copied().filter(|x| deep(x.0) > 0.0).reduce(|a, b| if deep(b.0) > deep(a.0) { b } else { a })
    }
    /// 这一格的液体几度结冰。没有会结冰的，算水的
    pub fn frost_at(&self, i: usize) -> f32 {
        self.icing(i).map_or(0.0, |x| x.1)
    }
    /// 把这一格的冰敲开推走，露出底下的活水。返回原来有没有冰
    pub(crate) fn chip(&mut self, i: usize) -> bool {
        let had = self.ice[i] > 0.0;
        if had {
            self.ice[i] = 0.0;
            self.t[i] = self.t[i].max(self.frost_at(i) + 2.0);
            self.wake(i);
        }
        had
    }
    /// 这一格的液体有多稠，按各种液体的深浅平均；多半是不是会凝住的
    fn stiff(&self, i: usize) -> (f32, bool) {
        if self.goo.iter().all(|(k, _)| self.liq[*k].is_dry()) {
            return (0.0, false);
        }
        let d = self.depth(i).max(1e-6);
        let sum = |f: &dyn Fn(&Material) -> f32| self.goo.iter().map(|(k, m)| self.liq[*k].at(i) * f(m)).sum::<f32>() / d;
        (sum(&|m| m.thick_at(self.t[i])), sum(&|m| m.congeals() as u8 as f32) > 0.5)
    }
    /// 这个区块里可能有冰、有熔岩的壳，要一格格看站不站得住
    pub(crate) fn crusty(&self, c: Tid) -> bool {
        let a = self.start(c);
        let any = |v: &[f32]| (0..T).any(|r| v[a + r * N..][..T].iter().fold(false, |o, x| o | (*x > 0.0)));
        any(&self.ice) || self.fed.iter().any(|l| !self.liq[l.0].is_dry() && any(&self.liq[l.0]))
    }
    /// 窗口里的区块
    pub fn tiles(&self) -> impl Iterator<Item = Tid> {
        let c = self.corner();
        (0..TILES as i32).flat_map(move |z| (0..TILES as i32).map(move |x| (c.0 + x, c.1 + z)))
    }
    pub fn corner(&self) -> Tid {
        (self.at.0 / T as i32, self.at.1 / T as i32)
    }
    pub fn has(&self, c: Tid) -> bool {
        let o = self.corner();
        (0..TILES as i32).contains(&(c.0 - o.0)) && (0..TILES as i32).contains(&(c.1 - o.1))
    }
    /// 区块里各格的窗口下标
    pub(crate) fn cells(&self, c: Tid) -> impl Iterator<Item = usize> {
        let a = self.start(c);
        (0..T * T).map(move |k| a + k / T * N + k % T)
    }
    /// 区块左上角那一格的窗口下标
    fn start(&self, c: Tid) -> usize {
        let o = self.corner();
        ((c.1 - o.1) as usize * N + (c.0 - o.0) as usize) * T
    }
    /// 窗口整体移动；留在窗口里的数据跟着挪
    pub fn shift(&mut self, corner: Tid) {
        let to = (corner.0 * T as i32, corner.1 * T as i32);
        let (dx, dz) = (to.0 - self.at.0, to.1 - self.at.1);
        self.at = to;
        self.id += 1;
        self.hot.clear();
        self.chore.shift(dx, dz);
        self.react.shift(dx, dz);
        // 波及的邻格会在轮到的时候重新挑
        self.stir.fill(false);
        self.liq.iter_mut().for_each(Layer::tidy);
        self.liq.iter_mut().for_each(|l| l.slide(dx, dz));
        self.zone.slide(dx, dz);
        for v in [&mut self.h, &mut self.t, &mut self.ice, &mut self.grass, &mut self.damp, &mut self.fire, &mut self.soot, &mut self.air, &mut self.arid] {
            v.slide(dx, dz);
        }
        slide(&mut self.awake, NB, dx / B as i32, dz / B as i32);
    }
    /// 区块恢复成原样，再加上以前留下的变化
    pub fn load(&mut self, terrain: &Terrain, c: Tid, patch: Option<&Patch>) {
        let t = terrain.tile(c);
        let from = self.start(c);
        // 一层一层、一行一行地抄，比一格一格地跳着写快得多
        for r in 0..T {
            let (to, k) = (from + r * N..from + r * N + T, r * T..r * T + T);
            let still = [(&mut self.h, &t.h), (&mut self.grass, &t.grass), (&mut self.air, &t.air), (&mut self.arid, &t.arid)];
            still.into_iter().for_each(|(a, b)| a[to.clone()].copy_from_slice(&b[k.clone()]));
            self.zone[to.clone()].copy_from_slice(&t.zone[k.clone()]);
            self.flow[to.clone()].fill(Vec2::ZERO);
            for a in self.liq.iter_mut().filter(|l| !l.is_dry()) {
                a[to.clone()].fill(0.0);
            }
            for a in [&mut self.damp, &mut self.fire, &mut self.soot, &mut self.ice] {
                a[to.clone()].fill(0.0);
            }
            self.t[to.clone()].copy_from_slice(&t.calm[k.clone()]);
            if let Some(w) = self.pools[0] {
                self.liq[w][to.clone()].copy_from_slice(&t.water[k.clone()]);
                self.ice[to.clone()].copy_from_slice(&t.ice[k.clone()]);
            }
            // 多半的地方没有别的液体，别白白铺开一层
            for k in k.filter(|k| t.mixed && t.pool[*k] != 0.0) {
                if let Some(l) = self.pools[t.kind[k] as usize] {
                    self.liq[l][from + r * N + k % T] = t.pool[k];
                    self.ice[from + r * N + k % T] = t.ice[k];
                }
            }
        }
        let cells: Vec<usize> = if patch.is_some() { self.cells(c).collect() } else { vec![] };
        for (k, v) in patch.into_iter().flatten() {
            let i = cells[*k as usize];
            for (a, x) in [&mut self.h, &mut self.t, &mut self.ice, &mut self.grass, &mut self.damp, &mut self.fire, &mut self.soot].into_iter().zip(v) {
                a[i] = *x;
            }
            for (a, x) in self.liq.iter_mut().zip(&v[7..]).filter(|(a, x)| **x != 0.0 || !a.is_dry()) {
                a[i] = *x;
            }
        }
        let o = self.corner();
        for k in 0..4 {
            let (bx, bz) = ((c.0 - o.0) as usize * 2 + k % 2, (c.1 - o.1) as usize * 2 + k / 2);
            self.awake[bz * NB + bx] = if patch.is_some() { AWAKE } else { 1 };
        }
    }
    /// 区块里第 k 格没人动过时的样子，和 `load` 摆出来的一样。pools 是地形里原有的液体各在第几种
    pub(crate) fn untouched(t: &Tile, k: usize, pools: &[Option<usize>], kinds: usize) -> Vec<f32> {
        let mut v = vec![t.h[k], t.calm[k], if pools[t.kind[k] as usize].is_some() { t.ice[k] } else { 0.0 }, t.grass[k], 0.0, 0.0, 0.0];
        v.resize(7 + kinds, 0.0);
        for (l, d) in [(pools[0], t.water[k]), (pools[t.kind[k] as usize], t.pool[k])] {
            if let Some(l) = l.filter(|_| d != 0.0) {
                v[7 + l] = d;
            }
        }
        v
    }
    /// 地形里原有的几种液体各是第几种
    pub(crate) fn pools(&self) -> &[Option<usize>] {
        &self.pools
    }
    /// 区块里和原样不同的格子
    pub fn patch(&self, terrain: &Terrain, c: Tid) -> Patch {
        let t = terrain.tile(c);
        let a = self.start(c);
        // 多半一格都没变：一层一层比，变了的记下来再收
        let mut diff = [false; T * T];
        // 除了湖和海，这一块地形里还有哪几种
        let wild: Vec<Option<usize>> = (0..if t.mixed { T * T } else { 0 }).map(|k| self.pools[t.kind[k] as usize].filter(|_| t.pool[k] != 0.0)).collect();
        let own = |l: usize| wild.contains(&Some(l));
        for r in 0..T {
            let (at, k) = (a + r * N..a + r * N + T, r * T..r * T + T);
            let d = &mut diff[k.clone()];
            differ(d, &self.h[at.clone()], 1e-4, &t.h[k.clone()]);
            differ(d, &self.t[at.clone()], 0.6, &t.calm[k.clone()]);
            differ(d, &self.ice[at.clone()], 1e-4, &t.ice[k.clone()]);
            differ(d, &self.grass[at.clone()], 1e-4, &t.grass[k.clone()]);
            for v in [&self.damp, &self.fire, &self.soot] {
                differ(d, &v[at.clone()], 1e-4, &NONE);
            }
            for (l, v) in self.liq.iter().enumerate().filter(|(l, v)| !v.is_dry() || Some(*l) == self.pools[0] || own(*l)) {
                let mut some = NONE;
                let raw = if Some(l) == self.pools[0] {
                    &t.water[k.clone()]
                } else if own(l) {
                    k.clone().filter(|k| wild[*k] == Some(l)).for_each(|k| some[k % T] = t.pool[k]);
                    &some[..]
                } else {
                    &NONE[..]
                };
                differ(d, &v[at.clone()], 2e-3, raw);
            }
        }
        let mut out = vec![];
        for k in (0..T * T).filter(|k| diff[*k]) {
            let i = a + k / T * N + k % T;
            let mut v = vec![self.h[i], self.t[i], self.ice[i], self.grass[i], self.damp[i], self.fire[i], self.soot[i]];
            v.extend(self.liq.iter().map(|l| l.at(i)));
            out.push((k as u16, v));
        }
        out
    }
    /// 有变化的格子所在的区块要继续算
    pub fn wake(&mut self, i: usize) {
        self.awake[i / N / B * NB + i % N / B] = AWAKE;
    }
    pub fn wake_all(&mut self) {
        self.awake.fill(AWAKE);
    }
    /// 所有活动区块里的格子
    pub fn live(&self) -> Vec<usize> {
        let mut v = vec![];
        for (b, _) in self.awake.iter().enumerate().filter(|b| *b.1 > 0) {
            v.extend(Self::block(b));
        }
        v
    }
    pub fn block(b: usize) -> impl Iterator<Item = usize> {
        let (x0, z0) = (b % NB * B, b / NB * B);
        (z0..(z0 + B).min(N)).flat_map(move |z| (x0..(x0 + B).min(N)).map(move |x| z * N + x))
    }
    /// 某点周围 r 米内的格子
    pub fn around(&self, p: Vec2, r: f32) -> Vec<usize> {
        let (x0, z0) = (self.at.0 as f32, self.at.1 as f32);
        let clip = |v: f32| v.clamp(0.0, (N - 1) as f32) as usize;
        let mut v = vec![];
        for z in clip((p.y - r) / CELL - z0)..=clip((p.y + r) / CELL - z0 + 1.0) {
            for x in clip((p.x - r) / CELL - x0)..=clip((p.x + r) / CELL - x0 + 1.0) {
                if self.pos(z * N + x).distance(p) <= r {
                    v.push(z * N + x);
                }
            }
        }
        v
    }
    /// 土壤湿度：局部泼水和全岛下雨取大的
    pub fn moist(&self, i: usize) -> f32 {
        self.damp[i].max(self.soak)
    }
    pub fn slot(&self, m: MatId) -> Option<usize> {
        self.kinds.iter().position(|k| *k == m)
    }
    pub fn depth(&self, i: usize) -> f32 {
        self.liq.iter().map(|l| l.at(i)).sum()
    }
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        let (u, v) = (
            (x / CELL - self.at.0 as f32).clamp(0.0, (N - 2) as f32 + 0.999),
            (z / CELL - self.at.1 as f32).clamp(0.0, (N - 2) as f32 + 0.999),
        );
        let (i, j) = (u as usize, v as usize);
        let (fx, fz) = (u - i as f32, v - j as f32);
        let g = |a: usize, b: usize| self.h[(j + b) * N + i + a];
        (g(0, 0) * (1.0 - fx) + g(1, 0) * fx) * (1.0 - fz) + (g(0, 1) * (1.0 - fx) + g(1, 1) * fx) * fz
    }
    /// 液面高度；没有液体时返回 None
    pub fn level(&self, x: f32, z: f32) -> Option<(f32, usize)> {
        let i = self.cell(x, z)?;
        let d = self.depth(i);
        (d > 0.015).then(|| (self.h[i] + d, i))
    }
    /// 部件底面附近最深的液体，薄液膜也算接触
    pub fn contact(&self, lo: Vec3, hi: Vec3) -> Option<(f32, usize)> {
        let c = (lo + hi) / 2.0;
        [(c.x, c.z), (lo.x, c.z), (hi.x, c.z), (c.x, lo.z), (c.x, hi.z)]
            .into_iter()
            .filter_map(|(x, z)| self.cell(x, z))
            .map(|i| (self.depth(i), i))
            .filter(|x| x.0 > 0.002)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(d, i)| (self.h[i] + d, i))
    }
    /// 这一格主要是哪种液体。溶液算它本来的那种：盐水也是水
    pub fn main_liquid(&self, i: usize) -> Option<MatId> {
        let k = (0..self.kinds.len()).max_by(|a, b| self.liq[*a].at(i).total_cmp(&self.liq[*b].at(i)))?;
        (self.liq[k][i] > 0.0).then(|| self.bases[k])
    }
    fn capacity(&self, i: usize, lib: &Matter) -> f32 {
        // 只有表层 0.15 m 参与快速换热，地面按 2 cm 土壤计
        let d = self.depth(i);
        let k = if d > 0.15 { 0.15 / d } else { 1.0 };
        let l: f32 = self
            .kinds
            .iter()
            .zip(&self.liq)
            .filter(|(_, l)| !l.is_dry())
            .map(|(m, l)| l[i] * k * AREA * lib.get(*m).density * lib.get(*m).cp)
            .sum();
        l + BED
    }
    pub fn add_liquid(&mut self, lib: &Matter, p: Vec3, m: MatId, kg: f32, t: f32) {
        let Some(k) = self.slot(m) else { return };
        let md = lib.get(m);
        // 稠的滴在哪就堆在哪，自己慢慢摊开
        if let Some(c) = self.cell(p.x, p.z).filter(|_| md.thick_at(t) > 0.3) {
            self.blend(lib, c, m, kg, t);
            return;
        }
        // 摊在 3×3 格上；铁水、玻璃液又稠又重，有坑就只往坑里去
        let cells: Vec<usize> = (-1..=1)
            .flat_map(|a| (-1..=1).map(move |b| (a, b)))
            .filter_map(|(a, b)| self.cell(p.x + a as f32 * CELL, p.z + b as f32 * CELL))
            .collect();
        let top = |i: usize| self.h[i] + self.depth(i);
        let low = cells.iter().map(|i| top(*i)).fold(f32::MAX, f32::min);
        let cells: Vec<usize> = cells.into_iter().filter(|i| md.freeze < 400.0 || top(*i) < low + 0.04).collect();
        let each = kg / cells.len().max(1) as f32;
        for i in cells {
            let c = self.capacity(i, lib);
            let q = each * md.cp;
            self.t[i] = (self.t[i] * c + t * q) / (c + q);
            self.liq[k][i] += each / md.density / AREA;
            self.damp[i] = 1.0;
            self.wake(i);
        }
    }
    /// 一格里添些液体，和这一格的混在一起
    pub(crate) fn blend(&mut self, lib: &Matter, i: usize, m: MatId, kg: f32, t: f32) {
        let Some(k) = self.slot(m) else { return };
        let (c, q) = (self.capacity(i, lib), kg * lib.get(m).cp);
        self.t[i] = (self.t[i] * c + t * q) / (c + q);
        self.liq[k][i] += kg / lib.get(m).density / AREA;
        self.wake(i);
    }
    /// 冰层侧面有多少露在水里（米）：四邻的冰比它薄多少，合起来算
    fn bare_side(&self, i: usize) -> f32 {
        let (x, z) = (i % N, i / N);
        let ice = self.ice[i];
        if ice <= 0.0 || x == 0 || z == 0 || x == N - 1 || z == N - 1 {
            return 0.0;
        }
        [i - 1, i + 1, i - N, i + N].into_iter().filter(|j| self.depth(*j) > 0.05).map(|j| (ice - self.ice[j]).max(0.0)).sum()
    }
    /// 一格现在散掉多少热（kW，吸热为负）。冰的底下和侧面也受热：活水不断把热带过来，土地慢一些。
    /// 边上的冰两面挨着水，所以从边往里一圈圈化。化多少冰就要吸多少热，不会凭空化掉
    fn loss(&self, i: usize) -> f32 {
        if self.molten(i) {
            return self.rise(i);
        }
        let (t, d) = (self.t[i], self.depth(i));
        let (air, at) = (self.rest(i, d), self.frost_at(i));
        let k = |t: f32| (t + 273.0).max(0.0).powi(4);
        let up = 0.02 * (t - air) + 5.67e-11 * (k(t) - k(air));
        let under = if self.ice[i] > 0.0 && air > at { (if d - self.ice[i] > 0.05 { UNDER } else { 0.1 }) + SIDE * self.bare_side(i) } else { 0.0 };
        // 冷风刮着的水面结冰：头一层结得快，冰越厚隔得越严，越结越慢
        let frost = if self.freezing(i) { FROST * (t.max(at) - self.air[i]) / (1.0 + self.ice[i] / 0.05) } else { 0.0 };
        // 一摊还淌着的贴着凉地皮，热也往地里走；火一直烤着，底下的地皮也烫了，就不怎么往里走
        let wet = self.goo.iter().find(|(k, m)| self.liq[*k].at(i) > 0.002 && m.congeals()).filter(|_| t > air + 5.0 && self.fire[i] <= 0.0);
        let sink = wet.map_or(1.0, |(_, m)| 1.0 + (SINK * (MILD / (t - air)).clamp(1.0, 3.0) - 1.0) * (1.0 - (t - m.freeze - 40.0) / 60.0).clamp(0.0, 1.0));
        (up * sink + frost - under * (air - t.min(at)).max(0.0)) * AREA * 8.0
    }
    /// 冷的地方，水还没冻到该有的厚度；和 frozen 说的是同一回事
    fn freezing(&self, i: usize) -> bool {
        // 够不上任何一种的冰点就不用往下看
        self.icy.iter().any(|x| self.air[i] < x.1 - 2.0) && self.icing(i).is_some_and(|(k, at)| self.liq[k][i] > 0.01 && self.ice[i] < iced(self.air[i], self.liq[k][i], at) - 1e-4)
    }
    /// 离开了 secs 秒的区块一次补上：冰化掉或冻上、温度回到当地气温、水膜和湿土变干、油烧完。
    /// 和每步计算用同样的规律，只是一步跨过一段平稳的变化
    pub(crate) fn lapse(&mut self, lib: &Matter, c: Tid, secs: f32) {
        if self.running(c) {
            self.owed = self.owed.max(secs.min(OWED));
        }
        // 冰从边上往里化，要一段一段算，先化的让出水面，后面的才挨得着
        let mut last = secs;
        while last > THAW && self.cells(c).any(|i| self.ice[i] > 0.0 && self.air[i] > self.frost_at(i)) {
            self.cells(c).collect::<Vec<_>>().into_iter().for_each(|i| self.temper(lib, i, THAW));
            last -= THAW;
        }
        let fuels: Vec<(usize, f32)> = (0..self.kinds.len()).filter(|k| !self.liq[*k].is_dry()).filter_map(|k| Some((k, lib.burns(self.kinds[k])?.rate * 8.0 / lib.get(self.kinds[k]).density))).collect();
        for i in self.cells(c).collect::<Vec<_>>() {
            if let Some((o, rate)) = fuels.iter().copied().find(|o| self.fire[i] > 0.0 && self.liq[o.0][i] > 0.0004) {
                // 和 field_reacts 里的油火一样快
                self.liq[o][i] -= rate * secs;
                self.soot[i] = 1.0;
                if self.liq[o][i] <= 0.0005 {
                    (self.liq[o][i], self.fire[i]) = (0.0, 0.0);
                } else {
                    continue;
                }
            }
            self.temper(lib, i, last);
            self.sprout(i, secs);
            let mut left = secs;
            let d = self.depth(i);
            if d > 0.0 && d < 0.006 {
                self.dry_film(lib, i, secs);
                left -= d / 0.0001;
            }
            if self.depth(i) <= 0.0 {
                self.damp[i] = (self.damp[i] - 0.01 * left.max(0.0)).max(0.0);
                self.ice[i] = 0.0;
            }
        }
    }
    fn temper(&mut self, lib: &Matter, i: usize, secs: f32) {
        let w = self.icing(i);
        let at = w.map_or(0.0, |w| w.1);
        let mut left = secs;
        for _ in 0..80 {
            let deep = w.map_or(0.0, |w| self.liq[w.0][i]);
            let (t, air, q) = (self.t[i], self.rest(i, self.depth(i)), self.loss(i));
            let melting = deep > 0.0 && self.ice[i] > 0.0 && q < 0.0;
            let icing = self.freezing(i);
            if left <= 0.0 || !melting && !icing && (t - air).abs() <= 0.5 {
                return;
            }
            let latent = w.map(|w| lib.get(self.kinds[w.0])).map_or(0.0, |m| m.latent * m.density) * AREA;
            let room = deep.min(0.3) - self.ice[i];
            if melting && t >= at {
                let x = (-q * left / latent).min(self.ice[i]);
                left -= x * latent / -q;
                self.ice[i] = if self.ice[i] - x < 1e-5 { 0.0 } else { self.ice[i] - x };
                continue;
            }
            if deep > 0.0 && q > 0.0 && t <= at && room > 1e-5 {
                let x = (q * left / latent).min(room).min(0.01);
                left -= x * latent / q;
                self.ice[i] += x;
                continue;
            }
            // 朝着气温变，遇到冰点先停下
            let stop = deep > 0.0 && (melting && t < at || q > 0.0 && t > at && air < at);
            let rate = q / self.capacity(i, lib);
            let dt = (((t - air) / rate).abs() * 0.3).max(0.05).min(left);
            let to = t - rate * dt;
            if stop && (to >= at) != (t > at) {
                left -= (t - at) / rate;
                self.t[i] = at;
            } else {
                left -= dt;
                self.t[i] = to;
            }
        }
        self.t[i] = self.rest(i, self.depth(i));
    }
    /// 薄薄一层水自己晾干 secs 秒。清水先干，溶液后干，溶着的东西留下来
    fn dry_film(&mut self, lib: &Matter, i: usize, secs: f32) {
        let mut most: f32 = 0.0;
        for salty in [false, true] {
            for k in 0..self.kinds.len() {
                let m = lib.get(self.kinds[k]);
                let d = self.liq[k].at(i);
                if d <= 0.0 || m.boil > 105.0 || m.leaves.is_some() != salty {
                    continue;
                }
                let x = (0.0001 * secs - if salty { most } else { 0.0 }).clamp(0.0, d);
                most = most.max(x);
                self.liq[k][i] = d - x;
                self.settle_out(m, i, x * AREA * m.density);
            }
        }
    }
    /// 走了 kg 公斤溶液，剩下的先记着
    fn settle_out(&mut self, m: &Material, i: usize, kg: f32) {
        if let Some(s) = m.leaves.filter(|_| kg > 0.0) {
            *self.dregs.entry((i, s)).or_insert(0.0) += kg * m.leave;
        }
    }
    /// 该落成堆的：在哪、什么东西、多少公斤。all：不管攒够没有都拿走
    pub(crate) fn residue(&mut self, all: bool) -> Vec<(Vec3, MatId, f32)> {
        let list = std::mem::take(&mut self.dregs);
        let (go, stay): (Vec<_>, Vec<_>) = list.into_iter().partition(|((i, _), kg)| all || *kg > 0.25 || self.depth(*i) <= 0.0);
        self.dregs.extend(stay);
        go.into_iter().map(|((i, m), kg)| (vec3(self.pos(i).x, self.h[i] + 0.03, self.pos(i).y), m, kg)).collect()
    }
    /// 给一格加热（kJ，可为负），处理沸腾和结冰；返回蒸发的蒸汽质量
    pub fn heat(&mut self, lib: &Matter, i: usize, q: f32) -> f32 {
        self.wake(i);
        let c = self.capacity(i, lib);
        let mut t = self.t[i] + q / c;
        let mut steam = 0.0;
        let icing = self.icing(i).map(|x| x.0);
        if icing.is_none() {
            self.ice[i] = 0.0;
        }
        for k in 0..self.kinds.len() {
            let m = lib.get(self.kinds[k]);
            let d = self.liq[k].at(i);
            if d <= 0.0 {
                continue;
            }
            let kg = d * AREA * m.density;
            if t > m.boil {
                let x = ((t - m.boil) * c / m.latent_boil).min(kg);
                t -= x * m.latent_boil / c;
                self.liq[k][i] = (d - x / m.density / AREA).max(0.0);
                match m.boils.filter(|b| lib.steam != Some(*b)) {
                    // 酒精、汽油、液氮烧开了，跑出来的不是水汽，是它自己的气
                    Some(b) => *self.dregs.entry((i, b)).or_insert(0.0) += x * (1.0 - m.leave),
                    None => steam += x * (1.0 - m.leave),
                }
                self.settle_out(m, i, x);
            }
            if Some(k) == icing {
                // 水结成冰仍计入深度，ice 记录已冻厚度
                if t < m.freeze && self.ice[i] < d.min(0.3) {
                    let x = ((m.freeze - t) * c / m.latent / m.density / AREA).min(d.min(0.3) - self.ice[i]);
                    self.ice[i] += x;
                    t += x * m.latent * m.density * AREA / c;
                } else if t > m.freeze && self.ice[i] > 0.0 {
                    let x = ((t - m.freeze) * c / m.latent / m.density / AREA).min(self.ice[i]);
                    self.ice[i] -= x;
                    t -= x * m.latent * m.density * AREA / c;
                }
                self.ice[i] = self.ice[i].min(self.liq[k][i]);
            }
        }
        self.t[i] = t.clamp(-60.0, 2600.0);
        steam
    }
    /// 第 i 格里第 k 种液体凝住了 done 成（0..1）：凉过凝点，散掉的热先拿去凝，凝透了才接着凉；
    /// 又热过凝点就反过来化。厚的要散的热多，凝得慢。返回现在凝住了几成
    pub(crate) fn harden(&mut self, lib: &Matter, i: usize, k: usize, done: f32) -> f32 {
        let m = lib.get(self.kinds[k]);
        self.harden_at(lib, i, m.freeze, m.latent * m.density * self.liq[k][i] * AREA, done)
    }
    /// 同上，几样混在一起的：合在一起几度凝，一共要散多少热
    pub(crate) fn harden_at(&mut self, lib: &Matter, i: usize, freeze: f32, whole: f32, done: f32) -> f32 {
        let c = self.capacity(i, lib);
        let whole = whole.max(1e-6);
        let now = (done + (freeze - self.t[i]) * c / whole).clamp(0.0, 1.0);
        self.t[i] += (now - done) * whole / c;
        self.wake(i);
        now
    }
    pub fn ignite(&mut self, i: usize) {
        if self.grass[i] > 0.12 && self.fire[i] <= 0.0 && self.moist(i) < 0.35 && self.depth(i) < 0.01 {
            self.wake(i);
            self.fire[i] = 0.05;
        }
    }
    /// 旱地还旱几成：草木长回来多少，就好了多少
    pub fn thirst(&self, i: usize) -> f32 {
        self.parched(self.arid[i], self.grass[i])
    }
    pub fn parched(&self, arid: f32, grass: f32) -> f32 {
        arid * (1.0 - grass / GREEN).clamp(0.0, 1.0)
    }
    /// 旱地湿透了或者积着浅水，草木正在长回来。烧焦的地方不长
    fn sprouting(&self, i: usize, d: f32) -> bool {
        self.arid[i] > 0.0
            && self.grass[i] < GREEN * self.arid[i] - 1e-4
            && self.fire[i] <= 0.0
            && self.soot[i] < 0.3
            && d < 0.3
            && (self.damp[i] > SOAKED || self.flooded(i))
    }
    fn flooded(&self, i: usize) -> bool {
        self.ice[i] <= 0.0 && self.water.is_some_and(|w| self.liq[w][i] > 0.002)
    }
    /// 过了 secs 秒，草木长回来多少。返回这一步长了没有
    fn sprout(&mut self, i: usize, secs: f32) -> bool {
        if !self.sprouting(i, self.depth(i)) {
            return false;
        }
        // 地每秒干 0.01，干到不够湿就停；积着水的一直长
        let secs = if self.flooded(i) { secs } else { secs.min((self.damp[i] - SOAKED) / 0.01) };
        self.grass[i] = (self.grass[i] + secs * GREEN / 45.0).min(GREEN * self.arid[i]);
        true
    }
    pub fn wet(&mut self, i: usize, k: f32) {
        self.wake(i);
        self.damp[i] = (self.damp[i] + k).min(1.0);
        if self.damp[i] > 0.4 {
            self.fire[i] = 0.0;
        }
    }
    /// 这一步算下来会不会有变化：水要流、薄水膜在干、地还湿着、冷热没追平、有火。
    /// 条件要和 step 里的一样，少一条就会有格子停住不动
    fn stirs(&self, i: usize, d: f32) -> bool {
        if self.sprouting(i, d) || self.fire[i] > 0.0 || self.t[i] > 260.0 || (self.t[i] - self.rest(i, d)).abs() > 0.5 {
            return true;
        }
        if d < 0.006 {
            return d > 0.0 || self.damp[i] > 0.0 || self.ice[i] != 0.0;
        }
        if self.freezing(i) {
            return true;
        }
        let (x, z) = (i % N, i / N);
        let edge = x == 0 || z == 0 || x == N - 1 || z == N - 1;
        !edge && !self.holds(i) && self.downhill(i, d, 0.002)
    }
    /// 先挑出会变的格子。刚读档、刚走进一片新地方时十几万格都醒着，真有变化的没几格，几个核一起挑很快
    fn stirring(&self, cells: &[usize]) -> Vec<bool> {
        let mut out = vec![false; N * N];
        self.pick(cells, &mut out);
        out
    }
    /// 把要算的格子记进 out，原来记着的留着
    fn pick(&self, cells: &[usize], out: &mut [bool]) {
        // 叫醒别的核也要花时间，两万多格以内自己看更快
        if cells.len() < 100 * B * B {
            self.choose(cells).into_iter().for_each(|i| out[i] = true);
            return;
        }
        let hit: Vec<Vec<usize>> = crate::base::crew::together(|| {
            cells.par_chunks(4096).map(|c| self.choose(c)).collect()
        });
        hit.into_iter().flatten().for_each(|i| out[i] = true);
    }
    /// 这些格子里会变的。格子多半一排排挨着，液体一排一起加，比一格格查快得多
    fn choose(&self, cells: &[usize]) -> Vec<usize> {
        let mut out = vec![];
        for row in cells.chunks(B) {
            let (a, n) = (row[0].min(row[row.len() - 1]), row.len());
            let mut deep = [0.0; B];
            if row.iter().enumerate().all(|(k, i)| *i == a + k) || row.iter().enumerate().all(|(k, i)| *i == a + n - 1 - k) {
                for l in self.liq.iter().filter(|l| !l.is_dry()) {
                    deep[..n].iter_mut().zip(&l[a..a + n]).for_each(|(d, l)| *d += l);
                }
                out.extend(row.iter().filter(|i| self.stirs(**i, deep[**i - a])));
            } else {
                out.extend(row.iter().filter(|i| self.stirs(**i, self.depth(**i))));
            }
        }
        out
    }
    pub fn step(&mut self, lib: &Matter, dt: f32, rng: &mut Rng) {
        let cells = self.due(dt);
        let mut stir = self.stirring(&cells);
        self.sweep(cells, &mut stir, lib, dt, rng);
    }
    /// 和 step 一样，只是不挑，每格都算。慢，只用来核对 step 有没有漏掉哪一格
    pub fn step_every(&mut self, lib: &Matter, dt: f32, rng: &mut Rng) {
        let cells = self.due(dt);
        self.sweep(cells, &mut vec![true; N * N], lib, dt, rng);
    }
    /// 新的一轮开始：排好要算哪些格子。接着每步叫一次 share
    pub(crate) fn begin(&mut self, dt: f32) {
        self.chore = Chore::new(self.due(dt));
        self.stir.clear();
        self.stir.resize(N * N, false);
    }
    /// 算这一步该算的那一份，结果和 step 一样，只是大片的水和火分在四步里
    pub(crate) fn share(&mut self, lib: &Matter, dt: f32, rng: &mut Rng) {
        let cells = self.chore.next();
        if cells.is_empty() {
            return;
        }
        let mut stir = std::mem::take(&mut self.stir);
        self.pick(&cells, &mut stir);
        self.sweep(cells, &mut stir, lib, dt, rng);
        self.stir = stir;
    }
    /// 这一步轮到哪些格子，按什么顺序
    fn due(&mut self, dt: f32) -> Vec<usize> {
        self.tick += 1;
        self.soak = (self.soak + dt * if self.rain > 0.05 { 0.03 * self.rain } else { -0.004 }).clamp(0.0, 1.0);
        // 轮流叫醒一个区块兜底
        let b = self.tick as usize % (NB * NB);
        self.awake[b] = self.awake[b].max(1);
        let mut cells = self.live();
        let keep = (-dt / FLOW_LAG).exp();
        for i in &cells {
            self.flow[*i] *= keep;
        }
        for b in 0..self.awake.len() {
            // 要歇了：水早就停了
            if self.awake[b] == 1 {
                Self::block(b).for_each(|i| self.flow[i] = Vec2::ZERO);
            }
            self.awake[b] = self.awake[b].saturating_sub(1);
        }
        if self.tick % 2 == 1 {
            cells.reverse();
        }
        cells
    }
    /// 一格的液体向更低的邻格流一步。返回流走多深
    fn pour(&mut self, lib: &Matter, i: usize, stir: &mut [bool]) -> f32 {
        let (nk, mut gone) = (self.kinds.len(), 0.0);
        if self.depth(i) <= 0.005 || self.holds(i) {
            return gone;
        }
        let drawn = self.drawn(i);
        for j in [i - 1, i + 1, i - N, i + N] {
            if self.holds(j) {
                continue;
            }
            let (a, b) = (self.depth(i), self.depth(j));
            let diff = self.h[i] + a - self.h[j] - b;
            let pull = if drawn { self.pull(i, j) } else { 0.0 };
            if a > 0.005 && (diff > 0.002 || pull != 0.0) {
                let (mv, w, cb) = if pull != 0.0 {
                    self.separate(lib, i, j, a, diff, pull)
                } else {
                    let mv = self.ooze(i, j, diff, (diff * 0.22).min((a - 0.004) * 0.25), false);
                    if mv <= 0.0 {
                        continue;
                    }
                    let (ca, cb) = (self.capacity(i, lib), self.capacity(j, lib));
                    for k in 0..nk {
                        if self.liq[k].is_dry() {
                            continue;
                        }
                        let q = self.liq[k][i] / a * mv;
                        self.liq[k][i] -= q;
                        self.liq[k][j] += q;
                    }
                    (mv, mv / a * (ca - BED), cb)
                };
                if mv <= 0.0 {
                    continue;
                }
                gone += mv;
                if self.tempo > 0.0 {
                    let to = if j + 1 == i { -Vec2::X } else if j == i + 1 { Vec2::X } else if j < i { -Vec2::Y } else { Vec2::Y };
                    // 这一面流过去的水，摊到整个截面上有多快
                    self.flow[i] += to * (mv * CELL / self.tempo / a) * (1.0 - (-self.tempo / FLOW_LAG).exp());
                }
                // 流走多少就带走多少热，地皮那份热留在原地
                self.t[j] = (self.t[j] * cb + self.t[i] * w) / (cb + w);
                self.damp[j] = 1.0;
                // 自己低了，四邻可能流过来；流进去的那格也在四邻里
                around(i, stir);
                if mv > 4e-5 {
                    self.wake(i);
                    self.wake(j);
                }
            }
        }
        gone
    }
    /// 离开时水还在流的，回来以后多流几遍，追上欠的时间。流平了就不再追。
    /// 一轮四步里挑两步各流一遍，和平时那遍错开，免得挤在同一步：欠两分钟，一分钟追上。
    /// fresh：重新看所有醒着的块；不然只管上一遍水在动的和它四周的
    pub(crate) fn catch_up(&mut self, lib: &Matter, dt: f32, fresh: bool) {
        if self.owed <= 0.0 {
            return;
        }
        if fresh || self.hot.is_empty() {
            self.hot = self.awake.iter().map(|a| *a > 0).collect();
        }
        self.owed -= dt;
        let cells: Vec<usize> = (0..NB * NB).filter(|b| self.hot[*b]).flat_map(Self::block).collect();
        let mut stir = self.stirring(&cells);
        self.hot.fill(false);
        for i in cells {
            let (x, z) = (i % N, i / N);
            if stir[i] && x > 0 && z > 0 && x < N - 1 && z < N - 1 && self.pour(lib, i, &mut stir) > 4e-5 {
                let (bx, bz) = (x / B, z / B);
                for z in bz.saturating_sub(1)..(bz + 2).min(NB) {
                    self.hot[z * NB + bx.saturating_sub(1)..z * NB + (bx + 2).min(NB)].fill(true);
                }
            }
        }
        if !self.hot.contains(&true) {
            self.owed = 0.0;
        }
    }
    /// 这个区块里有水正往低处流
    fn running(&self, c: Tid) -> bool {
        self.cells(c).any(|i| {
            let d = self.depth(i);
            let (x, z) = (i % N, i / N);
            d > 0.02 && !self.holds(i) && x > 0 && z > 0 && x < N - 1 && z < N - 1
                && self.downhill(i, d, 0.03)
        })
    }
    /// 照顺序算挑出来的格子。算的时候波及的邻格也跟着挑进来，结果和每格都算一遍完全一样
    fn sweep(&mut self, cells: Vec<usize>, stir: &mut [bool], lib: &Matter, dt: f32, rng: &mut Rng) {
        self.tempo = dt;
        for i in cells {
            if !stir[i] {
                continue;
            }
            let (x, z) = (i % N, i / N);
            let edge = x == 0 || z == 0 || x == N - 1 || z == N - 1;
            let d = self.depth(i);
            // 流动：向更低的邻格按液面差输送，留一层薄膜
            if !edge {
                self.pour(lib, i, stir);
            }
            if self.sprout(i, dt) {
                self.wake(i);
            }
            // 薄水膜蒸发、散热
            if d > 0.0 && d < 0.006 {
                self.wake(i);
                around(i, stir);
                self.dry_film(lib, i, dt);
            } else if d <= 0.0 {
                if self.damp[i] > 0.0 {
                    self.wake(i);
                }
                self.damp[i] = (self.damp[i] - 0.01 * dt).max(0.0);
                self.ice[i] = 0.0;
            }
            let air = self.rest(i, self.depth(i));
            let icing = self.freezing(i);
            if icing || (self.t[i] - air).abs() > 0.5 {
                let (c, loss) = (self.capacity(i, lib), self.loss(i));
                let q = (loss * dt).abs().min(if icing { f32::MAX } else { (self.t[i] - air).abs() * c * 0.5 });
                self.heat(lib, i, -q * loss.signum());
                if d > 0.0 {
                    around(i, stir);
                }
            }
            // 草火（没有加载的地方见 stream/blaze.rs，改规律时两边一起改）
            if self.fire[i] > 0.0 {
                self.wake(i);
                self.fire[i] = (self.fire[i] + dt * 1.5).min(1.0);
                self.grass[i] -= dt * 0.16;
                self.soot[i] = (self.soot[i] + dt * 0.4).min(1.0);
                if self.grass[i] <= 0.05 || self.damp[i] > 0.5 || self.soak > 0.4 && rng.f() < dt * 0.5 {
                    self.fire[i] = 0.0;
                    self.grass[i] = self.grass[i].max(0.0);
                } else if !edge && self.fire[i] > 0.5 {
                    let dir = [i - 1, i + 1, i - N, i + N, i - N - 1, i - N + 1, i + N - 1, i + N + 1];
                    let j = dir[(rng.next() % 8) as usize];
                    // 顺风蔓延得快，逆风慢
                    let to = (self.pos(j) - self.pos(i)).normalize_or_zero();
                    let k = (1.0 + to.dot(self.wind_on(self.pos(i))) * 0.28).clamp(0.15, 3.5);
                    if rng.f() < dt * 0.42 * k * self.grass[j] * (1.0 - self.moist(j)) {
                        self.ignite(j);
                        stir[j] = true;
                    }
                }
            } else if self.t[i] > 260.0 {
                self.ignite(i);
            }
        }
        self.tempo = 0.0;
    }
}
/// 这一格的水面变了，四邻也要跟着算
fn around(i: usize, stir: &mut [bool]) {
    for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(N), i + N] {
        if let Some(s) = stir.get_mut(j) {
            *s = true;
        }
    }
}
