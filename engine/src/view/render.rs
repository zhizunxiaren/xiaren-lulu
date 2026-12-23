//! 自研渲染器（wgpu）：阴影、HDR、环境光遮蔽、草、液面、粒子、泛光、抗锯齿和界面。
//! 每帧直接读取模拟状态：温度决定发光，含水决定深浅，烧焦程度决定颜色。
use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use rapier3d::glamx::glam::camera::rh::{proj::directx as proj, view::look_to_mat4};
use wgpu::util::DeviceExt;

use crate::view::vista::Vista;
use crate::world::field::{B, CELL, N, NB};
use crate::content::geom::{Hull, Shape};
use crate::base::math::*;
use crate::content::matter::Phase;
use crate::world::sim::Sim;

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const LDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ATLAS: u32 = 2048;
const MAX_INST: usize = 20000;
const MAX_FX: usize = 5000;
const MAX_UI: usize = 30000;
const HULL_VERTS: usize = 1 << 18;
const BLOOM: usize = 5;
/// 远裁剪面，和着色器里的 eye() 一致
const FAR: f32 = 2600.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    vp: Mat4,
    ivp: Mat4,
    svp: Mat4,
    cam: Vec4,
    sun: Vec4,
    sunc: Vec4,
    amb: Vec4,
    screen: Vec4,
    right: Vec4,
    up: Vec4,
    /// 云量、雨量、地面湿度、闪光
    env: Vec4,
    /// 风、是不是海岛
    wind: Vec4,
    /// 地表窗口左上角的坐标（米），和它在循环缓冲里的位置（格）
    org: Vec4,
    lp: [Vec4; 16],
    lc: [Vec4; 16],
    /// 大范围的粗阴影
    svp2: Mat4,
    /// 清晨的程度、太阳有多低、低处薄雾、画质档
    mood: Vec4,
    /// 天顶颜色、光柱强度
    zen: Vec4,
    /// 地平线颜色、饱和度
    hor: Vec4,
    /// 调色、曝光
    grade: Vec4,
}
/// 一个时刻的天光。画面的气氛全在这张表里调
struct Mood {
    sun: Vec3,
    amb: Vec3,
    zen: Vec3,
    hor: Vec3,
    tint: Vec3,
    sat: f32,
    mist: f32,
}
impl Mood {
    const NOON: Mood = Mood {
        sun: vec3(1.0, 0.93, 0.80),
        amb: vec3(0.36, 0.49, 0.72),
        zen: vec3(0.075, 0.25, 0.66),
        hor: vec3(0.50, 0.74, 0.92),
        tint: vec3(1.0, 1.0, 1.0),
        sat: 1.16,
        mist: 0.0,
    };
    const DAWN: Mood = Mood {
        sun: vec3(1.0, 0.66, 0.47),
        amb: vec3(0.37, 0.43, 0.62),
        zen: vec3(0.20, 0.34, 0.62),
        hor: vec3(1.0, 0.72, 0.62),
        tint: vec3(1.01, 0.99, 1.03),
        sat: 1.08,
        mist: 1.0,
    };
    const DUSK: Mood = Mood {
        sun: vec3(1.18, 0.52, 0.19),
        amb: vec3(0.35, 0.30, 0.45),
        zen: vec3(0.13, 0.16, 0.43),
        hor: vec3(1.15, 0.50, 0.21),
        tint: vec3(1.05, 0.98, 0.94),
        sat: 1.18,
        mist: 0.18,
    };
    const NIGHT: Mood = Mood {
        sun: vec3(0.17, 0.25, 0.44),
        amb: vec3(0.060, 0.092, 0.175),
        zen: vec3(0.006, 0.012, 0.036),
        hor: vec3(0.030, 0.050, 0.105),
        tint: vec3(0.95, 1.0, 1.07),
        sat: 1.02,
        mist: 0.25,
    };
    fn mix(&self, b: &Mood, k: f32) -> Mood {
        let f = |a: f32, b: f32| a + (b - a) * k;
        Mood {
            sun: self.sun.lerp(b.sun, k),
            amb: self.amb.lerp(b.amb, k),
            zen: self.zen.lerp(b.zen, k),
            hor: self.hor.lerp(b.hor, k),
            tint: self.tint.lerp(b.tint, k),
            sat: f(self.sat, b.sat),
            mist: f(self.mist, b.mist),
        }
    }
}
/// 粗阴影盖住镜头周围多远（米）
const WIDE: f32 = 115.0;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vtx {
    p: Vec3,
    n: Vec3,
    ins: Vec3,
}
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
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct UiInst {
    pub r: [f32; 4],
    pub uv: [f32; 4],
    pub c: [f32; 4],
    pub k: [f32; 4],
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
    /// 圆柱上端相对下端的粗细
    pub taper: f32,
}
struct Glyph {
    uv: [f32; 4],
    size: Vec2,
    off: Vec2,
    adv: f32,
}
pub struct Text {
    fonts: Vec<fontdue::Font>,
    glyphs: HashMap<(char, u32), Glyph>,
    cur: (u32, u32, u32),
    uploads: Vec<(u32, u32, u32, u32, Vec<u8>)>,
}
impl Text {
    pub fn new() -> Text {
        let mut fonts = vec![];
        let mut add = |b: &[u8]| {
            if let Ok(f) = fontdue::Font::from_bytes(b, fontdue::FontSettings { scale: 40.0, ..Default::default() }) {
                fonts.push(f);
            }
        };
        add(include_bytes!("../../assets/font.otf"));
        // 自己改内容用到了内置字体没有的字时，借用系统字体
        for p in ["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"] {
            if let Ok(b) = std::fs::read(p) {
                add(&b);
                break;
            }
        }
        Text { fonts, glyphs: HashMap::new(), cur: (1, 1, 0), uploads: vec![] }
    }
    fn glyph(&mut self, c: char, px: u32) -> &Glyph {
        if !self.glyphs.contains_key(&(c, px)) {
            let f = self.fonts.iter().find(|f| f.lookup_glyph_index(c) != 0).unwrap_or(&self.fonts[0]);
            let (m, b) = f.rasterize(c, px as f32);
            let (w, h) = (m.width as u32, m.height as u32);
            if self.cur.0 + w + 1 >= ATLAS {
                self.cur = (1, self.cur.1 + self.cur.2 + 1, 0);
            }
            let (x, y) = (self.cur.0, self.cur.1.min(ATLAS - h - 1));
            self.cur.0 += w + 1;
            self.cur.2 = self.cur.2.max(h);
            if w > 0 {
                self.uploads.push((x, y, w, h, b));
            }
            let k = ATLAS as f32;
            let g = Glyph {
                uv: [x as f32 / k, y as f32 / k, (x + w) as f32 / k, (y + h) as f32 / k],
                size: vec2(w as f32, h as f32),
                off: vec2(m.xmin as f32, -(m.ymin as f32) - h as f32),
                adv: m.advance_width,
            };
            self.glyphs.insert((c, px), g);
        }
        &self.glyphs[&(c, px)]
    }
    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        s.chars().map(|c| self.glyph(c, px.round() as u32).adv).sum()
    }
}
/// 界面绘制列表
pub struct Ui {
    pub q: Vec<UiInst>,
    pub text: Text,
    pub size: Vec2,
    pub scale: f32,
}
impl Ui {
    /// 绘制期间临时占位，避免重复载入字体
    pub fn empty() -> Ui {
        Ui {
            q: vec![],
            text: Text { fonts: vec![], glyphs: HashMap::new(), cur: (1, 1, 0), uploads: vec![] },
            size: Vec2::ONE,
            scale: 1.0,
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
        let s = self.scale;
        self.q.push(UiInst { r: [x * s, y * s, w * s, h * s], uv: [0.0; 4], c, k: [r * s, 0.0, 0.0, 0.0] });
    }
    pub fn label(&mut self, x: f32, y: f32, px: f32, c: [f32; 4], s: &str) -> f32 {
        let k = self.scale;
        let size = (px * k).round();
        let mut cx = (x * k).round();
        let by = (y * k + size * 0.88).round();
        for ch in s.chars() {
            let g = self.text.glyph(ch, size as u32);
            if g.size.x > 0.0 {
                let p = vec2(cx, by) + g.off;
                let r = [p.x.round(), p.y.round(), g.size.x, g.size.y];
                self.q.push(UiInst { r, uv: g.uv, c, k: [0.0, 1.0, 0.0, 0.0] });
            }
            cx += g.adv;
        }
        cx / k - x
    }
    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        let k = self.scale;
        self.text.width(s, px * k) / k
    }
    pub fn w(&self) -> f32 {
        self.size.x / self.scale
    }
    pub fn h(&self) -> f32 {
        self.size.y / self.scale
    }
}

