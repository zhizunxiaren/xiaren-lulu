//! 某一处的风：天上的风和常年的大风，顺着地形爬坡、翻过山头，被东西挡住就小，火和熔岩上方有热气往上冲。
//! 都是当场从地形、摆着的东西和火算出来的，不存档。
use super::*;
use crate::world::signs::Blaze;

/// 顺着风往前、往后看地面多高（米）
const LOOK: [f32; 13] = [-80.0, -40.0, -20.0, -10.0, -5.0, -2.0, 0.0, 2.0, 5.0, 10.0, 20.0, 40.0, 80.0];
/// 坡再陡也按这么陡算（高比宽）：崖脚下的风会打转，不会全顺着崖面往上
const STEEP: f32 = 1.2;
/// 山头上的风最多快几成，山脚下最多慢几成
const SWING: f32 = 0.6;
/// 背风坡上气流和地面分开了，往下压的只剩几成
const SINK: f32 = 0.4;
/// 高度每翻一倍，风大一成多：指数，和天气里说的风是在多高处量的（米）
const SHEAR: (f32, f32) = (0.16, 2.0);
/// 上风头这么远以内（米）的东西挡得住风，挡得最严时还漏过来几成
const LEE: f32 = 14.0;
const LEAK: f32 = 0.15;
/// 火放的热有几成进了往上走的热气，别的照出去了
const RISING: f32 = 0.7;
/// 敞着的熔岩每平方米烘热多少空气（kW）
const LAVA: f32 = 20.0;
/// 每秒冒一公斤水汽，往上的劲相当于多少千瓦的火
const VAPOUR: f32 = 290.0;
/// 热气往上越来越粗：每高一米粗多少米
const SPREAD: f32 = 0.12;
/// 火的位置每隔多少步看一次
const WATCH: u64 = 30;

