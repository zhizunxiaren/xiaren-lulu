//! 没混匀的混合物的花纹钉在哪。化着的每格记一个花纹坐标，浆往哪流就跟着挪，流得有快有慢，纹就拉长；
//! 凝成块时从那一摊接过来，切开时从原来那块接过来，再烤化时又从块上接回去，所以不会突然换一套花纹。
//! 花纹怎么画在 scene.wgsl 的 marble 和 oil。这里只看，不改世界。
use super::*;
use crate::content::matter::{MatId, Material, Matter};
use crate::view::guise;
use crate::world::sim::DT;
use crate::world::terrain::CELL;
use rapier3d::prelude::Pose;
use std::collections::HashMap;

/// 花纹坐标绕一圈多少米：再大就压不进颜色里了
const LOOP: f32 = 64.0;
/// 一秒里把和邻格差出来的一半抹平：不然转着流的地方会越绞越细，细得看不清
const EASE: f32 = 0.12;
/// 凝住的花纹再淡也看得出来，不然和名字对不上
const FAINT: f32 = 0.4;
/// 高低这么多米一个来回
const TALL: f32 = 4.0;
/// 相邻两格差出这么多米，就不是流开的，是两摊各数各的
const TORN: f32 = 2.0;
/// 一格浆不见以后，花纹还记多少步，等着给凝出来的块用
const KEEP: u64 = 240;

