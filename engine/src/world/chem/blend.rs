//! 几样化开的东西搅到一处：混得开的合成一家，一起凝成一整块；混不开的分层，谁也不穿进谁里头。
//! 还化着的时候，各样仍按自己的份量记在各层里（一两也不会错），凝住那一刻才照配方做成一样材料，见 content/blend.rs。
use super::*;
use crate::content::blend::{Share, MOST};
use crate::content::lang::Program;
use std::sync::Arc;

/// 烫得稀了，化学钟的一秒混匀几成；热过凝点多少度算烫透
const FOLD: f32 = 0.6;
const RUNNY: f32 = 60.0;
/// 流得快的（米每秒）再添多少
const STIRRED: f32 = 0.3;
/// 混匀到这么多就看不出花纹了
const SMOOTH: f32 = 0.6;
/// 软到这么多，压在一起就粘住了
const TACKY: f32 = 0.35;
/// 不到这么深（米）的不算
const SMEAR: f32 = 1e-5;

impl Sim {
    /// 这个配方凝成哪种材料；头一回遇到就现做一样
    pub(crate) fn alloy(&mut self, mix: &[Share], veined: bool) -> Option<MatId> {
        let name = self.lib().blend_name(mix, veined)?;
        if let Some(m) = self.lib().find(&name) {
            return Some(m);
        }
        if self.lib().blends().count() >= MOST {
            let main = || mix.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
            return self.lib().nearest(mix).or_else(main);
        }
        self.learn(std::iter::once(name.as_str()));
        self.lib().find(&name)
    }
    /// 材料表里添上这几种混合物。原来的编号都不变，排在最后
    pub fn learn<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        let Some(lib) = self.lib().with_blends(names) else { return };
        self.pg = Arc::new(Program::with_lib(&self.pg, lib));
        let pg = self.pg.clone();
        self.shock.extend(pg.lib.mats[self.shock.len()..].iter().map(Material::shock));
        self.field.admit(&pg.lib, &self.stream.terrain);
        let wide = 7 + self.field.kinds.len();
        for p in self.stream.patches.values_mut() {
            Arc::make_mut(p).iter_mut().for_each(|c| c.1.resize(wide, 0.0));
        }
    }
    /// 第 i 格里会凝住的几种液体，各多少公斤
    fn thick_mix(&self, i: usize) -> Vec<Share> {
        let f = &self.field;
        let own = |k: usize| f.liq[k].at(i) > SMEAR && Some(k) != f.water;
        (0..f.kinds.len()).filter(|k| own(*k)).map(|k| (f.kinds[k], f.liq[k].at(i))).filter_map(|(m, d)| {
            let l = self.lib().get(m);
            (l.freezes.is_some() && l.base.is_none()).then_some((m, d * AREA * l.density))
        }).collect()
    }
    /// 第 i 格里和 m 混成一家的有哪些，各多少公斤。一家只看最多的那样是谁，从哪一样问起都一样
    pub(super) fn family(&self, m: MatId, i: usize) -> Vec<Share> {
        kindred(self.lib(), m, self.thick_mix(i))
    }
    /// 画面用：第 i 格化着的东西是什么配方（凝住后的材料，占几成），和混匀了几成。只有一样时是 1
    pub fn recipe_at(&self, i: usize) -> (Vec<Share>, f32) {
        let mix = self.thick_mix(i);
        let all = mix.iter().map(|x| x.1).sum::<f32>().max(1e-9);
        let even = if mix.len() < 2 { 1.0 } else { self.folded.get(&self.spot_key(i)).map_or(0.0, |x| x.0) };
        let one: Vec<Share> = mix.iter().flat_map(|(m, kg)| self.lib().recipe(*m).into_iter().map(move |(s, k)| (s, k * kg / all))).collect();
        (gather(one), even)
    }
    pub(super) fn spot_key(&self, i: usize) -> (i32, i32) {
        (self.field.at.0 + (i % N) as i32, self.field.at.1 + (i / N) as i32)
    }
    /// 这几格里混得开的东西慢慢混匀 secs 秒（化学钟）：越热越稀越快，正流着的更快；相邻两格也互相掺
    pub(super) fn fold_in(&mut self, cells: &[usize], secs: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let f = &self.field;
        let wet: Vec<usize> = (0..f.kinds.len()).filter(|k| !f.liq[*k].is_dry() && lib.get(f.kinds[*k]).freezes.is_some() && Some(*k) != f.water).collect();
        if wet.len() < 2 {
            self.folded.clear();
            return;
        }
        if self.folded.len() > N * N {
            // 走远了的不记
            let at = self.field.at;
            self.folded.retain(|k, _| (0..N as i32).contains(&(k.0 - at.0)) && (0..N as i32).contains(&(k.1 - at.1)));
        }
        for &i in cells {
            let here = wet.iter().filter(|k| self.field.liq[**k].at(i) > SMEAR).count();
            if here == 0 {
                self.folded.remove(&self.spot_key(i));
                continue;
            }
            for j in [i + 1, i + N] {
                if i % N + 1 < N && j < N * N {
                    self.trade(lib, &wet, i, j, secs);
                }
            }
            let here = wet.iter().filter(|k| self.field.liq[**k].at(i) > SMEAR).count();
            let key = self.spot_key(i);
            if here < 2 {
                self.folded.remove(&key);
                continue;
            }
            let mix = self.thick_mix(i);
            let more = self.runny(lib, &mix, i) + STIRRED * self.field.flow[i].length();
            let was = self.folded.entry(key).or_insert((0.0, here as u8));
            // 又掺进来一样，花纹从头搅
            if here as u8 > was.1 {
                was.0 *= 0.5;
            }
            *was = (1.0 - (1.0 - was.0) * (-more * secs).exp(), here as u8);
        }
    }
    /// 这一格混得多快（每秒几成）
    fn runny(&self, lib: &Matter, mix: &[Share], i: usize) -> f32 {
        let t = self.field.t[i];
        let all = mix.iter().map(|x| x.1).sum::<f32>().max(1e-9);
        let thick = mix.iter().map(|x| lib.get(x.0).thick_at(t) * x.1).sum::<f32>() / all;
        let over = ((t - lib.joint(mix).0) / RUNNY).clamp(0.0, 1.5);
        FOLD * (1.0 - thick).powi(2) * over
    }
    /// 相邻两格换掉同样多的一点，两边的配方就近了。深浅、总量都不变
    fn trade(&mut self, lib: &Matter, wet: &[usize], i: usize, j: usize, secs: f32) {
        let mixes = [self.thick_mix(i), self.thick_mix(j)];
        if mixes.iter().any(|m| m.is_empty()) || mixes[0].len() == 1 && mixes[1].len() == 1 && mixes[0][0].0 == mixes[1][0].0 {
            return;
        }
        let both = gather(mixes.iter().flatten().copied().collect());
        let Some(lead) = most(&both) else { return };
        let own = lib.melds(lead, &both);
        let ks: Vec<usize> = wet.iter().copied().filter(|k| own.contains(&self.field.kinds[*k])).collect();
        let sum = |f: &Field, c: usize| ks.iter().map(|k| f.liq[*k].at(c)).sum::<f32>();
        let (a, b) = (sum(&self.field, i), sum(&self.field, j));
        let pace = self.runny(lib, &mixes[0], i).min(self.runny(lib, &mixes[1], j));
        let v = a.min(b) * 0.5 * (1.0 - (-pace * secs).exp());
        if v <= SMEAR {
            return;
        }
        for k in ks {
            let (x, y) = (self.field.liq[k].at(i), self.field.liq[k].at(j));
            let d = v * (y / b - x / a);
            if d != 0.0 {
                self.field.liq[k][i] = (x + d).max(0.0);
                self.field.liq[k][j] = (y - d).max(0.0);
            }
        }
    }
    /// 一池子里的几样混匀了没有：各格配方差得多不多，格子里头搅开了没有
    pub(super) fn smooth(&self, pool: &[usize], own: &[usize]) -> bool {
        let f = &self.field;
        let deep = |c: usize| own.iter().map(|k| f.liq[*k].at(c)).sum::<f32>();
        let all = pool.iter().map(|c| deep(*c)).sum::<f32>().max(1e-9);
        // 每样在各格里占几成，离平均差多少：全分开是 1，处处一样是 0
        let (mut off, mut most) = (0.0, 0.0);
        for k in own {
            let mean = pool.iter().map(|c| f.liq[*k].at(*c)).sum::<f32>() / all;
            off += pool.iter().filter(|c| deep(**c) > 0.0).map(|c| (f.liq[*k].at(*c) / deep(*c) - mean).powi(2) * deep(*c)).sum::<f32>() / all;
            most += mean * (1.0 - mean);
        }
        let mixed = |c: &&usize| own.iter().filter(|k| f.liq[**k].at(**c) > SMEAR).count() > 1;
        let (kg, even) = pool.iter().filter(mixed).fold((0.0, 0.0), |a, c| (a.0 + deep(*c), a.1 + deep(*c) * self.folded.get(&self.spot_key(*c)).map_or(0.0, |x| x.0)));
        let even = if kg > 0.0 { even / kg } else { 1.0 };
        (1.0 - (off / f32::max(most, 1e-6)).min(1.0)) * even >= SMOOTH
    }
    /// 软了的两块压在一起，混得开的就粘成一件
    pub(super) fn cleave_to(&mut self, a: usize, b: usize) {
        let tacky = |s: &Sim, i: usize| {
            let p = &s.parts[i];
            let m = s.lib().get(p.mat);
            p.mix.is_none() && !p.anchor && m.melts.is_some() && icy(m) && m.give(p.t) > TACKY && m.give(p.t) < 1.0
        };
        let (ha, hb) = (self.parts[a].body, self.parts[b].body);
        if ha == hb || !tacky(self, a) || !tacky(self, b) || self.is_fixed(a) || self.is_fixed(b) || self.siblings(a).len() + self.siblings(b).len() > 6 {
            return;
        }
        let (ma, mb) = (self.parts[a].mat, self.parts[b].mat);
        if ma != mb && !self.lib().one_phase(&[(ma, 1.0), (mb, 1.0)]) {
            return;
        }
        let hold = self.lib().get(ma).tough.min(self.lib().get(mb).tough) * self.parts[a].mass.min(self.parts[b].mass).clamp(0.5, 30.0);
        self.parts[a].bonds.push((b, hold));
        self.parts[b].bonds.push((a, hold));
        self.fuse(ha, hb);
        self.event("cling");
    }
    /// 锅里化开的几样，凉到合在一起的凝点就一起凝。返回现在多少度，和哪几样归这里管
    pub(super) fn set_in_pot(&mut self, i: usize) -> Vec<MatId> {
        let Some(x) = &self.parts[i].mix else { return vec![] };
        let lib = self.lib();
        let own = |m: MatId| lib.get(m).phase == Phase::Liquid && lib.get(m).freezes.is_some() && lib.get(m).base.is_none();
        let mix: Vec<Share> = x.items.iter().copied().filter(|q| q.1 > 1e-3 && own(q.0) && Some(q.0) != lib.find("water")).collect();
        if mix.len() < 2 {
            return vec![];
        }
        let c = x.items.iter().map(|(m, k)| k * lib.get(*m).cp).sum::<f32>().max(0.05);
        let Some(lead) = most(&mix) else { return vec![] };
        let ids: Vec<Share> = kindred(lib, lead, mix);
        if ids.len() < 2 {
            return vec![];
        }
        let ((freeze, latent), all) = (lib.joint(&ids), ids.iter().map(|q| q.1).sum::<f32>());
        let t = self.parts[i].t;
        let names: Vec<MatId> = ids.iter().map(|q| q.0).collect();
        let n = ((freeze - t) * c / latent).min(all);
        if n <= 0.0 {
            return names;
        }
        let recipe = gather(ids.iter().flat_map(|(m, kg)| lib.recipe(*m).into_iter().map(move |(s, k)| (s, k * kg))).collect());
        // 锅里又烫又滚，总是匀的
        let Some(solid) = self.alloy(&recipe, false) else { return names };
        // 凝得只剩一点了就一次凝完
        let n = if all - n < 0.01 { all } else { n };
        let p = &mut self.parts[i];
        let x = p.mix.as_mut().unwrap();
        ids.iter().for_each(|(m, kg)| x.add(*m, -n * kg / all));
        x.add(solid, n);
        p.t = t + n * latent / c;
        names
    }
}
fn most(mix: &[Share]) -> Option<MatId> {
    mix.iter().copied().reduce(|a, b| if b.1 > a.1 { b } else { a }).map(|x| x.0)
}
/// 同一种的并成一份
pub(super) fn gather(v: Vec<Share>) -> Vec<Share> {
    let mut out: Vec<Share> = vec![];
    for (m, k) in v {
        match out.iter_mut().find(|x| x.0 == m) {
            Some(x) => x.1 += k,
            None => out.push((m, k)),
        }
    }
    out
}
/// m 在这一堆里和谁是一家。从最多的那样起，一家一家地分
pub(super) fn kindred(lib: &Matter, m: MatId, mut mix: Vec<Share>) -> Vec<Share> {
    while let Some(lead) = most(&mix) {
        let own = lib.melds(lead, &mix);
        let (yes, no): (Vec<Share>, Vec<Share>) = mix.into_iter().partition(|x| own.contains(&x.0));
        if own.contains(&m) {
            return yes;
        }
        mix = no;
    }
    vec![]
}
