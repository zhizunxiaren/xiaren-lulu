//! 地形的“原样”：由笔刷和种子算出，同一个坐标永远得到同一个结果。
//! 世界再大也不用存它，存档只记和它的差别。算出来的结果按区块缓存，后台线程提前备好前方的区块。
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::base::math::*;
use crate::content::lang::Land;
use crate::content::pool::Pool;
use crate::world::field::{iced, lull};

pub const CELL: f32 = 0.5;
/// 区块边长（格）。地形、物体和存档都按区块加载
pub const T: usize = 32;
/// 最多留着这么多块算好的地形
const KEEP: usize = 1200;
/// 区块边长（米）
pub const TILE: f32 = T as f32 * CELL;
pub const AMBIENT: f32 = 18.0;
/// 远景网格的间距（米）和每边点数
pub const FAR_STEP: f32 = 4.0;
pub const FAR_N: usize = 512;
/// 有植物的范围：离原点多少个区块
const WIDE: i32 = 64;

/// 区块坐标
pub type Tid = (i32, i32);
pub fn tile_of(x: f32, z: f32) -> Tid {
    ((x / TILE).floor() as i32, (z / TILE).floor() as i32)
}

fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) >> 8) as f32 / 16777216.0
}
pub fn noise(p: Vec2) -> f32 {
    let (i, f) = (p.floor(), p - p.floor());
    let u = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let g = |a: i32, b: i32| hash(i.x as i32 + a, i.y as i32 + b);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(l(g(0, 0), g(1, 0), u.x), l(g(0, 1), g(1, 1), u.x), u.y)
}
/// 山脊状的噪声，0..1
fn crest(p: Vec2) -> f32 {
    let r = |p: Vec2| 1.0 - (noise(p) * 2.0 - 1.0).abs();
    r(p) * 0.6 + r(p * 2.3 + 11.0) * 0.27 + r(p * 5.1 + 5.0) * 0.13
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 地貌：雪原、沙漠、火山灰地、沼泽。每格记四个权重
pub const ZONES: [(&str, f32); 4] = [("snow", -9.0), ("desert", 34.0), ("ash", 27.0), ("swamp", 20.0)];

/// 一个点的原样
#[derive(Clone, Copy, Default, Debug)]
pub struct Spot {
    pub h: f32,
    pub grass: f32,
    /// 湖、河、海有多深（米），装的是 Terrain::pools 的第 0 种
    pub water: f32,
    /// 别的液体有多深（米），是第几种。有它的地方没有上面那种
    pub pool: f32,
    pub kind: u8,
    pub air: f32,
    pub zone: [f32; 4],
    /// 树林的茂密程度，和不许长树的程度
    pub woods: f32,
    pub bare: f32,
    /// 旱了多久：0 平常，1 干裂。浇透以后草木慢慢长回来
    pub arid: f32,
}
/// 一个区块的原样
pub struct Tile {
    pub h: Vec<f32>,
    pub grass: Vec<f32>,
    pub water: Vec<f32>,
    pub pool: Vec<f32>,
    pub kind: Vec<u8>,
    /// 这一块里有没有湖和海以外的液体。多半没有，省得一格格看
    pub mixed: bool,
    pub air: Vec<f32>,
    pub zone: Vec<u32>,
    pub arid: Vec<f32>,
    /// 没人动过时有多热、水面冻多厚
    pub calm: Vec<f32>,
    pub ice: Vec<f32>,
}
/// 一株自然生长的植物或石头：种类、变体、位置（世界坐标 x、z）、朝向
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub kind: u8,
    pub form: u8,
    pub at: Vec3,
    pub yaw: f32,
}
/// 整个世界的概貌：远景用的粗网格，和所有植物的位置
pub struct Wide {
    /// 每点：地面高、水面高（没有水时低于地面）、草（小数部分）和树（整数部分 0..8，焦土再加 16 的倍数）、地貌
    pub far: Vec<[f32; 4]>,
    plants: Vec<Vec<Plant>>,
}
pub struct Terrain {
    pub land: Option<Land>,
    /// 这片地上原有的液体，第 0 种是湖、河、海里的
    pools: Vec<Pool>,
    /// 算好的区块，各是什么时候最后用到的
    tiles: RwLock<HashMap<Tid, (Arc<Tile>, AtomicU64)>>,
    uses: AtomicU64,
    asked: Mutex<HashSet<Tid>>,
    jobs: Mutex<Option<Sender<Tid>>>,
    wide: OnceLock<Wide>,
}
/// 植物每个区块最多这么多乘这么多个位置
const PATCH: i32 = 4;

