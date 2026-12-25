//! 窗口里的画布：打开显卡、等一张能画的画布、窗口和显示器变了就重新配。
//! 显卡掉线以后整个扔掉，再 `open` 一个。
use std::sync::Arc;
use std::time::Duration;

use engine::base::meter::time;
use engine::view::render::{instance, Boot};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

/// 编好的显卡程序放在这里，删掉也没关系。别放进存档的文件夹
const STORE: &str = "cache";
/// 连着这么多次等不到画布，就把画布重新建一个
const PATIENCE: u32 = 100;

/// 各项按写的次序放掉：先放画布上的一张，再放画布
pub struct Glass {
    /// 下一帧要画的画布。画完一帧就先等好，等的时候不占着按键
    next: Option<wgpu::SurfaceTexture>,
    surface: Option<wgpu::Surface<'static>>,
    inst: wgpu::Instance,
    ad: wgpu::Adapter,
    /// 走的是哪一种
    pub kind: wgpu::Backends,
    win: Arc<Window>,
    pub cfg: wgpu::SurfaceConfiguration,
    misses: u32,
    /// 换了几次画布还没等到一张能画的
    renewed: u32,
    /// 画布怎么也建不起来，要连显卡一起重新开
    pub broken: Option<String>,
}
impl Glass {
    /// 打开显卡。优先 Vulkan，不行再用 DirectX 12、OpenGL。环境变量 WGPU_BACKEND=dx12 只试这一种；
    /// skip 是刚才打开了却没准备成的，放到最后
    pub fn open(win: &Arc<Window>, el: &ActiveEventLoop, skip: wgpu::Backends) -> Result<(Glass, Boot), String> {
        let mut why = String::new();
        let only = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all());
        let mut list = [wgpu::Backends::VULKAN, wgpu::Backends::DX12, wgpu::Backends::GL];
        list.sort_by_key(|b| skip.contains(*b));
        for b in list.into_iter().filter(|b| only.contains(*b)) {
            let inst = instance(Some(Box::new(el.owned_display_handle())), b);
            match Glass::on(win, inst, b) {
                Ok(r) => return Ok(r),
                Err(e) => why += &format!("{b:?}：{e}\n"),
            }
        }
        Err(why)
    }
    fn on(win: &Arc<Window>, inst: wgpu::Instance, kind: wgpu::Backends) -> Result<(Glass, Boot), String> {
        let s = inst.create_surface(win.clone()).map_err(|e| e.to_string())?;
        let b = Boot::open(Some(&s), &inst, None, Some(STORE.as_ref()))?;
        let size = win.inner_size();
        let caps = s.get_capabilities(b.adapter());
        let mut cfg = s.get_default_config(b.adapter(), size.width.max(1), size.height.max(1)).ok_or("显示器不支持")?;
        cfg.format = b.format();
        cfg.view_formats = vec![];
        cfg.desired_maximum_frame_latency = 2;
        cfg.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoVsync };
        let ad = b.adapter().clone();
        let mut g = Glass { next: None, surface: Some(s), inst, ad, kind, win: win.clone(), cfg, misses: 0, renewed: 0, broken: None };
        g.fit(b.dev());
        // 刚打开就掉了：画布没配成，再去要它会当场出错
        match b.fault() {
            Some(f) => Err(f.why.clone()),
            None => Ok((g, b)),
        }
    }
    /// 照窗口现在的大小重新配画布；最小化了就不动
    pub fn fit(&mut self, dev: &wgpu::Device) {
        let size = self.win.inner_size();
        // 换大小之前要先放开旧的画布
        self.next = None;
        if size.width > 0 && size.height > 0 {
            let most = dev.limits().max_texture_dimension_2d;
            (self.cfg.width, self.cfg.height) = (size.width.min(most), size.height.min(most));
            if let Some(s) = &self.surface {
                s.configure(dev, &self.cfg);
            }
        }
    }
    /// 一张能画的画布。窗口刚变过、暂时等不到时是 None，这一帧先不画
    pub fn take(&mut self, dev: &wgpu::Device) -> Option<wgpu::SurfaceTexture> {
        let t = self.next.take().or_else(|| self.wait(dev));
        if t.is_none() {
            // 屏幕关着、锁屏时一直等不到，别占着处理器空转
            std::thread::sleep(Duration::from_millis(10));
        }
        t
    }
    /// 画好的一张送上屏幕
    pub fn show(&self, q: &wgpu::Queue, t: wgpu::SurfaceTexture) {
        self.win.pre_present_notify();
        q.present(t);
    }
    /// 先把下一张等好
    pub fn ahead(&mut self, dev: &wgpu::Device) {
        self.next = self.wait(dev);
    }
    fn wait(&mut self, dev: &wgpu::Device) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as C;
        let got = time("等画布", || self.surface.as_ref().map(|s| s.get_current_texture()));
        if let Some(C::Success(t) | C::Suboptimal(t)) = got {
            (self.misses, self.renewed) = (0, 0);
            return Some(t);
        }
        self.misses += 1;
        match got {
            Some(C::Outdated) if self.misses < PATIENCE => self.fit(dev),
            // 屏幕关着或者窗口被挡住，等着就好
            Some(C::Occluded | C::Timeout) => {}
            Some(C::Validation) if self.misses < PATIENCE => {}
            _ => self.renew(dev),
        }
        None
    }
    /// 显卡还好好的，只是画布没了：换一个
    fn renew(&mut self, dev: &wgpu::Device) {
        self.misses = 0;
        self.renewed += 1;
        self.surface = None;
        if self.renewed > 20 {
            self.broken = Some("画布一直用不了".into());
            return;
        }
        match self.inst.create_surface(self.win.clone()) {
            Ok(s) if s.get_capabilities(&self.ad).formats.contains(&self.cfg.format) => {
                self.surface = Some(s);
                self.fit(dev);
            }
            Ok(_) => self.broken = Some("换了显示器，原来的显卡接不上它".into()),
            Err(e) => self.broken = Some(format!("画布没了：{e}")),
        }
    }
}
