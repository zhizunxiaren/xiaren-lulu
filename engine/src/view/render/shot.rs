//! 离屏截图。
use super::*;

impl Renderer {
    /// 把 shot 读回的像素写成 PNG
    pub fn png(path: &str, d: &[u8], w: u32, h: u32) {
        Renderer::png_to(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), d, w, h);
    }
    pub fn png_to(f: impl std::io::Write, d: &[u8], w: u32, h: u32) {
        let mut e = png::Encoder::new(f, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(d).unwrap();
    }
    /// 正画着窗口的时候另外拍一张，窗口里的画面不受影响：换一张自己的画布，不动多帧合成记着的上一帧
    pub fn aside(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], w: u32, h: u32) -> Result<Vec<u8>, String> {
        if rgba(self.format).is_none() {
            return Err(format!("这台机器的窗口用的颜色格式 {:?} 拍不了照", self.format));
        }
        let was = (self.target.take(), std::mem::take(&mut self.trail), self.coming.take(), self.fitted);
        let set = (self.steady, self.scale, self.smooth, self.tier, self.every);
        self.target = self.spare.take();
        (self.steady, self.scale, self.smooth, self.tier, self.every) = (false, 1.0, false, Some(2), 0);
        let d = self.shot(sim, view, lights, fx, w, h);
        self.spare = self.target.take();
        (self.target, self.trail, self.coming, self.fitted) = was;
        (self.steady, self.scale, self.smooth, self.tier, self.every) = set;
        Ok(d)
    }
    /// 离屏渲染一帧并读回像素（测试截图用）
    pub fn shot(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], w: u32, h: u32) -> Vec<u8> {
        // 画法是照窗口的颜色格式备好的，拍照也得用那一种，读回来再换成红绿蓝
        let f = self.format;
        let t = self.dev.create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            ..tex(w, h, f)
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
        let to = rgba(f).unwrap_or(|p| p);
        let px = |r: &[u8]| r[..(w * 4) as usize].chunks_exact(4).flat_map(|p| to([p[0], p[1], p[2], p[3]])).collect::<Vec<u8>>();
        d.chunks(row as usize).flat_map(px).collect()
    }
}
type Px = [u8; 4];
/// 这种格式的一个像素怎么换成红绿蓝。不认识的是 None
fn rgba(f: wgpu::TextureFormat) -> Option<fn(Px) -> Px> {
    use wgpu::TextureFormat as T;
    match f.remove_srgb_suffix() {
        T::Rgba8Unorm => Some(|p| p),
        T::Bgra8Unorm => Some(|[b, g, r, a]| [r, g, b, a]),
        T::Rgb10a2Unorm => Some(|p| {
            let n = u32::from_le_bytes(p);
            [n >> 2, n >> 12, n >> 22, 255].map(|x| x as u8)
        }),
        _ => None,
    }
}
