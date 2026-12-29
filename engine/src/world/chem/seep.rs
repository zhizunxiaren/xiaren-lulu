//! 沼气：从烂泥里冒出来，贴着地飘，没风就积着，见了明火一团接一团地烧过去。
//! 泥上面盖着水、冰、土，气就冒不出来。
use super::*;

/// 每立方米有这么多公斤，烧起来最厉害
const RICH: f32 = 0.05;
/// 浓到几成才点得着
pub const LEAN: f32 = 0.2;
/// 着了以后火在一团里烧多久（秒），多热
const FLARE: f32 = 0.6;
const FLASH: f32 = 1150.0;
/// 火在气里每秒走多少米
const FRONT: f32 = 5.0;
/// 挨得这么近的几团一起往外推；一次最多这么大（千焦）
const CLUMP: f32 = 1.8;
const MOST: f32 = 6000.0;
/// 冒出来的气最多分这么多团，再多就并到旁边的一团里，给水汽和烟留出地方
const PUFFS: usize = 110;
/// 放出的热有几成变成往外推的力气
const PUSH: f32 = 0.15;
/// 逆着风看多远有没有挡风的土坎，挡严了还剩几成风
const LEE: [f32; 4] = [0.75, 1.5, 3.0, 5.0];
const CALM: f32 = 0.1;

impl Sim {
    /// 这种气会不会烧：慢慢烧过去的，不是一下就炸光的（氢气）
    pub(crate) fn slow_gas(&self, m: MatId) -> Option<usize> {
        let r = *self.lib().solo.get(&m)?;
        let rx = &self.lib().reactions[r];
        (rx.blast && rx.rate > 0.0 && self.lib().get(m).phase == Phase::Gas).then_some(r)
    }
    /// p 处能点着的气有多浓：0 没有，到 LEAN 点得着，1 最厉害
    pub fn fume(&self, p: Vec3) -> f32 {
        let gas = |m: MatId| self.slow_gas(m).is_some();
        let near = self.clouds.iter().filter(|c| c.p.distance_squared(p) < c.r * c.r && gas(c.mat));
        (near.map(|c| c.kg / (4.19 * c.r.powi(3)) * (2.0 * (1.0 - c.p.distance(p) / c.r)).min(1.0)).sum::<f32>() / RICH).min(1.0)
    }
    /// at 四周 r 米这一片，贴地一人高里平均有多浓。0 没有；到 LEAN 是一片连着烧，不到只会零星地噗一下
    pub fn fumes(&self, at: Vec3, r: f32) -> f32 {
        let near = self.clouds.iter().filter(|c| c.p.with_y(0.0).distance(at.with_y(0.0)) < r && c.age >= 0.0);
        let kg: f32 = near.filter(|c| self.slow_gas(c.mat).is_some()).map(|c| c.kg).sum();
        (kg / (3.14 * r * r * 1.7) / RICH).min(1.0)
    }
    /// p 处贴着地的风：上风头有土坎，坎后面就没什么风
    pub(super) fn breeze(&self, p: Vec3) -> Vec2 {
        let w = self.field.wind_on(vec2(p.x, p.z));
        let Some(dir) = w.try_normalize() else { return w };
        let hid = LEE.iter().map(|d| (self.ground(p.x - dir.x * d, p.z - dir.y * d) - p.y) / (0.3 + 0.12 * d)).fold(0.0, f32::max);
        w * (1.0 - (1.0 - CALM) * hid.min(1.0))
    }
    /// 部件 i 底下连着冒气的地方。气是从底下来的，炸飞、刨散的碎泥块离了那儿就不再冒
    pub fn rooted(&self, i: usize) -> bool {
        self.parts[i].level == 0 || self.is_fixed(i)
    }
    /// 部件 i 往外冒气，dt 秒
    pub(super) fn seep(&mut self, i: usize, dt: f32) {
        if !self.rooted(i) {
            return;
        }
        let m = self.lib().get(self.parts[i].mat);
        let (Some(gas), rate) = (m.seeps, m.seep) else { return };
        let (lo, hi) = self.part_aabb(i);
        let top = vec3((lo.x + hi.x) / 2.0, hi.y, (lo.z + hi.z) / 2.0);
        // 冻住了、泡在水里、埋在土里都冒不出来
        if self.parts[i].t < -2.0 || self.field.level(top.x, top.z).is_some_and(|(l, _)| l > top.y + 0.03) || self.buried(i) {
            return;
        }
        let kg = (rate * (hi.x - lo.x) * (hi.z - lo.z) * dt).min(self.parts[i].mass * 0.5);
        self.parts[i].mass -= kg;
        // 东冒一下，西冒一下
        let a = self.ticks as f32 / 40.0 + i as f32 * 2.4;
        let off = vec3(a.sin() * (hi.x - lo.x), 0.0, (a * 1.7).cos() * (hi.z - lo.z)) * 0.35;
        let t = self.parts[i].t;
        let at = top + off + Vec3::Y * 0.2;
        if self.clouds.iter().filter(|c| c.mat == gas).count() >= PUFFS {
            let near = self.clouds.iter_mut().filter(|c| c.mat == gas && c.age >= 0.0);
            if let Some(c) = near.min_by(|a, b| a.p.distance_squared(at).total_cmp(&b.p.distance_squared(at))) {
                c.kg += kg;
            }
            return;
        }
        self.emit(gas, kg, at, t);
    }
    /// 第 k 团气正在烧，或者刚被点着。烧完了返回真
    pub(super) fn flare(&mut self, k: usize, r: usize, lit: bool, dt: f32) -> bool {
        let (p, size, kg) = (self.clouds[k].p, self.clouds[k].r, self.clouds[k].kg);
        if self.clouds[k].age >= 0.0 {
            if !lit || self.fume(p) < LEAN || !self.oxygen(p) {
                return false;
            }
            self.clouds[k].age = -FLARE;
            self.react_event(r, p);
        }
        let heat = self.lib().reactions[r].heat;
        self.clouds[k].t = FLASH;
        self.clouds[k].v *= 1.0 - dt * 3.0;
        if self.clouds[k].age < -dt {
            // 火往外走，走到哪一团就点着哪一团
            let far = (self.clouds[k].age + FLARE) * FRONT;
            for c in &mut self.clouds {
                let d = c.p.distance(p);
                if c.age >= 0.0 && d < far && d < c.r + size {
                    c.t = c.t.max(700.0);
                }
            }
            return false;
        }
        for i in self.near(p - Vec3::splat(size), p + Vec3::splat(size)) {
            let share = (self.parts[i].area * 0.3 / (size * size)).min(0.3);
            self.heat_part(i, kg * heat * share);
            self.ignite_near(i, FLASH);
        }
        for c in self.field.around(vec2(p.x, p.z), size) {
            if self.field.h[c] > p.y - size {
                self.field.ignite(c);
            }
        }
        let e = kg * heat * PUSH;
        match self.puffs.iter_mut().find(|q| q.0.distance(p) < CLUMP && q.1 + e < MOST) {
            Some(q) => *q = ((q.0 * q.1 + p * e) / (q.1 + e), q.1 + e),
            None => self.puffs.push((p, e)),
        }
        true
    }
}
