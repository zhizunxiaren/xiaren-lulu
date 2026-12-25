//! 自研渲染器（wgpu）：阴影、HDR、环境光遮蔽、草、液面、粒子、泛光、抗锯齿和界面。
//! 每帧直接读取模拟状态：温度决定发光，含水决定深浅，烧焦程度决定颜色。
//!
//! 这里是对外的类型和一帧的主线，每一步在各自的文件里：
//! `setup` 建缓冲和管线，`sky` 天光和取景，`land` 地表，`parts` 部件，`soft` 绳子和布，`mesh` 网格，
//! `passes` 各个画面通道，`steady` 多帧合成，`ui` 界面和文字，`clock` 显卡计时，`panel` 耗时面板和日志，`shot` 截图。
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use rapier3d::glamx::glam::camera::rh::{proj::directx as proj, view::look_to_mat4};
use wgpu::util::DeviceExt;

use crate::view::vista::{Seen, Vista};
use crate::view::icon::SIDE;
use crate::world::field::{B, CELL, N, NB};
use crate::content::geom::{Hull, Shape};
use crate::base::math::*;
use crate::base::meter::{time, Meter};
use crate::content::matter::{Material, Phase};
use crate::world::sim::{Part, Sim};
use crate::world::soft::{Sheet, Strand};
mod cache;
mod clock;
mod land;
pub(in crate::view) use land::cut;
mod mesh;
mod panel;
mod parts;
mod passes;
mod setup;
mod shot;
mod sky;
mod soft;
mod steady;
mod ui;

