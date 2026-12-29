//! 世界存取：读和写共用同一份描述，避免两边对不上。
//! 只记和原样不同的部分：动过的物体（和分区加载收起来的是同一种格式）、变过的地表。
//! 游戏在同一个 Bin 里接着写自己的数据。
use std::collections::HashMap;
use std::sync::Arc;

use rapier3d::prelude::*;

use crate::base::math::*;
use crate::base::table::*;
use crate::content::geom::{Hull, Shape as Geo};
use crate::content::lang::{JointKind, Program};
use crate::content::matter::{MatId, Phase};
use crate::world::field::*;
use crate::world::lump::Lump;
use crate::world::sim::*;
use crate::world::soft::{Pin, Soft};
use crate::world::stream::{Ghost, Nap};
use crate::world::terrain::{Terrain, Tid};
use crate::world::weather::Sky;

/// 后面才写的一段
type Later = Box<dyn FnOnce() -> Vec<u8> + Send>;

pub struct Bin {
    pub write: bool,
    pub d: Vec<u8>,
    at: usize,
    /// 读到了不合理的内容
    pub bad: bool,
    /// 读的是 0.5 以前的存档：没有记房子塌到了哪一步
    pub unfallen: bool,
    /// 读的是 0.12 以前的存档：变过的地表每格把所有数都写全了
    pub wordy: bool,
    /// 收着的东西和变过的地表先不写成字节，留到 `finish`：东西多了要好几十毫秒，可以拿到后台去做
    lazy: bool,
    /// 留到后面写的那一段，和它该插在哪
    later: Option<(usize, Later)>,
    /// 文件里的每种液体，对应现在的第几种。后来添的液体，旧存档里没有
    pools: Vec<usize>,
    /// 收着的东西要不要换材料编号
    turn: Option<Box<Relabel>>,
}
impl Bin {
    pub fn writer() -> Bin {
        Bin { write: true, d: vec![], at: 0, bad: false, unfallen: false, wordy: false, lazy: false, later: None, pools: vec![], turn: None }
    }
    /// 要用的东西当场抄下来，费时间的留到 `finish`，可以换一个线程做
    pub fn draft() -> Bin {
        Bin { lazy: true, ..Bin::writer() }
    }
    /// 把留下的那一段补上，返回全部内容
    pub fn finish(self) -> Vec<u8> {
        let mut d = self.d;
        if let Some((at, f)) = self.later {
            let tail = d.split_off(at);
            d.extend(f());
            d.extend(tail);
        }
        d
    }
    pub fn reader(d: Vec<u8>) -> Bin {
        Bin { write: false, d, ..Bin::writer() }
    }
    pub fn raw(&mut self, b: &mut [u8]) {
        if self.write {
            self.d.extend_from_slice(b);
        } else if self.at + b.len() <= self.d.len() {
            b.copy_from_slice(&self.d[self.at..self.at + b.len()]);
            self.at += b.len();
        } else {
            self.bad = true;
            b.fill(0);
        }
    }
    pub fn u(&mut self, x: &mut u32) {
        let mut b = x.to_le_bytes();
        self.raw(&mut b);
        *x = u32::from_le_bytes(b);
    }
    pub fn f(&mut self, x: &mut f32) {
        let mut b = x.to_le_bytes();
        self.raw(&mut b);
        *x = f32::from_le_bytes(b);
    }
    pub fn d(&mut self, x: &mut f64) {
        let mut b = x.to_le_bytes();
        self.raw(&mut b);
        *x = f64::from_le_bytes(b);
        if !x.is_finite() {
            (*x, self.bad) = (0.0, true);
        }
    }
    pub fn n(&mut self, x: &mut usize) {
        let mut u = *x as u32;
        self.u(&mut u);
        *x = u as usize;
    }
    pub fn b(&mut self, x: &mut bool) {
        let mut u = [*x as u8];
        self.raw(&mut u);
        *x = u[0] != 0;
    }
    pub fn v3(&mut self, v: &mut Vec3) {
        self.f(&mut v.x);
        self.f(&mut v.y);
        self.f(&mut v.z);
    }
    pub fn pose(&mut self, p: &mut Pose) {
        self.v3(&mut p.translation);
        let mut q = p.rotation.to_array();
        q.iter_mut().for_each(|x| self.f(x));
        p.rotation = Quat::from_array(q).normalize();
        if !p.rotation.is_finite() {
            p.rotation = Quat::IDENTITY;
        }
    }
    pub fn s(&mut self, s: &mut String) {
        let mut b = std::mem::take(s).into_bytes();
        let n = self.len(b.len());
        b.resize(n, 0);
        self.raw(&mut b);
        *s = String::from_utf8(b).unwrap_or_default();
    }
    /// 列表长度；读到离谱的数说明文件坏了
    pub fn len(&mut self, n: usize) -> usize {
        let mut n = n;
        self.n(&mut n);
        if !self.write && n > self.d.len() {
            self.bad = true;
            return 0;
        }
        n
    }
    /// 后面还有没有内容
    pub fn more(&self) -> bool {
        !self.bad && self.at < self.d.len()
    }
    pub fn strs(&mut self, v: &mut Vec<String>) {
        let n = self.len(v.len());
        v.resize(n, String::new());
        v.iter_mut().for_each(|s| self.s(s));
    }
}

