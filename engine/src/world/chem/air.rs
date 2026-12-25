//! 地表上的反应、空气里的气体，以及电的传导。
use super::*;
use crate::base::table::Set;

/// 找东西时几格见方算一块
const LOT: usize = 4;
/// 真的要几十秒到半小时才凝透，这里按开方压到几秒到二十几秒：谁先谁后不变
const BRISK: f32 = 1.2;

impl Sim {
    pub(crate) fn oxygen(&self, p: Vec3) -> bool {
        !self.clouds.iter().any(|c| self.lib().get(c.mat).stifles && c.kg > 0.25 && c.t < 200.0 && c.p.distance(p) < c.r)
    }
    pub(super) fn under(&self, p: Vec3) -> bool {
        self.field.level(p.x, p.z).is_some_and(|(l, c)| p.y < l && self.field.main_liquid(c).is_none_or(|m| self.lib().burns(m).is_none()) && !self.field.molten(c))
    }
    /// 液体与环境：油着火、铁水遇水、酸蚀
    pub(super) fn field_reacts(&mut self, ct: f32) {
        let cells = self.field.react.next();
        if cells.is_empty() {
            return;
        }
        let pg = self.pg.clone();
        let lib = &pg.lib;
        // 窗口里有的、烧得着的液体
        let fuels: Vec<(usize, &Reaction, f32, bool)> = self.field.kinds.iter().enumerate().filter(|(k, _)| !self.field.liq[*k].is_dry()).filter_map(|(k, m)| lib.burns(*m).map(|r| (k, r, lib.get(*m).density, lib.get(*m).boil < r.at || lib.get(*m).congeals()))).collect();
        // 会凝住的：铁水、玻璃液，化开的油脂
        let molten: Vec<usize> = (0..self.field.kinds.len()).filter(|k| !self.field.liq[*k].is_dry() && lib.get(self.field.kinds[*k]).freezes.is_some_and(|s| Some(s) != lib.find("ice"))).collect();
        let mut hot = Set::default();
        // 流走了、又化开了的不用再记着
        let f = &self.field;
        self.setting.retain(|(m, x, z), _| {
            let (x, z) = (x - f.at.0, z - f.at.1);
            (0..N as i32).contains(&x) && (0..N as i32).contains(&z) && f.liq[*m][z as usize * N + x as usize] > 0.0
        });
        // 多半的格子什么都不会发生，先挑出来，不用一样样看
        let quiet = |f: &Field, i: usize| f.fire[i] <= 0.3 && fuels.iter().all(|o| f.liq[o.0][i] <= 0.0004) && molten.iter().all(|m| f.liq[*m][i] <= 0.0) && !f.molten(i);
        let cells: Vec<usize> = cells.into_iter().filter(|i| !quiet(&self.field, *i)).collect();
        // 烧着的格子很多时，先记下哪些地方有东西，空地上的火不用去找
        let busy = (cells.len() > 300).then(|| self.crowded());
        for i in cells {
            let p = self.field.pos(i);
            let at = vec3(p.x, self.field.h[i] + self.field.depth(i), p.y);
            let mut flame = 0.0;
            for &(o, rx, rho, damp) in &fuels {
                let d = self.field.liq[o][i];
                if d > 0.0004 {
                    // 含着水的，旁边有火也只是先烧开，水跑光了才着；化开的蜡、塑料要自己烫到着火点
                    let hot = self.field.t[i] > rx.at || !damp && self.field.fire[i] > 0.0;
                    if hot && self.oxygen(at) {
                        let x = (rx.rate * AREA * ct).min(d * AREA * rho);
                        self.field.liq[o][i] -= x / rho / AREA;
                        self.field.heat(lib, i, x * rx.heat * 0.12);
                        self.field.soot[i] = (self.field.soot[i] + 0.02).min(1.0);
                        self.field.fire[i] = 1.0;
                        flame += x * rx.heat * 0.3;
                        // 油面连着烧
                        for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(N), i + N] {
                            if !damp && j < N * N && self.field.liq[o][j] > 0.0004 && self.rng.f() < 0.25 {
                                self.field.t[j] = self.field.t[j].max(rx.at + 50.0);
                            }
                        }
                        if self.happened.insert(rx.name.clone()) {
                            self.log.push(rx.title.clone());
                        }
                    } else if hot {
                        self.field.fire[i] = 0.0;
                    }
                    // 没着火的，会凝住的还得凝回来，不能抹掉
                    if self.field.liq[o][i] <= 0.0005 && (hot || !damp) {
                        self.field.liq[o][i] = 0.0;
                        self.field.fire[i] = 0.0;
                    }
                }
            }
            if self.field.fire[i] > 0.3 && flame == 0.0 {
                flame = GRASS_FIRE * AREA * ct;
            }
            for &m in &molten {
                let l = lib.get(self.field.kinds[m]);
                let d = self.field.liq[m][i];
                if d > 0.0 && l.freeze <= 400.0 && self.field.t[i] >= l.freeze {
                    self.setting.remove(&self.setting_key(m, i));
                }
                if d > 0.0 {
                    // 红热的才烤得着旁边
                    if l.freeze > 400.0 {
                        flame += 60.0 * AREA * ct;
                    }
                    // 冷却凝固
                    if self.field.t[i] < l.freeze && self.set_yet(m, i, ct) && !self.cast(m, i, &mut hot) {
                        self.field.liq[m][i] = 0.0;
                        let kg = d * AREA * l.density;
                        let solid = l.freezes.unwrap();
                        // 离开很久再回来时，早就凉透了
                        let t = self.field.t[i].min(1200.0);
                        self.emit(solid, kg, at + Vec3::Y * 0.05, t);
                    }
                }
            }
            // 敞着的熔岩烤着近旁的东西，结了壳就只剩一点
            if self.field.molten(i) {
                flame += 60.0 * AREA * ct * (1.0 - self.field.crust(i) / CRUST).max(0.05);
            }
            if flame > 0.0 && busy.as_ref().is_none_or(|b| b[i / N / LOT * (N / LOT + 1) + i % N / LOT]) {
                for j in self.near(at - vec3(0.25, 0.3, 0.25), at + vec3(0.25, 0.9, 0.25)) {
                    let k = (self.parts[j].area * 1.5).min(1.0);
                    self.heat_at(j, flame * k, Spot::Near(at, 0.3));
                    self.ignite_near(j, GRASS_FLAME);
                }
            }
        }
    }
    /// 凉到凝点以下的一格，凝透了没有。从贴地和朝天的两面往中间凝，热要穿过已经凝住的那层：越厚越慢，凝的时候放热越多越慢。
    /// 烧红了才化得开的和地面差几百度，当场就凝
    fn set_yet(&mut self, m: usize, i: usize, ct: f32) -> bool {
        let l = self.lib().get(self.field.kinds[m]);
        if l.freeze > 400.0 {
            return true;
        }
        let d = self.field.liq[m][i] / 2.0;
        let whole = l.latent * 1000.0 * l.density * d * d / (2.0 * l.k.max(0.05) * (l.freeze - self.field.t[i]).max(1.0));
        let key = self.setting_key(m, i);
        let done = self.setting.entry(key).or_insert(0.0);
        *done += ct / (BRISK * whole.max(0.01).sqrt());
        if *done >= 1.0 {
            return true;
        }
        // 凉到和四周一样了也还得接着凝，别让这一片睡过去
        self.field.wake(i);
        false
    }
    pub(super) fn setting_key(&self, m: usize, i: usize) -> (usize, i32, i32) {
        (m, self.field.at.0 + (i % N) as i32, self.field.at.1 + (i / N) as i32)
    }
    /// 第 i 格里的液体凝住了几成，0 还全淌着，1 凝透了。边上薄，先凝。画面用
    pub fn set_share(&self, i: usize) -> f32 {
        if self.setting.is_empty() {
            return 0.0;
        }
        (0..self.field.kinds.len()).filter(|m| self.field.liq[*m].at(i) > 0.0).filter_map(|m| self.setting.get(&self.setting_key(m, i))).fold(0.0, |a: f32, x| a.max(*x)).min(1.0)
    }
    /// 两米见方的地块上有没有东西，多算半米
    fn crowded(&self) -> Vec<bool> {
        let row = N / LOT + 1;
        let mut out = vec![false; row * row];
        for i in (0..self.parts.len()).filter(|i| self.parts[*i].alive) {
            let (lo, hi) = self.part_aabb(i);
            let at = |v: f32, o: i32| ((v / CELL).floor() as i32 - o).clamp(-1, N as i32);
            let (x, z) = (self.field.at.0, self.field.at.1);
            let (a, b) = (at(lo.x - 0.5, x), at(hi.x + 0.5, x));
            let (c, d) = (at(lo.z - 0.5, z), at(hi.z + 0.5, z));
            if b < 0 || d < 0 || a >= N as i32 || c >= N as i32 {
                continue;
            }
            for z in c.max(0) as usize / LOT..=d as usize / LOT {
                for x in a.max(0) as usize / LOT..=b as usize / LOT {
                    out[z * row + x] = true;
                }
            }
        }
        out
    }
    pub(super) fn gases(&mut self, dt: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let mut k = 0;
        while k < self.clouds.len() {
            let slow = self.slow_gas(self.clouds[k].mat);
            // 会烧的气贴着地，土坎挡得住风；没风的地方散得慢
            let low = self.clouds[k].p - Vec3::Y * self.clouds[k].r * 0.5;
            let wind = if slow.is_some() { self.breeze(low) } else { self.field.wind };
            let c = &mut self.clouds[k];
            c.age += if slow.is_some() && c.age >= 0.0 { dt * (0.25 + wind.length() * 0.6).min(3.0) } else { dt };
            let m = lib.get(c.mat);
            // 实际体积随温度膨胀，扩散时半径继续变大
            let v = c.kg / m.density * (c.t + 273.0) / 291.0;
            let rest = (v * 0.24).cbrt().clamp(0.3, 4.0);
            c.r += ((rest + c.age.max(0.0) * 0.12) - c.r) * dt * 1.5;
            c.t += (AMBIENT - c.t) * dt * 0.4;
            let lift = (1.2 - m.density * 291.0 / (c.t + 273.0)) * 2.2;
            c.v.y += lift.clamp(-1.5, 3.0) * dt;
            c.v *= 1.0 - dt * 0.8;
            let w = wind * 0.6;
            c.p += (c.v + vec3(w.x, 0.0, w.y)) * dt;
            let g = self.field.ground(c.p.x, c.p.z);
            let g = if slow.is_some() { self.field.level(c.p.x, c.p.z).map_or(g, |l| l.0) } else { g };
            if c.p.y < g + c.r * 0.5 {
                c.p.y = g + c.r * 0.5;
                c.v.y = c.v.y.max(0.0);
            }
            let (p, r, mat, kg, t, age) = (c.p, c.r, c.mat, c.kg, c.t, c.age);
            let mut dead = age > 14.0;
            if let Some(&ri) = lib.solo.get(&mat) {
                let rx = &lib.reactions[ri];
                // 可燃气体遇到明火或高温物体
                if rx.blast && kg > 0.004 && (age > 0.4 || slow.is_some()) {
                    let cell = self.field.cell(p.x, p.z);
                    let lit = t > rx.at
                        || cell.is_some_and(|c| self.field.fire[c] > 0.0 && p.y - r < self.field.h[c] + 1.0)
                        || self
                            .near(p - Vec3::splat(r), p + Vec3::splat(r))
                            .into_iter()
                            .any(|i| self.parts[i].burning || self.parts[i].t > rx.at);
                    if slow.is_some() {
                        dead |= self.flare(k, ri, lit, dt);
                    } else if lit {
                        self.react_event(ri, p);
                        self.pending.push((p, kg * rx.heat));
                        dead = true;
                    }
                }
            }
            if dead {
                self.clouds.swap_remove(k);
            } else {
                k += 1;
            }
        }
    }

    // ───────────── 电 ─────────────
    pub(crate) fn conductive(&self, i: usize) -> bool {
        let p = &self.parts[i];
        match &p.mix {
            Some(x) => x.items.iter().any(|(m, k)| self.lib().get(*m).conducts && *k > 0.5),
            None => self.lib().get(p.mat).conducts || p.wet > 0.05 * p.mass.min(8.0) && p.wet > 0.05,
        }
    }
    /// 从源头沿导体和水面传导
    pub fn electrify(&mut self, src: &[usize], secs: f32) {
        let battery = src.iter().all(|s| self.parts[*s].battery);
        let mut seen: std::collections::HashSet<usize> = src.iter().copied().collect();
        let mut cells = std::collections::HashSet::new();
        let mut q: Vec<usize> = src.to_vec();
        let mut joints = vec![];
        let mut k = 0;
        while k < q.len() && q.len() < 600 {
            let i = q[k];
            k += 1;
            self.parts[i].power = secs;
            if self.parts[i].lamp {
                self.event("powered");
            }
            // 真正由电池供电才算接通电路，徒手放电不算
            if battery && (self.parts[i].lamp || self.has_motor(i)) {
                self.event("circuit");
            }
            let e = Vec3::splat(0.05);
            let (lo, hi) = self.part_aabb(i);
            for j in self.near(lo - e, hi + e) {
                // 供电的时候，每一对挨着的都要记下，算电流用
                let met = seen.contains(&j);
                if j == i || met && !(battery && i < j) || !self.conductive(j) {
                    continue;
                }
                let (gap, at) = self.meet(i, j);
                if gap < 0.045 {
                    if battery && !joints.iter().any(|x: &super::joule::Joint| (x.a, x.b) == (j, i)) {
                        joints.push(super::joule::Joint { a: i, b: j, at });
                    }
                    if !met {
                        seen.insert(j);
                        q.push(j);
                    }
                }
            }
            // 接触导电液体：整片相连的液面一起带电
            // 薄薄一层水也导电，脚沾着水就算接上
            let Some((_, cell)) = self.field.contact(lo, hi) else { continue };
            let lv = self.field.h[cell] + self.field.depth(cell);
            if lo.y > lv || !cells.insert(cell) || !self.wet_cell(cell) {
                continue;
            }
            let mut fl = vec![cell];
            let mut f = 0;
            while f < fl.len() && fl.len() < 900 {
                let c = fl[f];
                f += 1;
                for n in [c.wrapping_sub(1), c + 1, c.wrapping_sub(N), c + N] {
                    if n < N * N && self.wet_cell(n) && cells.insert(n) {
                        fl.push(n);
                    }
                }
                let p = self.field.pos(c);
                let y = self.field.h[c];
                for j in self.near(vec3(p.x - 0.25, y - 0.1, p.y - 0.25), vec3(p.x + 0.25, y + self.field.depth(c), p.y + 0.25))
                {
                    if !seen.contains(&j) && self.conductive(j) {
                        seen.insert(j);
                        q.push(j);
                    }
                }
            }
        }
        if battery {
            self.wires.clear();
            self.joule(&q, &joints, secs.min(16.0 / 60.0));
        }
        self.note_live(q, cells.into_iter().collect(), secs, battery);
    }
    pub(crate) fn wet_cell(&self, c: usize) -> bool {
        self.field.ice[c] < ICE_HOLD
            && self.field.kinds.iter().zip(&self.field.liq).any(|(m, l)| l[c] > 0.003 && self.lib().get(*m).conducts)
    }
}
