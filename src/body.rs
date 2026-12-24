//! 身体状况：着火、湿透、发冷、触电、呛烟。主角、村民和动物用同一套规则，
//! 只从 `Sim::touch` 得知身上受到了什么，结果影响走得多快、要不要逃。
//! 伤势只有主角记（`wound`、`blow`、`mend`），动物有自己的一套。
use engine::base::math::*;
use engine::content::matter::Matter;
use engine::world::sim::*;
use engine::world::touch::Touch;

/// 挨着火多久才真的烧起来（秒）。一步跨过火堆不会着
const KINDLE: f32 = 0.5;
/// 没人管时，身上的火多久自己烧完（秒）
const BURN: f32 = 14.0;
/// 雨最多把人淋到这么湿，再湿就得下水
const SOAK: f32 = 0.6;
/// 湿到这个程度就点不着
pub const DAMP: f32 = 0.35;
/// 一次触电僵多久，之后多久不会再僵，好让人走得出来（秒）
const STUN: f32 = 0.7;
const SPARED: f32 = 1.6;
/// 走过身体的电超过这么多才会僵住（焦每步）。电池那点电（0.2）只是发麻，不管它
const JOLT: f32 = 0.5;
/// 比这轻的伤不用管
const SCRATCH: f32 = 0.15;

