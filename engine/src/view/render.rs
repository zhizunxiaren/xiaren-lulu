//! 自研渲染器（wgpu）：阴影、HDR、环境光遮蔽、草、液面、粒子、泛光、抗锯齿和界面。
//! 每帧直接读取模拟状态：温度决定发光，含水决定深浅，烧焦程度决定颜色。
//!
//! 这里是对外的类型和一帧的主线，每一步在各自的文件里：
//! `boot` 开机，`setup` 建缓冲和管线，`sky` 天光和取景，`land` 地表，`parts` 部件，`soft` 绳子和布，`mesh` 网格，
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
mod basin;
mod boot;
mod cache;
mod clock;
mod fault;
mod land;
pub(in crate::view) use land::cut;
mod mesh;
mod panel;
mod parts;
mod passes;
mod recode;
mod setup;
mod shot;
mod sky;
mod soft;
mod steady;
mod ui;
pub mod vein;

pub use boot::Boot;
use boot::Hands;
use cache::Cache;
use clock::{Clock, Drawn};
pub use fault::Fault;
use fault::Alarm;
use land::Land;
use mesh::{cells, meshes, share};
pub use panel::Panel;
use parts::Parts;
use passes::{Onto, Rec, Scene};
pub use setup::Card;
use setup::{tex, Forge, Pipes, Target};
use sky::{frame, lens, Frame, Globals};
use steady::{Mesh, Step, Still, Trail};
pub use recode::{code, proof, NAMES as SHADERS};
pub use ui::{Text, Ui, UiInst, Words};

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
    field: wgpu::Buffer,
    liquid: wgpu::Buffer,
    zone: wgpu::Buffer,
    vista: Vista,
    /// 草被踩倒的痕迹
    tread: wgpu::Buffer,
    /// 痕迹整张传过一次了
    laid: bool,
    /// 远处用的粗模型
    low: [Range<u32>; 3],
    shadow: wgpu::TextureView,
    wide: wgpu::TextureView,
    bg: wgpu::BindGroup,
    bg_shadow: wgpu::BindGroup,
    bg_post: wgpu::BindGroup,
    hands: Hands,
    depth_l: wgpu::BindGroupLayout,
    slide_l: wgpu::BindGroupLayout,
    forms: setup::Forms,
    /// 正在后台重编的显卡程序
    redo: Option<recode::Redo>,
    coded: [String; 2],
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
    /// 每格是不是属于海、池子这样的大水面，和第几步算的，见 basin.rs
    basin: (std::sync::Arc<Vec<bool>>, u64),
    /// 显存里现在的内容，按显存里的位置放：每个区块先是地表，再是液体
    sent: Vec<Vec4>,
    /// 变过的地表先一次写进这里，再一段段抄到位：什么、从哪、到哪、多长（字节）
    relay: Option<wgpu::Buffer>,
    pack: Vec<u8>,
    copies: Vec<(land::Dst, u64, u64, u64)>,
    /// 轮到哪个区块，上次画的时候世界走到第几步
    cursor: usize,
    ticks: u64,
    inst: wgpu::Buffer,
    fx: wgpu::Buffer,
    /// 烟和火正厚得要画在小画布上
    thick: bool,
    hulls: wgpu::Buffer,
    hull_at: u32,
    hull_map: HashMap<usize, (Arc<Hull>, Range<u32>)>,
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
    /// 镜头周围的风，草和树照着它倒
    pub breeze: crate::view::breeze::Breeze,
    /// 这个人要看得见：镜头和人之间的部件只留影子，不画出来
    pub reveal: Option<Vec3>,
    /// 刚撞过、正一弹一弹的部件：往哪边扁、扁了几成。fx.rs 每帧给
    /// 哪些部件挪开一点画：壁被里头的气撑得往外鼓
    pub nudge: std::collections::HashMap<usize, Vec3>,
    /// 选中的部件蒙上一层亮色：什么颜色、蒙几成
    pub tint: std::collections::HashMap<usize, ([f32; 3], f32)>,
    /// 没混匀的花纹钉在哪
    veins: vein::Veins,
    pub wobble: std::collections::HashMap<usize, (Vec3, f32)>,
    /// 眼前发黑几成，从画面边缘往里漫；1 是全黑。界面不受影响
    pub dim: f32,
    /// 地方的气氛各有几成：桦溪的秋天、雪山的冷、沙漠的沙尘、沼泽的瘴气
    pub air: [f32; 4],
    /// 火山灰和烟熏的天有几成
    pub scorch: f32,
    /// 草木发黄的地方：中心，黄到多远、多远以外不黄。都是 0 就没有
    pub fall: Vec4,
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
    /// 刚读回来的，由看耗时的人收走
    took: Vec<Drawn>,
    /// 换内部分辨率时，新画布先在后台备好再换上，这期间照旧的大小画。不开就当场换
    pub smooth: bool,
    /// 后台正在备的画布，和现在的画布是照多大的窗口配的
    coming: Option<std::sync::mpsc::Receiver<Target>>,
    fitted: (u32, u32),
    /// 另外拍照用的画布
    spare: Option<Target>,
    /// 只做处理器这边的活，不让显卡画。量帧间隔时用
    pub dry: bool,
}