use cache::Cache;
use clock::Clock;
use land::Land;
use mesh::{cells, meshes, share};
pub use panel::Panel;
use parts::Parts;
use passes::{Onto, Rec, Scene};
use setup::{tex, Pipes, Target};
use sky::{frame, lens, Frame, Globals};
use steady::{Mesh, Step, Still, Trail};
pub use ui::{Text, Ui, UiInst};

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const LDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// 动着的东西在画面上另外挪了多少
const SLIDE: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ATLAS: u32 = 2048;
const MAX_INST: usize = 20000;
const MAX_FX: usize = 5000;
const MAX_UI: usize = 30000;
const HULL_VERTS: usize = 1 << 18;
/// 软布的顶点接在碎块后面，每帧重写
const SOFT_VERTS: usize = 1 << 16;
const BLOOM: usize = 5;
/// 远裁剪面，和着色器里的 eye() 一致
const FAR: f32 = 2600.0;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Inst {
    pub pt: [f32; 4],
    pub q: [f32; 4],
    pub sl: [f32; 4],
    pub ct: [f32; 4],
    pub st: [f32; 4],
}
/// 粒子：位置大小、颜色、(种类, 旋转, 种子, 年龄)、速度与拉伸
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FxInst {
    pub ps: [f32; 4],
    pub c: [f32; 4],
    pub k: [f32; 4],
    pub vel: [f32; 4],
}
pub struct View {
    pub eye: Vec3,
    pub dir: Vec3,
    pub fov: f32,
    /// 太阳高度角对应的时间 0..24
    pub hour: f32,
    pub time: f32,
}
#[derive(Clone)]
pub struct Light {
    pub p: Vec3,
    pub r: f32,
    pub c: Vec3,
}
/// 盒子、圆柱、球，再加两种粗一些的球：在画面里小的时候用，看不出差别。最后是边数少的细圆柱，画绳子用
const SHAPES: usize = 6;
const CORD: usize = 5;
type Shapes = [Range<u32>; SHAPES];
/// 通着电的样子，加在外观编号上：LIVE 是会电人的，爬满电弧；FLOW 是电池那样的弱电，只有一道道微光流过
pub const LIVE: u32 = 256;
const FLOW: u32 = 512;
/// 电池每次续 0.6 秒，剩得比这多的就是法杖和雷电
pub const WEAK: f32 = 0.6;
/// 外观编号上再捎上被酸蚀了几成（0..1）和还剩几秒电，着色器里拆开
pub fn mark(look: u32, etch: f32, power: f32) -> u32 {
    look | ((etch.clamp(0.0, 1.0) * 7.0).ceil() as u32) << 5 | if power > WEAK { LIVE } else if power > 0.0 { FLOW } else { 0 }
}
/// 不属于模拟的附加物体（手里的工具）
#[derive(Clone)]
pub struct Extra {
    pub kind: usize,
    pub pos: Vec3,
    pub rot: Quat,
    pub size: Vec3,
    pub color: [f32; 3],
    pub look: u32,
    pub glow: f32,
    pub t: f32,
    /// 湿了几成、烧焦几成
    pub wet: f32,
    pub char: f32,
    /// 圆柱上端相对下端的粗细
    pub taper: f32,
}
pub struct Renderer {
    pub dev: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: String,
    pub adapter_h: wgpu::Adapter,
    pub format: wgpu::TextureFormat,
    p: Pipes,
    globals: wgpu::Buffer,
    globals_ui: wgpu::Buffer,
    field: wgpu::Buffer,
    liquid: wgpu::Buffer,
    zone: wgpu::Buffer,
    vista: Vista,
    /// 草被踩倒的痕迹
    tread: wgpu::Buffer,
    /// 远处用的粗模型
    low: [Range<u32>; 3],
    shadow: wgpu::TextureView,
    wide: wgpu::TextureView,
    bg: wgpu::BindGroup,
    bg_shadow: wgpu::BindGroup,
    bg_post: wgpu::BindGroup,
    bg_ui: wgpu::BindGroup,
    tex_l: wgpu::BindGroupLayout,
    depth_l: wgpu::BindGroupLayout,
    slide_l: wgpu::BindGroupLayout,
    smp: wgpu::Sampler,
    mesh: wgpu::Buffer,
    /// 基本形状的顶点次序；ranges 和 low 是里面的段落
    corners: wgpu::Buffer,
    ranges: Shapes,
    grid: wgpu::Buffer,
    /// 隔一格取一点的地形，画远影用
    sparse: wgpu::Buffer,
    /// 已经上传的是哪一片地形
    seen: (u32, u32),
    corner: (i32, i32),
    /// 每个地形区块的高度范围和有没有液体
    blocks: Vec<(f32, f32, bool)>,
    /// 哪些区块变了还没传
    late: Vec<bool>,
    /// 显存里现在的内容，按显存里的位置放：每个区块先是地表，再是液体
    sent: Vec<Vec4>,
    /// 轮到哪个区块，上次画的时候世界走到第几步
    cursor: usize,
    ticks: u64,
    inst: wgpu::Buffer,
    fx: wgpu::Buffer,
    /// 烟和火正厚得要画在小画布上
    thick: bool,
    uib: wgpu::Buffer,
    hulls: wgpu::Buffer,
    hull_at: u32,
    hull_map: HashMap<usize, (Arc<Hull>, Range<u32>)>,
    atlas: wgpu::Texture,
    /// 东西的小图标
    tray: wgpu::Texture,
    atlas_bg: wgpu::BindGroup,
    target: Option<Target>,
    /// 多帧合成抗锯齿。关掉时每帧单独抹平锯齿
    pub steady: bool,
    trail: Trail,
    moves: wgpu::Buffer,
    pub ui: Ui,
    pub extra: Vec<Extra>,
    /// 不属于模拟的绳子和布
    pub strands: Vec<Strand>,
    pub sheets: Vec<Sheet>,
    /// 这个人要看得见：镜头和人之间的部件只留影子，不画出来
    pub reveal: Option<Vec3>,
    /// 眼前发黑几成，从画面边缘往里漫；1 是全黑。界面不受影响
    pub dim: f32,
    /// 地方的气氛各有几成：桦溪的秋天、雪山的冷、沙漠的沙尘、沼泽的瘴气
    pub air: [f32; 4],
    /// 火山灰和烟熏的天有几成
    pub scorch: f32,
    pub scale: f32,
    /// 指定画质档：0 低 1 中 2 高。不指定时跟着 scale 走
    pub tier: Option<u8>,
    clock: Option<Clock>,
    cache: Option<Cache>,
    /// 显卡程序用的是上次存盘的
    pub kept: bool,
    /// 显卡每一段的耗时。显卡不支持计时就一直是空的
    pub gpu: Meter,
    /// 每几帧量一次显卡，0 不量
    pub every: u32,
    /// 画到第几次了
    turn: u32,
    /// 刚读回来的：第几次画，显卡一共忙了多少毫秒。由看耗时的人收走
    took: Vec<(u32, f32)>,
    /// 只做处理器这边的活，不让显卡画。量帧间隔时用
    pub dry: bool,
}

