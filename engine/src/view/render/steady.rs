//! 多帧合成抗锯齿：每帧把镜头挪开不到一个像素，和前面十来帧叠在一起。
//! 这里记着上一帧镜头和每件东西在哪；着色器在 post.wgsl 的 `blend` 和 scene.wgsl 的 `vs_move`。
//!
//! 次序：不透明的、水、玻璃先画好、叠好，再在叠好的画面上画粒子，所以火星和水花不会拖影。
use super::*;

/// 这一帧用的投影，和回到上一帧的办法
pub(super) struct Step {
    pub vp: DMat4,
    pub was: DMat4,
    pub old: DMat4,
    pub still: Vec4,
}
/// 自己在动的一件：现在的样子，加上一帧的位置和朝向
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Move {
    now: Inst,
    pt: [f32; 4],
    q: [f32; 4],
}
/// 一件东西的外形：基本形状里的一段，或者碎块和布的一段顶点
#[derive(Clone, PartialEq)]
pub(super) enum Mesh {
    Plain(usize),
    Hull(Range<u32>),
}
pub(super) const MAX_MOVES: usize = 6000;
/// 一帧里挪得比这还远的是换了地方，不是在动（米）
const JUMP: f32 = 1.5;
/// 抖动转一圈有几个位置
const CYCLE: u32 = 8;
#[derive(Clone, Copy)]
struct Spot {
    turn: u32,
    /// 认是不是同一件
    mark: f32,
    at: Vec3,
    rot: Quat,
}
#[derive(Default)]
pub(super) struct Trail {
    /// 上一帧不带抖动的投影、镜头在哪、哪个世界
    last: Option<(DMat4, Vec3, u32)>,
    parts: Vec<Option<Spot>>,
    extra: Vec<Option<Spot>>,
    ropes: HashMap<usize, Vec<Spot>>,
    sheets: HashMap<usize, Spot>,
    pub moves: Vec<(Mesh, Move)>,
    /// 这一帧要不要记
    pub on: bool,
    turn: u32,
}
impl Trail {
    /// 开始新的一帧，给出投影。fresh：画布刚换过，上面没有前一帧
    pub fn step(&mut self, on: bool, fresh: bool, view: &View, world: u32, w: u32, h: u32) -> Step {
        let vp = lens(view, w as f32 / h as f32);
        if !on {
            *self = Trail::default();
            return Step { vp, was: DMat4::IDENTITY, old: vp, still: Vec4::ZERO };
        }
        self.on = true;
        self.turn = self.turn.wrapping_add(1);
        self.moves.clear();
        let known = self.last.take().filter(|l| !fresh && l.2 == world && l.1.distance(view.eye) < 4.0);
        // 抖多少，按画布的几成算；画布往下是正的
        let k = self.turn % CYCLE + 1;
        let j = vec2(halton(k, 2) - 0.5, halton(k, 3) - 0.5) / vec2(w as f32, h as f32);
        let shaken = DMat4::from_translation(dvec3(j.x as f64 * 2.0, j.y as f64 * -2.0, 0.0)) * vp;
        let old = known.map_or(vp, |l| l.0);
        self.last = Some((vp, view.eye, world));
        Step { vp: shaken, was: old * shaken.inverse(), old, still: vec4(j.x, j.y, 0.0, known.is_some() as u8 as f32) }
    }
    /// 记下这件东西现在在哪；上一帧也在、而且动了，就给出上一帧的位置
    fn swap(old: &mut Option<Spot>, new: Spot) -> Option<Spot> {
        let was = old.replace(new)?;
        let same = was.turn.wrapping_add(1) == new.turn && was.mark == new.mark;
        let far = was.at.distance(new.at);
        (same && far < JUMP && (far > 2e-5 || was.rot.dot(new.rot).abs() < 1.0 - 1e-7)).then_some(was)
    }
    fn push(&mut self, mesh: Mesh, now: Inst, was: Spot) {
        if self.moves.len() < MAX_MOVES {
            self.moves.push((mesh, Move { now, pt: was.at.extend(1.0).to_array(), q: was.rot.to_array() }));
        }
    }
    fn spot(&self, mark: f32, i: &Inst) -> Spot {
        Spot { turn: self.turn, mark, at: vec3(i.pt[0], i.pt[1], i.pt[2]), rot: Quat::from_array(i.q) }
    }
    fn slot(l: &mut Vec<Option<Spot>>, i: usize) -> &mut Option<Spot> {
        if l.len() <= i {
            l.resize(i + 1, None);
        }
        &mut l[i]
    }
    /// 模拟里的第 i 件
    pub fn part(&mut self, i: usize, seed: f32, mesh: Mesh, now: &Inst) {
        if self.on {
            let new = self.spot(seed, now);
            if let Some(was) = Trail::swap(Trail::slot(&mut self.parts, i), new) {
                self.push(mesh, *now, was);
            }
        }
    }
    /// 附加的第 i 件：主角的身体、手里的工具、远处的人
    pub fn extra(&mut self, i: usize, kind: usize, now: &Inst) {
        if self.on {
            let new = self.spot(kind as f32 + now.ct[0], now);
            if let Some(was) = Trail::swap(Trail::slot(&mut self.extra, i), new) {
                self.push(Mesh::Plain(kind), *now, was);
            }
        }
    }
    /// 一根绳子的各节。节数变了就当是新的
    pub fn rope(&mut self, id: usize, l: &[Inst]) {
        if !self.on {
            return;
        }
        let new: Vec<Spot> = l.iter().map(|i| self.spot(l.len() as f32, i)).collect();
        let old = self.ropes.insert(id, new.clone()).unwrap_or_default();
        for ((now, new), old) in l.iter().zip(new).zip(old) {
            if let Some(was) = Trail::swap(&mut Some(old), new) {
                self.push(Mesh::Plain(CORD), *now, was);
            }
        }
    }
    /// 一块布，只看整块挪了多少
    pub fn sheet(&mut self, id: usize, mesh: Range<u32>, now: &Inst) {
        if self.on {
            let new = self.spot(0.0, now);
            let mut old = self.sheets.insert(id, new);
            if let Some(was) = Trail::swap(&mut old, new) {
                self.push(Mesh::Hull(mesh), *now, was);
            }
        }
    }
    /// 都挑完了：同样形状的排在一起，不见了的绳子和布忘掉
    pub fn done(&mut self) {
        let turn = self.turn;
        self.ropes.retain(|_, l| l.first().is_some_and(|s| s.turn == turn));
        self.sheets.retain(|_, s| s.turn == turn);
        self.moves.sort_by_key(|m| match &m.0 {
            Mesh::Plain(k) => *k,
            Mesh::Hull(_) => SHAPES,
        });
    }
}
/// 均匀铺开的数列，0 到 1
fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}
/// 合成要用的画布
pub(super) struct Still {
    /// 叠好的画面，这一帧读一张写另一张
    past: [wgpu::TextureView; 2],
    from: [wgpu::BindGroup; 2],
    /// 叠好、还没调色的画面，后面的步骤都用它
    pub clean: wgpu::TextureView,
    pub clean_bg: wgpu::BindGroup,
    pub tone_bg: wgpu::BindGroup,
    /// 动着的东西挪了多少
    slide: wgpu::TextureView,
    deep: wgpu::BindGroup,
    /// 里面还没有前一帧
    pub fresh: bool,
}
impl Still {
    pub(super) fn all(&self) -> [&wgpu::TextureView; 4] {
        [&self.past[0], &self.past[1], &self.clean, &self.slide]
    }
}
impl Forge {
    /// 多帧合成要的几张，和 t 一样大
    pub(super) fn still(&self, t: &Target) -> Still {
        let new = |f| self.view(t.w, t.h, f);
        let (past, clean, slide) = ([new(HDR), new(HDR)], new(HDR), new(SLIDE));
        Still {
            from: past.each_ref().map(|p| self.bind_tex(&t.hdr, p)),
            clean_bg: self.bind_tex(&clean, &clean),
            tone_bg: self.bind_tex(&clean, &t.bloom[0]),
            deep: self.dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.slide_l,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&t.depth) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&slide) },
                ],
            }),
            past,
            clean,
            slide,
            fresh: true,
        }
    }
}
impl Renderer {
    /// 开着就备好画布，关了就还回去
    pub(super) fn make_still(&mut self) {
        let f = self.forge();
        let Some(t) = &mut self.target else { return };
        if self.steady != t.still.is_some() {
            t.still = self.steady.then(|| f.still(t));
        }
    }
    /// 把动着的东西挪了多少画下来，再和前面的画面叠起来
    pub(super) fn settle_frame(&self, r: &mut Rec, s: &Still) {
        let t = self.target.as_ref().unwrap();
        {
            let mut ps = r.pass("合成", Onto { color: Some(&s.slide), depth: Some(&t.depth), clear: true, read: true });
            if !self.trail.moves.is_empty() {
                ps.set_pipeline(&self.p.slide);
                ps.set_bind_group(0, &self.bg, &[]);
                ps.set_vertex_buffer(1, self.moves.slice(..));
                self.shapes(&mut ps);
                let mut a = 0;
                for l in self.trail.moves.chunk_by(|a, b| a.0 == b.0) {
                    let r = a..a + l.len() as u32;
                    a = r.end;
                    match &l[0].0 {
                        Mesh::Plain(k) => ps.draw_indexed(self.ranges[*k].clone(), 0, r),
                        Mesh::Hull(v) => {
                            ps.set_vertex_buffer(0, self.hulls.slice(..));
                            ps.draw(v.clone(), r);
                        }
                    }
                }
            }
        }
        let k = (self.turn & 1) as usize;
        let mut ps = r.pair("合成", &s.past[k], &s.clean);
        ps.set_pipeline(&self.p.blend);
        ps.set_bind_group(0, &self.bg_post, &[]);
        ps.set_bind_group(1, &s.from[1 - k], &[]);
        ps.set_bind_group(2, &s.deep, &[]);
        ps.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(x: f32, yaw: f32) -> View {
        View { eye: vec3(x, 2.0, -500.0), dir: vec3(yaw.sin(), -0.1, -yaw.cos()), fov: 60.0, hour: 12.0, time: 0.0 }
    }
    /// 不动的点，按算出来的办法找得回上一帧的位置；镜头不动时一点都不偏
    #[test]
    fn a_still_point_is_found_again() {
        let (w, h) = (1920, 1080);
        for (x, yaw) in [(0.0, 0.0), (0.05, 0.0), (0.0, 0.08), (0.3, -0.2)] {
            let mut t = Trail::default();
            t.step(true, true, &view(0.0, 0.0), 1, w, h);
            let s = t.step(true, false, &view(x, yaw), 1, w, h);
            assert_eq!(s.still.w, 1.0);
            let old = lens(&view(0.0, 0.0), w as f32 / h as f32);
            for d in [1.0, 8.0, 90.0, 900.0] {
                let p = (vec3(x, 2.0, -500.0) + (view(x, yaw).dir + vec3(0.1, 0.05, 0.0)) * d).as_dvec3();
                // 画布上的点带着抖动，用单精度传给着色器
                let c = s.vp.project_point3(p).as_vec3();
                let got = s.was.as_mat4().project_point3(c);
                let want = old.project_point3(p).as_vec3();
                let off = (got - want).truncate() * vec2(w as f32, h as f32) * 0.5;
                assert!(off.length() < 0.02, "{d} 米远偏了 {off} 像素");
            }
        }
    }
    /// 只有真在动的才算；换了地方、换了一件、中间断过的都不算
    #[test]
    fn only_moving_things_count() {
        let mut t = Trail::default();
        let mut go = |x: f32, seed: f32, show: bool| {
            t.step(true, false, &view(0.0, 0.0), 1, 64, 64);
            if show {
                t.part(3, seed, Mesh::Plain(0), &Inst { pt: [x, 0.0, 0.0, 2.0], q: Quat::IDENTITY.to_array(), ..Default::default() });
            }
            t.done();
            t.moves.first().map(|m| m.1.pt[0])
        };
        assert_eq!(go(1.0, 0.5, true), None);
        assert_eq!(go(1.0, 0.5, true), None);
        assert_eq!(go(1.1, 0.5, true), Some(1.0));
        assert_eq!(go(9.0, 0.5, true), None);
        assert_eq!(go(9.1, 0.7, true), None);
        assert_eq!(go(9.1, 0.7, false), None);
        assert_eq!(go(9.2, 0.7, true), None);
        assert_eq!(go(9.3, 0.7, true), Some(9.2));
    }
}
