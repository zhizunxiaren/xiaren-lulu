//! 没加载的地方，草火烧到收起来的东西和还没放出来的房子。
//! blaze.rs 每点着一格草就在这里记一笔；隔一阵，或者玩家要回来时，把被烧到的放出来，
//! 按 air.rs 里同样的火力补算（见 lapse），再收回去。
use super::*;

/// 一格草烧过：在哪、从什么时候起、烧多少秒
#[derive(Clone, Copy)]
pub(crate) struct Flame {
    pub at: Vec3,
    pub from: f64,
    pub secs: f32,
}
impl Flame {
    pub fn end(&self) -> f64 {
        self.from + self.secs as f64
    }
    /// 火苗够得着这个范围吗，和 air.rs 里取的盒子一样
    pub fn touches(&self, lo: Vec3, hi: Vec3) -> bool {
        lo.cmple(self.at + vec3(0.25, 0.9, 0.25)).all() && (self.at - vec3(0.25, 0.3, 0.25)).cmple(hi).all()
    }
}
/// 火头还没过完时最多攒这么久（秒）再算一次
const PATIENCE: f64 = 60.0;

pub(super) fn nine(t: Tid) -> impl Iterator<Item = Tid> {
    (-1..=1).flat_map(move |z| (-1..=1).map(move |x| (t.0 + x, t.1 + z)))
}

impl Sim {
    /// 记下区块里这格草从 from 起烧起来
    pub(super) fn singe(&mut self, t: Tid, k: usize, grass: f32, from: f64) {
        let (x, z) = ((t.0 * T as i32 + (k % T) as i32) as f32 * CELL, (t.1 * T as i32 + (k / T) as i32) as f32 * CELL);
        if nine(t).any(|c| self.stream.asleep.contains_key(&c) || self.stream.plan.contains_key(&c)) {
            let f = Flame { at: vec3(x, self.ground(x, z), z), from, secs: burn_time(grass) };
            self.stream.flames.entry(t).or_default().push(f);
        }
    }
    /// 等火头过去了再算，免得一点点热量零敲碎打
    pub(super) fn scorch_when_ready(&mut self) {
        let all = || self.stream.flames.values().flatten();
        let first = all().map(|f| f.from).fold(f64::INFINITY, f64::min);
        let last = all().map(|f| f.end()).fold(0.0, f64::max);
        if first.is_finite() && (last < self.time || first < self.time - PATIENCE) {
            self.scorch();
        }
    }
    /// 把已经烧完的草对周围东西的影响一次算清
    pub(super) fn scorch(&mut self) {
        let now = self.time;
        let mut flames: BTreeMap<Tid, Vec<Flame>> = BTreeMap::new();
        for (t, v) in &mut self.stream.flames {
            let done: Vec<Flame> = v.extract_if(.., |f| f.end() < now).collect();
            if !done.is_empty() {
                flames.insert(*t, done);
            }
        }
        self.stream.flames.retain(|_, v| !v.is_empty());
        let mut around: Vec<Tid> = flames.keys().flat_map(|t| nine(*t)).collect();
        around.sort_unstable();
        around.dedup();
        let (mut hit, mut raise) = (vec![], vec![]);
        for t in around {
            let close: Vec<&Flame> = nine(t).filter_map(|c| flames.get(&c)).flatten().collect();
            let burnt = |lo: Vec3, hi: Vec3| close.iter().any(|f| f.touches(lo, hi));
            let nap = |n: &Nap| {
                n.ghosts.iter().any(|g| {
                    let (lo, hi) = aabb(g.pos, g.rot, g.size);
                    burnt(lo, hi)
                })
            };
            let mut any = self.stream.asleep.get(&t).is_some_and(|v| v.iter().any(nap));
            for k in self.stream.plan.get(&t).into_iter().flatten() {
                let (id, p) = &self.stream.placed[*k];
                if self.stream.gone.contains(id) || self.stream.src.contains_key(id) {
                    continue;
                }
                let root = self.rest(&p.built, vec2(p.pos[0], p.pos[1]), p.yaw, p.z);
                let part = |s: &crate::content::lang::PartSpec| {
                    let at = root * Pose::from_parts(s.pos, s.rot);
                    let geo: Geo = (s.prim, s.taper).into();
                    let (lo, hi) = aabb(at.translation, at.rotation, crate::content::geom::half_extents(&geo, s.size));
                    burnt(lo, hi)
                };
                if p.built.parts.iter().any(part) {
                    raise.push(*k);
                    any = true;
                }
            }
            if any {
                hit.push(t);
            }
        }
        if hit.is_empty() {
            return;
        }
        let raised = raise.into_iter().map(|k| self.raise(k)).collect();
        self.rouse(&hit, raised, flames.into_values().flatten().collect());
    }
}
/// 草从点着到烧完要多少秒，和 field.rs 里烧草的速度一致
fn burn_time(grass: f32) -> f32 {
    ((grass - 0.05) / 0.16).max(0.0)
}