impl Renderer {
    /// 画质档。内部分辨率降下来时，费时的效果也跟着关：
    /// 2 全开；1 关掉光柱、接触阴影、软阴影和细节起伏；0 再关掉大范围阴影和云的明暗
    pub fn tier(&self) -> u8 {
        self.tier.unwrap_or(if self.scale >= 0.85 { 2 } else if self.scale >= 0.6 { 1 } else { 0 })
    }

    /// 显卡支不支持计时
    pub fn timed(&self) -> bool {
        self.clock.is_some()
    }
    /// 草被踩倒的痕迹变了的几行
    pub fn lay(&mut self, t: &mut crate::view::tread::Tread) {
        t.send(|at, b| self.queue.write_buffer(&self.tread, at, b));
    }
    pub fn draw(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], out: &wgpu::TextureView, ow: u32, oh: u32) {
        let (w, h) = (((ow as f32 * self.scale) as u32).max(64), ((oh as f32 * self.scale) as u32).max(64));
        if self.target.as_ref().is_none_or(|t| t.w != w || t.h != h) {
            self.make_target(w, h);
        }
        self.make_still();
        if let Some(c) = &mut self.clock {
            // 没人收的时候别越攒越多
            if self.took.len() > 4000 {
                self.took.clear();
            }
            for (turn, l) in c.collect() {
                self.gpu.frame(&l);
                self.took.push((turn, l.iter().map(|s| s.1).sum()));
            }
        }
        let fresh = self.target.as_mut().and_then(|t| t.still.as_mut()).is_none_or(|s| std::mem::take(&mut s.fresh));
        let step = self.trail.step(self.steady, fresh, view, sim.stream.uid, w, h);
        let (f, mut g) = frame(sim, view, lights, self.tier(), (self.air, self.scorch), &step, w, h);
        g.up.w = self.dim.clamp(0.0, 1.0);
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        g.screen = vec4(ow as f32, oh as f32, 1.0 / ow as f32, 1.0 / oh as f32);
        self.queue.write_buffer(&self.globals_ui, 0, bytemuck::bytes_of(&g));
        time("·传地表", || self.upload_land(sim, f.eye));
        let (woods, groves) = time("·挑远景", || self.vista.prepare(&self.queue, sim, f.eye, &|p, r| f.sees(p, r)));
        let land = self.pick_land(sim, &f);
        let parts = time("·挑部件", || self.pick_parts(sim, &f));
        let nfx = fx.len().min(MAX_FX);
        let mut haze = 0;
        if nfx > 0 {
            let fx = &fx[..nfx];
            // 所有烟和火加起来盖住几个画面。来回变的时候留一点余地，免得一会儿这样一会儿那样
            let much = cover(fx, view, w as f32 / h as f32);
            self.thick = much > if self.thick { 1.5 } else { 2.5 };
            if self.thick {
                let (a, b): (Vec<FxInst>, Vec<FxInst>) = fx.iter().partition(|i| misty(i));
                haze = a.len();
                self.queue.write_buffer(&self.fx, 0, bytemuck::cast_slice(&[a, b].concat()));
            } else {
                self.queue.write_buffer(&self.fx, 0, bytemuck::cast_slice(fx));
            }
        }
        let nui = self.ui.q.len().min(MAX_UI);
        if nui > 0 {
            self.queue.write_buffer(&self.uib, 0, bytemuck::cast_slice(&self.ui.q[..nui]));
        }
        for (x, y, w, h, b) in self.ui.text.uploads.drain(..) {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &b,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: None },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        for (i, b) in self.ui.icons.uploads.drain(..) {
            let n = SIDE as u32;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.tray,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: i % ui::TRAY * n, y: i / ui::TRAY * n, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &b,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 4), rows_per_image: None },
                wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
            );
        }
        self.turn += 1;
        let timed = self.every > 0 && self.turn % self.every == 0;
        time("·录制", || self.record(&Scene { f: &f, land, parts, woods, groves, nfx, haze, nui }, out, timed));
    }
}
/// 烟、火、光晕这些软的、大的。火星、水滴和波纹不算
fn misty(i: &FxInst) -> bool {
    i.k[0] < 2.5 || i.k[0] == 4.0
}
/// 软的粒子一共要画多少像素，按画面的几倍算
fn cover(fx: &[FxInst], v: &View, aspect: f32) -> f32 {
    let t = (v.fov.to_radians() * 0.5).tan();
    let one = |i: &FxInst| {
        let d = Vec3::from_slice(&i.ps[..3]) - v.eye;
        let z = d.dot(v.dir);
        if z < 0.05 {
            return 0.0;
        }
        // 圆盖住画面的多少，伸出去的不算
        let r = i.ps[3] / (z * t);
        let side = |c: f32, half: f32| ((c + r).min(half) - (c - r).max(-half)).max(0.0) / (2.0 * half);
        let right = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        side(d.dot(right) / (z * t), aspect) * side(d.dot(right.cross(v.dir)) / (z * t), 1.0) * 0.785
    };
    fx.iter().filter(|i| misty(i)).map(one).sum()
}
fn vec3_of(c: [f32; 3]) -> Vec3 {
    Vec3::from_array(c)
}
pub fn instance(display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>, backends: wgpu::Backends) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = backends;
    d.display = display.map(|d| Box::new(d) as _);
    d.backend_options.vulkan.swapchain_kind = d.backend_options.vulkan.swapchain_kind.with_env();
    wgpu::Instance::new(d)
}
/// 画面从哪条路送到屏幕，记进日志。平时走显卡驱动自己的路；
/// 环境变量 WGPU_VULKAN_SWAPCHAIN_KIND=dxgi-hwnd 改走 Windows 的路，用来比较哪条更稳
pub fn route() -> &'static str {
    match wgpu::wgt::VulkanSwapchainKind::from_env() {
        None | Some(wgpu::wgt::VulkanSwapchainKind::Native) => "驱动自己的路",
        Some(_) => "Windows 的路",
    }
}
pub fn all() -> wgpu::Backends {
    wgpu::Backends::all()
}
pub fn shot_format() -> wgpu::TextureFormat {
    LDR
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 站在烟里时软的粒子盖住画面好多遍，要改画半幅；远处的篝火、背后的烟、满天火星都不用
    #[test]
    fn only_thick_smoke_goes_half_size() {
        let v = View { eye: Vec3::ZERO, dir: Vec3::NEG_Z, fov: 60.0, hour: 12.0, time: 0.0 };
        let puffs = |z: f32, size: f32, kind: f32| {
            let one = FxInst { ps: [0.0, 0.0, z, size], k: [kind, 0.0, 0.0, 0.0], ..bytemuck::Zeroable::zeroed() };
            cover(&[one; 40], &v, 16.0 / 9.0)
        };
        let (inside, far, behind, sparks) = (puffs(-1.5, 1.2, 1.0), puffs(-30.0, 0.8, 1.0), puffs(9.0, 1.2, 1.0), puffs(-1.5, 1.2, 3.0));
        println!("烟里 {inside:.1} 遍，远处 {far:.2}，背后 {behind:.2}，火星 {sparks:.2}");
        assert!(inside > 2.5 && far < 0.2 && behind == 0.0 && sparks == 0.0);
    }
}