/// 显卡是哪一类
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Power {
    /// 没有显卡，是处理器在画
    None,
    /// 和处理器做在一起的
    Weak,
    Strong,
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
        if !std::mem::replace(&mut self.laid, true) {
            t.renew();
        }
        t.send(|at, b| self.queue.write_buffer(&self.tread, at, b));
    }
    pub fn draw(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], out: &wgpu::TextureView, ow: u32, oh: u32) {
        let (w, h) = self.fit_target(ow, oh);
        if let Some(c) = &mut self.clock {
            // 没人收的时候别越攒越多
            if self.took.len() > 4000 {
                self.took.clear();
            }
            for (d, l) in c.collect() {
                self.gpu.frame(&l);
                self.took.push(d);
            }
        }
        let fresh = self.target.as_mut().and_then(|t| t.still.as_mut()).is_none_or(|s| std::mem::take(&mut s.fresh));
        let step = self.trail.step(self.steady, fresh, view, sim.stream.uid, w, h);
        let (f, mut g) = frame(sim, view, lights, self.tier(), (self.air, self.scorch, self.fall), &step, w, h);
        g.up.w = self.dim.clamp(0.0, 1.0);
        (g.gale, g.roll, g.gust) = self.breeze.sheet();
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        g.screen = vec4(ow as f32, oh as f32, 1.0 / ow as f32, 1.0 / oh as f32);
        self.queue.write_buffer(&self.hands.globals, 0, bytemuck::bytes_of(&g));
        time("·传地表", || self.upload_land(sim, f.eye));
        let (woods, groves) = time("·挑远景", || self.vista.prepare(&self.queue, sim, f.eye, &|p, r| f.sees(p, r)));
        let land = self.pick_land(sim, &f);
        let parts = time("·挑部件", || self.pick_parts(sim, &f));
        // 从远到近排着：装不下时少的是最远的
        let fx = &fx[fx.len().saturating_sub(MAX_FX)..];
        let kept = thin(fx, view, w as f32 / h as f32);
        let fx = kept.as_deref().unwrap_or(fx);
        let (nfx, mut haze) = (fx.len(), 0);
        if nfx > 0 {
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
        let nui = self.hands.send(&mut self.ui);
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
/// 画面分成这么多块，每块里烟和火叠到多厚就不再往后画
const TILES: (usize, usize) = (16, 9);
/// 前面的已经把后面遮得只剩百分之一
const SOLID: f32 = 4.6;
/// 再薄也最多叠这么多层，显卡用时才有个顶
const LAYERS: u32 = 40;
/// 给烟和火的层数设上限：看不见的那些不画。都看得见时是 None，一个也不动
fn thin(fx: &[FxInst], v: &View, aspect: f32) -> Option<Vec<FxInst>> {
    if fx.iter().filter(|i| misty(i)).count() <= LAYERS as usize / 2 {
        return None;
    }
    let t = (v.fov.to_radians() * 0.5).tan();
    let right = v.dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(v.dir);
    let mut tiles = [(0.0f32, 0u32); TILES.0 * TILES.1];
    let mut keep = vec![true; fx.len()];
    let mut lost = false;
    for (n, i) in fx.iter().enumerate().rev().filter(|x| misty(x.1)) {
        let d = Vec3::from_slice(&i.ps[..3]) - v.eye;
        let z = d.dot(v.dir);
        if z < 0.05 {
            continue;
        }
        // 圆心和半径，按块算。火舌是竖着的长条，照长的一边算，宁可多画
        let one = TILES.1 as f32 / (2.0 * t * z);
        let mid = vec2(TILES.0 as f32 * 0.5 + d.dot(right) * one * TILES.0 as f32 / TILES.1 as f32 / aspect, TILES.1 as f32 * 0.5 - d.dot(up) * one);
        let r = i.ps[3] * one * if i.k[0] == 0.0 { 2.1 } else { 1.0 };
        let span = |c: f32, max: usize| (c - r).floor().clamp(0.0, max as f32) as usize..(c + r).ceil().clamp(0.0, max as f32) as usize;
        let (xs, ys) = (span(mid.x, TILES.0), span(mid.y, TILES.1));
        let all = || ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y)));
        if all().all(|(x, y)| tiles[y * TILES.0 + x].0 > SOLID || tiles[y * TILES.0 + x].1 >= LAYERS) {
            // 画面外面的也到这里，不画正好
            (keep[n], lost) = (false, true);
            continue;
        }
        for (x, y) in all() {
            let k = &mut tiles[y * TILES.0 + x];
            // 越靠边越薄
            let far = vec2(x as f32 + 0.5, y as f32 + 0.5).distance(mid) / r.max(1e-3);
            if far < 1.0 {
                k.1 += 1;
                // 烟团中间也有虚的地方，打个折；光晕只加亮，不遮
                k.0 += if i.k[0] == 2.0 { 0.0 } else { i.c[3].clamp(0.0, 1.0) * (1.0 - far) * 0.9 };
            }
        }
    }
    lost.then(|| fx.iter().zip(keep).filter(|x| x.1).map(|x| *x.0).collect())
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
    /// 铺满画面的烟再多，画的层数也有顶；稀稀拉拉的一个也不少，火星都留着
    #[test]
    fn endless_smoke_has_a_ceiling() {
        let v = View { eye: Vec3::ZERO, dir: Vec3::NEG_Z, fov: 60.0, hour: 12.0, time: 0.0 };
        let puffs = |n: usize, a: f32, kind: f32| -> Vec<FxInst> {
            let one = |k: usize| {
                let z = 12.0 - 10.0 * k as f32 / n as f32;
                let at = |s: f32| ((k as f32 * s).fract() * 2.0 - 1.0) * z;
                FxInst { ps: [at(0.618), at(0.755) * 0.6, -z, z * 0.35], c: [0.3, 0.3, 0.3, a], k: [kind, 0.0, 0.0, 0.0], vel: [0.0; 4] }
            };
            (0..n).map(one).collect()
        };
        for (n, a) in [(900, 0.5), (5000, 0.5), (5000, 0.03)] {
            let l = puffs(n, a, 1.0);
            let left = thin(&l, &v, 16.0 / 9.0).unwrap();
            let layers = cover(&left, &v, 16.0 / 9.0);
            println!("{n} 团，浓 {a}：{:.0} 层减到 {layers:.0} 层", cover(&l, &v, 16.0 / 9.0));
            assert!(layers < 1.8 * LAYERS as f32);
            // 留下的是近的，次序没变
            assert_eq!(left.last().unwrap().ps, l.last().unwrap().ps);
            assert!(left.windows(2).all(|w| w[0].ps[2] <= w[1].ps[2]));
        }
        assert!(thin(&puffs(60, 0.3, 1.0), &v, 16.0 / 9.0).is_none());
        assert!(thin(&puffs(5000, 1.0, 3.0), &v, 16.0 / 9.0).is_none());
    }
}