/// 一个多面体的点和面
fn faceted(b: &mut Bin, h: &mut Hull) {
    let n = b.len(h.verts.len());
    h.verts.resize(n, Vec3::ZERO);
    h.verts.iter_mut().for_each(|v| b.v3(v));
    let n = b.len(h.faces.len());
    h.faces.resize(n, vec![]);
    for f in &mut h.faces {
        let n = b.len(f.len());
        f.resize(n, 0);
        for x in f {
            let mut u = *x as u32;
            b.u(&mut u);
            *x = u as u16;
        }
    }
}
/// 材料表：文件里的编号对应现在的哪种材料。按名字对应，内容改过也能读
pub struct Names(Vec<MatId>);
/// 存档里有这一局现做的混合物，先照名字做出来，s 的材料表会变长
pub fn names(b: &mut Bin, s: &mut Sim) -> Names {
    let mut names: Vec<String> = s.pg.lib.mats.iter().map(|m| m.name.clone()).collect();
    b.strs(&mut names);
    if !b.write {
        s.learn(names.iter().map(|n| n.as_str()));
    }
    let pg = &s.pg;
    let map: Vec<MatId> = names.iter().map(|n| pg.lib.find(n).unwrap_or(MatId(0))).collect();
    let wet: Vec<MatId> = (0..pg.lib.mats.len() as u16).map(MatId).filter(|m| pg.lib.get(*m).phase == Phase::Liquid).collect();
    b.pools = map.iter().filter_map(|m| wet.iter().position(|w| w == m)).collect();
    Names(map)
}
impl Names {
    /// 编号和现在的材料表一致（可以在后面添新材料）
    pub fn same(&self) -> bool {
        self.0.iter().enumerate().all(|(i, m)| m.0 as usize == i)
    }
}
/// 存档之后材料表里插进了新的，收着的东西里写的还是旧编号：借一块空场地打开，按名字换成现在的编号再收好
pub struct Relabel {
    map: Names,
    bench: Sim,
}
impl Bin {
    /// 从这里往后读到的收着的东西，都按 map 换编号
    pub fn relabel(&mut self, map: Names, pg: &Arc<Program>) {
        if !self.write && !map.same() {
            self.turn = Some(Box::new(Relabel { map, bench: Sim::empty(pg.clone()) }));
        }
    }
    pub(super) fn turn_mat(&mut self, m: &mut MatId) {
        if let Some(r) = &self.turn {
            match r.map.0.get(m.0 as usize) {
                Some(new) => *m = *new,
                None => self.bad = true,
            }
        }
    }
    pub(super) fn turn_blob(&mut self, blob: &mut Vec<u8>) {
        let Some(Relabel { map, bench: s }) = self.turn.as_deref_mut() else { return };
        let mut b = Bin::reader(std::mem::take(blob));
        let ids = group(&mut b, s, &[], None, map);
        if b.bad {
            self.bad = true;
            return;
        }
        let loose = (ids.is_empty() && !s.softs.is_empty()).then_some(0);
        *blob = freeze(s, &ids, loose);
        let hs: Vec<RigidBodyHandle> = ids.iter().map(|i| s.parts[*i].body).collect();
        s.vanish(&hs);
        s.softs.clear();
    }
}
fn mat(b: &mut Bin, m: &mut MatId, map: &Names) {
    let mut i = m.0 as usize;
    b.n(&mut i);
    if !b.write {
        *m = map.0.get(i).copied().unwrap_or_else(|| {
            b.bad = true;
            MatId(0)
        });
    }
}
/// 收起来的物体在内存里用现在的材料编号
fn plain(pg: &Program) -> Names {
    Names((0..pg.lib.mats.len() as u16).map(MatId).collect())
}
/// 把一组部件写成字节，loose 是要一起收的一根没拴着部件的绳子
pub(crate) fn freeze(s: &mut Sim, ids: &[usize], loose: Option<usize>) -> Vec<u8> {
    let mut b = Bin::writer();
    let map = plain(&s.pg);
    group(&mut b, s, ids, loose, &map);
    b.d
}
/// 把收起来的部件放回世界，返回它们的编号
pub(crate) fn thaw(s: &mut Sim, blob: Vec<u8>) -> Vec<usize> {
    let map = plain(&s.pg);
    let mut b = Bin::reader(blob);
    group(&mut b, s, &[], None, &map)
}