struct Target {
    w: u32,
    h: u32,
    depth: wgpu::TextureView,
    hdr: wgpu::TextureView,
    ao: wgpu::TextureView,
    shaft: wgpu::TextureView,
    ldr: wgpu::TextureView,
    bloom: Vec<wgpu::TextureView>,
    depth_bg: wgpu::BindGroup,
    hdr_bg: wgpu::BindGroup,
    ao_bg: wgpu::BindGroup,
    shaft_bg: wgpu::BindGroup,
    ldr_bg: wgpu::BindGroup,
    tone_bg: wgpu::BindGroup,
    bloom_bg: Vec<wgpu::BindGroup>,
}
struct Pipes {
    shadow: wgpu::RenderPipeline,
    wide: wgpu::RenderPipeline,
    wide_land: wgpu::RenderPipeline,
    near_land: wgpu::RenderPipeline,
    shaft: wgpu::RenderPipeline,
    shaft_add: wgpu::RenderPipeline,
    part: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    far: wgpu::RenderPipeline,
    grass: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    fx: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    ao_apply: wgpu::RenderPipeline,
    first: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    tone: wgpu::RenderPipeline,
    fxaa: wgpu::RenderPipeline,
    ui: wgpu::RenderPipeline,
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
    /// 远处用的粗模型
    low: [std::ops::Range<u32>; 3],
    shadow: wgpu::TextureView,
    wide: wgpu::TextureView,
    bg: wgpu::BindGroup,
    bg_shadow: wgpu::BindGroup,
    bg_post: wgpu::BindGroup,
    bg_ui: wgpu::BindGroup,
    tex_l: wgpu::BindGroupLayout,
    depth_l: wgpu::BindGroupLayout,
    smp: wgpu::Sampler,
    mesh: wgpu::Buffer,
    ranges: [std::ops::Range<u32>; 3],
    grid: wgpu::Buffer,
    /// 已经上传的是哪一片地形
    seen: (u32, u32),
    corner: (i32, i32),
    /// 每个地形区块的高度范围和有没有液体
    blocks: Vec<(f32, f32, bool)>,
    inst: wgpu::Buffer,
    fx: wgpu::Buffer,
    uib: wgpu::Buffer,
    hulls: wgpu::Buffer,
    hull_at: u32,
    hull_map: HashMap<usize, (Arc<Hull>, std::ops::Range<u32>)>,
    atlas: wgpu::Texture,
    atlas_bg: wgpu::BindGroup,
    target: Option<Target>,
    pub ui: Ui,
    pub extra: Vec<Extra>,
    pub scale: f32,
    /// 指定画质档：0 低 1 中 2 高。不指定时跟着 scale 走
    pub tier: Option<u8>,
}

