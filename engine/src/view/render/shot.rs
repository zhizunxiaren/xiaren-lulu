//! 离屏截图。
use super::*;

impl Renderer {
    /// 把 shot 读回的像素写成 PNG
    pub fn png(path: &str, d: &[u8], w: u32, h: u32) {
        let f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut e = png::Encoder::new(f, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(d).unwrap();
    }
    /// 离屏渲染一帧并读回像素（测试截图用）
    pub fn shot(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], w: u32, h: u32) -> Vec<u8> {
        let t = self.dev.create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            ..tex(w, h, LDR)
        });
        let v = t.create_view(&Default::default());
        self.draw(sim, view, lights, fx, &v, w, h);
        let row = (w * 4).next_multiple_of(256);
        let b = self.dev.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.dev.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &b,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([e.finish()]);
        b.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        self.dev.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
        let d = b.get_mapped_range(..).unwrap();
        d.chunks(row as usize).flat_map(|r| r[..(w * 4) as usize].to_vec()).collect()
    }
}
