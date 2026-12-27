//! 扬在空中的粉：每一粒都挨着空气，一着就一起烧完，成了一炸。面粉、炭粉、铝粉都是，堆在地上的只是慢慢烧。
use super::*;

/// 这么小的一撮才散得开；落到离地这么近就算堆着了
const PUFF: f32 = 0.1;
const ALOFT: f32 = 0.3;
/// 两撮挨得这么近，火就跳得过去
const JUMP: f32 = 0.9;
/// 一共有这么多公斤才炸得响，少了只是呼地一下烧掉
const LEAST: f32 = 0.3;
/// 放的热有几成变成往外推的力气
const PUSH: f32 = 0.15;

/// 粉里带着点潮气的，一小撮在火里转眼就烤干，热到这么多度就着
const FLASH: f32 = 120.0;

/// 一撮粉怎么烧：哪条反应，烧以前要跑掉几成水，几度着
struct Blaze {
    r: usize,
    damp: f32,
    at: f32,
}
impl Sim {
    /// 粉烧得着的话怎么烧。有点潮的（面粉）按烤干以后的算
    fn blaze(&self, m: MatId) -> Option<Blaze> {
        let lib = self.lib();
        let r = *lib.solo.get(&m)?;
        let rx = &lib.reactions[r];
        if rx.air > 0.0 && !rx.blast {
            return Some(Blaze { r, damp: 0.0, at: rx.at });
        }
        // 水多的烤不干那么快
        let dry = rx.out.iter().find(|o| rx.air == 0.0 && !rx.blast && o.1 > 0.7 && lib.burns(o.0).is_some())?;
        Some(Blaze { r: lib.solo[&dry.0], damp: 1.0 - dry.1, at: FLASH })
    }
    /// i 是扬在空中的一撮粉
    fn aloft(&self, i: usize) -> bool {
        let p = &self.parts[i];
        if !p.alive || p.mix.is_some() || p.mass > PUFF || p.wet > 0.02 * p.mass || self.lib().get(p.mat).phase != Phase::Powder {
            return false;
        }
        let at = self.pos(i);
        at.y - self.field.level(at.x, at.z).map_or(self.ground(at.x, at.z), |l| l.0) > ALOFT && !self.under(at)
    }
    /// i 要是扬着的粉又够热，就带着四周的一起炸。返回炸了没有
    pub(super) fn dust_off(&mut self, i: usize) -> bool {
        // 多半不是粉，先挡掉
        if self.parts[i].mass > PUFF || !self.aloft(i) || self.blaze(self.parts[i].mat).is_none_or(|b| self.parts[i].t < b.at) {
            return false;
        }
        let mut all = vec![i];
        let mut k = 0;
        while k < all.len() {
            let at = self.pos(all[k]);
            for j in self.near(at - Vec3::splat(JUMP), at + Vec3::splat(JUMP)) {
                if !all.contains(&j) && self.aloft(j) && self.pos(j).distance(at) < JUMP && self.blaze(self.parts[j].mat).is_some() {
                    all.push(j);
                }
            }
            k += 1;
        }
        let kg: f32 = all.iter().map(|j| self.parts[*j].mass).sum();
        if kg < LEAST {
            return false;
        }
        let pg = self.pg.clone();
        let steam = pg.lib.steam;
        let (mut heat, mut mid) = (0.0, Vec3::ZERO);
        for j in all {
            let (at, x) = (self.pos(j), self.parts[j].mass);
            let b = self.blaze(self.parts[j].mat).unwrap();
            let rx = &pg.lib.reactions[b.r];
            let dry = x * (1.0 - b.damp);
            heat += dry * rx.heat - (x - dry) * 2257.0;
            mid += at * (x / kg);
            self.react_event(b.r, at);
            self.remove(j);
            for (o, w) in &rx.out {
                self.emit(*o, dry * w, at, rx.flame);
            }
            if let Some(s) = steam {
                self.emit(s, x - dry, at, rx.flame);
            }
        }
        self.pending.push((mid, heat.max(0.0) * PUSH));
        true
    }
    /// 把一堆粉扬起来：散成一撮撮，跟着 v 飞，分量不变
    pub fn scatter(&mut self, i: usize, v: Vec3) {
        let p = &self.parts[i];
        if !p.alive || p.mix.is_some() || self.lib().get(p.mat).phase != Phase::Powder {
            return;
        }
        let (m, kg, t, at) = (p.mat, p.mass, p.t, self.pos(i));
        let n = (kg / (PUFF * 0.5)).ceil().clamp(1.0, 60.0);
        self.remove(i);
        for k in 0..n as usize {
            // 一圈圈排开，越往外飞得越快
            let (a, r) = (k as f32 * 2.4, ((k as f32 + 0.5) / n).sqrt());
            let out = vec3(a.cos() * r, (k % 5) as f32 * 0.25, a.sin() * r);
            self.spawn_loose(m, kg / n, at + out, v + out * 0.5, t);
        }
    }
}
