//! 一帧里的各个画面通道，按画的次序排：
//! 近处阴影、粗阴影、不透明物体、环境光遮蔽、透明物体、光柱、泛光、调色、抗锯齿、界面。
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
    pub nui: usize,
}
impl Renderer {
    pub(super) fn record(&self, s: &Scene, out: &wgpu::TextureView) {
        let Scene { f, land, parts, woods, groves, nfx, nui } = s;
        let (nfx, nui) = (*nfx, *nui);
        let t = self.target.as_ref().unwrap();
        let mut enc = self.dev.create_command_encoder(&Default::default());
        let draw_parts = |ps: &mut wgpu::RenderPass, rs: &[Range<u32>], glass: bool, seen: bool| {
            ps.set_vertex_buffer(1, self.inst.slice(..));
            ps.set_vertex_buffer(0, self.mesh.slice(..));
            for (k, r) in rs.iter().enumerate() {
                if !r.is_empty() {
                    ps.draw(self.ranges[k].clone(), r.clone());
                }
            }
            ps.set_vertex_buffer(0, self.hulls.slice(..));
            for (n, h) in parts.hulls.iter().enumerate() {
                let i = parts.first.start + n as u32;
                if h.glass == glass && i < parts.first.end && (h.seen || !seen) {
                    ps.draw(h.mesh.clone(), i..i + 1);
                }
            }
        };
        let zatt = |v, clear: bool| wgpu::RenderPassDepthStencilAttachment {
            view: v,
            depth_ops: Some(wgpu::Operations {
                load: if clear { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load },
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        };
        {
            let mut ps = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                depth_stencil_attachment: Some(zatt(&self.shadow, true)),
                ..Default::default()
            });
            ps.set_pipeline(&self.p.shadow);
            ps.set_bind_group(0, &self.bg_shadow, &[]);
            draw_parts(&mut ps, &parts.dark, false, false);
            if f.tier > 0 {
                ps.set_vertex_buffer(0, self.mesh.slice(..));
                self.vista.draw_woods(&mut ps, &self.low, groves);
                ps.set_pipeline(&self.p.near_land);
                ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
                land.close.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            }
        }
        if f.tier > 0 {
            let mut ps = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                depth_stencil_attachment: Some(zatt(&self.wide, true)),
                ..Default::default()
            });
            ps.set_bind_group(0, &self.bg_shadow, &[]);
            ps.set_pipeline(&self.p.wide_land);
            ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
            ps.draw_indexed(0..(NB * NB * B * B * 6) as u32, 0, 0..1);
            ps.set_pipeline(&self.p.wide);
            ps.set_vertex_buffer(0, self.mesh.slice(..));
            ps.set_vertex_buffer(1, self.inst.slice(..));
            for (k, r) in parts.wide.iter().enumerate().filter(|r| !r.1.is_empty()) {
                ps.draw(self.low[k].clone(), r.clone());
            }
            self.vista.draw_woods(&mut ps, &self.low, groves);
        }
        fn col(v: &wgpu::TextureView, clear: bool) -> Option<wgpu::RenderPassColorAttachment<'_>> {
            Some(wgpu::RenderPassColorAttachment {
                view: v,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if clear { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load },
                    store: wgpu::StoreOp::Store,
                },
            })
        }
        {
            let mut ps = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[col(&t.hdr, true)],
                depth_stencil_attachment: Some(zatt(&t.depth, true)),
                ..Default::default()
            });
            ps.set_bind_group(0, &self.bg, &[]);
            ps.set_pipeline(&self.p.part);
            draw_parts(&mut ps, &parts.seen, false, true);
            ps.set_pipeline(&self.p.ground);
            ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
            land.land.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            ps.set_pipeline(&self.p.part);
            ps.set_vertex_buffer(0, self.mesh.slice(..));
            self.vista.draw_woods(&mut ps, &self.low, woods);
            ps.set_pipeline(&self.p.far);
            self.vista.draw_ground(&mut ps);
            ps.set_pipeline(&self.p.grass);
            ps.draw(0..9, 0..150 * 150);
            ps.set_pipeline(&self.p.sky);
            ps.draw(0..3, 0..1);
        }
        let mut full = |v: &wgpu::TextureView, clear: bool, p: &wgpu::RenderPipeline, b: &wgpu::BindGroup, d: Option<&wgpu::BindGroup>| {
            let mut ps = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[col(v, clear)], ..Default::default() });
            ps.set_pipeline(p);
            ps.set_bind_group(0, &self.bg_post, &[]);
            ps.set_bind_group(1, b, &[]);
            if let Some(d) = d {
                ps.set_bind_group(2, d, &[]);
            }
            ps.draw(0..3, 0..1);
        };
        full(&t.ao, true, &self.p.ao, &self.atlas_bg, Some(&t.depth_bg));
        full(&t.hdr, false, &self.p.ao_apply, &t.ao_bg, None);
        {
            // 透明层：深度只读，同时作为纹理采样
            let mut ps = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[col(&t.hdr, false)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            ps.set_bind_group(0, &self.bg, &[]);
            ps.set_bind_group(1, &t.depth_bg, &[]);
            ps.set_pipeline(&self.p.water);
            ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
            land.pools.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            ps.set_pipeline(&self.p.glass);
            draw_parts(&mut ps, &parts.glass, true, true);
            if nfx > 0 {
                ps.set_pipeline(&self.p.fx);
                ps.set_vertex_buffer(0, self.fx.slice(..));
                ps.draw(0..4, 0..nfx as u32);
            }
        }
        if f.shaft > 0.02 {
            let mut ps = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[col(&t.shaft, true)], ..Default::default() });
            ps.set_pipeline(&self.p.shaft);
            ps.set_bind_group(0, &self.bg_post, &[]);
            ps.set_bind_group(1, &t.hdr_bg, &[]);
            ps.set_bind_group(2, &t.depth_bg, &[]);
            ps.draw(0..3, 0..1);
        }
        let mut full = |v: &wgpu::TextureView, clear: bool, p: &wgpu::RenderPipeline, b: &wgpu::BindGroup| {
            let mut ps = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[col(v, clear)], ..Default::default() });
            ps.set_pipeline(p);
            ps.set_bind_group(0, &self.bg_post, &[]);
            ps.set_bind_group(1, b, &[]);
            ps.draw(0..3, 0..1);
        };
        if f.shaft > 0.02 {
            full(&t.hdr, false, &self.p.shaft_add, &t.shaft_bg);
        }
        full(&t.bloom[0], true, &self.p.first, &t.hdr_bg);
        for i in 1..BLOOM {
            full(&t.bloom[i], true, &self.p.down, &t.bloom_bg[i - 1]);
        }
        for i in (1..BLOOM).rev() {
            full(&t.bloom[i - 1], false, &self.p.up, &t.bloom_bg[i]);
        }
        full(&t.ldr, true, &self.p.tone, &t.tone_bg);
        full(out, true, &self.p.fxaa, &t.ldr_bg);
        if nui > 0 {
            let mut ps = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[col(out, false)], ..Default::default() });
            ps.set_pipeline(&self.p.ui);
            ps.set_bind_group(0, &self.bg_ui, &[]);
            ps.set_bind_group(1, &self.atlas_bg, &[]);
            ps.set_vertex_buffer(0, self.uib.slice(..));
            ps.draw(0..4, 0..nui as u32);
        }
        self.queue.submit([enc.finish()]);
    }
}