pub fn pack(z: [f32; 4]) -> u32 {
    z.iter().enumerate().fold(0, |a, (i, v)| a | ((v.clamp(0.0, 1.0) * 255.0) as u32) << (8 * i))
}

impl Terrain {
    /// 同一片土地只算一次，几局游戏共用
    pub fn of(land: Option<&Land>) -> Arc<Terrain> {
        static ALL: Mutex<Vec<Arc<Terrain>>> = Mutex::new(vec![]);
        let mut all = ALL.lock().unwrap();
        if let Some(t) = all.iter().find(|t| t.land.as_ref() == land) {
            return t.clone();
        }
        let t = Arc::new(Terrain {
            land: land.cloned(),
            pools: land.map_or_else(|| vec![Pool::default()], |l| l.pools.clone()),
            tiles: Default::default(),
            uses: AtomicU64::new(0),
            asked: Default::default(),
            jobs: Mutex::new(None),
            wide: OnceLock::new(),
        });
        let (tx, rx) = channel::<Tid>();
        *t.jobs.lock().unwrap() = Some(tx);
        let rx = Arc::new(Mutex::new(rx));
        for k in 0..2 {
            let (w, rx) = (Arc::downgrade(&t), rx.clone());
            let job = move || {
                crate::base::os::later();
                if let (0, Some(t)) = (k, w.upgrade()) {
                    t.wide();
                }
                loop {
                    let Ok(c) = rx.lock().unwrap().recv() else { return };
                    let Some(t) = w.upgrade() else { return };
                    t.tile(c);
                    t.asked.lock().unwrap().remove(&c);
                }
            };
            let _ = std::thread::Builder::new().name("terrain".into()).spawn(job);
        }
        // 编辑内容时会不断出现新的土地，旧的不留
        if all.len() > 6 {
            all.remove(0);
        }
        all.push(t.clone());
        t
    }
    /// 可活动范围的半边长
    pub fn bound(&self) -> f32 {
        self.land.as_ref().map_or(40.0, |l| l.bound)
    }
    pub fn pools(&self) -> &[Pool] {
        &self.pools
    }
    /// 第 kind 种液体是不是自带热源，一直滚烫
    pub fn hot(&self, kind: u8) -> bool {
        self.pools[kind as usize].feed.is_some()
    }
    /// 请后台线程先把这些区块算好
    pub fn ask(&self, list: impl Iterator<Item = Tid>) {
        let have = self.tiles.read().unwrap();
        let mut asked = self.asked.lock().unwrap();
        for c in list.filter(|c| !have.contains_key(c)) {
            if asked.insert(c) {
                if let Some(tx) = &*self.jobs.lock().unwrap() {
                    let _ = tx.send(c);
                }
            }
        }
    }
    /// 用到区块的先后
    fn now(&self) -> u64 {
        self.uses.fetch_add(1, Relaxed)
    }
    pub fn tile(&self, c: Tid) -> Arc<Tile> {
        if let Some((t, used)) = self.tiles.read().unwrap().get(&c) {
            used.store(self.now(), Relaxed);
            return t.clone();
        }
        let mut t = Tile { h: vec![], grass: vec![], water: vec![], pool: vec![], kind: vec![], mixed: false, air: vec![], zone: vec![], arid: vec![], calm: vec![], ice: vec![] };
        let near = self.near(c, 1);
        for z in 0..T as i32 {
            for x in 0..T as i32 {
                let p = vec2((c.0 * T as i32 + x) as f32, (c.1 * T as i32 + z) as f32) * CELL;
                let s = self.eval(p, &near);
                t.h.push(s.h);
                t.grass.push(s.grass);
                t.water.push(s.water);
                t.pool.push(s.pool);
                t.kind.push(s.kind);
                t.air.push(s.air);
                t.zone.push(pack(s.zone));
                t.arid.push(s.arid);
            }
        }
        t.mixed = t.pool.iter().any(|d| *d != 0.0);
        for k in 0..T * T {
            let (p, d) = if t.pool[k] > 0.004 { (&self.pools[t.kind[k] as usize], t.pool[k]) } else { (&self.pools[0], t.water[k]) };
            t.calm.push(p.feed.filter(|_| d > 0.004).unwrap_or_else(|| p.ice.map_or(t.air[k], |at| lull(t.air[k], d, at))));
            t.ice.push(p.ice.map_or(0.0, |at| iced(t.air[k], d, at)));
        }
        let t = Arc::new(t);
        let mut all = self.tiles.write().unwrap();
        // 太多了就扔掉最久没用的。不能按离 c 多远来扔：后台先算前面的，会把身后正要收起来的扔掉，又得当场重算
        let mut old = vec![];
        if all.len() >= KEEP {
            let mut last: Vec<(u64, Tid)> = all.iter().map(|(k, v)| (v.1.load(Relaxed), *k)).collect();
            last.sort_unstable();
            old.extend(last[..KEEP / 4].iter().filter_map(|x| all.remove(&x.1)));
        }
        all.insert(c, (t.clone(), AtomicU64::new(self.now())));
        // 先放开锁再拆，免得主线程等
        drop(all);
        drop(old);
        t
    }
    /// 任意一点的原样
    pub fn at(&self, x: f32, z: f32) -> Spot {
        self.eval(vec2(x, z), &self.near(tile_of(x, z), 1))
    }
    /// 会影响 n×n 个区块的笔刷
    fn near(&self, c: Tid, n: i32) -> Vec<usize> {
        let Some(l) = &self.land else { return vec![] };
        let lo = vec2(c.0 as f32, c.1 as f32) * TILE;
        let hi = lo + n as f32 * TILE;
        let (lo, hi) = (vec2(lo.x, -hi.y), vec2(hi.x, -lo.y));
        (0..l.brushes.len())
            .filter(|i| {
                let (a, b) = reach(&l.brushes[*i]);
                a.cmple(hi).all() && lo.cmple(b).all()
            })
            .collect()
    }
    fn eval(&self, p: Vec2, near: &[usize]) -> Spot {
        match &self.land {
            Some(l) => paint(l, vec2(p.x, -p.y), near),
            None => yard(p),
        }
    }
    /// 整个世界的概貌，第一次用到时算
    pub fn wide(&self) -> &Wide {
        self.wide.get_or_init(|| {
            if self.land.is_none() {
                return Wide { far: vec![], plants: vec![] };
            }
            let side = 2 * WIDE as usize;
            let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
            // 每 4×4 个区块一组，正好是 16×16 个远景点
            let cols: Vec<_> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..n)
                    .map(|k| {
                        s.spawn(move || {
                            let mut v = vec![];
                            for g in (0..side * side / 16).filter(|g| g % n == k) {
                                let c = ((g % (side / 4)) as i32 * 4 - WIDE, (g / (side / 4)) as i32 * 4 - WIDE);
                                v.push((c, self.survey(c)));
                            }
                            v
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
            });
            let mut w = Wide { far: vec![[0.0; 4]; FAR_N * FAR_N], plants: vec![vec![]; side * side] };
            for (c, (far, plants)) in cols {
                let (x0, z0) = ((c.0 + WIDE) as usize, (c.1 + WIDE) as usize);
                for (i, f) in far.into_iter().enumerate() {
                    w.far[(z0 * 4 + i / 16) * FAR_N + x0 * 4 + i % 16] = f;
                }
                for (i, p) in plants.into_iter().enumerate() {
                    w.plants[(z0 + i / 4) * side + x0 + i % 4] = p;
                }
            }
            w
        })
    }
    fn survey(&self, c: Tid) -> (Vec<[f32; 4]>, Vec<Vec<Plant>>) {
        let near = self.near(c, 4);
        let o = vec2(c.0 as f32, c.1 as f32) * TILE;
        let far = (0..256).map(|i| self.far_of(&self.eval(o + vec2((i % 16) as f32, (i / 16) as f32) * FAR_STEP, &near))).collect();
        let plants = (0..16).map(|i| self.sow((c.0 + i % 4, c.1 + i / 4), &near)).collect();
        (far, plants)
    }
    fn far_of(&self, s: &Spot) -> [f32; 4] {
        let deep = s.water.max(s.pool);
        let lv = if deep > 0.0 { s.h + deep } else { s.h - 0.5 };
        let hot = if self.hot(s.kind) { s.pool } else { 0.0 };
        // 远处的熔岩焦痕记成 9，比烧透的 8 还多一档，着色器认得出来，画成发红的
        let char = if hot > 0.0 { 16.0 * 9.0 } else { 0.0 };
        [s.h + hot, lv + if hot > 0.0 { hot - 0.5 - deep } else { 0.0 }, char + s.grass * 0.99 + (s.woods * (1.0 - s.bare) * 8.0).floor(), f32::from_bits(pack(s.zone))]
    }
    pub fn plants(&self, c: Tid) -> &[Plant] {
        let side = 2 * WIDE;
        let (x, z) = (c.0 + WIDE, c.1 + WIDE);
        if x < 0 || z < 0 || x >= side || z >= side {
            return &[];
        }
        self.wide().plants.get((z * side + x) as usize).map_or(&[], |v| v)
    }
    /// 一个区块里自然长出来的东西
    fn sow(&self, c: Tid, near: &[usize]) -> Vec<Plant> {
        let Some(l) = &self.land else { return vec![] };
        let mut v = vec![];
        let side = TILE / PATCH as f32;
        for i in 0..PATCH * PATCH {
            let (gx, gz) = (c.0 * PATCH + i % PATCH, c.1 * PATCH + i / PATCH);
            let r = |k: i32| hash(gx * 7 + k * 1031, gz * 13 - k * 577);
            let p = vec2(gx as f32 + 0.12 + 0.76 * r(1), gz as f32 + 0.12 + 0.76 * r(2)) * side;
            let s = self.eval(p, near);
            if s.water.max(s.pool) > 0.0 || s.bare > 0.25 || p.x.abs().max(p.y.abs()) > l.bound - 6.0 {
                continue;
            }
            let e = 1.0;
            let slope = (self.eval(p + vec2(e, 0.0), near).h - s.h).abs().max((self.eval(p + vec2(0.0, e), near).h - s.h).abs());
            let mut pick = r(3);
            for (k, g) in l.grow.iter().enumerate() {
                // 每一百平方米大约几株，换算成这个位置长出来的机会
                let zone = match ZONES.iter().position(|z| z.0 == g.zone) {
                    Some(z) => s.zone[z],
                    None => 1.0 - s.zone.iter().cloned().fold(0.0, f32::max),
                };
                let fit = smooth(0.4, 0.7, zone) * if s.h > g.low && s.h < g.high && slope < g.steep { 1.0 } else { 0.0 };
                // 成片生长：林子里密，空地上稀
                let patch = if g.clump > 0.0 { (1.0 - g.clump) + g.clump * 2.2 * s.woods } else { 1.0 };
                pick -= g.dense * side * side / 100.0 * fit * patch;
                if pick < 0.0 {
                    let form = (r(4) * FORMS as f32) as u8;
                    v.push(Plant { kind: k as u8, form, at: vec3(p.x, s.h, p.y), yaw: r(5) * std::f32::consts::TAU });
                    break;
                }
            }
        }
        v
    }
}
/// 每种植物备几种长相
pub const FORMS: usize = 5;

/// 笔刷影响的范围（内容坐标）
fn reach((k, a, _): &(String, Vec<f32>, u8)) -> (Vec2, Vec2) {
    let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
    let ball = |x: f32, y: f32, r: f32| (vec2(x - r, y - r), vec2(x + r, y + r));
    match k.as_str() {
        "isle" => ball(g(2), g(3), g(0) * if a.len() > 2 { 1.35 } else { 1.0 } + 30.0),
        "hill" | "flat" | "bare" | "mount" | "dune" | "lake" | "gale" => ball(g(0), g(1), g(2) * 1.42 + 1.0),
        "glade" | "arid" | "woods" | "snow" | "desert" | "ash" | "swamp" => ball(g(0), g(1), g(2) * 1.25 + 1.0),
        _ => {
            let w = g(0) * 1.4 + 1.0;
            let p = a[2.min(a.len())..].chunks_exact(2).map(|c| vec2(c[0], c[1]));
            let (lo, hi) = p.fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |q, p| (q.0.min(p), q.1.max(p)));
            (lo - w, hi + w)
        }
    }
}
/// 按笔刷画出一点。p 是内容坐标：x 向东、y 向北
fn paint(l: &Land, p: Vec2, near: &[usize]) -> Spot {
    let (n1, n2) = (noise(p * 0.045 + 5.0) - 0.5, noise(p * 0.16 + 9.0) - 0.5);
    let bump = (noise(p * 0.35 + 3.0) - 0.5) * 0.16;
    let wide = noise(p * 0.011 + 17.0) - 0.5;
    let (mut h, mut bare, mut lv, mut glade) = (-3.4, 0.0f32, 0.0, 0.0f32);
    let mut zone = [0.0f32; 4];
    let mut arid = 0.0f32;
    let mut kind = 0;
    let mut woods = smooth(0.42, 0.66, noise(p * 0.017 + 41.0) * 0.75 + noise(p * 0.06 + 2.0) * 0.25);
    for i in near {
        let (k, a, n) = &l.brushes[*i];
        let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
        // 折线笔刷：前两个数是宽和高，后面是点
        let line = || {
            a[2..]
                .windows(4)
                .step_by(2)
                .map(|w| {
                    let (a, d) = (vec2(w[0], w[1]), vec2(w[2] - w[0], w[3] - w[1]));
                    let t = ((p - a).dot(d) / d.length_squared().max(1e-4)).clamp(0.0, 1.0);
                    p.distance(a + d * t)
                })
                .fold(1e9, f32::min)
        };
        let round = || p.distance(vec2(g(0), g(1))) / g(2);
        match k.as_str() {
            // 陆地的底子：半径、离海面高度、中心。写了中心的海岸线更曲折
            "isle" => {
                let far = a.len() > 2;
                let edge = if far { 16.0 } else { 9.0 };
                let d = p.distance(vec2(g(2), g(3))) + n1 * 26.0 + n2 * 5.0 + if far { wide * g(0) * 0.6 } else { 0.0 };
                // 几块陆地相接的地方取高的，不互相挖
                let to = if far { g(1).max(h) } else { g(1) };
                h += (to - h) * (1.0 - smooth(g(0) - edge, g(0) + edge, d));
                h += (n1 * 1.6 + bump) * smooth(-0.5, 1.5, h);
            }
            "hill" => {
                let d = round() + (n1 * 0.5 + n2 * 0.25);
                h += g(3) * (1.0 - smooth(0.0, 1.0, d)) * (1.0 + n2 * 0.25);
            }
            // 高山：有山脊和沟壑
            "mount" => {
                let d = round() + n1 * 0.3;
                let k = 1.0 - smooth(0.0, 1.0, d);
                h += g(3) * k * (0.45 + 0.75 * crest(p * 0.013 + 3.0) * (0.4 + 0.6 * k)) + n2 * 2.2 * k;
            }
            "dune" => {
                let k = 1.0 - smooth(0.7, 1.0, round() + n1 * 0.2);
                let w = p.x * 0.055 + p.y * 0.035 + noise(p * 0.02) * 5.0;
                let s = w.sin() * 0.5 + 0.5;
                h += g(3) * k * (s * s * 0.8 + noise(p * 0.03 + 8.0) * 0.6);
            }
            "flat" => {
                let d = round() + n2 * 0.12;
                h += (g(3) + bump * 0.4 - h) * (1.0 - smooth(0.62, 1.05, d));
            }
            // 湖、别的液体的池子：液面高度和深度。周围不够高的地方自动垫出岸
            "lake" => {
                let d = round() + n1 * 0.24;
                let bed = 1.0 - smooth(0.55, 1.0, d);
                let shore = g(3) + 0.5 + bump;
                h += (h.max(shore) - h) * (1.0 - smooth(1.05, 1.24, d));
                h += (g(3) - g(4) - h) * bed;
                // 只有挖到液面以下的地方才有水。岸外的坡后来再削低，也不会凭空多出水来
                if d < 1.0 && h < g(3) {
                    (lv, kind) = (g(3), *n);
                }
                // 池边寸草不生
                if *n > 0 {
                    bare = bare.max(1.0 - smooth(1.1, 1.4, d));
                }
            }
            "bare" => bare = bare.max(1.0 - smooth(0.5, 1.0, round() + n2 * 0.35)),
            // 久旱的地：草枯了，土裂开
            "arid" => arid = arid.max(g(3) * (1.0 - smooth(0.72, 1.0, round() + n2 * 0.45 + n1 * 0.25))),
            // 只管风，见 `Field::wind_on`
            "gale" => {}
            "glade" => glade = glade.max(1.0 - smooth(0.9, 1.0, round())),
            "woods" => woods += (g(3) - woods) * (1.0 - smooth(0.6, 1.0, round() + n1 * 0.3)),
            // 山脊：在原地面上加高，两侧陡
            "ridge" => h += g(1) * (1.0 - smooth(0.35, 1.0, line() / g(0) + n2 * 0.18)) * (1.0 + n2 * 0.3),
            // 河道、堤坝：挖到或填到这个高度
            "river" => {
                let k = 1.0 - smooth(0.3, 1.0, line() / g(0) + n2 * 0.12);
                h += (g(1) - h) * k;
                bare = bare.max(k);
            }
            // 切口：把山脊切开一条平底的窄道，两侧陡
            "cut" => {
                let k = 1.0 - smooth(0.5, 1.0, line() / g(0) + n2 * 0.1);
                h += (g(1) - h) * k;
                bare = bare.max(k * 0.9);
            }
            "path" => {
                let k = 1.0 - smooth(0.4, 1.0, line() / g(0) + n2 * 0.5);
                bare = bare.max(k * 0.95);
                h -= bump * 0.7 * k;
            }
            z => {
                if let Some(z) = ZONES.iter().position(|x| x.0 == z) {
                    zone[z] = zone[z].max(1.0 - smooth(0.78, 1.0, round() + n1 * 0.22 + n2 * 0.06));
                }
            }
        }
    }
    let deep = if h < lv { lv - h } else { 0.0 };
    let (water, pool) = if kind > 0 { (0.0, deep) } else { (deep, 0.0) };
    // 高处更冷，山顶积雪
    let high = smooth(46.0, 62.0, h + n1 * 14.0) * (1.0 - zone[2]);
    zone[0] = zone[0].max(high);
    let air = ZONES.iter().zip(zone).fold(AMBIENT, |a, (z, w)| a + (z.1 - a) * w);
    let g = noise(p * 0.11 + 31.0) * 0.55 + noise(p * 0.7 + 3.0) * 0.45;
    let dry = 1.0 - zone[0].max(zone[1]).max(zone[2]) * 0.92;
    // 沙滩和水边不长草
    let shore = h - if deep > 0.0 { lv } else { 0.0 };
    let grass = (smooth(0.22, 0.45, g) * smooth(0.55, 1.3, shore + n2 * 0.6) * (1.0 - bare) * dry * (1.0 - 0.94 * arid)).clamp(0.0, 1.0);
    Spot { h, grass, water, pool, kind, air, zone, woods: woods.clamp(0.0, 1.0), bare: bare.max(glade), arid }
}
/// 没有地形定义时的场地：一块平地，一个水池，四周是坡
fn yard(p: Vec2) -> Spot {
    let r = p.length();
    let hills = smooth(26.0, 40.0, r) * (3.0 + 5.0 * noise(p * 0.09 + 7.0));
    let bump = (noise(p * 0.35) - 0.5) * 0.10 * smooth(3.0, 10.0, r);
    // 水池：椭圆水道接一个圆池（引擎 z = -北）
    let e = |c: Vec2, r: Vec2| ((p - c) / r).length();
    let wob = (noise(p * 0.8) - 0.5) * 0.12;
    let d = e(vec2(-13.5, -3.0), vec2(7.0, 2.7)).min(e(vec2(-21.0, -3.0), vec2(6.5, 6.5))) + wob;
    let pit = 1.0 - smooth(0.62, 1.08, d);
    // 南边一个浅坑，好倒一池东西
    let bowl = 1.0 - smooth(0.5, 1.0, vec2(p.x + 9.75, p.y - 13.25).length());
    let h = hills * (1.0 - pit) + bump * (1.0 - pit) * (1.0 - bowl) - 1.9 * pit - 0.25 * bowl;
    let g = noise(p * 0.22 + 31.0) * 0.6 + noise(p * 0.9 + 3.0) * 0.4;
    // 炼药的地方和东边烧水的地方不长草，火不会顺着草跑
    let near = smooth(4.0, 9.0, vec2(p.x - 4.5, p.y + 5.0).length()).min(smooth(0.8, 1.1, e(vec2(22.5, -1.4), vec2(9.5, 5.5))));
    Spot {
        h,
        grass: (smooth(0.30, 0.52, g) * near * (1.0 - smooth(0.0, 0.12, pit + bowl))).clamp(0.0, 1.0),
        water: if d < 1.3 { (-0.28 - h).max(0.0) } else { 0.0 },
        air: AMBIENT,
        bare: 1.0,
        ..Default::default()
    }
}
