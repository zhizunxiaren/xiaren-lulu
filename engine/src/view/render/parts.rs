//! 挑出这一帧要画的部件，按形状合成几批。
use super::*;
use crate::view::guise::{self, Guise};

/// 一个碎块：顶点在哪、实例排第几、透不透明、看不看得见
pub(super) struct Chunk {
    pub mesh: Range<u32>,
    pub glass: bool,
    pub seen: bool,
}
/// 每一批都是实例缓冲里的一段，次序和 Shapes 一样
pub(super) struct Parts {
    pub seen: Shapes,
    pub dark: Shapes,
    pub glass: Shapes,
    pub wide: [Range<u32>; 3],
    pub hulls: Vec<Chunk>,
    /// 碎块的实例从哪到哪
    pub first: Range<u32>,
}
fn kind_of(g: &Shape) -> usize {
    match g {
        Shape::Box => 0,
        Shape::Cyl(_) => 1,
        Shape::Sph => 2,
        Shape::Hull(_) => 3,
    }
}
impl Renderer {
    pub(super) fn pick_parts(&mut self, sim: &Sim, f: &Frame) -> Parts {
        let mut lists: [Vec<Inst>; SHAPES] = Default::default();
        // 投影子的物体和看得见的物体分开挑
        let mut dark: [Vec<Inst>; SHAPES] = Default::default();
        let mut dusk: [Vec<Inst>; 3] = Default::default();
        let mut clear: [Vec<Inst>; SHAPES] = Default::default();
        let mut hulls: Vec<(Range<u32>, Inst, bool, bool)> = vec![];
        let lib = sim.lib();
        let mut trail = std::mem::take(&mut self.trail);
        for i in 0..sim.parts.len() {
            let p = &sim.parts[i];
            if !p.alive {
                continue;
            }
            let m = lib.get(p.mat);
            // 没混匀的带花纹。漆过、锈了的看不出来。背后的也要记着，回头一看还是那样
            let grain = (m.veined && p.color.is_none() && p.mix.is_none()).then(|| (guise::veins(lib, m), self.veins.grain(sim, i))).filter(|v| v.0 > 0.0);
            let pose = sim.seen(i);
            let r = p.size.length() * p.scale + 0.1;
            let (show, cast) = (f.shows(pose.translation, r), f.casts(pose.translation, r));
            let half = sim.girth(i);
            let show = show && !self.reveal.is_some_and(|p| f.hides(pose.translation, pose.rotation, half, p));
            let wide = f.broad(pose.translation, r);
            if !show && !cast && !wide {
                continue;
            }
            let mut color = p.color.unwrap_or(m.color);
            let (mut pos, mut size) = (pose.translation, half);
            let mut look = m.look;
            // 石头里颜色鲜的小块按矿石画，亮晶晶的；敲不出矿粉的（陶、砖头块）不是矿，按特性画
            if look == 2 && m.crush.is_none() && half.max_element() < 0.55 && color[2] < 0.55 * color[0] {
                look = Guise::of(m, p.t, 0.0).code();
            }
            // 玻璃的这一格是绷了几成：裂纹跟着它长
            let tense = if sim.strain.is_empty() { 0.0 } else { (sim.strained(i) / sim.shock[p.mat.0 as usize].max(f32::EPSILON)).clamp(0.0, 1.0) };
            let worn = if look == 4 { tense } else { p.char };
            // 离裂还远的时候看不出来
            let split = ((tense - 0.35) / 0.65).max(0.0);
            if let Some(x) = &p.mix {
                let lv = x.level(lib);
                if x.items.is_empty() || lv < 0.005 {
                    continue;
                }
                let lv = lv.max(0.03);
                size = vec3(x.r * 0.99, x.h * lv / 2.0, x.r * 0.99);
                pos += pose.rotation * Vec3::Y * (x.h * (lv - 1.0) / 2.0);
                let s: f32 = x.items.iter().map(|q| q.1).sum();
                let c = x.items.iter().map(|(m, k)| vec3_of(lib.get(*m).color) * *k / s).sum::<Vec3>();
                color = c.to_array();
                // 锅里凝住的玻璃还是玻璃，不是一堆粉
                look = if guise::paste(lib, p.mat) { Guise::broth(m).code() } else if m.phase == Phase::Liquid { 10 } else if m.look == 4 { 4 } else { 8 };
            }
            let mut worn = worn;
            // 清透的硬东西按玻璃画，第 10 位说它有自己的颜色
            let limpid = look == 0 && p.mix.is_none() && guise::clear(m);
            let mut glow = if p.lamp && p.power > 0.0 { 1.0 } else { 0.0 };
            // 没指定外观的：样子由特性推出来，编在外观编号里；软塌了几成写成负的亮度
            if limpid {
                look = 4 | 1 << 10;
                worn = tense;
            } else if look == 0 && p.mix.is_none() && !guise::unknown(m) {
                let g = Guise::of(m, p.t, 0.0);
                look = g.code();
                worn = worn.min(1.0) + guise::scorch(m);
                if !p.lamp {
                    glow = -g.slump;
                }
            }
            // 锈了的金属：颜色一格放锈色，本来的颜色压成 12 位放在外观编号里
            let mut rust = 0.0;
            if let Some((k, ore, own)) = p.color.filter(|_| p.mix.is_none()).and_then(|c| guise::rust(lib, p.mat, c)) {
                let q = |x: f32| (x.clamp(0.0, 1.0) * 15.0).round() as u32;
                (rust, color, look) = (k, ore, 3 | q(own[0]) << 10 | q(own[1]) << 14 | q(own[2]) << 18);
            }
            // 沉在水底的粉摊成薄薄一层
            let mut turn = pose.rotation;
            if m.phase == Phase::Powder && p.mix.is_none() && kind_of(&p.geo) != 3 {
                if guise::aloft(sim, i).is_some() {
                    // 扬在空中的是一团尘，在 veil.rs 里画
                    continue;
                }
                if sim.field.level(pos.x, pos.z).is_some_and(|l| pos.y < l.0 + 0.05) {
                    let tall = size.y * 0.35;
                    pos.y -= size.y - tall;
                    size = vec3(size.x * 1.75, tall, size.z * 1.75);
                    let f = turn * Vec3::X;
                    turn = Quat::from_rotation_y((-f.z).atan2(f.x));
                }
            }
            if let Some(by) = self.nudge.get(&i) {
                pos += *by;
            }
            // 刚撞了一下，正一弹一弹的：顺着撞的方向扁，往旁边鼓
            if let Some((way, k)) = self.wobble.get(&i) {
                let girth = size;
                let d = pose.rotation.inverse() * *way;
                let d = (d * d).min(Vec3::ONE);
                size *= Vec3::ONE - d * *k + (Vec3::ONE - d) * *k * 0.5;
                pos -= *way * *k * (d * girth).length();
            }
            let (kind, taper) = match &p.geo {
                Shape::Box => (0, 2.0),
                Shape::Cyl(t) => (1, *t),
                Shape::Sph => (2, 3.0),
                Shape::Hull(_) => (3, 2.0),
            };
            // 碎块的外形写在顶点里，尺寸都是 1；它有多大另外告诉着色器：2.15 到 2.45 是半边长 0 到 1 米
            let girth = 2.15 + 0.3 * (p.area.max(0.0) / 24.0).sqrt().min(1.0);
            // 花纹钉在哪，写成两倍的整数加在颜色上，见 scene.wgsl 的 unpin
            let mut veins = 0.0;
            if let Some((code, (at, show))) = grain {
                veins = code;
                let step = (at * 128.0).floor();
                // 五处各有多清楚，每处三位，两倍的负整数摞在软塌那个数上
                glow = glow.clamp(-0.998, 0.0) - show.iter().fold(0.0, |a, x| a * 8.0 + (x * 7.0).round().clamp(0.0, 7.0)) * 2.0;
                color = std::array::from_fn(|k| step[k] * 2.0 + color[k].min(0.998));
            }
            if let Some((c, k)) = self.tint.get(&i).filter(|_| grain.is_none() && p.mix.is_none()) {
                // 锈和本来的颜色编在外观编号里，蒙上亮色时不管它们
                (look, rust) = (if rust > 0.0 { m.look } else { look }, 0.0);
                color = std::array::from_fn(|j| color[j] + (c[j] - color[j]) * k);
                glow = glow.max(0.0) + k * 0.10;
            }
            let ins = Inst {
                pt: [pos.x, pos.y, pos.z, if kind == 3 { girth } else { taper }],
                q: turn.to_array(),
                sl: [size.x, size.y, size.z, mark(look, if rust > 0.0 { 0.0 } else { soft::etch(p, m) }, if p.lamp { 0.0 } else { p.power }) as f32],
                ct: [color[0], color[1], color[2], p.t],
                st: [guise::stamp((p.wet / (p.area * 0.5).max(0.05)).min(1.0), if look & 31 == 4 { 0.0 } else { split }, rust), worn, p.seed.fract() + veins, glow],
            };
            let glass = look & 31 == 4;
            match &p.geo {
                Shape::Hull(h) => {
                    let r = self.hull_range(&h.clone());
                    if show && !glass {
                        trail.part(i, p.seed, Mesh::Hull(r.clone()), &ins);
                    }
                    hulls.push((r, ins, glass, show));
                }
                _ if glass => clear[kind].push(ins),
                _ => {
                    if show {
                        let k = f.shape(kind, pose.translation, r);
                        trail.part(i, p.seed, Mesh::Plain(k), &ins);
                        lists[k].push(ins);
                    }
                    if cast {
                        dark[if kind == 2 { 3 } else { kind }].push(ins);
                    }
                    if wide {
                        dusk[kind].push(ins);
                    }
                }
            }
        }
        for (k, e) in self.extra.iter().enumerate() {
            let taper = [2.0, e.taper.min(1.45), 3.0][e.kind];
            let r = e.size.length() + 0.1;
            let (show, cast) = (f.shows(e.pos, r), f.casts(e.pos, r));
            let ins = Inst {
                pt: [e.pos.x, e.pos.y, e.pos.z, taper],
                q: e.rot.to_array(),
                sl: [e.size.x, e.size.y, e.size.z, e.look as f32],
                ct: [e.color[0], e.color[1], e.color[2], e.t],
                st: [e.wet, e.char, 0.5, e.glow],
            };
            if show && e.look == 4 {
                clear[e.kind].push(ins);
            } else if show {
                trail.extra(k, e.kind, &ins);
                lists[e.kind].push(ins);
            }
            if cast {
                dark[e.kind].push(ins);
            }
        }
        self.pick_soft(sim, f, &mut trail, &mut lists, &mut dark, &mut hulls);
        trail.done();
        if !trail.moves.is_empty() {
            let l: Vec<_> = trail.moves.iter().map(|m| m.1).collect();
            self.queue.write_buffer(&self.moves, 0, bytemuck::cast_slice(&l));
        }
        self.trail = trail;
        // 从近到远画，被挡住的就不用上色。按 2 米一档，同档保持原来的次序，紧贴的面不会随镜头闪
        for l in &mut lists {
            l.sort_by_cached_key(|i| (vec3(i.pt[0], i.pt[1], i.pt[2]).distance(f.eye) * 0.5) as u32);
        }
        let mut all: Vec<Inst> = vec![];
        let mut span = |l: &[Inst]| {
            let a = all.len();
            all.extend_from_slice(&l[..l.len().min(MAX_INST - a)]);
            a as u32..all.len() as u32
        };
        let seen = lists.each_ref().map(|l| span(l));
        let dark = dark.each_ref().map(|l| span(l));
        let glass = clear.each_ref().map(|l| span(l));
        let hi: Vec<Inst> = hulls.iter().map(|h| h.1).collect();
        let first = span(&hi);
        let wide = dusk.each_ref().map(|l| span(l));
        if !all.is_empty() {
            self.queue.write_buffer(&self.inst, 0, bytemuck::cast_slice(&all));
        }
        let hulls = hulls.into_iter().map(|(mesh, _, glass, seen)| Chunk { mesh, glass, seen }).collect();
        Parts { seen, dark, glass, wide, hulls, first }
    }
}
