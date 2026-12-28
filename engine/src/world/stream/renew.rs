//! 原地换内容：玩到一半内容文件改了，只换改到的那几件，其余的一样不动。
//! 没动过的东西按新内容重新摆；动过的（挪了、烧了、砸了、拿在手里）是这一局的经历，留着。
//! 新内容先在后台排好（Draft），`Sim::renew` 只做替换，所以一帧就能换完。
use super::pocket::Pocketed;
use super::*;
use crate::base::crew::together;
use crate::content::lang::{Dice, Error, Program};
use crate::content::matter::Matter;
use crate::world::terrain::Tile;
use rayon::prelude::*;

/// 照新内容排好、还没有启用的世界
pub struct Draft {
    sim: Sim,
}
/// 换了什么，给人看的
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    /// 内容改了，但东西已经被动过，留着原来的
    pub kept: usize,
    /// 地形也变了
    pub land: bool,
}
/// 画草稿要知道的：从哪片土地换过来，玩家在哪，哪些地方的地表变过
pub struct Base {
    land: String,
    from: Arc<Terrain>,
    centre: Tid,
    patched: Vec<Tid>,
    dice: Dice,
    /// 这一局现做的混合物，新内容里也要有
    blends: Vec<String>,
}
/// 有些改动不能在玩到一半时换，说明是哪一处
pub fn fits(old: &Program, new: &Program, land: &str) -> Vec<Error> {
    let mut v = vec![];
    // 世界里的材料按次序编号。玩出来的混合物排在最后，换的时候照样再做一遍
    let own = old.lib.mats.iter().position(|m| m.blended()).unwrap_or(old.lib.mats.len());
    if own < old.lib.mats.len() && new.lib.mats.len() != own {
        v.push(Error { file: "content".into(), line: 0, msg: "这一局里已经熔出过混合物，加了新材料要重新进入才行".into() });
    }
    if let Some(i) = old.lib.mats[..own].iter().enumerate().position(|(i, m)| new.lib.mats.get(i).is_none_or(|n| n.name != m.name)) {
        let (file, line) = new.mats_at.get(i).or(new.mats_at.last()).cloned().unwrap_or_default();
        let name = &old.lib.mats[i].name;
        // 带 ~ 的是由成分自动添上的（化开的、烤干的……），写内容的人没写过这个名字
        let grown = |p: &Program| p.lib.mats.get(i).is_some_and(|m| m.name.contains('~'));
        let msg = if grown(old) || grown(new) {
            let of = if grown(new) { &new.lib.mats[i].name } else { name };
            format!("材料 `{}` 的成分或熔点改得多了或少了一种样子（化开的、烤干的……），要重新进入才行", of.split('~').next().unwrap_or(of))
        } else {
            format!("这里原来是材料 `{name}`。材料不能删、不能改名、不能换次序，新材料写在最后")
        };
        v.push(Error { file, line, msg });
    }
    let has = |p: &Program| p.lands.iter().any(|l| l.name == land);
    if has(old) != has(new) {
        v.push(Error { file: "content".into(), line: 0, msg: format!("加上或拿掉整片地形 land {land}，要重新进入才行") });
    }
    v
}
impl Draft {
    /// 要花些时间，放在后台做
    pub fn new(pg: Arc<Program>, base: Base) -> Draft {
        let mut sim = Sim::on(pg, &base.land);
        sim.learn(base.blends.iter().map(|n| n.as_str()));
        sim.furnish(&base.land, &base.dice);
        let t = &sim.stream.terrain;
        if !Arc::ptr_eq(t, &base.from) {
            t.wide();
            let r = HALF_TILES + 2;
            let near = (-r..=r).flat_map(|z| (-r..=r).map(move |x| (base.centre.0 + x, base.centre.1 + z)));
            near.chain(base.patched).for_each(|c| drop((t.tile(c), base.from.tile(c))));
        }
        Draft { sim }
    }
    /// 背包里的一件东西也换上新的材料数值。old 是换之前的内容；材料没变就什么也不做
    pub fn recast(&mut self, old: &Program, p: &mut Pocketed) {
        if self.sim.pg.lib.mats.iter().zip(&old.lib.mats).all(|(a, b)| a == b) {
            return;
        }
        let (new, kg) = self.sim.recast(std::mem::take(&mut p.blob), &old.lib, None);
        p.kg = kg;
        p.fill(new);
    }
}
fn differs(a: &Tile, b: &Tile) -> bool {
    a.h != b.h || a.water != b.water || a.pool != b.pool || a.calm != b.calm || a.grass != b.grass || a.air != b.air || a.zone != b.zone
}
/// 地表的变化原来是对旧地形说的，改成对新地形说：挖过的坑还是那么深，烧过的还是焦的，没变过的几项跟着新地形
fn rebase(p: &mut Patch, (a, pa): (&Tile, &[Option<usize>]), (b, pb): (&Tile, &[Option<usize>])) {
    for (k, v) in p {
        let k = *k as usize;
        let kinds = v.len() - 7;
        let (x, y) = (Field::untouched(a, k, pa, kinds), Field::untouched(b, k, pb, kinds));
        v[0] += b.h[k] - a.h[k];
        for (i, near) in [(1, 0.6), (2, 1e-4), (3, 1e-4)].into_iter().chain((0..kinds).map(|l| (7 + l, 2e-3))) {
            if x[i] != y[i] && (v[i] - x[i]).abs() < near {
                v[i] = y[i];
            }
        }
    }
}
/// 旱地上这一处升了多少
fn rise(ta: &Terrain, tb: &Terrain, p: Vec3) -> f32 {
    let (a, b) = (ta.at(p.x, p.z), tb.at(p.x, p.z));
    if a.water.max(a.pool) <= 0.0 && a.h > 0.0 { b.h - a.h } else { 0.0 }
}
fn same_forms(a: &(String, Vec<Form>), b: &(String, Vec<Form>)) -> bool {
    a.0 == b.0 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(a, b)| a.built.alike(&b.built))
}