/// 一格浆怎么画：两边各是什么颜色，第二边占几成，花纹有多清楚；分层的是一层浮在另一层上
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swirl {
    pub one: Vec3,
    pub two: Vec3,
    pub k: f32,
    pub show: f32,
    pub apart: bool,
}
#[derive(Clone, Copy)]
struct Spot {
    at: Vec2,
    how: Swirl,
    seen: u64,
}
/// 一块带花纹的：花纹坐标 = 自己的坐标 + base
#[derive(Clone, Copy)]
struct Grain {
    seed: f32,
    mat: MatId,
    pose: Pose,
    org: Option<Vec3>,
    base: Vec3,
    /// 刚凝住时哪里匀了、哪里没匀，和量它时的中心（花纹坐标）
    show: Clear,
    mid: Vec2,
    r: f32,
    seen: u64,
}
/// 花纹在各处有多清楚：当中，和离当中一格远的四个角（西北、东北、西南、东南）。当中匀得快，边上凉得快
pub type Clear = [f32; 5];
/// 离当中 d 远的地方有多清楚。scene.wgsl 的 clear 是同一个式子
pub fn clear(c: &Clear, d: Vec2) -> f32 {
    let q = (d / CELL).clamp(Vec2::NEG_ONE, Vec2::ONE);
    let (u, v) = (q.x * 0.5 + 0.5, q.y * 0.5 + 0.5);
    let edge = (c[1] * (1.0 - u) + c[2] * u) * (1.0 - v) + (c[3] * (1.0 - u) + c[4] * u) * v;
    edge + (c[0] - (c[1] + c[2] + c[3] + c[4]) / 4.0) * (1.0 - q.x.abs()) * (1.0 - q.y.abs())
}
const POSTS: [Vec2; 5] = [Vec2::ZERO, vec2(-CELL, -CELL), vec2(CELL, -CELL), vec2(-CELL, CELL), vec2(CELL, CELL)];
#[derive(Default)]
pub struct Veins {
    spots: HashMap<(i32, i32), Spot>,
    grains: HashMap<usize, Grain>,
    of: (u32, u64),
}
fn shade(c: Vec3) -> f32 {
    c.dot(vec3(0.3, 0.55, 0.15))
}
fn spin(v: Vec2) -> Vec2 {
    vec2(v.x.rem_euclid(LOOP), v.y.rem_euclid(LOOP))
}
/// 新的一摊从哪数起：离绕圈的接头远远的，不然那里会有一道缝
fn start(p: Vec2) -> Vec2 {
    let one = |x: f32| {
        let x = x.rem_euclid(LOOP);
        if (LOOP * 0.25..LOOP * 0.75).contains(&x) { x } else { (x + LOOP * 0.5).rem_euclid(LOOP) }
    };
    vec2(one(p.x), one(p.y))
}
fn seen_color(m: &Material) -> Vec3 {
    Vec3::from_array(m.color).powf(1.9)
}
/// 没混匀的一块：拿出和平均差得最远的那样，剩下的算一边。返回两边的颜色和第二边占几成（按体积）
fn parted(lib: &Matter, m: &Material) -> Option<(Vec3, Vec3, f32)> {
    let (id, k) = guise::odd_one(lib, m)?;
    let two = Vec3::from_array(lib.get(id).color);
    let one = ((Vec3::from_array(m.color) - two * k) / (1.0 - k)).clamp(Vec3::ZERO, Vec3::ONE);
    Some((one, two, k))
}
/// 一格里几种浆（各多深）该怎么画。even 是混匀了几成。只有一种又不带花纹的没有
pub fn swirl(lib: &Matter, mix: &[(MatId, f32)], even: f32) -> Option<Swirl> {
    let m = |x: &(MatId, f32)| lib.get(x.0);
    if let [x] = mix {
        let solid = lib.get(m(x).freezes?);
        let (one, two, k) = if solid.veined { parted(lib, solid)? } else { return None };
        return Some(Swirl { one: one.powf(1.9), two: two.powf(1.9), k, show: 1.0, apart: false });
    }
    let heavy: Vec<_> = mix.iter().map(|x| (x.0, x.1 * m(x).density)).collect();
    let mut v = mix.to_vec();
    let mean = |v: &[(MatId, f32)]| {
        let d = v.iter().map(|x| x.1).sum::<f32>().max(1e-9);
        (v.iter().map(|x| seen_color(m(x)) * x.1).sum::<Vec3>() / d, d)
    };
    let how = if lib.one_phase(&heavy) {
        v.sort_by(|a, b| shade(seen_color(m(a))).total_cmp(&shade(seen_color(m(b)))));
        // 从深浅差得最远的地方分成两边
        let gap = |k: usize| shade(seen_color(m(&v[k]))) - shade(seen_color(m(&v[k - 1])));
        let cut = (1..v.len()).max_by(|a, b| gap(*a).total_cmp(&gap(*b)))?;
        let ((one, a), (two, b)) = (mean(&v[..cut]), mean(&v[cut..]));
        Swirl { one, two, k: b / (a + b), show: 1.0 - guise::smooth(0.12, 0.64, even), apart: false }
    } else {
        // 混不开的分层：轻的浮在上面，薄了就破成一片一片，露出底下的
        v.sort_by(|a, b| m(b).density.total_cmp(&m(a).density));
        let top = v.len() - 1;
        let ((one, _), (two, d)) = (mean(&v[..top]), mean(&v[top..]));
        Swirl { one, two, k: guise::smooth(0.0, 0.016, d), show: 1.0, apart: true }
    };
    (how.one.distance(how.two) > 0.02).then_some(how)
}
/// 这种液体掺了别的会不会现出花纹：化开的浆，和化开的金属
pub fn streaks(lib: &Matter, id: MatId) -> bool {
    let m = lib.get(id);
    guise::paste(lib, id) || m.made.metal > 0.5 && m.freezes.is_some() && m.base.is_none()
}
impl Veins {
    /// 每帧看一遍还在动的那些格
    pub fn watch(&mut self, sim: &Sim) {
        let (f, lib, now) = (&sim.field, sim.lib(), sim.ticks);
        if self.of.0 != sim.stream.uid || now < self.of.1 {
            *self = Veins { of: (sim.stream.uid, now), ..Default::default() };
        }
        let dt = ((now - self.of.1) as f32 * DT).min(0.1);
        self.of.1 = now;
        let pastes: Vec<usize> = (0..f.kinds.len()).filter(|k| !f.liq[*k].is_dry() && streaks(lib, f.kinds[*k])).collect();
        if !pastes.is_empty() {
            self.stir(sim, &pastes, dt);
        }
        self.spots.retain(|_, s| now - s.seen < KEEP);
        // 东西还在就一直记着，隔多久没画都一样；没了的再留一会儿，等着分给碎块
        self.grains.retain(|i, g| now - g.seen < KEEP || sim.parts.get(*i).is_some_and(|p| p.alive && p.seed == g.seed && p.mat == g.mat));
    }
    fn stir(&mut self, sim: &Sim, pastes: &[usize], dt: f32) {
        let (f, lib, now) = (&sim.field, sim.lib(), sim.ticks);
        let key = |i: usize| (f.at.0 + (i % N) as i32, f.at.1 + (i / N) as i32);
        let mix = |i: usize| -> Vec<(MatId, f32)> { pastes.iter().map(|k| (f.kinds[*k], f.liq[*k].at(i))).filter(|x| x.1 > 1e-5).collect() };
        // 睡着的区块没有变，记着的还能用
        for (k, spot) in self.spots.iter_mut() {
            let (x, z) = (k.0 - f.at.0, k.1 - f.at.1);
            if (0..N as i32).contains(&x) && (0..N as i32).contains(&z) {
                let i = z as usize * N + x as usize;
                if f.awake[i / N / B * NB + i % N / B] == 0 && pastes.iter().any(|k| f.liq[*k].at(i) > 1e-5) {
                    spot.seen = now;
                }
            }
        }
        // 醒着的多半是别的液体在动，一行一行地挑
        let rows = (0..NB * NB).filter(|b| f.awake[*b] > 0).flat_map(|b| (0..B).map(move |r| (b / NB * B + r) * N + b % NB * B));
        let some = |from: &usize| pastes.iter().any(|k| f.liq[*k][*from..][..B].iter().any(|d| *d > 1e-5));
        let wet: Vec<(usize, Vec<(MatId, f32)>)> = rows.filter(some).flat_map(|from| from..from + B).map(|i| (i, mix(i))).filter(|x| !x.1.is_empty()).collect();
        if wet.is_empty() {
            return;
        }
        let old = std::mem::take(&mut self.spots);
        let mut new = old.clone();
        for (i, m) in &wet {
            let (at, even) = (key(*i), if m.len() > 1 { sim.recipe_at(*i).1 } else { 1.0 });
            let near = || (0..9).map(|n| (n % 3 - 1, n / 3 - 1)).filter(|d| *d != (0, 0));
            let how = swirl(lib, m, even).or_else(|| {
                // 只有一样的一格挨着别样的：两样在当中绞着，不是一片渐变
                let own = seen_color(lib.get(m[0].0));
                near().find_map(|(x, z)| {
                    let (x, z) = ((i % N) as i32 + x, (i / N) as i32 + z);
                    let inside = (0..N as i32).contains(&x) && (0..N as i32).contains(&z);
                    let by = if inside { mix(z as usize * N + x as usize) } else { vec![] };
                    let other = by.iter().find(|q| q.0 != m[0].0 && seen_color(lib.get(q.0)).distance(own) > 0.02)?;
                    let apart = !lib.one_phase(&[(m[0].0, 1.0), (other.0, 1.0)]);
                    let by = seen_color(lib.get(other.0));
                    let last = if apart { lib.get(other.0).density > lib.get(m[0].0).density } else { shade(own) > shade(by) };
                    Some(if last { Swirl { one: by, two: own, k: 1.0, show: 1.0, apart } } else { Swirl { one: own, two: by, k: 0.0, show: 1.0, apart } })
                })
            });
            let Some(mut how) = how else {
                new.remove(&at);
                continue;
            };
            let here = f.pos(*i);
            let spot = match old.get(&at) {
                Some(s) => {
                    // 从上游来的：花纹坐标跟着浆走
                    // 各从各的数起的两摊流到一处：都照编号小的那摊数
                    let join = near().filter(|d| *d < (0, 0)).find_map(|(x, z)| old.get(&(at.0 + x, at.1 + z)).map(|n| n.at - vec2(x as f32, z as f32) * CELL).filter(|n| nearest(*n - s.at).length() > TORN));
                    let back = -f.flow[*i] * dt / CELL;
                    let off = |x: i32, z: i32| old.get(&(at.0 + x, at.1 + z)).map(|n| nearest(n.at - vec2(x as f32, z as f32) * CELL - s.at)).filter(|d| d.length() <= TORN);
                    let (sx, sz) = (back.x.signum() as i32, back.y.signum() as i32);
                    let (ax, az) = (off(sx, 0).unwrap_or(Vec2::ZERO), off(0, sz).unwrap_or(Vec2::ZERO));
                    let round: Vec<Vec2> = near().filter_map(|(x, z)| off(x, z)).collect();
                    let even = round.iter().sum::<Vec2>() / round.len().max(1) as f32;
                    let go = back * CELL + ax * back.x.abs().min(1.0) + az * back.y.abs().min(1.0) + even * (EASE * dt).min(1.0);
                    // 清楚不清楚也慢慢变，不闪
                    let want = if m.len() > 1 { how.show } else { s.how.show };
                    how.show = s.how.show + (want - s.how.show).clamp(-dt * 1.5, dt * 1.5);
                    spin(join.unwrap_or(s.at + go))
                }
                // 新湿的一格：跟着旁边的；旁边没有就看是不是哪块带花纹的化出来的
                None => {
                    let by = near().find_map(|(x, z)| new.get(&(at.0 + x, at.1 + z)).map(|n| (n.at - vec2(x as f32, z as f32) * CELL, n.how.show)));
                    let from = by.or_else(|| self.under(vec3(here.x, f.h[*i], here.y), None).map(|(p, show)| (vec2(p.x, p.z), show)));
                    if let ([_], Some((_, show))) = (&m[..], from) {
                        how.show = show;
                    }
                    from.map_or_else(|| start(here), |x| spin(x.0))
                }
            };
            new.insert(at, Spot { at: spot, how, seen: now });
        }
        self.spots = new;
    }
    /// 这一点在哪块带花纹的里面（或者刚才还在），那里的花纹坐标，和花纹有多清楚
    fn under(&self, p: Vec3, mat: Option<MatId>) -> Option<(Vec3, f32)> {
        let far = |g: &Grain| g.pose.translation.distance(p);
        let own = |g: &&Grain| mat.is_none_or(|m| m == g.mat) && far(g) < g.r + 0.15;
        let g = self.grains.values().filter(own).min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let at = g.pose.inverse().transform_point(p) + g.base;
        Some((at, clear(&g.show, nearest(vec2(at.x, at.z) - g.mid))))
    }
    /// 第 i 件带花纹，它的花纹坐标比自己的坐标多多少，和花纹有多清楚
    pub fn grain(&mut self, sim: &Sim, i: usize) -> (Vec3, Clear) {
        let (p, pose, now) = (&sim.parts[i], sim.pose(i), sim.ticks);
        let org = p.lump.as_ref().map(|l| l.org);
        let (c, had) = (pose.translation, self.grains.get(&i).filter(|g| g.seed == p.seed && g.mat == p.mat).copied());
        let base = match had {
            // 烤得缺了一边，重心挪了，花纹不跟着挪
            Some(g) => g.base + g.org.zip(org).map_or(Vec3::ZERO, |(a, b)| a - b),
            None => {
                let key = ((c.x / CELL).round() as i32, (c.z / CELL).round() as i32);
                let pool = (0..9).map(|n| (key.0 + [0, 1, -1][n % 3], key.1 + [0, 1, -1][n / 3])).find_map(|k| Some((k, self.spots.get(&k)?)));
                // 从同样的一块上切下来的，或者一摊里刚凝出来的，都接着原来的数
                self.under(c, Some(p.mat)).map(|x| x.0).or_else(|| {
                    let (k, s) = pool?;
                    let v = s.at + vec2(c.x, c.z) - vec2(k.0 as f32, k.1 as f32) * CELL;
                    Some(vec3(v.x, c.y, v.y))
                }).unwrap_or_else(|| {
                    let s = start(vec2(c.x, c.z));
                    vec3(s.x, c.y, s.y)
                })
            }
        };
        let flat = spin(vec2(base.x, base.z));
        let base = vec3(flat.x, base.y.rem_euclid(TALL), flat.y);
        // 头一回见到时量一遍，往后重心挪了也还是那时那处的样子
        let (show, mid) = had.map_or_else(|| (POSTS.map(|d| self.clarity(pose.transform_point(vec3(d.x, 0.0, d.y)), p.mat)), flat), |g| (g.show, g.mid));
        let most = show.iter().copied().fold(0.0, f32::max);
        let show = show.map(|x| if most < FAINT { FAINT } else { x });
        self.grains.insert(i, Grain { seed: p.seed, mat: p.mat, pose, org, base, show, mid, r: sim.girth(i).length(), seen: now });
        (base, POSTS.map(|d| clear(&show, nearest(flat + d - mid))))
    }
    /// 世界里这一点的花纹有多清楚：从同样的一块上来的照那块，不然照化着的时候最近的几格
    fn clarity(&self, p: Vec3, mat: MatId) -> f32 {
        if let Some(x) = self.under(p, Some(mat)) {
            return x.1;
        }
        let key = ((p.x / CELL).round() as i32, (p.z / CELL).round() as i32);
        let near = (0..9).filter_map(|n| {
            let k = (key.0 + n % 3 - 1, key.1 + n / 3 - 1);
            let far = (vec2(k.0 as f32, k.1 as f32) * CELL).distance(vec2(p.x, p.z)) / CELL;
            Some(((-3.0 * far * far).exp(), self.spots.get(&k)?.how.show))
        });
        let (all, sum) = near.fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.0 * x.1));
        if all > 0.0 { sum / all } else { 1.0 }
    }
    /// 第 i 格的颜色，编成着色器认得的三个数，见 scene.wgsl 的 duo。没有花纹的没有
    fn code(&self, at: (i32, i32)) -> Option<Vec3> {
        let s = self.spots.get(&at)?;
        let show = (s.how.show * 7.0).round() as u32;
        let (one, two, k) = (guise::dab(s.how.one), guise::dab(s.how.two), (s.how.k * 15.0).round() as u32);
        let low = (one & 3) << 10 | (two & 3) << 8 | k << 4 | show << 1 | s.how.apart as u32;
        let part = |v: f32| ((v / LOOP * 8192.0).floor() / 8192.0).min(0.9998);
        (show > 0).then(|| vec3((one >> 2) as f32 + part(s.at.x), low as f32, (two >> 2) as f32 + part(s.at.y)) * 2.0)
    }
    /// 要画花纹的那些格
    pub(super) fn codes(&self) -> HashMap<(i32, i32), Vec3> {
        self.spots.keys().filter_map(|k| Some((*k, self.code(*k)?))).collect()
    }
    /// 测试用：这一格的花纹坐标和画法
    pub fn at(&self, p: Vec2) -> Option<(Vec2, Swirl)> {
        self.spots.get(&((p.x / CELL).round() as i32, (p.y / CELL).round() as i32)).map(|s| (s.at, s.how))
    }
}
/// 绕圈的坐标，差多少按近的那边算
fn nearest(d: Vec2) -> Vec2 {
    let one = |x: f32| (x + LOOP / 2.0).rem_euclid(LOOP) - LOOP / 2.0;
    vec2(one(d.x), one(d.y))
}
