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

/// 从一堆里扬出来的，起头挤在这么宽的一团里
const TIGHT: f32 = 0.35;
/// 一只桶破了、一堆粉挨了炸，最多扬起这么多公斤；一声炸一共掀起这么多
const SPILT: f32 = 2.5;
const WHIP: f32 = 6.0;
/// 火苗有多高，往四周舔多远
const FLAME: f32 = 0.8;
const LICK: f32 = 0.2;
/// 扬出来的粉记成碎过两回的，好和烧剩下、自己掉的渣子分开
const FLUNG: u8 = 2;
/// 落地以后隔这么远还并得到一起
const GATHER: f32 = 0.9;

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
        // 落在桶盖、桌面上停稳了的，离地再高也不是飘着的
        if self.phys.bodies.get(p.body).is_none_or(|b| b.is_sleeping()) {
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
        self.event("dust");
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
        self.remove(i);
        self.puff(m, kg, at, v, t, 1.0);
    }
    /// 散在 wide 米的一圈里
    fn puff(&mut self, m: MatId, kg: f32, at: Vec3, v: Vec3, t: f32, wide: f32) {
        let n = (kg / (PUFF * 0.5)).ceil().clamp(1.0, 60.0);
        for k in 0..n as usize {
            // 一圈圈排开，越往外飞得越快
            let (a, r) = (k as f32 * 2.4, ((k as f32 + 0.5) / n).sqrt());
            let out = vec3(a.cos() * r, (k % 5) as f32 * 0.25, a.sin() * r);
            let id = self.spawn_loose(m, kg / n, at + out * wide, v + out * 0.5 / wide, t);
            self.parts[id].level = FLUNG;
        }
    }
    /// 扬得起来的一堆粉。见火就炸的火药颗粒粗，成团地飞，散不开
    pub fn powdery(&self, i: usize) -> bool {
        let p = &self.parts[i];
        p.alive && p.mix.is_none() && self.fine(p.mat)
    }
    fn fine(&self, m: MatId) -> bool {
        let lib = self.lib();
        lib.get(m).phase == Phase::Powder && lib.solo.get(&m).is_none_or(|r| !lib.reactions[*r].blast)
    }
    /// 从一堆粉里抓起最多 kg 公斤扬出去，剩下的还是一堆。从 at 起跟着 v 飞，返回扬了多少
    pub fn fling(&mut self, i: usize, kg: f32, at: Vec3, v: Vec3) -> f32 {
        if !self.powdery(i) {
            return 0.0;
        }
        let (m, all, t) = (self.parts[i].mat, self.parts[i].mass, self.parts[i].t);
        // 剩不下多少的就一把全扬了
        let kg = if all - kg < PUFF { all } else { kg };
        if kg >= all {
            self.remove(i);
        } else {
            self.parts[i].mass -= kg;
            self.parts[i].wet *= 1.0 - kg / all;
            self.resize(i);
        }
        self.puff(m, kg, at, v, t, TIGHT);
        kg
    }
    /// 桶破了，漏出来的粉有一些扬在半空
    pub(super) fn burst_dust(&mut self, m: MatId, kg: f32, at: Vec3, t: f32) -> f32 {
        if !self.fine(m) {
            return 0.0;
        }
        let up = (kg * 0.5).min(SPILT);
        self.puff(m, up, at + Vec3::Y * 0.3, Vec3::Y * 2.0, t, TIGHT);
        up
    }
    /// 爆炸把近旁的粉堆掀起来：越近掀得越多越快
    pub(crate) fn whip_up(&mut self, at: Vec3, r: f32) {
        let e = Vec3::splat(r);
        let mut l: Vec<(f32, usize)> = self.near(at - e, at + e).into_iter().filter(|i| self.powdery(*i) && self.parts[*i].mass > PUFF && !self.is_fixed(*i)).map(|i| (self.pos(i).distance(at) / r, i)).filter(|x| x.0 < 0.8).collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut left = WHIP;
        for (d, i) in l {
            let kg = (SPILT * (1.0 - d)).min(left);
            if kg < PUFF {
                break;
            }
            let p = self.pos(i);
            let away = (p - at).with_y(0.0).normalize_or_zero();
            left -= self.fling(i, kg, p + Vec3::Y * 0.3, (away * 2.0 + Vec3::Y * 4.0) * (1.2 - d));
        }
    }
    /// 一撮粉这一轮的事：飘着的碰到火苗就着，落了地的并回一堆
    pub(super) fn dust_step(&mut self, i: usize) {
        if self.parts[i].level != FLUNG || self.parts[i].mass > PUFF || self.lib().get(self.parts[i].mat).phase != Phase::Powder {
            return;
        }
        if !self.aloft(i) {
            return self.regather(i);
        }
        let Some(b) = self.blaze(self.parts[i].mat).filter(|b| self.parts[i].t < b.at) else { return };
        // 火苗比烧着的东西高出一截。这么小的一粒碰到就热透了，不用等
        let at = self.pos(i);
        let lit = self.near(at - vec3(LICK, FLAME, LICK), at + vec3(LICK, 0.1, LICK)).into_iter().any(|j| j != i && self.parts[j].burning);
        if lit {
            self.parts[i].t = b.at;
            self.ignite_part(i);
        }
    }
    /// 落了地的一撮撮，挨着同样的粉就并回一堆
    fn regather(&mut self, i: usize) {
        let p = &self.parts[i];
        if p.burning || p.mix.is_some() {
            return;
        }
        if self.phys.bodies.get(p.body).is_none_or(|b| b.linvel().length() > 0.1) || self.held == Some(p.body) {
            return;
        }
        let (m, kg, t, ent, at) = (p.mat, p.mass, p.t, p.ent, self.pos(i));
        // 散得开，得往远处找；并进最近的那堆
        let e = Vec3::splat(GATHER);
        let to = self.near(at - e, at + e).into_iter().filter(|j| *j != i && self.parts[*j].mat == m && self.parts[*j].mix.is_none()).map(|j| self.pos(j)).min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        if to.is_some_and(|q| self.pile_up(m, kg, q, t, Some(ent))) {
            self.remove(i);
        }
    }
}