impl Sim {
    pub fn base(&self) -> Base {
        let s = &self.stream;
        Base { land: self.land.clone(), from: s.terrain.clone(), centre: s.centre.unwrap_or_default(), patched: s.patches.keys().copied().collect(), dice: s.dice.clone(), blends: self.lib().blends().map(|m| m.name.clone()).collect() }
    }
    /// 改过的东西都摆出来了；远处的树一步摆一块，要过一会儿
    pub fn unpacked(&self) -> bool {
        self.stream.queue.is_empty()
    }
    /// 换上新内容。换下来的留在 d 里，由调用的人找地方慢慢拆
    pub fn renew(&mut self, d: &mut Draft) -> Change {
        let mut out = Change::default();
        // 打草稿的这会儿工夫里又熔出来的
        d.sim.learn(self.lib().blends().map(|m| m.name.as_str()));
        let old = std::mem::replace(&mut self.pg, d.sim.pg.clone());
        self.shock.clone_from(&d.sim.shock);
        let hand = self.held;
        let fresh: Set<u64> = self.stream.src.iter().filter(|(_, e)| self.pristine(**e) && !self.ents[**e].parts.iter().any(|i| Some(self.parts[*i].body) == hand)).map(|x| *x.0).collect();

        // ── 材料 ──
        let recast = self.pg.lib.mats.iter().zip(&old.lib.mats).any(|(a, b)| a != b);
        if recast || self.pg.lib.mats.len() != old.lib.mats.len() {
            self.pour();
            let all: Vec<usize> = (0..self.parts.len()).filter(|i| self.parts[*i].alive).collect();
            self.retune(&all, &old.lib);
        }

        // ── 地形 ──
        let (ta, tb) = (self.stream.terrain.clone(), d.sim.stream.terrain.clone());
        let land = !Arc::ptr_eq(&ta, &tb);
        out.land = land;
        let bent = if land { self.regrade(&ta, &tb, &fresh) } else { Set::default() };
        if recast || land {
            self.recast_naps(d, &old.lib, recast, &ta, &tb);
        }

        // ── 摆放和草木 ──
        let forms: Vec<bool> = self.stream.forms.iter().zip(&d.sim.stream.forms).map(|(a, b)| same_forms(a, b)).collect();
        let regrown = forms.len() != d.sim.stream.forms.len() || forms.iter().any(|f| !f);
        std::mem::swap(&mut self.stream.placed, &mut d.sim.stream.placed);
        std::mem::swap(&mut self.stream.dice, &mut d.sim.stream.dice);
        std::mem::swap(&mut self.stream.plan, &mut d.sim.stream.plan);
        std::mem::swap(&mut self.stream.built_up, &mut d.sim.stream.built_up);
        std::mem::swap(&mut self.stream.forms, &mut d.sim.stream.forms);
        let mut drop = self.replan(&d.sim.stream.placed, &bent, &fresh, &mut out);
        drop.extend(self.replant(&ta, &d.sim.stream.forms, &forms, &bent, &fresh));
        self.clear_out(&drop);
        self.set_out();
        if recast || land || regrown {
            // 到处都可能变，画面全部重来
            self.stream.uid = d.sim.stream.uid;
        }
        out
    }
    /// 液体的种类变了，地表和收着的记录都跟着重排
    fn pour(&mut self) {
        let lib = self.pg.clone();
        let from = self.field.refit(&lib.lib, &self.stream.terrain);
        for (_, v) in self.stream.patches.values_mut().flat_map(Arc::make_mut) {
            let old = v.split_off(7);
            v.extend(from.iter().map(|k| k.map_or(0.0, |k| old[k])));
        }
    }
    /// 材料的数值变了：大小、温度、烧掉多少都不变，轻重和结实程度按新的算
    fn retune(&mut self, ids: &[usize], old: &Matter) {
        let pg = self.pg.clone();
        let differ: Vec<bool> = old.mats.iter().zip(&pg.lib.mats).map(|(a, b)| a != b).collect();
        let hit = |p: &Part| differ[p.mat.0 as usize];
        let hard = |lib: &Matter, p: &Part, kg: f32| lib.get(p.mat).tough * kg.clamp(0.3, 40.0);
        let kg = |p: &Part| if p.mix.is_none() { p.mass * pg.lib.get(p.mat).density / old.get(p.mat).density.max(1e-3) } else { p.mass };
        // 连接的强度由两头里弱的和轻的决定，趁质量还没改先算好比例
        let grip = |lib: &Matter, a: &Part, b: &Part, x: f32, y: f32| lib.get(a.mat).tough.min(lib.get(b.mat).tough) * x.min(y).clamp(0.5, 30.0);
        let mut bonds: Vec<(usize, usize, f32)> = vec![];
        for i in ids {
            let a = &self.parts[*i];
            for (k, (j, _)) in a.bonds.iter().enumerate() {
                let b = &self.parts[*j];
                if hit(a) || hit(b) {
                    bonds.push((*i, k, grip(&pg.lib, a, b, kg(a), kg(b)) / grip(old, a, b, a.mass, b.mass).max(1e-3)));
                }
            }
        }
        bonds.into_iter().for_each(|(i, k, x)| self.parts[i].bonds[k].1 *= x);
        for i in ids.iter().copied() {
            let p = &self.parts[i];
            if !hit(p) {
                continue;
            }
            let (was, now) = (old.get(p.mat), pg.lib.get(p.mat));
            let x = kg(p) / p.mass.max(1e-6);
            let tough = hard(&pg.lib, p, p.mass * x) / hard(old, p, p.mass).max(1e-3);
            let body = p.body;
            let p = &mut self.parts[i];
            (p.mass, p.mass0, p.hp, p.hp0) = (p.mass * x, p.mass0 * x, p.hp * tough, p.hp0 * tough);
            if (was.density, was.friction, was.bounce, was.soft) != (now.density, now.friction, now.bounce, now.soft) {
                self.collider(i);
                if let Some(b) = self.phys.bodies.get_mut(body) {
                    b.wake_up(true);
                }
            }
        }
    }
    /// 换地形。返回眼前这一带有哪些区块变了
    fn regrade(&mut self, ta: &Arc<Terrain>, tb: &Arc<Terrain>, fresh: &Set<u64>) -> Set<Tid> {
        let bent: Set<Tid> = self.field.tiles().filter(|t| differs(&ta.tile(*t), &tb.tile(*t))).collect();
        // 新旧两片地形里装的液体可能不是同几种
        let mut order: Vec<Tid> = bent.iter().copied().collect();
        order.sort_unstable();
        // 每块动过哪里各算各的，几个核一起
        let field = &self.field;
        let patches: Vec<Patch> = together(|| order.par_iter().map(|t| field.patch(ta, *t)).collect());
        let pa = self.field.pools().to_vec();
        self.field.settle(&self.pg.lib, tb);
        let pb = self.field.pools().to_vec();
        self.stream.terrain = tb.clone();
        for (t, p) in &mut self.stream.patches {
            rebase(Arc::make_mut(p), (&ta.tile(*t), &pa), (&tb.tile(*t), &pb));
        }
        // 动过的东西随脚下的地一起升降；在水里的不动
        let own: Set<usize> = fresh.iter().map(|id| self.stream.src[id]).collect();
        let sea = self.sea;
        let floor = |s: &Sim, p: Vec3| if sea { s.field.ground(p.x, p.z).max(0.0) } else { s.field.ground(p.x, p.z) };
        let mut ride: Vec<(RigidBodyHandle, Vec3, f32)> = self
            .body_parts()
            .filter(|(h, ps)| Some(**h) != self.held && ps.first().is_some_and(|i| !own.contains(&self.parts[*i].ent)))
            .filter_map(|(h, _)| {
                let p = self.phys.bodies.get(*h)?.center_of_mass();
                let dry = self.field.level(p.x, p.z).is_none();
                (dry && bent.contains(&tile_of(p.x, p.z))).then(|| (*h, p, floor(self, p)))
            })
            .collect();
        ride.sort_by_key(|x| x.0.into_raw_parts());
        for (t, mut p) in order.into_iter().zip(patches) {
            rebase(&mut p, (&ta.tile(t), &pa), (&tb.tile(t), &pb));
            self.field.load(tb, t, Some(&p));
            self.stream.dug.insert(t);
            self.stream.thaw.insert(t);
            for i in self.field.cells(t).collect::<Vec<_>>() {
                let g = self.field.global(i);
                if self.field.holds(i) {
                    self.stream.iced.insert(g);
                } else if !self.stream.iced.is_empty() {
                    self.stream.iced.remove(&g);
                }
            }
        }
        for (h, p, y) in ride {
            let up = floor(self, p) - y;
            if up.abs() > 0.005 {
                let b = &mut self.phys.bodies[h];
                let to = b.translation() + Vec3::Y * up;
                b.set_translation(to, true);
            }
        }
        self.ride_softs(0, |p| if bent.contains(&tile_of(p.x, p.z)) { rise(ta, tb, p) } else { 0.0 });
        self.resurface();
        self.freeze_over();
        if self.field.bound != tb.bound() {
            self.field.bound = tb.bound();
            self.fence();
        }
        self.field.id += 1;
        let now = self.settled();
        self.nav.reset(self.field.at, now);
        bent
    }
    /// 收起来的东西也换上新的数值、新的高度。借草稿的场地打开，改完再收好
    fn recast_naps(&mut self, d: &mut Draft, old: &Matter, recast: bool, ta: &Terrain, tb: &Terrain) {
        let far = &mut d.sim;
        let mut list: Vec<(&Tid, &mut Vec<Nap>)> = self.stream.asleep.iter_mut().collect();
        list.sort_by_key(|x| *x.0);
        for (t, naps) in list {
            let bent = differs(&ta.tile(*t), &tb.tile(*t));
            for n in naps.iter_mut().filter(|_| recast || bent) {
                let up = |p| rise(ta, tb, p);
                let new = far.recast(std::mem::take(&mut n.blob), old, bent.then_some(&up));
                (n.ghosts, n.blob) = (new.0.ghosts, new.0.blob);
            }
        }
    }
    /// 在草稿的场地上打开收着的一组，换上新的数值，要挪高就挪，再收好。返回收好的和有多重
    fn recast(&mut self, blob: Vec<u8>, old: &Matter, up: Option<&dyn Fn(Vec3) -> f32>) -> (Nap, f32) {
        let first = self.soft_id;
        let ids = store::thaw(self, blob);
        self.retune(&ids, old);
        let mut hs: Vec<RigidBodyHandle> = ids.iter().map(|i| self.parts[*i].body).collect();
        hs.sort_by_key(|h| h.into_raw_parts());
        hs.dedup();
        if let Some(up) = up {
            for h in &hs {
                let b = &mut self.phys.bodies[*h];
                let to = b.translation() + Vec3::Y * up(b.center_of_mass());
                b.set_translation(to, false);
            }
            self.ride_softs(first, up);
        }
        // 没拴着部件的绳和布是单独收着的
        let loose = self.softs.iter().position(|s| s.id >= first).filter(|_| ids.is_empty());
        let new = self.nap(&ids, loose);
        let kg = ids.iter().map(|i| self.parts[*i].mass).sum();
        self.vanish(&hs);
        self.softs.retain(|s| s.id < first);
        (new, kg)
    }
    /// 对照新旧摆放，返回要先拿走的物体
    fn replan(&mut self, was: &[(u64, Placement)], bent: &Set<Tid>, fresh: &Set<u64>, out: &mut Change) -> Vec<usize> {
        let mut drop = vec![];
        let new: Map<u64, usize> = self.stream.placed.iter().enumerate().map(|(k, p)| (p.0, k)).collect();
        let old: Set<u64> = was.iter().map(|p| p.0).collect();
        let mut extra: Vec<(u64, String)> = self.stream.placed.iter().filter(|p| !old.contains(&p.0)).map(|p| (p.0, p.1.asset.clone())).collect();
        out.added = extra.len();
        for (id, p) in was {
            let used = self.stream.gone.contains(id) || self.stream.src.contains_key(id) && !fresh.contains(id);
            let at = tile_of(p.pos[0], p.pos[1]);
            match new.get(id).map(|k| &self.stream.placed[*k].1) {
                Some(n) => {
                    let same = n.yaw == p.yaw && n.built.alike(&p.built);
                    if !same {
                        *(if used { &mut out.kept } else { &mut out.changed }) += 1;
                        self.stream.mark(at);
                    }
                    if (!same || scorch::nine(at).any(|t| bent.contains(&t))) && fresh.contains(id) {
                        drop.push(self.stream.src[id]);
                    }
                }
                None => {
                    self.stream.mark(at);
                    // 同一种东西少了一件又多了一件，当作挪了地方：动过的就不再摆出第二件
                    let to = extra.iter().position(|x| x.1 == p.asset).map(|k| extra.remove(k).0);
                    if to.is_some() {
                        out.added -= 1;
                    }
                    if used {
                        out.kept += 1;
                        self.stream.gone.extend([*id].into_iter().chain(to));
                        if let Some(e) = self.stream.src.remove(id) {
                            self.ents[e].src = None;
                        }
                    } else {
                        *(if to.is_some() { &mut out.changed } else { &mut out.removed }) += 1;
                        drop.extend(self.stream.src.get(id));
                    }
                }
            }
        }
        let fresh_at: Vec<Tid> = self.stream.placed.iter().filter(|p| !old.contains(&p.0)).map(|p| tile_of(p.1.pos[0], p.1.pos[1])).collect();
        fresh_at.into_iter().for_each(|t| self.stream.mark(t));
        drop
    }
    /// 草木按位置认：还长在原处的接着用，不再长的拿走。返回要拿走的物体
    fn replant(&mut self, ta: &Arc<Terrain>, was: &[(String, Vec<Form>)], same: &[bool], bent: &Set<Tid>, fresh: &Set<u64>) -> Vec<usize> {
        let tb = self.stream.terrain.clone();
        let land = !Arc::ptr_eq(ta, &tb);
        let name = |f: &[(String, Vec<Form>)], k: u8| f.get(k as usize).map(|f| f.0.clone());
        // 原来的编号对应现在的哪个，是不是还长一样的东西
        let find = |s: &Stream, id: u64, home: Tid| -> Option<(u64, bool)> {
            let p = ta.plants(home).get((id & 0xff) as usize)?;
            let (k, q) = tb.plants(home).iter().enumerate().find(|(_, q)| (q.at.x, q.at.z) == (p.at.x, p.at.z))?;
            let kind = name(was, p.kind) == name(&s.forms, q.kind) && (p.form, p.yaw) == (q.form, q.yaw);
            let ok = kind && (p.kind != q.kind || same.get(p.kind as usize) == Some(&true)) && !bent.contains(&home);
            Some((plant_id(home, k), ok && !s.crowded(home, q)))
        };
        if land {
            let gone: Vec<u64> = self.stream.gone.iter().copied().filter(|id| id >> 63 == 1).collect();
            let to: Vec<u64> = gone.iter().filter_map(|id| find(&self.stream, *id, self.home(*id))).map(|x| x.0).collect();
            self.stream.gone.retain(|id| id >> 63 == 0);
            self.stream.gone.extend(to);
        }
        let mut list: Vec<(u64, usize)> = self.stream.src.iter().map(|x| (*x.0, *x.1)).filter(|x| x.0 >> 63 == 1).collect();
        list.sort_unstable();
        let mut out = vec![];
        let mut keep = vec![];
        for (id, e) in list {
            let to = find(&self.stream, id, self.home(id));
            match to {
                Some((n, true)) => {
                    self.stream.src.remove(&id);
                    self.ents[e].src = Some(n);
                    keep.push((n, e));
                }
                _ if fresh.contains(&id) => out.push(e),
                _ => {
                    self.stream.src.remove(&id);
                    self.ents[e].src = None;
                    self.stream.gone.extend(to.map(|x| x.0));
                }
            }
        }
        // 编号可能互相换了，先全部拿掉再放回去；等着拿走的那几件的旧编号由它们自己带走
        for e in &out {
            if let Some(id) = self.ents[*e].src.take() {
                self.stream.src.remove(&id);
            }
        }
        self.stream.src.extend(keep);
        out
    }
    /// 拿走这些物体，压在上面的东西会自己落下来
    fn clear_out(&mut self, list: &[usize]) {
        let mut hs = vec![];
        let mut room = vec![];
        for e in list {
            let ids = &self.ents[*e].parts;
            hs.extend(ids.iter().map(|i| self.parts[*i].body));
            let all = ids.iter().map(|i| self.part_aabb(*i));
            room.extend(all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))));
            if let Some(id) = self.ents[*e].src.take() {
                self.stream.src.remove(&id);
            }
        }
        hs.sort_by_key(|h| h.into_raw_parts());
        hs.dedup();
        self.vanish(&hs);
        // 只搭在地上的绳和布没有拴着部件，不会跟着走
        self.softs.retain(|s| !s.ent.is_some_and(|e| list.contains(&e)));
        for (a, b) in room {
            self.wake_box(a - Vec3::splat(0.1), b + Vec3::splat(0.1));
            let t = self.settled();
            self.nav.touch(a, b, t);
        }
    }
    /// 眼前缺的都摆出来：脚边的立刻放，远一点的排队，一步一块，排到之前照样画着
    fn set_out(&mut self) {
        let s = &self.stream;
        let new = |id: &u64| !s.gone.contains(id) && !s.src.contains_key(id);
        let mut put: Vec<usize> = s.live.iter().filter(|t| !s.queue.contains(&(**t, false))).filter_map(|t| s.plan.get(t)).flatten().copied().filter(|k| new(&s.placed[*k].0)).collect();
        put.sort_unstable();
        let mut grow: Vec<Tid> = s.green.iter().copied().filter(|t| s.terrain.plants(*t).iter().enumerate().any(|(k, p)| new(&plant_id(*t, k)) && !s.crowded(*t, p))).collect();
        grow.sort_unstable();
        let c = tile_of(self.focus.x, self.focus.z);
        // 附近有留着没换的东西就不能等：它可能正搁在桌上、靠着墙，等一会儿就掉下来了
        let loose = self.parts.iter().enumerate().filter(|(i, p)| p.alive && self.ents[p.ent].src.is_none() && !self.is_fixed(*i));
        let busy: Set<Tid> = loose.map(|(i, _)| self.pos(i)).flat_map(|p| scorch::nine(tile_of(p.x, p.z))).collect();
        // 只换几件花不了多久，不用排队
        let few = put.len() <= 40;
        for k in put {
            let p = self.stream.placed[k].1.pos;
            let t = tile_of(p[0], p[1]);
            if few || ring(t, c) <= 1 || busy.contains(&t) {
                self.reset(k);
            } else if self.stream.mend.insert(t) {
                self.stream.queue.push((t, false));
                self.stream.mark(t);
            }
        }
        for t in grow {
            self.stream.green.remove(&t);
            if ring(t, c) <= 1 {
                self.wake_tile(t, true);
            } else {
                self.stream.queue.push((t, true));
            }
        }
        self.rebuild();
    }

    /// 换了内容以后重新摆出一件
    pub(super) fn reset(&mut self, k: usize) {
        let e = self.raise(k);
        self.unbury(e);
        for i in self.ents[e].parts.clone() {
            let (a, b) = self.part_aabb(i);
            let t = self.settled();
            self.nav.touch(a, b, t);
        }
    }
    /// 新地面在屋里拱起来时，床这类散放的东西抬到地面上。陷在土里会被猛地弹出去，把房子撞塌
    fn unbury(&mut self, e: usize) {
        let mut up: Map<RigidBodyHandle, f32> = Map::default();
        for i in self.ents[e].parts.iter().copied().filter(|i| !self.is_fixed(*i)) {
            let (a, b) = self.part_aabb(i);
            let mid = (a + b) * 0.5;
            let top = [(a.x, a.z), (a.x, b.z), (b.x, a.z), (b.x, b.z), (mid.x, mid.z)].map(|p| self.field.ground(p.0, p.1)).into_iter().fold(f32::MIN, f32::max);
            let u = up.entry(self.parts[i].body).or_default();
            *u = u.max(top - a.y);
        }
        for (h, u) in up.into_iter().filter(|x| x.1 > 0.15) {
            let b = &mut self.phys.bodies[h];
            b.set_translation(b.translation() + Vec3::Y * u, true);
        }
    }

    // ───────────── 给人让地方 ─────────────
    /// 站在这里（at 是身体中心）的人是不是和东西挤在一起。逐件看，不等碰撞查询跟上
    pub fn squeezed(&self, at: Vec3) -> bool {
        let body = Capsule::new_y(0.5, 0.24);
        let (lo, hi) = (at - vec3(0.24, 0.74, 0.24), at + vec3(0.24, 0.74, 0.24));
        (0..self.parts.len()).any(|i| {
            let p = &self.parts[i];
            if !p.alive || Some(p.body) == self.held {
                return false;
            }
            let Some(c) = p.col.and_then(|c| self.phys.colliders.get(c)) else { return false };
            let (a, b) = self.part_aabb(i);
            c.collision_groups().memberships.bits() & G_SOLID != 0
                && a.cmple(hi).all()
                && lo.cmple(b).all()
                && rapier3d::parry::query::intersection_test(&Pose::from_translation(at), &body, &self.pose(i), c.shape()).is_ok_and(|x| x.intersecting)
        })
    }
    /// 离这里最近、站得下人的地方，返回脚底
    pub fn aside(&mut self, at: Vec3) -> Vec3 {
        let here = vec2(at.x, at.z);
        let mut spots = self.field.around(here, 9.0);
        spots.sort_by(|a, b| self.field.pos(*a).distance(here).total_cmp(&self.field.pos(*b).distance(here)));
        for c in spots {
            let q = self.field.pos(c);
            if let Some(y) = self.stand(c).filter(|y| !self.squeezed(vec3(q.x, y + 0.9, q.y))) {
                return vec3(q.x, y, q.y);
            }
        }
        // 四面都堵着，就站到上面去
        let up = (0..80).map(|k| at + Vec3::Y * (k as f32 * 0.25)).find(|p| !self.squeezed(*p)).unwrap_or(at);
        up - Vec3::Y * 0.9
    }
}