/// 这一刻值得告诉人的事
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pang {
    Alight,
    Doused,
    Cold,
    Jolt,
    Choke,
}
/// 前七项都是 0..1，0 是没事
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub burn: f32,
    pub wet: f32,
    pub cold: f32,
    pub hot: f32,
    pub shock: f32,
    pub choke: f32,
    /// 伤得多重。到 1 就撑不住了
    pub hurt: f32,
    /// 挨着火多久了
    singe: f32,
    /// 还有多久不会再被电僵
    spared: f32,
    /// 已经说过冷、说过呛，缓过来之前不再说
    told: (bool, bool),
}
fn ease(a: &mut f32, to: f32, up: f32, down: f32, dt: f32) {
    let k = if to > *a { up } else { down };
    *a += (to - *a) * (1.0 - (-dt / k).exp());
}
impl Body {
    /// 过去 dt 秒里身上受到 t
    pub fn step(&mut self, t: &Touch, lib: &Matter, tall: f32, dt: f32) -> Option<Pang> {
        let mut pang = None;
        let deep = (t.depth / tall).clamp(0.0, 1.0);
        // 水、盐水和酸都能打湿人；油不能，烫的铁水更不能
        let water = t.liquid.is_some_and(|m| lib.get(m).conducts) && t.liquid_t < 95.0;
        // ── 湿和干 ──
        if water && deep > 0.1 {
            self.wet = self.wet.max((deep * 1.6).min(1.0));
        }
        if t.rain > 0.0 && self.wet < SOAK {
            self.wet = (self.wet + t.rain * dt / 30.0).min(SOAK);
        } else if !(water && deep > 0.1) {
            // 平常一分多钟干透，火边十来秒
            let dry = (t.air.clamp(0.0, 40.0) + 10.0) / 30.0 / 90.0 + t.heat.min(4.0) / 25.0;
            self.wet = (self.wet - dry * dt).max(0.0);
        }
        // ── 火 ──
        let lava = t.depth > 0.03 && t.liquid_t > 250.0;
        let licked = t.flame || t.heat > 35.0 || lava;
        self.singe = if licked && self.wet < DAMP { (self.singe + dt).min(KINDLE) } else { (self.singe - dt * 2.0).max(0.0) };
        let was = self.burn;
        if water && t.depth > 0.35 || self.wet > 0.85 {
            // 被水裹住，重新烤一会儿才会再着
            (self.burn, self.singe) = (0.0, 0.0);
        } else if self.singe >= KINDLE {
            if self.burn == 0.0 {
                self.burn = 0.1;
                pang = Some(Pang::Alight);
            }
            self.burn = (self.burn + dt / 1.5).min(1.0);
        } else if self.burn > 0.0 {
            // 雨和湿衣服都让它灭得快
            self.burn -= dt * (1.0 / BURN + self.wet * 0.5 + t.rain * 0.15);
        }
        self.burn = self.burn.max(0.0);
        if was > 0.0 && self.burn == 0.0 {
            pang = Some(Pang::Doused);
        }
        // ── 冷热 ──
        // 泡着的部分按水温算，露着的按气温算；湿衣服多带走热。火烤着就暖
        let air = t.air - 22.0 * self.wet;
        let sink = if water { deep } else { 0.0 };
        let feel = air + (t.liquid_t - 14.0 - air) * sink + t.heat.min(12.0) * 9.0 + self.burn * 60.0;
        ease(&mut self.cold, ((-14.0 - feel) / 22.0).clamp(0.0, 1.0), 22.0, 5.0, dt);
        let hot = (t.heat - 3.0) / 9.0 + (t.air - 42.0) / 40.0;
        ease(&mut self.hot, if self.burn > 0.0 { 1.0 } else { (hot - self.wet * 0.4).clamp(0.0, 1.0) }, 0.8, 1.5, dt);
        // ── 电和烟 ──
        self.spared = (self.spared - dt).max(0.0);
        self.shock = (self.shock - dt / STUN).max(0.0);
        if t.shock > JOLT && self.spared == 0.0 {
            (self.shock, self.spared) = (1.0, STUN + SPARED);
            pang = Some(Pang::Jolt);
        }
        ease(&mut self.choke, t.smoke.clamp(0.0, 1.0), 1.5, 2.5, dt);
        for (v, told, p) in [(self.cold, &mut self.told.0, Pang::Cold), (self.choke, &mut self.told.1, Pang::Choke)] {
            if v > 0.45 && !*told {
                *told = true;
                pang = pang.or(Some(p));
            } else if v < 0.15 {
                *told = false;
            }
        }
        pang
    }
    /// 过去 dt 秒里受的伤。harm 是难度带来的倍数
    pub fn wound(&mut self, t: &Touch, lib: &Matter, tall: f32, dt: f32, harm: f32) {
        let deep = (t.depth / tall).clamp(0.0, 1.0);
        let acid = t.liquid.is_some_and(|m| lib.find("acid") == Some(m)) && t.depth > 0.03;
        // 一身火烧到自己灭，去掉小半条命；站在铁水里只有几秒
        let burn = self.burn / 22.0 + (t.heat - 40.0).clamp(0.0, 60.0) / 400.0;
        let melt = if t.depth > 0.03 && t.liquid_t > 250.0 { 0.35 } else { 0.0 };
        let boil = if t.depth > 0.1 { (t.liquid_t.min(250.0) - 60.0).max(0.0) / 300.0 * (0.3 + deep) } else { 0.0 };
        let sour = if acid { 0.03 + deep * 0.12 } else { 0.0 };
        let cold = (self.cold - 0.6).max(0.0) / 0.4 / 80.0;
        let smoke = (self.choke - 0.5).max(0.0) / 0.5 / 20.0;
        self.blow((burn + melt + boil + sour + cold + smoke) * dt * harm);
        // 擦破点皮，过一会儿自己就好
        if self.hurt < SCRATCH && self.burn == 0.0 {
            self.mend(dt / 300.0);
        }
    }
    /// 一下子受的伤：摔、砸、咬、炸、电
    pub fn blow(&mut self, k: f32) {
        self.hurt = (self.hurt + k.max(0.0)).min(1.0);
    }
    pub fn mend(&mut self, k: f32) {
        self.hurt = (self.hurt - k).max(0.0);
    }
    /// 被水浇到
    pub fn douse(&mut self, dt: f32) {
        self.wet = (self.wet + dt * 1.6).min(1.0);
    }
    /// 走得多快，1 是平常。湿了、热了都不减速
    pub fn pace(&self) -> f32 {
        if self.stiff() {
            return 0.0;
        }
        1.0 - (self.hurt - 0.5).max(0.0) * 0.4 - (self.cold - 0.35).max(0.0) * 0.45 - (self.choke - 0.35).max(0.0) * 0.45
    }
    /// 电得动不了
    pub fn stiff(&self) -> bool {
        self.shock > 0.0
    }
    /// 歇口气恢复得多快，1 是平常
    pub fn wind(&self) -> f32 {
        (1.0 - self.cold * 0.6) * (1.0 - self.choke * 0.9)
    }
    /// 存档里记的几项。正挨着火、正僵着这种一眨眼的事不记
    pub fn kept(&mut self) -> [&mut f32; 5] {
        [&mut self.burn, &mut self.wet, &mut self.cold, &mut self.choke, &mut self.hurt]
    }
}
/// at 附近能灭火的水：够没过小腿，又蹚得进去。离得最近的那一处
pub fn water_near(w: &Sim, at: Vec3, far: f32) -> Option<Vec2> {
    let here = vec2(at.x, at.z);
    let lib = w.lib();
    let f = &w.field;
    let fits = |c: &usize| {
        (0.4..0.54).contains(&f.depth(*c)) && f.t[*c] < 60.0 && f.ice[*c] < 0.02 && f.main_liquid(*c).is_some_and(|m| lib.get(m).conducts && lib.find("acid") != Some(m))
    };
    // 先看近处，没有再往远找
    [8.0, far].into_iter().find_map(|r| {
        let c = f.around(here, r).into_iter().filter(fits).min_by(|a, b| f.pos(*a).distance(here).total_cmp(&f.pos(*b).distance(here)))?;
        Some(f.pos(c))
    })
}
/// p 离线段 a-b 多远
pub fn near_line(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
}
