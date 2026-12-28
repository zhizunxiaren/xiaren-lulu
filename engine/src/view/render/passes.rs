//! 一帧里的各个画面通道，按画的次序排：
//! 近处阴影、粗阴影、不透明物体、环境光遮蔽、水和玻璃、多帧合成、粒子、光柱、泛光、调色、抗锯齿、界面。
use super::*;

/// 这一帧要画的东西
pub(super) struct Scene<'a> {
    pub f: &'a Frame,
    pub land: Land,
    pub parts: Parts,
    pub woods: Seen,
    /// 附近会投影子的树林
    pub groves: Seen,
    pub nfx: usize,
    /// 排在前面这么多个粒子画在一半大的画布上
    pub haze: usize,
    pub nui: usize,
}
type Pass<'a> = wgpu::RenderPass<'a>;
/// 画布的用法：画什么颜色、深度，要不要先清空
#[derive(Clone, Copy)]
pub(super) struct Onto<'a> {
    pub color: Option<&'a wgpu::TextureView>,
    pub depth: Option<&'a wgpu::TextureView>,
    pub clear: bool,
    /// 深度只读，这样同时能当纹理采样
    pub read: bool,
}
/// 开通道，顺便计时
pub(super) struct Rec<'a> {
    enc: wgpu::CommandEncoder,
    clock: Option<&'a Clock>,
    names: Vec<&'static str>,
}
impl Rec<'_> {
    /// 一次写两张同样大的画布
    pub fn pair(&mut self, name: &'static str, a: &wgpu::TextureView, b: &wgpu::TextureView) -> Pass<'_> {
        let stamp = self.clock.and_then(|c| c.stamp(self.names.len()));
        self.names.push(name);
        let one = |view| Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        });
        self.enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(name),
            color_attachments: &[one(a), one(b)],
            timestamp_writes: stamp,
            ..Default::default()
        })
    }
    pub fn pass(&mut self, name: &'static str, o: Onto) -> Pass<'_> {
        let stamp = self.clock.and_then(|c| c.stamp(self.names.len()));
        self.names.push(name);
        fn ops<T>(clear: Option<T>) -> wgpu::Operations<T> {
            wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store }
        }
        let color = o.color.map(|view| wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: ops(o.clear.then_some(wgpu::Color::TRANSPARENT)),
        });
        self.enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(name),
            color_attachments: if color.is_some() { std::slice::from_ref(&color) } else { &[] },
            depth_stencil_attachment: o.depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: (!o.read).then(|| ops(o.clear.then_some(1.0))),
                stencil_ops: None,
            }),
            timestamp_writes: stamp,
            ..Default::default()
        })
    }
    /// 画在同一块画布上的几组东西。平时是一个通道；计时的那一帧每组单独一个通道，画面一样
    fn group(&mut self, o: Onto, l: &[(&'static str, &dyn Fn(&mut Pass))]) {
        if self.clock.is_some() {
            for (k, (name, draw)) in l.iter().enumerate() {
                draw(&mut self.pass(name, Onto { clear: o.clear && k == 0, ..o }));
            }
        } else {
            let mut ps = self.pass(l[0].0, o);
            l.iter().for_each(|(_, draw)| draw(&mut ps));
        }
    }
}
impl Renderer {
    /// 录制并提交一帧。timed 时给每个通道计时
    pub(super) fn record(&mut self, s: &Scene, out: &wgpu::TextureView, timed: bool) {
        let mut enc = self.dev.create_command_encoder(&Default::default());
        self.relay(&mut enc);
        let clock = self.clock.as_ref().filter(|c| timed && c.ready());
        let mut r = Rec { enc, clock, names: vec![] };
        self.shadows(&mut r, s);
        self.solid(&mut r, s);
        self.clear(&mut r, s);
        let t = self.target.as_ref().unwrap();
        if let Some(l) = &t.still {
            // 光柱照着深度算，也跟着抖，一起叠进去才不闪
            self.beams(&mut r, s, &t.hdr);
            self.settle_frame(&mut r, l);
            self.fog(&mut r, s, &l.clean);
            self.finish(&mut r, s, (&l.clean_bg, &l.tone_bg, &self.p.crisp), out);
        } else {
            self.fog(&mut r, s, &t.hdr);
            self.beams(&mut r, s, &t.hdr);
            self.finish(&mut r, s, (&t.hdr_bg, &t.tone_bg, &self.p.fxaa), out);
        }
        let Rec { mut enc, clock, names } = r;
        let timed = clock.is_some();
        if let Some(c) = clock {
            c.copy(&mut enc, names.len());
        }
        let done = enc.finish();
        let at = clock.map_or(0.0, |c| c.now());
        self.queue.submit(if self.dry { None } else { Some(done) });
        if let Some(c) = self.clock.as_mut().filter(|_| timed) {
            c.sent(self.turn, at, names);
        }
    }
    /// 换上基本形状的顶点
    pub(super) fn shapes(&self, ps: &mut Pass) {
        ps.set_vertex_buffer(0, self.mesh.slice(..));
        ps.set_index_buffer(self.corners.slice(..), wgpu::IndexFormat::Uint32);
    }
    fn draw_parts(&self, ps: &mut Pass, parts: &Parts, rs: &[Range<u32>], glass: bool, seen: bool) {
        ps.set_vertex_buffer(1, self.inst.slice(..));
        self.shapes(ps);
        for (k, r) in rs.iter().enumerate() {
            if !r.is_empty() {
                ps.draw_indexed(self.ranges[k].clone(), 0, r.clone());
            }
        }
        ps.set_vertex_buffer(0, self.hulls.slice(..));
        for (n, h) in parts.hulls.iter().enumerate() {
            let i = parts.first.start + n as u32;
            if h.glass == glass && i < parts.first.end && (h.seen || !seen) {
                ps.draw(h.mesh.clone(), i..i + 1);
            }
        }
    }
    fn draw_cells(&self, ps: &mut Pass, rs: &[Range<u32>]) {
        ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
        rs.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
    }
    fn shadows(&self, r: &mut Rec, s: &Scene) {
        let onto = |v| Onto { color: None, depth: Some(v), clear: true, read: false };
        let parts = |ps: &mut Pass| {
            ps.set_pipeline(&self.p.shadow);
            ps.set_bind_group(0, &self.bg_shadow, &[]);
            self.draw_parts(ps, &s.parts, &s.parts.dark, false, false);
        };
        let land = |ps: &mut Pass| {
            ps.set_pipeline(&self.p.shadow);
            ps.set_bind_group(0, &self.bg_shadow, &[]);
            self.shapes(ps);
            self.vista.draw_woods(ps, &self.low, s.groves.iter().filter(|g| s.f.casts(g.mid, g.r)));
            ps.set_pipeline(&self.p.near_land);
            self.draw_cells(ps, &s.land.close);
        };
        if s.f.tier == 0 {
            return r.group(onto(&self.shadow), &[("近影部件", &parts)]);
        }
        r.group(onto(&self.shadow), &[("近影部件", &parts), ("近影地形", &land)]);
        let mut ps = r.pass("远影", onto(&self.wide));
        ps.set_bind_group(0, &self.bg_shadow, &[]);
        ps.set_pipeline(&self.p.wide_land);
        ps.set_index_buffer(self.sparse.slice(..), wgpu::IndexFormat::Uint32);
        ps.draw_indexed(0..(NB * NB * (B / 2) * (B / 2) * 6) as u32, 0, 0..1);
        ps.set_pipeline(&self.p.wide);
        self.shapes(&mut ps);
        ps.set_vertex_buffer(1, self.inst.slice(..));
        for (k, r) in s.parts.wide.iter().enumerate().filter(|r| !r.1.is_empty()) {
            ps.draw_indexed(self.low[k].clone(), 0, r.clone());
        }
        self.vista.draw_woods(&mut ps, &self.low, s.groves.iter().filter(|g| s.f.broad(g.mid, g.r)));
    }
    /// 不透明的东西
    fn solid(&self, r: &mut Rec, s: &Scene) {
        let t = self.target.as_ref().unwrap();
        let on = |ps: &mut Pass, p: &wgpu::RenderPipeline| {
            ps.set_bind_group(0, &self.bg, &[]);
            ps.set_pipeline(p);
        };
        r.group(
            Onto { color: Some(&t.hdr), depth: Some(&t.depth), clear: true, read: false },
            &[
                ("部件", &|ps| {
                    on(ps, &self.p.part);
                    self.draw_parts(ps, &s.parts, &s.parts.seen, false, true);
                }),
                ("地面", &|ps| {
                    on(ps, &self.p.ground);
                    self.draw_cells(ps, &s.land.land);
                }),
                ("树林", &|ps| {
                    on(ps, &self.p.part);
                    self.shapes(ps);
                    self.vista.draw_woods(ps, &self.low, s.woods.iter());
                }),
                ("远景", &|ps| {
                    on(ps, &self.p.far);
                    self.vista.draw_ground(ps);
                }),
                ("草", &|ps| {
                    on(ps, &self.p.grass);
                    // 近处一根根的，远处一丛丛的。个数和 vs_grass 里的一致
                    ps.draw(0..9, 0..90 * 90);
                    ps.draw(0..6, 90 * 90..90 * 90 + 78 * 78);
                }),
                ("天空", &|ps| {
                    on(ps, &self.p.sky);
                    ps.draw(0..3, 0..1);
                }),
            ],
        );
        // 最弱的显卡连缝里的暗影也省掉
        if self.tier.is_none() && self.scale < 0.45 {
            return;
        }
        self.full(r, "遮蔽", &t.ao, true, &self.p.ao, &self.hands.atlas_bg, Some(&t.depth_bg));
        self.full(r, "遮蔽", &t.hdr, false, &self.p.ao_apply, &t.ao_bg, None);
    }
    /// 水和玻璃
    fn clear(&self, r: &mut Rec, s: &Scene) {
        let t = self.target.as_ref().unwrap();
        let on = |ps: &mut Pass, p: &wgpu::RenderPipeline| {
            ps.set_bind_group(0, &self.bg, &[]);
            ps.set_bind_group(1, &t.depth_bg, &[]);
            ps.set_pipeline(p);
        };
        r.group(
            Onto { color: Some(&t.hdr), depth: Some(&t.depth), clear: false, read: true },
            &[
                ("水", &|ps| {
                    on(ps, &self.p.water);
                    self.draw_cells(ps, &s.land.pools);
                }),
                ("玻璃", &|ps| {
                    on(ps, &self.p.glass);
                    self.draw_parts(ps, &s.parts, &s.parts.glass, true, true);
                }),
            ],
        );
    }
    /// 粒子，画在 onto 上
    fn fog(&self, r: &mut Rec, s: &Scene, onto: &wgpu::TextureView) {
        let t = self.target.as_ref().unwrap();
        let on = |ps: &mut Pass, p: &wgpu::RenderPipeline| {
            ps.set_bind_group(0, &self.bg, &[]);
            ps.set_bind_group(1, &t.depth_bg, &[]);
            ps.set_pipeline(p);
        };
        if s.haze > 0 {
            // 烟和火一层叠一层铺满画面：先画在一半大的画布上，再照深度贴回来。火星、雨点很小，仍画在原来的画布上
            let mut ps = r.pass("粒子", Onto { color: Some(&t.haze), depth: None, clear: true, read: false });
            on(&mut ps, &self.p.haze);
            ps.set_vertex_buffer(0, self.fx.slice(..));
            ps.draw(0..4, 0..s.haze as u32);
            drop(ps);
            self.full(r, "粒子", onto, false, &self.p.haze_up, &t.haze_bg, Some(&t.depth_bg));
        }
        if s.nfx > s.haze {
            let mut ps = r.pass("粒子", Onto { color: Some(onto), depth: Some(&t.depth), clear: false, read: true });
            on(&mut ps, &self.p.fx);
            ps.set_vertex_buffer(0, self.fx.slice(..));
            ps.draw(0..4, s.haze as u32..s.nfx as u32);
        }
    }
    /// 光柱，加在 onto 上
    fn beams(&self, r: &mut Rec, s: &Scene, onto: &wgpu::TextureView) {
        let t = self.target.as_ref().unwrap();
        if s.f.shaft > 0.02 {
            self.full(r, "光柱", &t.shaft, true, &self.p.shaft, &t.hdr_bg, Some(&t.depth_bg));
            self.full(r, "光柱", onto, false, &self.p.shaft_add, &t.shaft_bg, None);
        }
    }
    /// 整个画面的后期处理和界面。lit 是画好的画面、它和泛光一起、最后一步用哪个
    fn finish(&self, r: &mut Rec, s: &Scene, lit: (&wgpu::BindGroup, &wgpu::BindGroup, &wgpu::RenderPipeline), out: &wgpu::TextureView) {
        let t = self.target.as_ref().unwrap();
        self.full(r, "泛光", &t.bloom[0], true, &self.p.first, lit.0, None);
        for i in 1..BLOOM {
            self.full(r, "泛光", &t.bloom[i], true, &self.p.down, &t.bloom_bg[i - 1], None);
        }
        for i in (1..BLOOM).rev() {
            self.full(r, "泛光", &t.bloom[i - 1], false, &self.p.up, &t.bloom_bg[i], None);
        }
        self.full(r, "调色", &t.ldr, true, &self.p.tone, lit.1, None);
        self.full(r, "抗锯齿", out, true, lit.2, &t.ldr_bg, None);
        if s.nui > 0 {
            let mut ps = r.pass("界面", Onto { color: Some(out), depth: None, clear: false, read: false });
            self.hands.draw(&mut ps, s.nui);
        }
    }
    /// 铺满整个画布的一步
    #[allow(clippy::too_many_arguments)]
    fn full(&self, r: &mut Rec, name: &'static str, onto: &wgpu::TextureView, clear: bool, p: &wgpu::RenderPipeline, from: &wgpu::BindGroup, depth: Option<&wgpu::BindGroup>) {
        let mut ps = r.pass(name, Onto { color: Some(onto), depth: None, clear, read: false });
        ps.set_pipeline(p);
        ps.set_bind_group(0, &self.bg_post, &[]);
        ps.set_bind_group(1, from, &[]);
        if let Some(d) = depth {
            ps.set_bind_group(2, d, &[]);
        }
        ps.draw(0..3, 0..1);
    }
}
