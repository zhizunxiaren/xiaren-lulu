//! 绳和布的冷热干湿：每个点单独算。化学每轮叫一次，工具碰到时直接作用。
use super::*;
use crate::world::chem::SPEED;
use crate::world::touch::Warm;

/// 烧着的绳和布往外放热 kW/m²
const FLAME: f32 = 45.0;
/// 湿到几成就点不着
const DAMP: f32 = 0.12;

/// 每个点的热容 kJ/K 和重量 kg
fn heft(s: &Soft, m: &crate::content::matter::Material) -> (f32, f32) {
    let kg = s.heft(m.density);
    (kg * m.cp, kg)
}
impl Sim {
    /// 加热一个点 q（kJ）：先把水烧干，再升温
    fn warm_point(&self, s: &mut Soft, k: usize, q: f32) {
        let m = self.lib().get(s.mat);
        let (c, kg) = heft(s, m);
        let soak = kg * m.absorb.max(0.05);
        let c = c + s.wet[k] * soak * 4.18;
        let mut t = s.t[k] + q / c;
        if t > 100.0 && s.wet[k] > 0.0 {
            let x = ((t - 100.0) * c / 2257.0).min(s.wet[k] * soak);
            s.wet[k] = (s.wet[k] - x / soak).max(0.0);
            t -= x * 2257.0 / c;
        }
        s.t[k] = t.clamp(-60.0, 1200.0);
    }
    fn light(&self, s: &mut Soft, k: usize) {
        let lib = self.lib();
        let Some(r) = lib.solo.get(&s.mat).map(|r| &lib.reactions[*r]) else { return };
        if !s.lit[k] && r.air > 0.0 && s.t[k] >= r.at && s.wet[k] < DAMP && self.breathes(s.pts[k]) {
            s.lit[k] = true;
        }
    }
    /// 一轮：被旁边的火烤、散热、烧、被水浸、被雨淋、晾干
    pub(crate) fn soft_chemistry(&mut self, dt: f32) {
        let mut k = 0;
        while k < self.softs.len() {
            let mut s = std::mem::take(&mut self.softs[k]);
            let burnt = self.soft_heat(&mut s, dt);
            let (id, n) = (s.id, self.softs.len());
            self.softs[k] = s;
            if !burnt.is_empty() {
                self.consume(k, burnt);
            }
            if self.softs.len() == n && self.softs[k].id == id {
                k += 1;
            }
        }
    }
    /// 返回烧穿了的点
    fn soft_heat(&mut self, s: &mut Soft, dt: f32) -> Vec<usize> {
        let pg = self.pg.clone();
        let m = pg.lib.get(s.mat);
        let (ct, n) = (dt * SPEED, s.pts.len());
        let air = self.air(s.pts[0]);
        let e = Vec3::splat(2.0);
        let hot: Vec<(Vec3, Vec3, f32, f32, bool)> = self.warm_in(s.lo - e, s.hi + e);
        let rained = self.field.rain > 0.05 && self.open_sky(s.pts[n / 2] + Vec3::Y * 0.1);
        let (cap, kg) = heft(s, m);
        let area = s.patch();
        let rx = pg.lib.solo.get(&s.mat).map(|r| &pg.lib.reactions[*r]);
        let (mut gone, mut ran) = (vec![], vec![]);
        for k in 0..n {
            let p = s.pts[k];
            if let Some(c) = self.field.cell(p.x, p.z) {
                let f = &self.field;
                let top = f.h[c] + f.depth(c);
                if f.depth(c) > 0.03 && p.y < top && f.main_liquid(c).is_none_or(|m| pg.lib.burns(m).is_none()) {
                    s.wet[k] = 1.0;
                    s.lit[k] = false;
                    s.t[k] += (f.t[c] - s.t[k]) * 0.5;
                    continue;
                }
                if f.fire[c] > 0.3 && p.y < top + 0.8 {
                    let q = FLAME * area * 0.5 * ct;
                    self.warm_point(s, k, q);
                }
            }
            for (lo, hi, flux, a, fire) in &hot {
                let q = p.clamp(*lo, *hi);
                let d = p.distance(q);
                // 火苗正上方直接燎着，旁边只是烤着
                let up = 0.3 + 0.6 * a.sqrt().min(1.2);
                let lick = *fire && p.y > hi.y && p.y < hi.y + up && vec2(p.x - q.x, p.z - q.z).length() < 0.2;
                let share = if lick { 0.7 } else { a * 0.33 / (12.6 * d * d + (a * 0.33).max(0.05)) };
                if share > 0.01 {
                    self.warm_point(s, k, flux * share * area * 0.5 * ct);
                }
            }
            if rained {
                s.wet[k] = (s.wet[k] + self.field.rain * dt * 0.12).min(1.0);
            } else if s.wet[k] > 0.0 && s.t[k] > 0.0 {
                s.wet[k] = (s.wet[k] - dt * 0.008).max(0.0);
            }
            // 散热
            let d = s.t[k] - air;
            if d.abs() > 0.5 {
                let q = (0.03 * d.abs() * area * ct).min(d.abs() * cap * 0.3) * d.signum();
                self.warm_point(s, k, -q);
            }
            // 塑料布、尼龙绳到了熔点就化成滴，从那里断开
            if let Some(to) = m.melts.filter(|_| s.t[k] >= m.melt) {
                // 绳子一轮只断一处，断开的那一点才真的没了，见 consume
                if s.char[k] < 0.98 && (s.w > 1 || gone.is_empty() && ran.is_empty()) {
                    s.char[k] = 1.0;
                    ran.push(k);
                    self.emit(to, kg, p, m.melt + 5.0);
                }
                s.t[k] = m.melt;
                continue;
            }
            self.light(s, k);
            let Some(r) = rx.filter(|_| s.lit[k]) else { continue };
            if s.wet[k] > 0.3 || !self.breathes(p) {
                s.lit[k] = false;
                continue;
            }
            s.t[k] = (s.t[k] + (r.flame - s.t[k]) * 0.3).max(r.at);
            // 绳子一股股的，比一整根木头烧得快得多
            let loose = if s.w == 1 { 6.0 } else { 2.0 };
            let ate = (r.rate * loose * area * ct / kg).min(1.0 - s.char[k]);
            s.char[k] += ate;
            // 烤热相邻的点；往上窜得快，往下慢
            let w = s.w;
            let next = [(w > 1 && k % w > 0, k.wrapping_sub(1)), (w > 1 && k % w + 1 < w, k + 1), (k >= w, k.wrapping_sub(w)), (k + w < n, k + w)];
            for j in next.into_iter().filter(|x| x.0).map(|x| x.1) {
                let up = (s.pts[j].y - p.y) / s.pts[j].distance(p).max(0.01);
                let q = FLAME * area * (0.55 + 0.35 * up) * ct;
                if !s.lit[j] {
                    self.warm_point(s, j, q);
                    self.light(s, j);
                }
            }
            // 火苗也燎旁边的东西
            if (k as u64 + self.ticks / 4) % 3 == 0 {
                let q = ate * kg * r.heat * 0.3 * 3.0;
                let near = self.near(p - vec3(0.12, 0.08, 0.12), p + vec3(0.12, 0.35, 0.12));
                let share = q / near.len().max(1) as f32;
                for i in near {
                    self.heat_part(i, share);
                    self.ignite_near(i, r.flame);
                }
                if let Some(c) = self.field.cell(p.x, p.z).filter(|c| p.y < self.field.h[*c] + 0.3) {
                    self.field.ignite(c);
                }
            }
            let e = Vec3::splat(0.06);
            self.warm_extra(Warm::flame(p - e, p + e, FLAME, area));
            if s.char[k] >= 0.98 {
                gone.push(k);
            }
        }
        if !gone.is_empty() || !ran.is_empty() || s.lit.iter().any(|l| *l) {
            (s.whole, s.still) = (false, 0);
            if let Some(ash) = pg.lib.find("ash") {
                for k in &gone {
                    self.emit(ash, kg * 0.05, s.pts[*k], 200.0);
                }
            }
        }
        gone.extend(ran);
        gone
    }
    fn breathes(&self, p: Vec3) -> bool {
        self.clouds.is_empty() || self.oxygen(p)
    }
    /// 烧穿的点没了：绳子从那里断，布从那里破
    fn consume(&mut self, k: usize, gone: Vec<usize>) {
        if self.softs[k].w == 1 {
            // 连着烧穿几个点时，从头一个断开，剩下的下一轮再断
            self.sever(k, gone[0]);
            self.event("burn_rope");
            return;
        }
        let s = &mut self.softs[k];
        for c in 0..s.gone.len() {
            if !s.gone[c] && s.corners(c).iter().any(|k| s.char[*k] >= 0.98) {
                s.gone[c] = true;
            }
        }
        self.event("burn_cloth");
        self.torn(k);
    }
    /// 工具碰到的点：给每个点一个动作
    fn dab(&mut self, at: Vec3, r: f32, mut f: impl FnMut(&Sim, &mut Soft, usize, f32)) {
        for k in 0..self.softs.len() {
            let s = &self.softs[k];
            if (at.clamp(s.lo, s.hi)).distance(at) > r {
                continue;
            }
            let mut s = std::mem::take(&mut self.softs[k]);
            for n in 0..s.pts.len() {
                let d = s.pts[n].distance(at);
                if d < r {
                    f(self, &mut s, n, d / r);
                    s.still = 0;
                }
            }
            self.softs[k] = s;
        }
    }
    pub(crate) fn soft_fire(&mut self, at: Vec3, dt: f32) {
        self.dab(at, 0.4, |w, s, k, _| {
            let q = 900.0 * s.patch() * dt;
            w.warm_point(s, k, q);
            w.light(s, k);
        });
    }
    pub(crate) fn soft_water(&mut self, at: Vec3, dir: Vec3, dt: f32) {
        self.dab(at, 0.7, |_, s, k, _| {
            s.wet[k] = (s.wet[k] + dt * 2.5).min(1.0);
            s.t[k] += (25.0 - s.t[k]) * (dt * 6.0).min(1.0);
            s.lit[k] &= s.wet[k] < 0.2;
            s.vel[k] += dir * 12.0 * dt;
        });
    }
    pub(crate) fn soft_cold(&mut self, at: Vec3, dt: f32) {
        self.dab(at, 0.6, |_, s, k, _| {
            s.t[k] += (-40.0 - s.t[k]) * (dt * 3.0).min(1.0);
            s.lit[k] &= s.t[k] > 200.0;
        });
    }
    pub(crate) fn soft_spark(&mut self, at: Vec3) {
        self.dab(at, 0.3, |w, s, k, _| {
            s.t[k] = s.t[k].max(320.0);
            w.light(s, k);
        });
    }
    /// 爆炸：近处撕碎，远处吹开
    pub(crate) fn soft_blast(&mut self, at: Vec3, r: f32) {
        self.dab(at, r, |w, s, k, d| {
            let f = 1.0 - d;
            s.vel[k] += (s.pts[k] - at).normalize_or(Vec3::Y) * 18.0 * f;
            w.warm_point(s, k, 90.0 * f * f * s.patch());
            w.light(s, k);
        });
        let ids: Vec<usize> = self.softs.iter().map(|s| s.id).collect();
        for id in ids {
            let Some(k) = self.softs.iter().position(|s| s.id == id) else { continue };
            let s = &mut self.softs[k];
            if s.w == 1 {
                let n = s.closest(at);
                if s.pts[n].distance(at) < r * 0.45 {
                    self.sever(k, n);
                }
                continue;
            }
            let hit: Vec<usize> = (0..s.gone.len()).filter(|c| !s.gone[*c] && s.pts[s.corners(*c)[0]].distance(at) < r * 0.4).collect();
            if !hit.is_empty() {
                hit.iter().for_each(|c| s.gone[*c] = true);
                self.torn(k);
            }
        }
    }
    /// 离开了一阵子：火早就烧完了，湿的也干了
    pub(crate) fn soft_lapse(&mut self, id: usize, secs: f32) {
        let Some(k) = self.softs.iter().position(|s| s.id == id) else { return };
        let s = &mut self.softs[k];
        s.wet.iter_mut().for_each(|w| *w = (*w - secs * 0.008).max(0.0));
        if secs > 20.0 && s.lit.iter().any(|l| *l) {
            self.loosen(k);
            let s = self.softs.remove(k);
            self.unlink(&s);
        } else if secs > 5.0 {
            let at = s.pts[0];
            let air = self.air(at);
            let s = &mut self.softs[k];
            s.t.iter_mut().for_each(|t| *t = air);
        }
    }
}
