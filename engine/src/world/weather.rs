//! 天气：晴、阴、雨、雷雨和风。天气改变世界（淋湿、浇灭、助燃），画面和声音只是读取它。
use crate::base::math::*;
use crate::world::sim::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Cloudy,
    Rain,
    Storm,
}
impl Sky {
    pub const ALL: [(Sky, &'static str, &'static str); 4] =
        [(Sky::Clear, "clear", "晴"), (Sky::Cloudy, "cloudy", "阴"), (Sky::Rain, "rain", "雨"), (Sky::Storm, "storm", "雷雨")];
    pub fn parse(s: &str) -> Option<Sky> {
        Sky::ALL.iter().find(|x| x.1 == s).map(|x| x.0)
    }
    pub fn title(self) -> &'static str {
        Sky::ALL.iter().find(|x| x.0 == self).unwrap().2
    }
}
#[derive(Debug, Clone)]
pub struct Weather {
    /// 室内实验场没有天气
    pub on: bool,
    pub sky: Sky,
    /// 离下次变天还有多少秒
    pub next: f32,
    /// 剧情需要时固定天气
    pub hold: bool,
    /// 云量 0..1，缓慢变化
    pub cloud: f32,
    /// 定住的风（米/秒，朝哪吹），不跟天气走。实验场也听它的
    pub gale: Option<Vec2>,
    pub bolt: f32,
    /// 闪电照亮天空的余辉
    pub flash: f32,
    at: usize,
    /// 下过的雨：开始、结束（世界时间，秒）和平均大小。没加载的地方靠它补算
    pub(crate) spells: Vec<(f64, f64, f32)>,
}
/// 记住最近多少场雨
const SPELLS: usize = 48;
impl Weather {
    pub fn new(on: bool) -> Weather {
        Weather { on, sky: Sky::Clear, next: 240.0, hold: false, cloud: 0.0, gale: None, bolt: 12.0, flash: 0.0, at: 0, spells: vec![] }
    }
}

