//! 容器：锅、桶、坩埚里的加热、混合和反应。
use super::*;

/// 胀破的那一下，放出的能量有几成砸在壁上
const SHARED: f32 = 0.2;
/// 放出多少千焦以上才震得动四周（十克火药大约三十千焦）
const POP: f32 = 20.0;
/// 烧得再猛，沸腾的液体每平方米壁上一秒最多也只成这么多汽（千焦）：再热，壁上就隔着一层汽，热递不进来了
const BOILING: f32 = 1800.0;

impl Sim {
    /// 容器：吸收投入的原料、混合反应、沸腾、涨破
    pub(super) fn vessel(&mut self, i: usize, dt: f32, ct: f32) {
        let melted = self.set_in_pot(i);
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let pose = self.pose(i);
        let (open, r, h) = {
            let x = self.parts[i].mix.as_ref().unwrap();
            (x.open, x.r, x.h)
        };
        let tipped = open && (pose.rotation * Vec3::Y).y < 0.45;
        if tipped && self.parts[i].mix.as_ref().unwrap().mass() > 0.0 {
            self.spill(i);
            return;
        }
        // 倒着的锅不接东西，刚倒出来的不会又回去
        if open && !tipped {
            for j in self.near(pose.translation - vec3(r, h * 0.6, r), pose.translation + vec3(r, h, r)) {
                let q = &self.parts[j];
                let l = pose.inverse_transform_point(self.pos(j));
                let inside = vec2(l.x, l.z).length() < r && l.y > -h * 0.6 && l.y < h * 0.75;
                let ph = lib.get(q.mat).phase;
                let small = ph == Phase::Powder || q.vol < 0.02 && !matches!(lib.get(q.mat).brk, Break::Splinter);
                if q.mix.is_some() || !small || !inside || self.is_fixed(j) || self.siblings(j).len() > 1 {
                    continue;
                }
                if q.body == self.parts[i].body || Some(q.body) == self.held {
                    continue;
                }
                let (m, kg, t, cj) = (q.mat, q.mass, q.t, q.mass * lib.get(q.mat).cp);
                let ci = self.capacity(i);
                let x = self.parts[i].mix.as_mut().unwrap();
                // 扔进来几块碎玻璃，化开以前还是碎的
                let more = x.items.iter().any(|q| q.0 == m && q.1 > 0.0);
                x.add(m, kg);
                if more && glassy(lib.get(m)) {
                    self.strain.insert(i, (t, BROKEN));
                }
                self.parts[i].t = (self.parts[i].t * ci + t * cj) / (ci + cj);
                let at = self.pos(j);
                let color = lib.get(m).color;
                self.fx.push(Fx::Bubble { p: at, color });
                self.remove(j);
                self.event("mixed");
            }
        }
        // 与容器壁换热
        for (j, _) in self.parts[i].bonds.clone() {
            if (self.parts[j].t - self.parts[i].t).abs() > 1.0 {
                self.conduct(i, j, ct);
            }
        }
        let walls = self.walls(i);
        let mut x = self.parts[i].mix.take().unwrap();
        // 木头拼的不严实，慢慢胀出来的热空气从缝里走了；一下子冒出来的一大股气还是来不及走
        x.loose = self.gappy(&walls);
        let mut t = self.parts[i].t;
        let cap = |x: &Mix| x.items.iter().map(|(m, k)| k * lib.get(*m).cp).sum::<f32>().max(0.05);
        let at = pose.translation + Vec3::Y * h * 0.5;
        let mut boom = 0.0;
        // 泡在水里的烧不着；油浮在上面，照样烧
        let soaked = x.items.iter().filter(|q| lib.aqueous(q.0)).map(|q| q.1).sum::<f32>() > 0.08 * x.mass();
        for ri in lib.mixed(x.items.clone().iter().map(|q| q.0)) {
            let rx = &lib.reactions[ri];
            let have = |m: MatId| x.items.iter().find(|q| q.0 == m).map_or(0.0, |q| q.1);
            if t < rx.at || rx.air > 0.0 && !open || rx.input.iter().any(|(m, _)| have(*m) <= 1e-4) {
                continue;
            }
            if soaked && rx.air > 0.0 && !rx.blast && rx.input.iter().all(|(m, _)| lib.get(*m).phase == Phase::Powder) {
                continue;
            }
            let most = rx.input.iter().map(|(m, k)| have(*m) / k).fold(f32::INFINITY, f32::min);
            let surface = std::f32::consts::PI * r * r;
            // 开着口子的，火药只从面上往里烧，气有处可去
            let slow = if rx.blast { self.layer(&x, dt) } else { None };
            let mut n = if let Some(k) = slow {
                k
            } else if rx.blast {
                most
            } else if rx.input.len() == 1 {
                rx.rate * surface * ct
            } else {
                most * (1.0 - (-rx.rate * dt * 1.5).exp()) + 0.02 * dt
            }
            .min(most);
            let c = cap(&x);
            if rx.heat < 0.0 {
                n = n.min((t - rx.at) * c / -rx.heat);
            }
            if n <= 1e-6 {
                continue;
            }
            for (m, k) in &rx.input {
                x.add(*m, -n * k);
            }
            if rx.blast && slow.is_none() {
                boom += n * rx.heat;
                for (m, k) in &rx.out {
                    if lib.get(*m).phase == Phase::Gas {
                        self.emit(*m, n * k, at, 400.0);
                    }
                }
                self.react_event(ri, at);
                continue;
            }
            for (m, k) in &rx.out {
                if lib.get(*m).phase != Phase::Gas {
                    x.add(*m, n * k);
                } else if open {
                    self.emit(*m, n * k, at, t);
                } else {
                    x.hold_gas(*m, n * k);
                }
            }
            t = (t + n * rx.heat / c).min(rx.flame.max(t));
            if rx.flame > 1500.0 && t > 1400.0 && self.rng.f() < 0.5 {
                self.fx.push(Fx::Spark { a: at, b: at + self.rng.v() * 0.6 + Vec3::Y * 0.8 });
            }
            if rx.air > 0.0 {
                self.parts[i].burning = true;
            }
            self.react_event(ri, at);
        }
        // 相变
        for k in 0..x.items.len() {
            let (m, kg) = x.items[k];
            let md = lib.get(m);
            if kg <= 0.0 {
                continue;
            }
            let c = cap(&x);
            let (to, limit, latent, up) = if let (Some(to), true) = (md.boils, t > md.boil) {
                (to, md.boil, md.latent_boil, true)
            } else if let (Some(to), true) = (md.melts, t > md.melt) {
                (to, md.melt, md.latent, true)
            } else if let (Some(to), true) = (md.freezes, t < md.freeze && !melted.contains(&m)) {
                (to, md.freeze, md.latent, false)
            } else {
                continue;
            };
            let mut n = ((t - limit).abs() * c / latent).min(kg);
            // 闷着的来不及全变成汽，剩下的热留在液体里
            if up && !open && lib.get(to).phase == Phase::Gas {
                n = n.min(BOILING * std::f32::consts::PI * r * (r + 2.0 * h) * dt / latent);
            }
            x.items[k].1 -= n;
            t -= n * latent / c * if up { 1.0 } else { -1.0 };
            // 溶液烧开了走的是水，溶着的留在锅里
            let kept = if up { md.leave } else { 0.0 };
            if let Some(s) = md.leaves.filter(|_| kept > 0.0) {
                x.add(s, n * kept);
            }
            let n = n * (1.0 - kept);
            if lib.get(to).phase == Phase::Gas {
                if open {
                    self.emit(to, n, at, limit);
                } else {
                    x.hold_gas(to, n);
                }
            } else {
                x.add(to, n);
            }
        }
        if !open {
            t = self.vent(i, &mut x, t, dt);
        }
        x.items.retain(|q| q.1 > 1e-3);
        let main = x.items.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|q| q.0);
        let mass = x.mass();
        // 憋着的气撑破了最不结实的一块壁
        let head = x.head(lib, t);
        let weak = if open || x.gas < 1e-5 && t < 200.0 { None } else { self.stoutest(&walls, r).filter(|w| head.p - press::ATM > w.1) };
        let c = cap(&x);
        let air = self.air(at);
        t -= (radiate(t, air) * 0.1 * r * r * ct / c).clamp(-20.0, 20.0);
        self.parts[i].t = t;
        self.parts[i].mass = mass.max(0.001);
        if let Some(m) = main {
            self.parts[i].mat = m;
        }
        if x.items.is_empty() {
            self.parts[i].burning = false;
        }
        // 锅里凝住的玻璃也有凉得太急这回事
        let glass = x.items.iter().filter(|q| glassy(lib.get(q.0))).map(|q| q.1 / lib.get(q.0).density).sum::<f32>();
        self.parts[i].mix = Some(x);
        if glass > 0.0 {
            self.anneal_in(i, glass / (std::f32::consts::PI * r * r), dt);
        }
        // 铁水会烧穿容器底；耐火泥这样烧不化也烧不着的不会
        let floor = self.parts[i].bonds.iter().map(|b| b.0).min_by(|a, b| self.pos(*a).y.total_cmp(&self.pos(*b).y));
        let yields = |j: &usize| {
            let m = self.parts[*j].mat;
            t > lib.get(m).melt || lib.burns(m).is_some()
        };
        if let Some(j) = floor.filter(|j| t > 1600.0 && yields(j)) {
            if self.rng.f() < dt * 1.5 {
                self.spill(i);
                return self.remove(j);
            }
        }
        if boom > 0.0 || weak.is_some() {
            let walls: Vec<usize> = self.parts[i].bonds.iter().map(|b| b.0).collect();
            let e = boom + if weak.is_some() { head.puff.work(head.p, head.room) * 1e-3 } else { 0.0 };
            let p = pose.translation;
            if let Some((w, _)) = weak {
                // 壁先裂开，气从裂口冲出去
                self.event("burst");
                let hole = self.pos(w);
                self.whoosh(i, hole);
                self.spill(i);
                self.damage(w, self.parts[w].hp0, hole);
            }
            // 憋得不厉害的，只崩开那一块，别的壁吃不着多少劲
            let each = if boom > 0.0 { 200.0 } else { (e * 1000.0 * SHARED / walls.len().max(1) as f32).min(200.0) };
            for w in walls {
                self.damage(w, each + e * 0.5, p);
            }
            // 轻轻崩开一条缝不算爆炸
            if boom > 0.0 || e > POP {
                self.pending.push((p, e));
            }
        }
    }
    /// 敞口容器里、位于该点附近的内容物
    pub(super) fn contents_at(&self, at: Vec3) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|i| {
                let p = &self.parts[*i];
                p.alive
                    && p.mix.as_ref().is_some_and(|x| {
                        x.open && {
                            let l = self.pose(*i).inverse_transform_point(at);
                            vec2(l.x, l.z).length() < x.r + 0.05 && l.y.abs() < x.h * 0.75
                        }
                    })
            })
            .collect()
    }
}