/// 基本形状：圆柱的边数和段数、球的细分次数
fn meshes(n: usize, rings: usize, fine: usize) -> (Vec<Vtx>, [std::ops::Range<u32>; 3]) {
    let mut v: Vec<Vtx> = vec![];
    let tri = |v: &mut Vec<Vtx>, mut t: [Vtx; 3]| {
        let n = (t[1].p - t[1].ins * 0.1 - t[0].p + t[0].ins * 0.1).cross(t[2].p - t[2].ins * 0.1 - t[0].p + t[0].ins * 0.1);
        if n.dot(t[0].n + t[1].n + t[2].n) < 0.0 {
            t.swap(1, 2);
        }
        v.extend(t);
    };
    // 倒角盒子：每个角 3 个点，分属 3 个面
    let c = |s: Vec3, a: usize| {
        let mut ins = s;
        ins[a] = 0.0;
        Vtx { p: s, n: Vec3::AXES[a] * s[a], ins }
    };
    let sg = [-1.0, 1.0];
    for a in 0..3 {
        let (b, d) = ((a + 1) % 3, (a + 2) % 3);
        let mk = |x: f32, y: f32, z: f32| {
            let mut s = Vec3::ZERO;
            s[a] = x;
            s[b] = y;
            s[d] = z;
            s
        };
        for x in sg {
            let q = [mk(x, -1.0, -1.0), mk(x, 1.0, -1.0), mk(x, 1.0, 1.0), mk(x, -1.0, 1.0)].map(|s| c(s, a));
            tri(&mut v, [q[0], q[1], q[2]]);
            tri(&mut v, [q[0], q[2], q[3]]);
            for y in sg {
                // 沿 d 方向的棱，连接 a 面和 b 面
                let (s0, s1) = (mk(x, y, -1.0), mk(x, y, 1.0));
                tri(&mut v, [c(s0, a), c(s1, a), c(s1, b)]);
                tri(&mut v, [c(s0, a), c(s1, b), c(s0, b)]);
            }
        }
    }
    for i in 0..8 {
        let s = vec3(sg[i & 1], sg[i >> 1 & 1], sg[i >> 2 & 1]);
        tri(&mut v, [c(s, 0), c(s, 1), c(s, 2)]);
    }
    let r0 = 0..v.len() as u32;
    let p = |i: usize, y: f32| {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        vec3(a.cos(), y, a.sin())
    };
    for i in 0..n {
        for k in 0..rings {
            let (y0, y1) = (k as f32 / rings as f32 * 2.0 - 1.0, (k + 1) as f32 / rings as f32 * 2.0 - 1.0);
            let m = |i, y| Vtx { p: p(i, y), n: p(i, 0.0), ins: Vec3::ZERO };
            tri(&mut v, [m(i, y0), m(i + 1, y0), m(i + 1, y1)]);
            tri(&mut v, [m(i, y0), m(i + 1, y1), m(i, y1)]);
        }
        for y in sg {
            let m = |q| Vtx { p: q, n: Vec3::Y * y, ins: Vec3::ZERO };
            tri(&mut v, [m(Vec3::Y * y), m(p(i, y)), m(p(i + 1, y))]);
        }
    }
    let r1 = r0.end..v.len() as u32;
    // 细分八面体球
    let mut t: Vec<[Vec3; 3]> = vec![];
    for i in 0..8 {
        t.push([Vec3::X * sg[i & 1], Vec3::Y * sg[i >> 1 & 1], Vec3::Z * sg[i >> 2 & 1]]);
    }
    for _ in 0..fine {
        t = t
            .into_iter()
            .flat_map(|[a, b, c]| {
                let (d, e, f) = ((a + b).normalize(), (b + c).normalize(), (a + c).normalize());
                [[a, d, f], [d, b, e], [f, e, c], [d, e, f]]
            })
            .collect();
    }
    for q in t {
        tri(&mut v, q.map(|p| Vtx { p, n: p, ins: Vec3::ZERO }));
    }
    let r2 = r1.end..v.len() as u32;
    (v, [r0, r1, r2])
}

