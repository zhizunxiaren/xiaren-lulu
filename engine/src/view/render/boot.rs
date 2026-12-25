//! 开机：先开显卡，备好画字和方块要用的一点东西，窗口里马上有画面；
//! 其余的在后台准备，显卡程序几个核一起编。
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use super::*;

/// 开机最先备好的东西，画界面只靠它们。里面都是引用，抄一份不费事
#[derive(Clone)]
pub(super) struct Hands {
    pub alarm: Alarm,
    pub dev: wgpu::Device,
    pub queue: wgpu::Queue,
    pub ad: wgpu::Adapter,
    pub fmt: wgpu::TextureFormat,
    pub smp: wgpu::Sampler,
    pub post: wgpu::ShaderModule,
    pub post_l: wgpu::BindGroupLayout,
    pub tex_l: wgpu::BindGroupLayout,
    pub globals: wgpu::Buffer,
    pub bg: wgpu::BindGroup,
    pub atlas: wgpu::Texture,
    /// 东西的小图标
    pub tray: wgpu::Texture,
    pub atlas_bg: wgpu::BindGroup,
    pub list: wgpu::Buffer,
    pub pipe: wgpu::RenderPipeline,
}
impl Hands {
    /// 把界面要画的和新画好的字、图标传给显卡，返回有几个
    pub fn send(&self, ui: &mut Ui) -> usize {
        let n = ui.q.len().min(MAX_UI);
        if n > 0 {
            self.queue.write_buffer(&self.list, 0, bytemuck::cast_slice(&ui.q[..n]));
        }
        let put = |texture, x, y, w, h, bytes: u32, b: &[u8]| {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                b,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bytes), rows_per_image: None },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            )
        };
        for (x, y, w, h, b) in ui.text.uploads.drain(..) {
            put(&self.atlas, x, y, w, h, 1, &b);
        }
        let n1 = SIDE as u32;
        for (i, b) in ui.icons.uploads.drain(..) {
            put(&self.tray, i % ui::TRAY * n1, i / ui::TRAY * n1, n1, n1, 4, &b);
        }
        n
    }
    pub fn draw(&self, ps: &mut wgpu::RenderPass, n: usize) {
        ps.set_pipeline(&self.pipe);
        ps.set_bind_group(0, &self.bg, &[]);
        ps.set_bind_group(1, &self.atlas_bg, &[]);
        ps.set_vertex_buffer(0, self.list.slice(..));
        ps.draw(0..4, 0..n as u32);
    }
}
/// 正在开机。每一帧先看 `ready`，没好就 `draw`
pub struct Boot {
    hands: Hands,
    ui: Ui,
    job: Option<JoinHandle<Renderer>>,
    /// 显卡程序编好了几个
    done: Arc<AtomicUsize>,
    /// 用的是上次存盘的，很快就好
    pub kept: bool,
    began: Instant,
}
impl Boot {
    /// store 是放显卡程序存盘的文件夹。出了画面以后要调用 `Renderer::keep`，才会存下来
    pub fn open(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>, store: Option<&Path>) -> Result<Boot, String> {
        Boot::with(Card::open(inst, surface, surface.is_none())?, surface, out, store)
    }
    /// 显卡已经开好了，接着往下
    pub fn with(card: Card, surface: Option<&wgpu::Surface>, out: Option<wgpu::TextureFormat>, store: Option<&Path>) -> Result<Boot, String> {
        let (hands, cache) = setup::hands(card, surface, out, store)?;
        let done = Arc::new(AtomicUsize::new(0));
        let kept = cache.as_ref().is_some_and(|c| c.hit());
        let (h, d) = (hands.clone(), done.clone());
        let job = std::thread::Builder::new().name("boot".into()).spawn(move || Renderer::build(h, cache, &d));
        let job = Some(job.map_err(|e| format!("开不了线程：{e}"))?);
        Ok(Boot { hands, ui: Ui { text: Text::new(), ..Ui::empty() }, job, done, kept, began: Instant::now() })
    }
    pub fn dev(&self) -> &wgpu::Device {
        &self.hands.dev
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.hands.queue
    }
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.hands.ad
    }
    /// 还没开完，显卡就出事了
    pub fn fault(&self) -> Option<&Fault> {
        self.hands.alarm.get()
    }
    pub fn format(&self) -> wgpu::TextureFormat {
        self.hands.fmt
    }
    /// 都好了就交出来，只交一次。半路上显卡出了事就不交，`fault` 说得出原因
    pub fn ready(&mut self) -> Option<Renderer> {
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        let r = self.job.take()?.join();
        // 显卡掉了以后，后面的步骤跟着出错，不是程序的毛病
        if self.fault().is_some() {
            return None;
        }
        Some(self.dress(r.unwrap_or_else(|e| resume_unwind(e))))
    }
    /// 一直等到好
    pub fn wait(&mut self) -> Renderer {
        let r = self.job.take().expect("已经交出去了").join().unwrap_or_else(|e| resume_unwind(e));
        self.dress(r)
    }
    fn dress(&mut self, mut r: Renderer) -> Renderer {
        r.ui = std::mem::replace(&mut self.ui, Ui::empty());
        r.ui.q.clear();
        r
    }
    /// 准备的时候窗口里画什么：游戏的名字和做到了几成。很快就好时只画底色，免得字一闪而过
    pub fn draw(&mut self, out: &wgpu::TextureView, w: u32, h: u32) {
        let u = &mut self.ui;
        u.size = vec2(w as f32, h as f32);
        u.scale = (h as f32 / 900.0).max(0.6);
        u.q.clear();
        let (cx, cy) = (u.w() / 2.0, u.h() / 2.0);
        u.rect(0.0, 0.0, u.w(), u.h(), 0.0, [0.030, 0.045, 0.060, 1.0]);
        if !self.kept || self.began.elapsed().as_secs_f32() > 0.6 {
            let mut mid = |y: f32, px: f32, c: [f32; 4], s: &str| {
                let x = cx - u.width(s, px) / 2.0;
                u.label(x, y, px, c, s);
            };
            mid(cy - 92.0, 54.0, [0.98, 0.76, 0.36, 1.0], "灰湾岛");
            mid(cy + 46.0, 17.0, [0.86, 0.87, 0.86, 1.0], "正在为这块显卡准备画面");
            if !self.kept && self.hands.dev.features().contains(wgpu::Features::PIPELINE_CACHE) {
                mid(cy + 74.0, 14.0, [0.60, 0.63, 0.65, 1.0], "只有第一次启动和更新以后要等这几秒");
            }
            let k = self.done.load(Ordering::Relaxed) as f32 / setup::PIPES as f32;
            u.rect(cx - 160.0, cy + 16.0, 320.0, 6.0, 3.0, [1.0, 1.0, 1.0, 0.14]);
            u.rect(cx - 160.0, cy + 16.0, 320.0 * k.clamp(0.02, 1.0), 6.0, 3.0, [0.93, 0.70, 0.30, 0.96]);
        }
        let g = Globals { screen: vec4(w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32), ..Zeroable::zeroed() };
        self.hands.queue.write_buffer(&self.hands.globals, 0, bytemuck::bytes_of(&g));
        let n = self.hands.send(&mut self.ui);
        let mut enc = self.hands.dev.create_command_encoder(&Default::default());
        {
            let mut ps = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: out,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            self.hands.draw(&mut ps, n);
        }
        self.hands.queue.submit([enc.finish()]);
    }
}