/// 一阵一阵的：p 处这会儿是平均的几倍。相隔几米的地方不一起变
fn gust(p: Vec3, t: f32) -> f32 {
    1.0 + 0.09 * (t * 1.1 + p.x * 0.21 + p.z * 0.17).sin() + 0.05 * (t * 2.3 - p.x * 0.33 + p.y * 0.29).sin()
}
/// 热气柱在 p 处往上多快（米/秒）。高处的风把它吹歪
fn plume(b: &Blaze, p: Vec3, wind: Vec2) -> f32 {
    let up = p.y - b.at.y;
    if up <= 0.0 {
        return 0.0;
    }
    // 从火底下一点看，像是从一个点冒出来的，半径随高度变大
    let z = up + b.r / SPREAD;
    // 点源热气柱中心的速度（McCaffrey）：和热量、高度的立方根走
    let w = 1.03 * (b.kw.max(0.0) / z.max(1.0)).cbrt();
    let mid = vec2(b.at.x, b.at.z) + wind * (up / w.max(0.3));
    let r = SPREAD * z + 0.3;
    w * (-(vec2(p.x, p.z) - mid).length_squared() / (r * r)).exp()
}
impl Sim {
    /// p 处的风（米/秒，三维）：带阵风，按地点加大，迎风坡上往上走，背风处减弱，火和熔岩上方有上升的热气
    pub fn wind_at(&self, p: Vec3) -> Vec3 {
        self.wind_past(p, 0.0, &|_| false)
    }
    /// 同上，wide 是挨吹的东西有多大（半径，米），own 说哪些刚体是它自己的，不算挡风
    pub(crate) fn wind_past(&self, p: Vec3, wide: f32, own: &dyn Fn(RigidBodyHandle) -> bool) -> Vec3 {
        let base = self.field.wind_on(vec2(p.x, p.z));
        let heat = self.updraft(p, base);
        let jets = if self.jets.is_empty() { Vec3::ZERO } else { self.blast_of_jets(p, wide, own) };
        let Some(dir) = base.try_normalize() else { return jets + Vec3::Y * heat };
        let tall = (p.y - self.roof(p.x, p.z)).max(0.5);
        let (along, up) = self.over_hills(p, dir);
        let k = self.lee(p, dir, own) * gust(p, self.time as f32) * (tall / SHEAR.1).powf(SHEAR.0).clamp(0.8, 1.5);
        let flat = base * (k * (1.0 + along));
        jets + vec3(flat.x, base.length() * k * up + heat, flat.y)
    }
    /// 那一带最大可能刮多大，只往多里估。算得快，用来先筛掉吹不动的
    pub(super) fn breath(&self, p: Vec3) -> f32 {
        let base = self.field.wind_on(vec2(p.x, p.z));
        base.length() * 1.9 + if self.jets.is_empty() { 0.0 } else { self.blast_of_jets(p, 0.0, &|_| false).length() } + if self.plumes.is_empty() { 0.0 } else { self.updraft(p, base) }
    }
    /// p 处的热气往上多快（米/秒）：只算火和熔岩的，不算风翻山
    pub fn hot_draft(&self, p: Vec3) -> f32 {
        if self.plumes.is_empty() { 0.0 } else { self.updraft(p, self.field.wind_on(vec2(p.x, p.z))) }
    }
    fn updraft(&self, p: Vec3, wind: Vec2) -> f32 {
        // 几处火的热量加在一起，速度按立方根涨
        self.plumes.iter().map(|b| plume(b, p, wind).powi(3)).sum::<f32>().cbrt()
    }
    /// 地面（海面）多高。加载好的地方以外按边上的算
    fn roof(&self, x: f32, z: f32) -> f32 {
        let h = self.field.ground(x, z);
        if self.sea { h.max(0.0) } else { h }
    }
    /// 风翻山：地面在前面升起来，气流就提前往上走，山头上快、山脚下慢。返回顺风快几成、往上是风速的几成。
    /// 把地面每一段坡当作一排往外吹气的小口，加起来就是绕过缓坡的无旋气流
    fn over_hills(&self, p: Vec3, dir: Vec2) -> (f32, f32) {
        let h = LOOK.map(|d| self.roof(p.x + dir.x * d, p.z + dir.y * d));
        if h.iter().all(|x| (x - h[0]).abs() < 0.3) {
            return (0.0, 0.0);
        }
        let (mut along, mut up) = (0.0, 0.0);
        for k in 0..LOOK.len() - 1 {
            let (a, b) = (LOOK[k], LOOK[k + 1]);
            let rise = ((h[k + 1] - h[k]) / (b - a)).clamp(-STEEP, STEEP) / std::f32::consts::PI;
            let z = (p.y - (h[k] + h[k + 1]) * 0.5).max(1.0);
            up += rise * ((b / z).atan() - (a / z).atan());
            along -= rise * 0.5 * ((b * b + z * z) / (a * a + z * z)).ln();
        }
        (along.clamp(-SWING, SWING), if up < 0.0 { up * SINK } else { up })
    }
    /// 上风头有没有房子、石头、土坎挡着：1 没有，挡得严严实实剩 LEAK。东西越远，风越绕得回来
    fn lee(&self, p: Vec3, dir: Vec2, own: &dyn Fn(RigidBodyHandle) -> bool) -> f32 {
        let from = -vec3(dir.x, 0.0, dir.y);
        let side = vec3(-dir.y, 0.0, dir.x) * 0.36;
        let solid = |_: ColliderHandle, c: &Collider| !c.parent().is_some_and(own);
        let q = QueryFilter::default().groups(groups(u32::MAX, G_TERRAIN | G_SOLID)).predicate(&solid);
        let shut = |d: Vec3| self.phys.cast_ray(&Ray::new(p, d.normalize()), LEE, true, q).map_or(0.0, |h| 1.0 - h.1 / LEE);
        let (l, r) = (shut(from + side), shut(from - side));
        // 只挡住正中一条的是细柱子，几步以外风就合拢了；左右、上面都挡着的才严实
        let k = 0.15 * shut(from) + 0.275 * (l + r) + 0.3 * shut(from + Vec3::Y * 0.36) * (0.2 + 0.8 * l.max(r));
        1.0 - (1.0 - LEAK) * k
    }
    /// 隔一阵看看哪儿有火、有熔岩
    pub(super) fn heat_watch(&mut self) {
        if self.ticks % WATCH != 1 {
            return;
        }
        let mut all = self.blazes();
        all.iter_mut().for_each(|b| b.kw *= RISING);
        all.extend(self.field.lava_heat().into_iter().map(|(id, at, kw)| Blaze { id, at, r: 2.0, kw: kw * LAVA }));
        // 冒出来的水汽比空气轻，也往上走：每公斤汽相当于烘热这么多空气
        all.extend(self.signs.vapours.iter().map(|v| Blaze { id: (0, 0), at: v.at, r: 0.3, kw: v.rate * VAPOUR }));
        // 几千瓦的小火，几米高处就散了
        all.retain(|b| b.kw > 5.0);
        self.plumes = all;
    }
}