fn group(b: &mut Bin, s: &mut Sim, ids: &[usize], loose: Option<usize>, map: &Names) -> Vec<usize> {
    // 部件属于哪些物体
    let mut ents: Vec<usize> = vec![];
    for i in ids {
        if !ents.contains(&s.parts[*i].ent) {
            ents.push(s.parts[*i].ent);
        }
    }
    let ne = b.len(ents.len());
    for k in 0..ne {
        let (mut name, mut title) = ents.get(k).map_or(Default::default(), |e| (s.ents[*e].name.clone(), s.ents[*e].title.clone()));
        b.s(&mut name);
        b.s(&mut title);
        if !b.write {
            ents.push(s.enlist(Ent { name, title, ..Default::default() }));
        }
    }
    let made = shapes(b, s, ids, &ents, map);
    // 0.9 以前收起来的没有这一段
    if b.write || b.more() {
        softs(b, s, if b.write { ids } else { &made }, loose, map);
    }
    // 0.20.2 以前收起来的没有这一段
    if b.write || b.more() {
        poles(b, s, if b.write { ids } else { &made });
    }
    if b.write || b.more() {
        s.keep_sizes(b, if b.write { ids } else { &made });
    }
    made
}
/// 线圈绕了几圈、磁性丢了几成。多半都没有，只记有的。磁铁的碎块当不了线圈，圈数那一格写成负的，记磁极朝哪根轴
fn poles(b: &mut Bin, s: &mut Sim, ids: &[usize]) {
    let mut list: Vec<(usize, f32, f32)> = vec![];
    if b.write {
        let some = ids.iter().enumerate().map(|(k, i)| (k, if s.parts[*i].grain > 0 { -(s.parts[*i].grain as f32) } else { s.parts[*i].turns }, s.parts[*i].faded));
        list.extend(some.filter(|x| x.1 != 0.0 || x.2 != 0.0));
    }
    let n = b.len(list.len());
    list.resize(n, (0, 0.0, 0.0));
    for (k, turns, faded) in &mut list {
        b.n(k);
        b.f(turns);
        b.f(faded);
        if b.write {
            continue;
        }
        match ids.get(*k).filter(|_| turns.is_finite() && faded.is_finite()) {
            Some(i) => {
                let p = &mut s.parts[*i];
                (p.turns, p.faded, p.grain) = (turns.max(0.0), faded.clamp(0.0, 1.0), (-*turns).clamp(0.0, 3.0) as u8);
            }
            None => b.bad = true,
        }
    }
}
/// 拴着这些部件的绳和布。loose 是没拴着任何部件、单独收起来的那一样
fn softs(b: &mut Bin, s: &mut Sim, ids: &[usize], loose: Option<usize>, map: &Names) {
    let list: Vec<Soft> = if b.write { s.softs_on(ids).into_iter().chain(loose).map(|k| s.softs[k].clone()).collect() } else { vec![] };
    let n = b.len(list.len());
    for k in 0..n {
        let mut x = list.get(k).cloned().unwrap_or_default();
        mat(b, &mut x.mat, map);
        let mut has = x.color.is_some();
        b.b(&mut has);
        let mut c = Vec3::from_array(x.color.unwrap_or_default());
        b.v3(&mut c);
        x.color = has.then_some(c.to_array());
        b.n(&mut x.w);
        for f in [&mut x.r, &mut x.du, &mut x.dv] {
            b.f(f);
        }
        let m = b.len(x.pts.len());
        x.pts.resize(m, Vec3::ZERO);
        x.pts.iter_mut().for_each(|p| b.v3(p));
        for v in [&mut x.t, &mut x.wet, &mut x.char] {
            v.resize(m, 0.0);
            v.iter_mut().for_each(|f| b.f(f));
        }
        x.lit.resize(m, false);
        x.lit.iter_mut().for_each(|f| b.b(f));
        let g = b.len(x.gaps.len());
        x.gaps.resize(g, 0.0);
        x.gaps.iter_mut().for_each(|f| b.f(f));
        let g = b.len(x.gone.len());
        x.gone.resize(g, false);
        x.gone.iter_mut().for_each(|f| b.b(f));
        // 拴在别处的一头存成地上的钉子会把东西拽住，不如松开
        let mut pins: Vec<(usize, usize, Vec3)> = x.pins.iter().filter_map(|p| {
            let i = match p.part {
                None => 0,
                Some(i) => 1 + ids.iter().position(|q| *q == i)?,
            };
            Some((p.k, i, p.at))
        }).collect();
        let g = b.len(pins.len());
        pins.resize(g, (0, 0, Vec3::ZERO));
        for p in &mut pins {
            b.n(&mut p.0);
            b.n(&mut p.1);
            b.v3(&mut p.2);
        }
        if b.write {
            continue;
        }
        let ok = x.w > 0 && m >= 2 * x.w && m % x.w == 0 && x.gone.len() == (x.w - 1) * (m / x.w - 1) && x.gaps.len() == if x.w == 1 { m - 1 } else { 0 } && x.gaps.iter().all(|g| *g > 1e-4) && x.dv > 1e-3 && x.pts.iter().all(|p| p.is_finite());
        if b.bad || !ok || pins.iter().any(|p| p.0 >= m || p.1 > ids.len()) {
            b.bad = true;
            return;
        }
        x.pins = pins.into_iter().map(|(k, i, at)| Pin { k, part: i.checked_sub(1).map(|i| ids[i]), at, hand: None }).collect();
        x.revive();
        s.add_soft(x);
    }
}