/// 淋雨最多淋得多湿（公斤）
pub(crate) fn rain_cap(absorb: f32, mass: f32, area: f32) -> f32 {
    (absorb * mass).min(area) * 0.7
}
impl Sim {
    pub fn set_sky(&mut self, s: Sky, hold: bool) {
        self.sky.sky = s;
        self.sky.hold = hold;
        self.sky.next = self.rng.r(180.0, 360.0);
    }
    pub(crate) fn weather(&mut self, dt: f32) {
        if let Some(to) = self.sky.gale {
            self.field.wind = self.field.wind.lerp(to, (dt * 2.0).min(1.0));
        }
        if !self.sky.on {
            return;
        }
        self.sky.next -= dt;
        if self.sky.next < 0.0 && !self.sky.hold {
            let r = self.rng.f();
            let s = match self.sky.sky {
                Sky::Clear if r < 0.45 => Sky::Clear,
                Sky::Clear => Sky::Cloudy,
                Sky::Cloudy if r < 0.55 => Sky::Clear,
                Sky::Cloudy => Sky::Rain,
                _ => Sky::Cloudy,
            };
            self.set_sky(s, false);
        }
        let w = &mut self.sky;
        let (cloud, rain, wind) = match w.sky {
            Sky::Clear => (0.0, 0.0, 1.2),
            Sky::Cloudy => (0.75, 0.0, 2.2),
            Sky::Rain => (1.0, 0.6, 2.6),
            Sky::Storm => (1.0, 1.0, 5.0),
        };
        w.cloud += (cloud - w.cloud) * dt * 0.25;
        w.flash = (w.flash - dt * 3.0).max(0.0);
        self.field.rain += (rain - self.field.rain) * dt * 0.25;
        if self.field.rain < 0.02 && rain == 0.0 {
            self.field.rain = 0.0;
        }
        // 风向慢慢转，风力有起伏
        let t = self.time as f32;
        let a = (t * 0.008).sin() * 1.4 + 0.5;
        let gust = wind * (0.8 + 0.25 * (t * 0.31).sin() + 0.15 * (t * 0.83).sin());
        let to = vec2(a.cos(), a.sin()) * gust;
        let k = (dt * 0.5).min(1.0);
        if self.sky.gale.is_none() {
            self.field.wind = self.field.wind.lerp(to, k);
        }
        if self.field.rain > 0.05 {
            self.drench(dt);
            let (now, r) = (self.time, self.field.rain);
            match self.sky.spells.last_mut().filter(|s| now - s.1 < 1.0) {
                Some(s) => {
                    let (a, b) = ((s.1 - s.0) as f32, dt);
                    (s.1, s.2) = (now, (s.2 * a + r * b) / (a + b));
                }
                None => self.sky.spells.push((now, now, r)),
            }
            if self.sky.spells.len() > SPELLS {
                self.sky.spells.remove(0);
            }
        }
        if self.sky.sky == Sky::Storm {
            self.sky.bolt -= dt;
            if self.sky.bolt < 0.0 {
                self.sky.bolt = self.rng.r(7.0, 18.0);
                // 普通的雷只落在远处的水面和空地
                let a = self.rng.r(0.0, std::f32::consts::TAU);
                let d = self.rng.r(35.0, 75.0);
                let p = self.focus + vec3(a.cos(), 0.0, a.sin()) * d;
                self.thunder(vec3(p.x, self.field.ground(p.x, p.z).max(0.0), p.z), false);
            }
        }
    }
    /// 雨水轮流淋到露天的部件上：受潮、降温、灭火
    fn drench(&mut self, dt: f32) {
        let n = self.parts.len();
        if n == 0 {
            return;
        }
        let rounds = (n / 40).max(6);
        let secs = dt * n as f32 / rounds as f32;
        let pg = self.pg.clone();
        for _ in 0..rounds {
            self.sky.at = (self.sky.at + 1) % n;
            let i = self.sky.at;
            let p = &self.parts[i];
            if !p.alive || p.mix.as_ref().is_some_and(|m| !m.open) {
                continue;
            }
            let (absorb, burning) = (pg.lib.get(p.mat).absorb, p.burning);
            if absorb == 0.0 && p.t < 40.0 && p.mix.is_none() {
                continue;
            }
            let (lo, hi) = self.part_aabb(i);
            let top = vec3((lo.x + hi.x) / 2.0, hi.y + 0.03, (lo.z + hi.z) / 2.0);
            if !self.open_sky(top) {
                continue;
            }
            let r = self.field.rain;
            let water = pg.lib.find("water");
            if let (Some(x), Some(w)) = (&mut self.parts[i].mix, water) {
                if x.level(&pg.lib) < 0.5 {
                    x.add(w, 0.05 * r * secs);
                }
                continue;
            }
            let p = &mut self.parts[i];
            let cap = rain_cap(absorb, p.mass, p.area);
            p.wet = (p.wet + r * p.area * 0.02 * secs).min(cap.max(p.wet));
            if burning && self.rng.f() < r * secs * 0.03 {
                self.parts[i].burning = false;
            }
            if self.parts[i].t > 40.0 {
                let q = (self.parts[i].area * r * 9.0 * secs).min(self.parts[i].t * 0.5);
                self.heat_part(i, -q);
            }
        }
    }
    /// 头顶没有遮挡
    pub fn open_sky(&self, p: Vec3) -> bool {
        self.ray(p, Vec3::Y, 25.0).is_none_or(|h| h.0.is_none()) && !self.canopy(p)
    }
    /// 雷电从天而降。real 为真时真的点火、通电
    pub fn thunder(&mut self, p: Vec3, real: bool) {
        self.sky.flash = 1.0;
        let from = p + vec3(self.rng.r(-8.0, 8.0), 45.0, self.rng.r(-8.0, 8.0));
        self.fx.push(Fx::Thunder { a: from, b: p });
        self.jolt(from, p, 500.0);
        if real {
            self.zap_water(p);
            let hit = self.near(p - Vec3::splat(0.7), p + Vec3::splat(0.7));
            for i in hit {
                let a = self.parts[i].area.min(1.5);
                self.heat_part(i, 900.0 * a);
                self.ignite_part(i);
            }
            for i in self.field.around(vec2(p.x, p.z), 1.6) {
                self.field.damp[i] = 0.0;
                self.field.ignite(i);
            }
        }
    }
}