impl Renderer {
    pub fn new(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>) -> Result<Renderer, String> {
        let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| format!("找不到可用的显卡：{e}"))?;
        let info = ad.get_info();
        let fmt = out.or_else(|| {
            let c = surface?.get_capabilities(&ad);
            c.formats.iter().copied().find(|f| *f == f.remove_srgb_suffix()).or(c.formats.first().copied())
        });
        let fmt = fmt.ok_or("显示器不支持所需的颜色格式")?;
        let (dev, queue) = pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits { max_texture_dimension_2d: 8192, ..Default::default() }
                .using_resolution(ad.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("显卡初始化失败：{e}"))?;
        let buf = |n: usize, u: wgpu::BufferUsages| {
            dev.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: n as u64,
                usage: u | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        let gs = std::mem::size_of::<Globals>();
        let (globals, globals_ui) = (buf(gs, U::UNIFORM), buf(gs, U::UNIFORM));
        let (field, liquid) = (buf(N * N * 32, U::STORAGE), buf(N * N * 16, U::STORAGE));
        let zone = buf(N * N * 4, U::STORAGE);
        let vista = Vista::new(&dev, &queue);
        let sh = dev.create_texture(&tex(2048, 2048, DEPTH));
        let shadow = sh.create_view(&Default::default());
        let wide = dev.create_texture(&tex(2048, 2048, DEPTH)).create_view(&Default::default());
        let sc = dev.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let smp = dev.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let e = |b: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry { binding: b, visibility: vf, ty, count: None };
        let ub = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let sb = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let dt = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let ft = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let lay = |en: &[wgpu::BindGroupLayoutEntry]| {
            dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: en })
        };
        let main_l = lay(&[
            e(0, ub),
            e(1, sb),
            e(2, dt),
            e(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            e(4, sb),
            e(5, sb),
            e(6, sb),
            e(7, dt),
        ]);
        let shadow_l = lay(&[e(0, ub), e(1, sb)]);
        let post_l = lay(&[e(0, ub)]);
        let depth_l = lay(&[e(0, dt)]);
        let tex_l = lay(&[e(0, ft), e(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)), e(2, ft)]);
        let bind = |l: &wgpu::BindGroupLayout, r: Vec<wgpu::BindingResource>| {
            let en: Vec<_> =
                r.into_iter().enumerate().map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r }).collect();
            dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: l, entries: &en })
        };
        let bg = bind(
            &main_l,
            vec![
                globals.as_entire_binding(),
                field.as_entire_binding(),
                wgpu::BindingResource::TextureView(&shadow),
                wgpu::BindingResource::Sampler(&sc),
                liquid.as_entire_binding(),
                zone.as_entire_binding(),
                vista.far.as_entire_binding(),
                wgpu::BindingResource::TextureView(&wide),
            ],
        );
        let bg_shadow = bind(&shadow_l, vec![globals.as_entire_binding(), field.as_entire_binding()]);
        let bg_post = bind(&post_l, vec![globals.as_entire_binding()]);
        let bg_ui = bind(&post_l, vec![globals_ui.as_entire_binding()]);
        let atlas = dev.create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..tex(ATLAS, ATLAS, wgpu::TextureFormat::R8Unorm)
        });
        let av = atlas.create_view(&Default::default());
        let atlas_bg = bind(
            &tex_l,
            vec![
                wgpu::BindingResource::TextureView(&av),
                wgpu::BindingResource::Sampler(&smp),
                wgpu::BindingResource::TextureView(&av),
            ],
        );

        // ── 管线 ──
        let module = |s: &str| {
            dev.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(s.to_string().into()),
            })
        };
        let (scene, post) = (module(include_str!("scene.wgsl")), module(include_str!("post.wgsl")));
        let pl = |l: &[Option<&wgpu::BindGroupLayout>]| {
            dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: l,
                immediate_size: 0,
            })
        };
        let l_main = pl(&[Some(&main_l)]);
        let l_soft = pl(&[Some(&main_l), Some(&depth_l)]);
        let l_shadow = pl(&[Some(&shadow_l)]);
        let l_post = pl(&[Some(&post_l), Some(&tex_l)]);
        let l_ao = pl(&[Some(&post_l), Some(&tex_l), Some(&depth_l)]);
        let va = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
        let ia = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
        let fa = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let geo = [
            Some(wgpu::VertexBufferLayout { array_stride: 36, step_mode: wgpu::VertexStepMode::Vertex, attributes: &va }),
            Some(wgpu::VertexBufferLayout { array_stride: 80, step_mode: wgpu::VertexStepMode::Instance, attributes: &ia }),
        ];
        let quads = [Some(wgpu::VertexBufferLayout {
            array_stride: 64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &fa,
        })];
        let na = wgpu::vertex_attr_array![0 => Float32x4];
        let nodes = [Some(wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &na })];
        let over = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let mul = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        #[derive(Clone, Copy, PartialEq)]
        enum Z {
            Off,
            Write,
            Read,
            Sky,
        }
        let pipe = |m: &wgpu::ShaderModule,
                    l: &wgpu::PipelineLayout,
                    vs: &str,
                    fs: Option<(&str, wgpu::TextureFormat, Option<wgpu::BlendState>)>,
                    bufs: &[Option<wgpu::VertexBufferLayout>],
                    z: Z,
                    cull: bool,
                    strip: bool| {
            let targets = fs.map(|f| {
                [Some(wgpu::ColorTargetState { format: f.1, blend: f.2, write_mask: wgpu::ColorWrites::ALL })]
            });
            let bias = if fs.is_none() {
                wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 }
            } else {
                Default::default()
            };
            dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(l),
                vertex: wgpu::VertexState {
                    module: m,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: bufs,
                },
                primitive: wgpu::PrimitiveState {
                    topology: if strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    cull_mode: cull.then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: (z != Z::Off).then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(z == Z::Write),
                    depth_compare: Some(if z == Z::Sky {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Less
                    }),
                    stencil: Default::default(),
                    bias,
                }),
                multisample: Default::default(),
                fragment: fs.map(|f| wgpu::FragmentState {
                    module: m,
                    entry_point: Some(f.0),
                    compilation_options: Default::default(),
                    targets: targets.as_ref().unwrap(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let rg8 = wgpu::TextureFormat::Rg8Unorm;
        let p = Pipes {
            shadow: pipe(&scene, &l_shadow, "vs_shadow", None, &geo, Z::Write, false, false),
            wide: pipe(&scene, &l_shadow, "vs_wide", None, &geo, Z::Write, false, false),
            wide_land: pipe(&scene, &l_shadow, "vs_wide_land", None, &[], Z::Write, false, false),
            near_land: pipe(&scene, &l_shadow, "vs_near_land", None, &[], Z::Write, false, false),
            shaft: pipe(&post, &l_ao, "vs", Some(("shaft", HDR, None)), &[], Z::Off, false, false),
            shaft_add: pipe(&post, &l_post, "vs", Some(("shaft_add", HDR, Some(add))), &[], Z::Off, false, false),
            part: pipe(&scene, &l_main, "vs_part", Some(("fs_part", HDR, None)), &geo, Z::Write, true, false),
            ground: pipe(&scene, &l_main, "vs_ground", Some(("fs_ground", HDR, None)), &[], Z::Write, false, false),
            far: pipe(&scene, &l_main, "vs_far", Some(("fs_far", HDR, None)), &nodes, Z::Write, false, false),
            grass: pipe(&scene, &l_main, "vs_grass", Some(("fs_grass", HDR, None)), &[], Z::Write, false, false),
            sky: pipe(&scene, &l_main, "vs_full", Some(("fs_sky", HDR, None)), &[], Z::Sky, false, false),
            water: pipe(&scene, &l_soft, "vs_water", Some(("fs_water", HDR, Some(over))), &[], Z::Read, false, false),
            glass: pipe(&scene, &l_main, "vs_part", Some(("fs_glass", HDR, Some(over))), &geo, Z::Read, true, false),
            fx: pipe(&scene, &l_soft, "vs_fx", Some(("fs_fx", HDR, Some(over))), &quads, Z::Read, false, true),
            ao: pipe(&post, &l_ao, "vs", Some(("ao", rg8, None)), &[], Z::Off, false, false),
            ao_apply: pipe(&post, &l_post, "vs", Some(("ao_apply", HDR, Some(mul))), &[], Z::Off, false, false),
            first: pipe(&post, &l_post, "vs", Some(("first", HDR, None)), &[], Z::Off, false, false),
            down: pipe(&post, &l_post, "vs", Some(("down", HDR, None)), &[], Z::Off, false, false),
            up: pipe(&post, &l_post, "vs", Some(("up", HDR, Some(add))), &[], Z::Off, false, false),
            tone: pipe(&post, &l_post, "vs", Some(("tone", LDR, None)), &[], Z::Off, false, false),
            fxaa: pipe(&post, &l_post, "vs", Some(("fxaa", fmt, None)), &[], Z::Off, false, false),
            ui: pipe(&post, &l_post, "vs_ui", Some(("fs_ui", fmt, Some(over))), &quads, Z::Off, false, true),
        };
        let (mut mv, ranges) = meshes(18, 5, 4);
        let (lv, low) = meshes(7, 1, 1);
        let low = low.map(|r| r.start + mv.len() as u32..r.end + mv.len() as u32);
        mv.extend(lv);
        let mesh = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&mv),
            usage: U::VERTEX,
        });
        let mut idx: Vec<u32> = vec![];
        // 按区块排列，看不见的区块整块跳过；边缘的区块补成退化三角形，保证每块一样长
        for b in 0..NB * NB {
            for z in 0..B {
                for x in 0..B {
                    let (x, z) = (b % NB * B + x, b / NB * B + z);
                    let a = (z.min(N - 1) * N + x.min(N - 1)) as u32;
                    let n = N as u32;
                    if x + 1 < N && z + 1 < N {
                        idx.extend([a, a + n, a + 1, a + 1, a + n, a + n + 1]);
                    } else {
                        idx.extend([0; 6]);
                    }
                }
            }
        }
        let grid = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&idx),
            usage: U::INDEX,
        });
        let r = Renderer {
            adapter: format!("{}（{:?}）", info.name, info.backend),
            adapter_h: ad,
            format: fmt,
            p,
            field,
            liquid,
            zone,
            vista,
            low,
            shadow,
            wide,
            bg,
            bg_shadow,
            bg_post,
            bg_ui,
            smp,
            mesh,
            ranges,
            grid,
            seen: (0, 0),
            corner: (0, 0),
            blocks: vec![(0.0, 0.0, false); NB * NB],
            inst: buf(MAX_INST * 80, U::VERTEX),
            fx: buf(MAX_FX * 64, U::VERTEX),
            uib: buf(MAX_UI * 64, U::VERTEX),
            hulls: buf(HULL_VERTS * 36, U::VERTEX),
            hull_at: 0,
            hull_map: HashMap::new(),
            atlas,
            atlas_bg,
            target: None,
            ui: Ui { q: vec![], text: Text::new(), size: Vec2::ONE, scale: 1.0 },
            scale: 1.0,
            tier: None,
            extra: vec![],
            globals,
            globals_ui,
            tex_l,
            depth_l,
            dev,
            queue,
        };
        Ok(r)
    }
    fn bind_tex(&self, a: &wgpu::TextureView, b: &wgpu::TextureView) -> wgpu::BindGroup {
        self.dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.tex_l,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
            ],
        })
    }
    fn make_target(&mut self, w: u32, h: u32) {
        let t = |w: u32, h: u32, f| {
            self.dev.create_texture(&tex(w.max(1), h.max(1), f)).create_view(&Default::default())
        };
        let depth = t(w, h, DEPTH);
        let hdr = t(w, h, HDR);
        let ao = t(w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm);
        let shaft = t(w / 4, h / 4, HDR);
        let ldr = t(w, h, LDR);
        let bloom: Vec<_> = (0..BLOOM).map(|i| t(w >> (i + 1), h >> (i + 1), HDR)).collect();
        self.target = Some(Target {
            w,
            h,
            depth_bg: self.dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.depth_l,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&depth) }],
            }),
            hdr_bg: self.bind_tex(&hdr, &hdr),
            ao_bg: self.bind_tex(&ao, &ao),
            shaft_bg: self.bind_tex(&shaft, &shaft),
            ldr_bg: self.bind_tex(&ldr, &ldr),
            tone_bg: self.bind_tex(&hdr, &bloom[0]),
            bloom_bg: bloom.iter().map(|b| self.bind_tex(b, b)).collect(),
            depth,
            hdr,
            ao,
            shaft,
            ldr,
            bloom,
        });
    }
    fn hull_range(&mut self, h: &Arc<Hull>) -> std::ops::Range<u32> {
        let key = Arc::as_ptr(h) as usize;
        if let Some(r) = self.hull_map.get(&key) {
            return r.1.clone();
        }
        let mut v = vec![];
        for f in &h.faces {
            let n = h.normal(f).normalize_or(Vec3::Y);
            let c = f.iter().map(|i| h.verts[*i as usize]).sum::<Vec3>() / f.len() as f32;
            let n = if n.dot(c) < 0.0 { -n } else { n };
            for i in 1..f.len() - 1 {
                let mut t = [f[0], f[i], f[i + 1]].map(|i| h.verts[i as usize]);
                if (t[1] - t[0]).cross(t[2] - t[0]).dot(n) < 0.0 {
                    t.swap(1, 2);
                }
                v.extend(t.map(|p| Vtx { p, n, ins: Vec3::ZERO }));
            }
        }
        if self.hull_at as usize + v.len() > HULL_VERTS {
            self.hull_at = 0;
            self.hull_map.clear();
        }
        let r = self.hull_at..self.hull_at + v.len() as u32;
        self.queue.write_buffer(&self.hulls, self.hull_at as u64 * 36, bytemuck::cast_slice(&v));
        self.hull_at = r.end;
        self.hull_map.insert(key, (h.clone(), r.clone()));
        r
    }

    /// 画质档。内部分辨率降下来时，费时的效果也跟着关：
    /// 2 全开；1 关掉光柱、接触阴影、软阴影和细节起伏；0 再关掉大范围阴影和云的明暗
    pub fn tier(&self) -> u8 {
        self.tier.unwrap_or(if self.scale >= 0.85 { 2 } else if self.scale >= 0.6 { 1 } else { 0 })
    }

    pub fn draw(&mut self, sim: &Sim, view: &View, lights: &[Light], fx: &[FxInst], out: &wgpu::TextureView, ow: u32, oh: u32) {
        let (w, h) = (((ow as f32 * self.scale) as u32).max(64), ((oh as f32 * self.scale) as u32).max(64));
        if self.target.as_ref().is_none_or(|t| t.w != w || t.h != h) {
            self.make_target(w, h);
        }
        // ── 相机和太阳 ──
        let up = Vec3::Y;
        let fwd = view.dir.normalize();
        let right = fwd.cross(up).normalize();
        let cup = right.cross(fwd);
        let pers = proj::perspective(view.fov.to_radians(), w as f32 / h as f32, 0.05, FAR);
        let vp = pers * look_to_mat4(view.eye, fwd, up);
        let a = (view.hour - 6.0) / 12.0 * std::f32::consts::PI;
        let raw = vec3(a.cos() * 0.8, a.sin(), 0.45).normalize();
        let night = (1.0 - (raw.y + 0.06) / 0.16).clamp(0.0, 1.0);
        let moon = vec3(-0.45, 0.62, 0.40).normalize();
        let sun = if night > 0.5 { moon } else { vec3(raw.x, raw.y.max(0.06), raw.z).normalize() };
        let low = (1.0 - (raw.y - 0.05) / 0.55).clamp(0.0, 1.0);
        let dawn = if view.hour < 12.0 { 1.0 } else { 0.0 };
        let day = Mood::NOON.mix(if dawn > 0.5 { &Mood::DAWN } else { &Mood::DUSK }, low * low * (3.0 - 2.0 * low));
        let mood = day.mix(&Mood::NIGHT, night);
        // 日月交替时直射光先暗下去再亮起来，影子换方向才不显眼
        let sc = if night > 0.5 { Mood::NIGHT.sun * ((night - 0.5) * 2.0) } else { day.sun * (1.0 - night * 2.0) };
        // 云遮住太阳，光变散变暗；闪电一瞬间照亮一切
        let (cloud, rain) = (sim.sky.cloud, sim.field.rain);
        let sc = sc * (1.0 - 0.9 * cloud);
        let amb = mood.amb;
        let grey = Vec3::splat(amb.dot(vec3(0.3, 0.5, 0.2))) * vec3(0.90, 1.0, 1.12) * (1.0 - 0.18 * rain * (1.0 - night)) * (1.0 + 0.25 * night);
        let amb = amb.lerp(grey, cloud * 0.85) + vec3(0.8, 0.88, 1.0) * sim.sky.flash * 0.9;
        let tier = self.tier();
        // 对着太阳看时才有光柱
        let shaft = if tier > 1 { fwd.dot(sun).max(0.0) * (0.10 + 0.50 * low) * (1.0 - cloud) * (1.0 - night).max(0.25) } else { 0.0 };
        let sea = if sim.sea { 1.0 } else { 0.0 };
        let c = view.eye + vec3(fwd.x, 0.0, fwd.z).normalize_or_zero() * 14.0;
        let c = vec3(c.x, 0.0, c.z);
        let spot = c;
        let su = if sun.y > 0.98 { Vec3::X } else { Vec3::Y };
        let sv = look_to_mat4(c + sun * 60.0, -sun, su);
        // 按纹素对齐，移动时阴影边缘不闪
        let ext = 27.0;
        let o = sv.transform_point3(Vec3::ZERO);
        let tx = 2.0 * ext / 2048.0;
        let snap = Mat4::from_translation(vec3((o.x / tx).round() * tx - o.x, (o.y / tx).round() * tx - o.y, 0.0));
        let svp = proj::orthographic(-ext, ext, -ext, ext, 1.0, 130.0) * snap * sv;
        // 粗阴影：山坡、树林和房子的长影子
        let c2 = vec3(view.eye.x + fwd.x * 45.0, 0.0, view.eye.z + fwd.z * 45.0);
        let sv2 = look_to_mat4(c2 + sun * 220.0, -sun, su);
        let o = sv2.transform_point3(Vec3::ZERO);
        let tx = 2.0 * WIDE / 2048.0;
        let snap = Mat4::from_translation(vec3((o.x / tx).round() * tx - o.x, (o.y / tx).round() * tx - o.y, 0.0));
        let svp2 = proj::orthographic(-WIDE, WIDE, -WIDE, WIDE, 1.0, 440.0) * snap * sv2;
        let mut g = Globals {
            svp2,
            mood: vec4(dawn, low, mood.mist * (1.0 - 0.6 * cloud), tier as f32),
            zen: mood.zen.extend(shaft),
            hor: mood.hor.extend(mood.sat * (1.0 - 0.16 * cloud)),
            grade: mood.tint.lerp(vec3(0.97, 1.0, 1.04), cloud).extend(1.0),
            vp,
            ivp: vp.inverse(),
            svp,
            cam: view.eye.extend(view.time),
            sun: sun.extend(3.3),
            sunc: sc.extend(night),
            amb: amb.extend(lights.len().min(16) as f32),
            screen: vec4(w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32),
            right: right.extend(0.0),
            up: cup.extend(0.0),
            env: vec4(cloud, sim.field.rain, sim.field.soak, sim.sky.flash),
            wind: vec4(sim.field.wind.x, sim.field.wind.y, sea, sim.wild_spot(vec2(view.eye.x, view.eye.z)).zone[3]),
            org: vec4(
                sim.field.at.0 as f32 * CELL,
                sim.field.at.1 as f32 * CELL,
                sim.field.at.0.rem_euclid(N as i32) as f32,
                sim.field.at.1.rem_euclid(N as i32) as f32,
            ),
            lp: [Vec4::ZERO; 16],
            lc: [Vec4::ZERO; 16],
        };
        for (i, l) in lights.iter().take(16).enumerate() {
            g.lp[i] = l.p.extend(l.r);
            g.lc[i] = l.c.extend(0.0);
        }
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        g.screen = vec4(ow as f32, oh as f32, 1.0 / ow as f32, 1.0 / oh as f32);
        self.queue.write_buffer(&self.globals_ui, 0, bytemuck::bytes_of(&g));

        // ── 地表 ──
        let f = &sim.field;
        let lib = sim.lib();
        let cols: Vec<_> = f.kinds.iter().map(|m| (vec3_of(lib.get(*m).color).powf(1.9), lib.get(*m).name == "molten_iron")).collect();
        let cell = |i: usize| {
            let a = [vec4(f.h[i], f.depth(i), f.t[i], f.ice[i]), vec4(f.grass[i], f.soot[i], f.damp[i], f.fire[i])];
            let (mut c, mut s, mut hot) = (Vec3::ZERO, 0.0, 0.0);
            for (k, (col, m)) in cols.iter().enumerate() {
                let d = f.liq[k][i];
                c += *col * d;
                s += d;
                hot += if *m { d } else { 0.0 };
            }
            (a, if s > 0.0 { (c / s).extend(hot / s) } else { Vec4::ZERO })
        };
        let span_of = |b: usize| {
            let (x0, z0) = (b % NB * B, b / NB * B);
            // 多看一格：区块边上的三角形用到隔壁的点
            let mut o = (f32::MAX, f32::MIN, false);
            for z in z0.max(1) - 1..(z0 + B + 2).min(N) {
                for x in x0.max(1) - 1..(x0 + B + 2).min(N) {
                    let (h, d) = (f.h[z * N + x], f.depth(z * N + x));
                    o = (o.0.min(h), o.1.max(h + d), o.2 || d > 0.0);
                }
            }
            o
        };
        // 显存里按世界坐标循环存放：窗口移动时，留下的部分不用重传
        let slot = |x: usize, z: usize| {
            let r = |v: i32| v.rem_euclid(N as i32) as usize;
            r(f.at.1 + z as i32) * N + r(f.at.0 + x as i32)
        };
        let seen = (sim.stream.uid, f.id);
        let all = self.seen.0 != seen.0;
        let old = ((f.at.0 - self.corner.0) / B as i32, (f.at.1 - self.corner.1) / B as i32);
        let moved = self.seen != seen;
        (self.seen, self.corner) = (seen, f.at);
        if moved {
            self.blocks = (0..NB * NB).map(span_of).collect();
        }
        let stale = |x: usize, z: usize| {
            let had = |v: usize, d: i32| (0..NB as i32).contains(&(v as i32 + d));
            all || f.awake[z * NB + x] > 0 || moved && !(had(x, old.0) && had(z, old.1))
        };
        // 只传有变化的区块，相邻的合成一段；跨过缓冲边界时断开
        for z in 0..NB {
            let mut x = 0;
            while x < NB {
                if !stale(x, z) {
                    x += 1;
                    continue;
                }
                let from = x;
                while x < NB && stale(x, z) && (x == from || slot(x * B, z * B) > slot(from * B, z * B)) {
                    self.blocks[z * NB + x] = span_of(z * NB + x);
                    x += 1;
                }
                for row in z * B..(z + 1) * B {
                    let (a, b) = (row * N + from * B, row * N + x * B);
                    let (mut fd, mut ld) = (Vec::with_capacity((b - a) * 2), Vec::with_capacity(b - a));
                    for i in a..b {
                        let (q, l) = cell(i);
                        fd.extend(q);
                        ld.push(l);
                    }
                    let to = slot(from * B, row) as u64;
                    self.queue.write_buffer(&self.field, to * 32, bytemuck::cast_slice(&fd));
                    self.queue.write_buffer(&self.liquid, to * 16, bytemuck::cast_slice(&ld));
                    if moved {
                        self.queue.write_buffer(&self.zone, to * 4, bytemuck::cast_slice(&f.zone[a..b]));
                    }
                }
            }
        }
        // 视锥的四个侧面，法线朝里
        let (tv, th) = ((view.fov.to_radians() / 2.0).tan(), (view.fov.to_radians() / 2.0).tan() * w as f32 / h as f32);
        let planes = [fwd * th + right, fwd * th - right, fwd * tv + cup, fwd * tv - cup].map(|n| n.normalize());
        let eye = view.eye;
        let sees = |p: Vec3, r: f32| planes.iter().all(|n| n.dot(p - eye) > -r) && fwd.dot(p - eye) > -r;
        let (woods, groves) = self.vista.prepare(&self.queue, sim, eye, &sees);
        let mut land: Vec<std::ops::Range<u32>> = vec![];
        let mut pools: Vec<std::ops::Range<u32>> = vec![];
        // 会往近处投影子的地块
        let mut close: Vec<std::ops::Range<u32>> = vec![];
        for (b, (lo, hi, wet)) in self.blocks.iter().enumerate() {
            let (x, z) = (b % NB, b / NB);
            // 没有远景的场地，边缘的点会被拉到地平线，所以总是画
            let edge = !sim.sea && (x == 0 || z == 0 || (x + 1) * B >= N - 1 || (z + 1) * B >= N - 1);
            let side = B as f32 * CELL;
            let c = vec3((x as f32 + 0.5) * side + g.org.x, (lo + hi) / 2.0, (z as f32 + 0.5) * side + g.org.y);
            let (mid, span) = (c, vec3(side / 2.0, (hi - lo) / 2.0, side / 2.0).length());
            let d = mid - spot;
            if (d - sun * d.dot(sun)).length() < ext * 1.42 + span && d.dot(sun) > -60.0 {
                close.push((b * B * B * 6) as u32..((b + 1) * B * B * 6) as u32);
            }
            if !edge && !sees(c, vec3(side / 2.0, (hi - lo) / 2.0, side / 2.0).length() + 0.5) {
                continue;
            }
            let r = (b * B * B * 6) as u32..((b + 1) * B * B * 6) as u32;
            for (on, l) in [(true, &mut land), (*wet, &mut pools)] {
                if on {
                    match l.last_mut() {
                        Some(q) if q.end == r.start => q.end = r.end,
                        _ => l.push(r.clone()),
                    }
                }
            }
        }

        // ── 部件 ──
        let mut lists: [Vec<Inst>; 3] = Default::default();
        // 投影子的物体和看得见的物体分开挑
        let mut dark: [Vec<Inst>; 3] = Default::default();
        let casts = |p: Vec3, r: f32| {
            let d = p - c;
            (d - sun * d.dot(sun)).length() < ext * 1.42 + r && d.dot(sun) > -60.0
        };
        let broad = |p: Vec3, r: f32| {
            let d = p - c2;
            tier > 0 && r > 0.25 && (d - sun * d.dot(sun)).length() < WIDE * 1.42 + r
        };
        let mut dusk: [Vec<Inst>; 3] = Default::default();
        // 太远太小、在画面里不到一个像素的不画
        let shows = |p: Vec3, r: f32| r > p.distance(eye) * 0.0011 && sees(p, r);
        let mut clear: [Vec<Inst>; 3] = Default::default();
        let mut hulls: Vec<(std::ops::Range<u32>, Inst, bool, bool)> = vec![];
        for i in 0..sim.parts.len() {
            let p = &sim.parts[i];
            if !p.alive {
                continue;
            }
            let pose = sim.pose(i);
            let r = p.size.length() * p.scale + 0.1;
            let (show, cast) = (shows(pose.translation, r), casts(pose.translation, r));
            let wide = broad(pose.translation, r);
            if !show && !cast && !wide {
                continue;
            }
            let m = lib.get(p.mat);
            let mut color = p.color.unwrap_or(m.color);
            let (mut pos, mut size) = (pose.translation, p.size * p.scale);
            let mut look = m.look;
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
                look = if m.phase == Phase::Liquid { 10 } else { 8 };
            }
            let (kind, taper) = match &p.geo {
                Shape::Box => (0, 2.0),
                Shape::Cyl(t) => (1, *t),
                Shape::Sph => (2, 3.0),
                Shape::Hull(_) => (3, 2.0),
            };
            let glow = if p.lamp && p.power > 0.0 { 1.0 } else { 0.0 };
            let ins = Inst {
                pt: [pos.x, pos.y, pos.z, if kind == 3 { 2.2 } else { taper }],
                q: pose.rotation.to_array(),
                sl: [size.x, size.y, size.z, look as f32],
                ct: [color[0], color[1], color[2], p.t],
                st: [(p.wet / (p.area * 0.5).max(0.05)).min(1.0), p.char, p.seed, glow],
            };
            let glass = look == 4;
            match &p.geo {
                Shape::Hull(h) => {
                    let r = self.hull_range(&h.clone());
                    hulls.push((r, ins, glass, show));
                }
                _ if glass => clear[kind].push(ins),
                _ => {
                    if show {
                        lists[kind].push(ins);
                    }
                    if cast {
                        dark[kind].push(ins);
                    }
                    if wide {
                        dusk[kind].push(ins);
                    }
                }
            }
        }
        for e in &self.extra {
            let taper = [2.0, e.taper.min(1.45), 3.0][e.kind];
            let r = e.size.length() + 0.1;
            let (show, cast) = (shows(e.pos, r), casts(e.pos, r));
            let ins = Inst {
                pt: [e.pos.x, e.pos.y, e.pos.z, taper],
                q: e.rot.to_array(),
                sl: [e.size.x, e.size.y, e.size.z, e.look as f32],
                ct: [e.color[0], e.color[1], e.color[2], e.t],
                st: [0.0, 0.0, 0.5, e.glow],
            };
            if show {
                lists[e.kind].push(ins);
            }
            if cast {
                dark[e.kind].push(ins);
            }
        }
        let mut all: Vec<Inst> = vec![];
        let mut span = |l: &[Inst]| {
            let a = all.len();
            all.extend_from_slice(&l[..l.len().min(MAX_INST - a)]);
            a as u32..all.len() as u32
        };
        let rs: Vec<_> = lists.iter().map(|l| span(l)).collect();
        let rd: Vec<_> = dark.iter().map(|l| span(l)).collect();
        let rc: Vec<_> = clear.iter().map(|l| span(l)).collect();
        let hi: Vec<Inst> = hulls.iter().map(|h| h.1).collect();
        let rh = span(&hi);
        let rw: Vec<_> = dusk.iter().map(|l| span(l)).collect();
        if !all.is_empty() {
            self.queue.write_buffer(&self.inst, 0, bytemuck::cast_slice(&all));
        }
        let nfx = fx.len().min(MAX_FX);
        if nfx > 0 {
            self.queue.write_buffer(&self.fx, 0, bytemuck::cast_slice(&fx[..nfx]));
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

        // ── 录制 ──
        let t = self.target.as_ref().unwrap();
        let mut enc = self.dev.create_command_encoder(&Default::default());
        let draw_parts = |ps: &mut wgpu::RenderPass, rs: &[std::ops::Range<u32>], glass: bool, seen: bool| {
            ps.set_vertex_buffer(1, self.inst.slice(..));
            ps.set_vertex_buffer(0, self.mesh.slice(..));
            for (k, r) in rs.iter().enumerate() {
                if !r.is_empty() {
                    ps.draw(self.ranges[k].clone(), r.clone());
                }
            }
            ps.set_vertex_buffer(0, self.hulls.slice(..));
            for (n, h) in hulls.iter().enumerate() {
                let i = rh.start + n as u32;
                if h.2 == glass && i < rh.end && (h.3 || !seen) {
                    ps.draw(h.0.clone(), i..i + 1);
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
            draw_parts(&mut ps, &rd, false, false);
            if tier > 0 {
                ps.set_vertex_buffer(0, self.mesh.slice(..));
                self.vista.draw_woods(&mut ps, &self.low, &groves);
                ps.set_pipeline(&self.p.near_land);
                ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
                close.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            }
        }
        if tier > 0 {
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
            for (k, r) in rw.iter().enumerate().filter(|r| !r.1.is_empty()) {
                ps.draw(self.low[k].clone(), r.clone());
            }
            self.vista.draw_woods(&mut ps, &self.low, &groves);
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
            draw_parts(&mut ps, &rs, false, true);
            ps.set_pipeline(&self.p.ground);
            ps.set_index_buffer(self.grid.slice(..), wgpu::IndexFormat::Uint32);
            land.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            ps.set_pipeline(&self.p.part);
            ps.set_vertex_buffer(0, self.mesh.slice(..));
            self.vista.draw_woods(&mut ps, &self.low, &woods);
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
            pools.iter().for_each(|r| ps.draw_indexed(r.clone(), 0, 0..1));
            ps.set_pipeline(&self.p.glass);
            draw_parts(&mut ps, &rc, true, true);
            if nfx > 0 {
                ps.set_pipeline(&self.p.fx);
                ps.set_vertex_buffer(0, self.fx.slice(..));
                ps.draw(0..4, 0..nfx as u32);
            }
        }
        if shaft > 0.02 {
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
        if shaft > 0.02 {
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
fn vec3_of(c: [f32; 3]) -> Vec3 {
    Vec3::from_array(c)
}
fn tex(w: u32, h: u32, f: wgpu::TextureFormat) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: f,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }
}
pub fn instance(display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>, backends: wgpu::Backends) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = backends;
    d.display = display.map(|d| Box::new(d) as _);
    wgpu::Instance::new(d)
}
pub fn all() -> wgpu::Backends {
    wgpu::Backends::all()
}
pub fn shot_format() -> wgpu::TextureFormat {
    LDR
}