fn shapes(b: &mut Bin, s: &mut Sim, ids: &[usize], ents: &[usize], map: &Names) -> Vec<usize> {
    let mut ids = ids.to_vec();
    let np = b.len(ids.len());
    let new: HashMap<usize, usize> = ids.iter().enumerate().map(|(k, i)| (*i, k)).collect();
    let mut made: Vec<usize> = vec![];
    let mut hs: Vec<RigidBodyHandle> = vec![];
    if b.write {
        for i in &ids {
            if !hs.contains(&s.parts[*i].body) {
                hs.push(s.parts[*i].body);
            }
        }
    }
    let hid: HashMap<RigidBodyHandle, usize> = hs.iter().enumerate().map(|(k, h)| (*h, k)).collect();
    let nb = b.len(hs.len());
    for k in 0..nb {
        let (mut pose, mut v, mut w, mut fixed) = (Pose::IDENTITY, Vec3::ZERO, Vec3::ZERO, false);
        if b.write {
            let r = &s.phys.bodies[hs[k]];
            (pose, v, w, fixed) = (*r.position(), r.linvel(), r.angvel(), r.is_fixed());
        }
        b.pose(&mut pose);
        b.v3(&mut v);
        b.v3(&mut w);
        b.b(&mut fixed);
        if !b.write && !b.bad {
            let h = s.new_body(pose, fixed);
            s.phys.bodies[h].set_linvel(v, false);
            s.phys.bodies[h].set_angvel(w, false);
            hs.push(h);
        }
    }
    if !b.write {
        ids = (0..np).collect();
    }
    let blank = |body, geo, mat| Part {
        alive: true, ent: 0, body, col: None, geo, size: Vec3::ONE, local: Pose::IDENTITY, mat, mass: 1.0, mass0: 1.0,
        vol: 1.0, area: 1.0, scale: 1.0, t: 18.0, wet: 0.0, burning: false, char: 0.0, hp: 1.0, hp0: 1.0, bonds: vec![],
        anchor: false, mix: None, battery: false, lamp: false, power: 0.0, color: None, seed: 0.0, level: 0, age: 0.0, float: 0.0, lump: None,
        turns: 0.0, faded: 0.0, grain: 0,
    };
    for i in ids {
        if b.bad {
            return made;
        }
        let mut bi = if b.write { hid[&s.parts[i].body] } else { 0 };
        b.n(&mut bi);
        // 形状
        let mut kind = 0;
        let mut taper = 1.0;
        let mut hull = Hull::default();
        let mut lump = Lump::default();
        if let Some(l) = s.parts.get(i).filter(|_| b.write).and_then(|p| p.lump.as_ref()) {
            (kind, lump) = (4, (**l).clone());
        } else if b.write {
            match &s.parts[i].geo {
                Geo::Box => {}
                Geo::Cyl(t) => (kind, taper) = (1, *t),
                Geo::Sph => kind = 2,
                Geo::Hull(h) => (kind, hull) = (if h.cells.is_empty() { 3 } else { 5 }, (**h).clone()),
            }
        }
        b.n(&mut kind);
        b.f(&mut taper);
        if kind == 3 || kind == 5 {
            faceted(b, &mut hull);
        }
        // 挖过的：另有法线和拼成它的凸块
        if kind == 5 {
            let n = b.len(hull.smooth.len());
            hull.smooth.resize(n, Vec3::ZERO);
            hull.smooth.iter_mut().for_each(|v| b.v3(v));
            let n = b.len(hull.cells.len());
            hull.cells.resize(n, Hull::default());
            hull.cells.iter_mut().for_each(|c| faceted(b, c));
            if !b.write && !hull.smooth.is_empty() && hull.smooth.len() != hull.verts.len() {
                b.bad = true;
                return made;
            }
        }
        if kind == 4 {
            lump.n.iter_mut().for_each(|n| b.n(n));
            b.v3(&mut lump.cell);
            b.v3(&mut lump.org);
            b.f(&mut lump.trim);
            let n = b.len(lump.n.iter().fold(1, |a, n| a.saturating_mul(*n)));
            lump.fill.resize(n, 0.0);
            for f in &mut lump.fill {
                let mut u = [(*f * 255.0).round() as u8];
                b.raw(&mut u);
                *f = u[0] as f32 / 255.0;
            }
            hull = lump.skin();
        }
        if !b.write {
            let geo = match kind {
                0 => Geo::Box,
                1 => Geo::Cyl(taper),
                2 => Geo::Sph,
                5 => Geo::Hull(crate::content::carve::share(hull)),
                _ => Geo::Hull(Arc::new(hull)),
            };
            let Some(h) = hs.get(bi) else {
                b.bad = true;
                return made;
            };
            made.push(s.slot(blank(*h, geo, MatId(0))));
        }
        let i = if b.write { i } else { made[i] };
        let p = &mut s.parts[i];
        if !b.write && kind == 4 {
            p.lump = Some(Box::new(lump));
        }
        let mut e = ents.iter().position(|e| *e == p.ent).unwrap_or(0);
        b.n(&mut e);
        if !b.write {
            p.ent = ents.get(e).copied().unwrap_or(0);
        }
        b.v3(&mut p.size);
        b.pose(&mut p.local);
        mat(b, &mut p.mat, map);
        for x in [&mut p.mass, &mut p.mass0, &mut p.vol, &mut p.area, &mut p.scale, &mut p.t, &mut p.wet, &mut p.char, &mut p.hp, &mut p.hp0, &mut p.seed] {
            b.f(x);
        }
        for x in [&mut p.burning, &mut p.anchor, &mut p.battery, &mut p.lamp] {
            b.b(x);
        }
        let mut lv = p.level as u32;
        b.u(&mut lv);
        p.level = lv as u8;
        let mut has = p.color.is_some();
        b.b(&mut has);
        if has {
            let mut c = Vec3::from_array(p.color.unwrap_or([0.0; 3]));
            b.v3(&mut c);
            p.color = Some(c.to_array());
        }
        // 0 不是容器，1 是，2 是容器、后面还写着憋的是哪几种气和开着的口子
        let mut has = [p.mix.as_ref().map_or(0, |m| if m.gases.is_empty() && m.vents.is_empty() { 1u8 } else { 2 })];
        b.raw(&mut has);
        if has[0] != 0 {
            let mut m = p.mix.clone().unwrap_or_default();
            let n = b.len(m.items.len());
            m.items.resize(n, (MatId(0), 0.0));
            for (k, kg) in &mut m.items {
                mat(b, k, map);
                b.f(kg);
            }
            b.b(&mut m.open);
            b.f(&mut m.r);
            b.f(&mut m.h);
            b.f(&mut m.gas);
            if has[0] == 2 {
                let n = b.len(m.gases.len());
                m.gases.resize(n, (MatId(0), 0.0));
                for (k, kg) in &mut m.gases {
                    mat(b, k, map);
                    b.f(kg);
                }
                let n = b.len(m.vents.len());
                m.vents.resize(n, Vent { at: Vec3::ZERO, aim: Vec3::Y, r: 0.0 });
                for v in &mut m.vents {
                    b.v3(&mut v.at);
                    b.v3(&mut v.aim);
                    b.f(&mut v.r);
                }
            }
            p.mix = Some(m);
        }
        let mut bonds: Vec<(usize, f32)> = p.bonds.iter().filter_map(|x| Some((*new.get(&x.0)?, x.1))).collect();
        let n = b.len(bonds.len());
        bonds.resize(n, (0, 0.0));
        for (j, k) in &mut bonds {
            b.n(j);
            b.f(k);
        }
        if !b.write {
            p.bonds = bonds.into_iter().filter(|x| x.0 < np).collect();
        }
    }
    // ── 铰链 ──
    let mut js: Vec<Joint> = vec![];
    if b.write {
        js = s.joints.iter().filter(|j| new.contains_key(&j.a) && new.contains_key(&j.b)).map(|j| j.copy()).collect();
        for j in &mut js {
            (j.a, j.b) = (new[&j.a], new[&j.b]);
        }
    }
    let n = b.len(js.len());
    if !b.write {
        js = (0..n).map(|_| Joint::blank()).collect();
    }
    for j in &mut js {
        b.n(&mut j.a);
        b.n(&mut j.b);
        for v in [&mut j.la, &mut j.lb, &mut j.xa, &mut j.xb] {
            b.v3(v);
        }
        let mut p = Pose::from_parts(Vec3::ZERO, j.ra);
        b.pose(&mut p);
        j.ra = p.rotation;
        let (mut axis, mut lim, mut hinge) = (Vec3::Y, Vec3::ZERO, false);
        let mut motor = false;
        if let JointKind::Hinge { axis: a, min, max, powered } = &j.kind {
            (axis, lim, hinge, motor) = (*a, vec3(*min, *max, powered.unwrap_or(0.0)), true, powered.is_some());
        }
        b.b(&mut hinge);
        b.b(&mut motor);
        b.v3(&mut axis);
        b.v3(&mut lim);
        j.kind = if hinge {
            JointKind::Hinge { axis, min: lim.x, max: lim.y, powered: motor.then_some(lim.z) }
        } else {
            JointKind::Ball
        };
    }
    if !b.write {
        // 编号换成部件表里实际的位置，再接回刚体
        for i in &made {
            s.parts[*i].bonds.iter_mut().for_each(|x| x.0 = made[x.0]);
        }
        for i in &made {
            let h = s.parts[*i].body;
            s.adopt(h, *i);
        }
        if js.iter().any(|j| j.a >= np || j.b >= np) {
            b.bad = true;
            return made;
        }
        for j in &mut js {
            (j.a, j.b) = (made[j.a], made[j.b]);
        }
        s.joints.extend(js);
        made.iter().for_each(|i| s.recall_gas(*i));
    }
    made
}
fn sky(b: &mut Bin, s: &mut Sim) {
    b.f(&mut s.hour);
    let mut sky = Sky::ALL.iter().position(|x| x.0 == s.sky.sky).unwrap();
    b.n(&mut sky);
    s.sky.sky = Sky::ALL[sky.min(3)].0;
    b.b(&mut s.sky.hold);
    b.f(&mut s.sky.next);
    b.f(&mut s.sky.cloud);
}
fn tid(b: &mut Bin, t: &mut Tid) {
    let (mut x, mut z) = (t.0 as u32, t.1 as u32);
    b.u(&mut x);
    b.u(&mut z);
    *t = (x as i32, z as i32);
}
pub(super) fn ghost(b: &mut Bin, g: &mut Ghost) {
    let mut p = Pose::from_parts(g.pos, g.rot);
    b.pose(&mut p);
    (g.pos, g.rot) = (p.translation, p.rotation);
    b.v3(&mut g.size);
    let mut c = Vec3::from_array(g.color);
    b.v3(&mut c);
    g.color = c.to_array();
    b.f(&mut g.taper);
    b.f(&mut g.char);
    b.u(&mut g.look);
    let mut k = [g.kind, g.soft as u8];
    b.raw(&mut k);
    (g.kind, g.soft) = (k[0].min(2), k[1] != 0);
}
/// 世界里所有和原样不同的东西。clock 为假时读的是没记时间的存档（第三阶段），当作刚刚离开
pub fn world(b: &mut Bin, s: &mut Sim, clock: bool) {
    s.settle_smears();
    sky(b, s);
    if clock {
        b.d(&mut s.time);
        let n = b.len(s.sky.spells.len());
        s.sky.spells.resize(n, Default::default());
        for r in &mut s.sky.spells {
            b.d(&mut r.0);
            b.d(&mut r.1);
            b.f(&mut r.2);
        }
    }
    b.f(&mut s.field.soak);
    b.f(&mut s.field.rain);
    let (gone, naps, patches) = if b.write { s.snapshot() } else { Default::default() };
    let mut gone: Vec<u64> = gone.into_iter().collect();
    gone.sort_unstable();
    let n = b.len(gone.len());
    gone.resize(n, 0);
    for g in &mut gone {
        let mut x = g.to_le_bytes();
        b.raw(&mut x);
        *g = u64::from_le_bytes(x);
    }
    if b.pools.is_empty() {
        b.pools = (0..s.field.liq.len()).collect();
    }
    let mut far = Far { naps, patches, terrain: s.terrain(), pools: s.field.pools().to_vec(), kinds: s.field.liq.len(), clock };
    if b.lazy {
        let pools = b.pools.clone();
        b.later = Some((b.d.len(), Box::new(move || {
            let mut b = Bin { pools, ..Bin::writer() };
            far.walk(&mut b);
            b.d
        })));
        return;
    }
    far.walk(b);
    if !b.write && !b.bad {
        s.restore(gone.into_iter().collect::<Set<_>>(), far.naps, far.patches);
    }
}
/// 收着的东西和变过的地表。自己带着要用的一切，写的时候不用再看世界
struct Far {
    naps: Vec<(Tid, Nap)>,
    patches: Vec<(Tid, f64, Arc<Patch>)>,
    terrain: Arc<Terrain>,
    /// 地形里原有的几种液体各是第几种
    pools: Vec<Option<usize>>,
    kinds: usize,
    clock: bool,
}
impl Far {
    fn walk(&mut self, b: &mut Bin) {
        let n = b.len(self.naps.len());
        self.naps.resize_with(n, || ((0, 0), Nap::default()));
        for (t, Nap { blob, ghosts, at, hot, fall }) in &mut self.naps {
            tid(b, t);
            if self.clock {
                b.d(at);
                b.b(hot);
            }
            if !b.unfallen {
                b.u(fall);
            }
            let n = b.len(blob.len());
            blob.resize(n, 0);
            b.raw(blob);
            b.turn_blob(blob);
            let n = b.len(ghosts.len());
            ghosts.resize(n, Ghost::default());
            ghosts.iter_mut().for_each(|g| ghost(b, g));
        }
        let n = b.len(self.patches.len());
        self.patches.resize_with(n, Default::default);
        for (t, at, p) in &mut self.patches {
            tid(b, t);
            if self.clock {
                b.d(at);
            }
            let n = b.len(p.len());
            if b.write {
                let base = self.terrain.tile(*t);
                for (k, v) in p.iter() {
                    pack_cell(b, *k, v, &Field::untouched(&base, *k as usize, &self.pools, self.kinds));
                }
                continue;
            }
            let mut cells = Vec::with_capacity(n.min(T * T));
            let base = (n > 0 && !b.wordy).then(|| self.terrain.tile(*t));
            for _ in 0..n {
                if b.bad {
                    return;
                }
                cells.push(match &base {
                    Some(base) => open_cell(b, |k| Field::untouched(base, k, &self.pools, self.kinds)),
                    None => wordy_cell(b, 7 + self.kinds),
                });
            }
            *p = Arc::new(cells);
        }
    }
}
/// 头一个字里除了格号，还记得下几层
const FIRST: usize = 22;
/// 一格地表：低 10 位是格号，往上每一位说后面有没有这一层，记不下的接着另起几个字。没写的那层和原样分毫不差。
/// 液体不到十六种的时候只有头一个字，和以前的存档一样
fn pack_cell(b: &mut Bin, k: u16, v: &[f32], base: &[f32]) {
    let slots: Vec<usize> = (0..7).chain(b.pools.iter().map(|l| 7 + l)).collect();
    let has: Vec<bool> = slots.iter().map(|i| v[*i].to_bits() != base[*i].to_bits()).collect();
    let bits = |x: &[bool]| x.iter().enumerate().fold(0, |w, (n, on)| w | (*on as u32) << n);
    let (first, rest) = has.split_at(has.len().min(FIRST));
    b.u(&mut (k as u32 | bits(first) << 10));
    rest.chunks(32).for_each(|x| b.u(&mut bits(x)));
    for (i, _) in slots.iter().zip(&has).filter(|x| *x.1) {
        b.f(&mut { v[*i] });
    }
}
fn open_cell(b: &mut Bin, base: impl Fn(usize) -> Vec<f32>) -> (u16, Vec<f32>) {
    let mut head = 0;
    b.u(&mut head);
    let k = head as usize & (T * T - 1);
    let mut v = base(k);
    let n = 7 + b.pools.len();
    let mut words = vec![(head >> 10, n.min(FIRST))];
    for at in (FIRST..n).step_by(32) {
        let mut w = 0;
        b.u(&mut w);
        words.push((w, (n - at).min(32)));
    }
    // 用不着的位上有东西，是坏了
    b.bad |= words.iter().any(|(w, n)| (*w as u64) >> n != 0);
    let has = words.into_iter().flat_map(|(w, n)| (0..n).map(move |i| w >> i & 1 == 1));
    for (n, _) in has.enumerate().filter(|x| x.1) {
        let i = if n < 7 { n } else { 7 + b.pools[n - 7] };
        b.f(&mut v[i]);
    }
    (k as u16, v)
}
fn wordy_cell(b: &mut Bin, wide: usize) -> (u16, Vec<f32>) {
    let mut c = [0; 2];
    b.raw(&mut c);
    let k = u16::from_le_bytes(c);
    b.bad |= k as usize >= T * T;
    let mut v = vec![0.0; wide];
    v[..7].iter_mut().for_each(|x| b.f(x));
    for n in 0..b.pools.len() {
        let l = b.pools[n];
        b.f(&mut v[7 + l]);
    }
    (k, v)
}
// 格号占 10 位
const _: () = assert!(T * T == 1024);
/// 第二阶段的存档：只有一座岛，所有物体都写在里面，地表按 401×401 的整块编号
pub fn old_world(b: &mut Bin, s: &mut Sim, map: &Names) {
    sky(b, s);
    let ne = b.len(0);
    let mut ents = vec![];
    for _ in 0..ne {
        let mut e = Ent::default();
        b.s(&mut e.name);
        b.s(&mut e.title);
        ents.push(s.enlist(e));
    }
    shapes(b, s, &[], &ents, map);
    let n = b.len(0);
    let mut patches: HashMap<Tid, Patch> = HashMap::new();
    for _ in 0..n {
        let mut i = 0;
        b.n(&mut i);
        let (x, z) = ((i % 401) as i32 - 200, (i / 401) as i32 - 200);
        let mut liq = vec![0.0; s.field.liq.len()];
        for n in 0..b.pools.len() {
            let l = b.pools[n];
            b.f(&mut liq[l]);
        }
        // 旧顺序：温度、冰、草、湿、火、焦
        let mut v = vec![0.0; 7];
        v[1..].iter_mut().for_each(|x| b.f(x));
        if b.bad {
            return;
        }
        v[0] = s.ground(x as f32 * CELL, z as f32 * CELL);
        v.extend(liq);
        let m = T as i32;
        patches.entry((x.div_euclid(m), z.div_euclid(m))).or_default().push(((z.rem_euclid(m) * m + x.rem_euclid(m)) as u16, v));
    }
    patches.values_mut().for_each(|p| p.sort_by_key(|c| c.0));
    b.f(&mut s.field.soak);
    b.f(&mut s.field.rain);
    if !b.bad {
        s.restore(Set::default(), vec![], patches.into_iter().map(|(t, p)| (t, 0.0, Arc::new(p))).collect());
        s.claim(100.0);
    }
}
