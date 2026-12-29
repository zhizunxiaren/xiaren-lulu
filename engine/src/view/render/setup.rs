//! 开机时建好的东西：缓冲、管线、网格，以及跟着窗口大小走的画布。
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use super::boot::{Boot, Hands};
use super::*;
use crate::base::crew::together;

type Job<'a> = Box<dyn Fn() -> wgpu::RenderPipeline + Send + Sync + 'a>;
pub(super) const CODE: [&str; 2] = [include_str!("../scene.wgsl"), include_str!("../post.wgsl")];

pub(super) struct Target {
    pub w: u32,
    pub h: u32,
    pub depth: wgpu::TextureView,
    pub hdr: wgpu::TextureView,
    pub ao: wgpu::TextureView,
    pub shaft: wgpu::TextureView,
    pub haze: wgpu::TextureView,
    pub ldr: wgpu::TextureView,
    pub bloom: Vec<wgpu::TextureView>,
    pub depth_bg: wgpu::BindGroup,
    pub hdr_bg: wgpu::BindGroup,
    pub ao_bg: wgpu::BindGroup,
    pub shaft_bg: wgpu::BindGroup,
    pub haze_bg: wgpu::BindGroup,
    pub ldr_bg: wgpu::BindGroup,
    pub tone_bg: wgpu::BindGroup,
    pub bloom_bg: Vec<wgpu::BindGroup>,
    /// 多帧合成的画布，关掉时没有
    pub still: Option<Still>,
}
/// 每个显卡程序的名字只写一遍；T 先是“怎么编”，编完换成管线
macro_rules! pipes {
    ($($(#[$note:meta])* $name:ident,)*) => {
        pub(super) struct Pipes<T = wgpu::RenderPipeline> {
            $($(#[$note])* pub $name: T,)*
        }
        impl<T> Pipes<T> {
            fn map<U>(self, mut f: impl FnMut(T) -> U) -> Pipes<U> {
                Pipes { $($name: f(self.$name),)* }
            }
        }
        /// 一共几个
        pub(super) const PIPES: usize = [$(stringify!($name)),*].len();
    };
}
pipes! {
    shadow,
    wide,
    wide_land,
    near_land,
    shaft,
    shaft_add,
    part,
    ground,
    far,
    grass,
    sky,
    water,
    glass,
    fx,
    /// 一半大小的烟和火，和贴回来的一步
    haze,
    haze_up,
    ao,
    ao_apply,
    first,
    down,
    up,
    tone,
    fxaa,
    /// 多帧合成：东西挪了多少、叠起来、提一点锐度
    slide,
    blend,
    crisp,
}
pub(super) fn module(dev: &wgpu::Device, s: &str) -> wgpu::ShaderModule {
    dev.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(s.into()) })
}
fn e(b: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding: b, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None }
}
fn uniform() -> wgpu::BindingType {
    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }
}
fn picture() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}
/// 粒子和界面：每个是四个角的一块
fn quads() -> wgpu::VertexBufferLayout<'static> {
    const L: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
    wgpu::VertexBufferLayout { array_stride: 64, step_mode: wgpu::VertexStepMode::Instance, attributes: &L }
}
/// 打开了的显卡。不用等窗口，可以早早地在后台先开
pub struct Card {
    ad: wgpu::Adapter,
    dev: wgpu::Device,
    queue: wgpu::Queue,
    alarm: Alarm,
}
impl Card {
    /// strict 是没有窗口的时候，画法写错了就当场停下
    pub fn open(inst: &wgpu::Instance, surface: Option<&wgpu::Surface>, strict: bool) -> Result<Card, String> {
        fault::listen();
        let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| format!("找不到可用的显卡：{e}"))?;
        let usual = wgpu::Limits { max_texture_dimension_2d: 8192, ..Default::default() }.using_resolution(ad.limits());
        let open = |f: wgpu::Features, limits: &wgpu::Limits| {
            pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor {
                required_features: f,
                required_limits: limits.clone(),
                ..Default::default()
            }))
        };
        // 计时和存盘只是锦上添花，开不了就不要
        // 老显卡够不上平常的上限，就按它自己的来；真不够用，编显卡程序时会说
        let least = wgpu::Limits { max_texture_dimension_2d: 8192, ..Default::default() }.or_worse_values_from(&ad.limits());
        let (dev, queue) = open(Clock::wants(&ad) | Cache::wants(&ad), &usual)
            .or_else(|_| open(wgpu::Features::empty(), &usual))
            .or_else(|_| open(wgpu::Features::empty(), &least))
            .map_err(|e| format!("{}：显卡初始化失败：{e}{}", ad.get_info().name, fault::heard()))?;
        let alarm = Alarm::default();
        alarm.watch(&dev, strict);
        Ok(Card { ad, dev, queue, alarm })
    }
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.ad
    }
    /// 能不能往这块画布上画。先开的时候还没有画布，要回头问一次
    pub fn suits(&self, s: &wgpu::Surface) -> bool {
        self.ad.is_surface_supported(s) && self.alarm.get().is_none()
    }
}
/// 开机的前半截：备好画界面要用的
pub(super) fn hands(card: Card, surface: Option<&wgpu::Surface>, out: Option<wgpu::TextureFormat>, store: Option<&std::path::Path>) -> Result<(Hands, Option<Cache>), String> {
    let Card { ad, dev, queue, alarm } = card;
    let info = ad.get_info();
    let fmt = out.or_else(|| {
        let c = surface?.get_capabilities(&ad);
        c.formats.iter().copied().find(|f| *f == f.remove_srgb_suffix()).or(c.formats.first().copied())
    });
    let fmt = fmt.ok_or("显示器不支持所需的颜色格式")?;
    let buf = |n: usize, u: wgpu::BufferUsages| {
        dev.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: n as u64,
            usage: u | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    use wgpu::BufferUsages as U;
    let smp = dev.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let lay = |en: &[wgpu::BindGroupLayoutEntry]| dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: en });
    let post_l = lay(&[e(0, uniform())]);
    let tex_l = lay(&[e(0, picture()), e(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)), e(2, picture())]);
    let globals = buf(std::mem::size_of::<Globals>(), U::UNIFORM);
    let bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &post_l,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
    });
    let sheet = |side: u32, f| {
        dev.create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..tex(side, side, f)
        })
    };
    let (atlas, tray) = (sheet(ATLAS, wgpu::TextureFormat::R8Unorm), sheet(SIDE as u32 * ui::TRAY, wgpu::TextureFormat::Rgba8Unorm));
    let (av, tv) = (atlas.create_view(&Default::default()), tray.create_view(&Default::default()));
    let atlas_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &tex_l,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&av) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&smp) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&tv) },
        ],
    });
    let cache = store.and_then(|d| Cache::open(&dev, &info, &CODE, d));
    let post = module(&dev, CODE[1]);
    let pipe = ui_pipe(&dev, fmt, &post, &post_l, &tex_l, cache.as_ref());
    let list = buf(MAX_UI * 64, U::VERTEX);
    Ok((Hands { alarm, dev, queue, ad, fmt, smp, post, post_l, tex_l, globals, bg, atlas, tray, atlas_bg, list, pipe }, cache))
}
/// 画界面的那一个，开机时最先编
pub(super) fn ui_pipe(dev: &wgpu::Device, fmt: wgpu::TextureFormat, post: &wgpu::ShaderModule, post_l: &wgpu::BindGroupLayout, tex_l: &wgpu::BindGroupLayout, cache: Option<&Cache>) -> wgpu::RenderPipeline {
    let layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(post_l), Some(tex_l)],
        immediate_size: 0,
    });
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vs_ui"),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: post, entry_point: Some("vs_ui"), compilation_options: Default::default(), buffers: &[Some(quads())] },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: post,
            entry_point: Some("fs_ui"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: fmt,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: cache.map(|c| &c.live),
    })
}
/// 显卡程序要的各种东西怎么摆
#[derive(Clone)]
pub(super) struct Forms {
    main: wgpu::BindGroupLayout,
    shadow: wgpu::BindGroupLayout,
    depth: wgpu::BindGroupLayout,
    slide: wgpu::BindGroupLayout,
    pub(super) post: wgpu::BindGroupLayout,
    pub(super) tex: wgpu::BindGroupLayout,
}
impl Forms {
    /// 编好全部显卡程序。done 是开机时的进度，几个核一起编；没有它就在这个线程里慢慢编
    pub(super) fn pipes(&self, dev: &wgpu::Device, fmt: wgpu::TextureFormat, scene: &wgpu::ShaderModule, post: &wgpu::ShaderModule, cache: Option<&Cache>, done: Option<&AtomicUsize>) -> Pipes {
        let pl = |l: &[Option<&wgpu::BindGroupLayout>]| {
            dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: l,
                immediate_size: 0,
            })
        };
        let l_main = pl(&[Some(&self.main)]);
        let l_soft = pl(&[Some(&self.main), Some(&self.depth)]);
        let l_shadow = pl(&[Some(&self.shadow)]);
        let l_post = pl(&[Some(&self.post), Some(&self.tex)]);
        let l_blend = pl(&[Some(&self.post), Some(&self.tex), Some(&self.slide)]);
        let l_ao = pl(&[Some(&self.post), Some(&self.tex), Some(&self.depth)]);
        let va = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
        let ia = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
        let geo = [
            Some(wgpu::VertexBufferLayout { array_stride: 36, step_mode: wgpu::VertexStepMode::Vertex, attributes: &va }),
            Some(wgpu::VertexBufferLayout { array_stride: 80, step_mode: wgpu::VertexStepMode::Instance, attributes: &ia }),
        ];
        let quads = [Some(quads())];
        let na = wgpu::vertex_attr_array![0 => Float32x4];
        let ma = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4];
        let moved = [
            geo[0].clone(),
            Some(wgpu::VertexBufferLayout { array_stride: 112, step_mode: wgpu::VertexStepMode::Instance, attributes: &ma }),
        ];
        let nodes = [Some(wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &na })];
        let over = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        // 水和玻璃照常盖上去，画布的第四格留下没被盖住几成，合成时要用
        let veil = wgpu::BlendState {
            color: over.color,
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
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
            Again,
        }
        let make = |m: &wgpu::ShaderModule,
                    l: &wgpu::PipelineLayout,
                    vs: &str,
                    fs: Option<(&str, &[wgpu::TextureFormat], Option<wgpu::BlendState>)>,
                    bufs: &[Option<wgpu::VertexBufferLayout>],
                    z: Z,
                    cull: bool,
                    strip: bool| {
            let targets: Vec<_> = fs.iter()
                .flat_map(|f| f.1.iter().map(|k| Some(wgpu::ColorTargetState { format: *k, blend: f.2, write_mask: wgpu::ColorWrites::ALL })))
                .collect();
            let bias = if fs.is_none() {
                wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 }
            } else if z == Z::Again {
                // 同一件东西再画一遍，深度可能差一点点
                wgpu::DepthBiasState { constant: -8, slope_scale: -1.0, clamp: 0.0 }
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
                    depth_compare: Some(if z == Z::Sky || z == Z::Again {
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
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: cache.map(|c| &c.live),
            })
        };
        let rg8 = [wgpu::TextureFormat::Rg8Unorm];
        let last = [fmt];
        // 先只记下怎么编，再几个核一起编
        let jobs: Pipes<Job> = Pipes {
            shadow: Box::new(|| make(scene, &l_shadow, "vs_shadow", None, &geo, Z::Write, false, false)),
            wide: Box::new(|| make(scene, &l_shadow, "vs_wide", None, &geo, Z::Write, false, false)),
            wide_land: Box::new(|| make(scene, &l_shadow, "vs_wide_land", None, &[], Z::Write, false, false)),
            near_land: Box::new(|| make(scene, &l_shadow, "vs_near_land", None, &[], Z::Write, false, false)),
            shaft: Box::new(|| make(post, &l_ao, "vs", Some(("shaft", &[HDR], None)), &[], Z::Off, false, false)),
            shaft_add: Box::new(|| make(post, &l_post, "vs", Some(("shaft_add", &[HDR], Some(add))), &[], Z::Off, false, false)),
            part: Box::new(|| make(scene, &l_main, "vs_part", Some(("fs_part", &[HDR], None)), &geo, Z::Write, true, false)),
            ground: Box::new(|| make(scene, &l_main, "vs_ground", Some(("fs_ground", &[HDR], None)), &[], Z::Write, false, false)),
            far: Box::new(|| make(scene, &l_main, "vs_far", Some(("fs_far", &[HDR], None)), &nodes, Z::Write, false, false)),
            grass: Box::new(|| make(scene, &l_main, "vs_grass", Some(("fs_grass", &[HDR], None)), &[], Z::Write, false, false)),
            sky: Box::new(|| make(scene, &l_main, "vs_full", Some(("fs_sky", &[HDR], None)), &[], Z::Sky, false, false)),
            water: Box::new(|| make(scene, &l_soft, "vs_water", Some(("fs_water", &[HDR], Some(veil))), &[], Z::Read, false, false)),
            glass: Box::new(|| make(scene, &l_main, "vs_part", Some(("fs_glass", &[HDR], Some(veil))), &geo, Z::Read, true, false)),
            fx: Box::new(|| make(scene, &l_soft, "vs_fx", Some(("fs_fx", &[HDR], Some(over))), &quads, Z::Read, false, true)),
            haze: Box::new(|| make(scene, &l_soft, "vs_fx", Some(("fs_haze", &[HDR], Some(over))), &quads, Z::Off, false, true)),
            haze_up: Box::new(|| make(post, &l_ao, "vs", Some(("haze_up", &[HDR], Some(over))), &[], Z::Off, false, false)),
            ao: Box::new(|| make(post, &l_ao, "vs", Some(("ao", &rg8, None)), &[], Z::Off, false, false)),
            ao_apply: Box::new(|| make(post, &l_post, "vs", Some(("ao_apply", &[HDR], Some(mul))), &[], Z::Off, false, false)),
            first: Box::new(|| make(post, &l_post, "vs", Some(("first", &[HDR], None)), &[], Z::Off, false, false)),
            down: Box::new(|| make(post, &l_post, "vs", Some(("down", &[HDR], None)), &[], Z::Off, false, false)),
            up: Box::new(|| make(post, &l_post, "vs", Some(("up", &[HDR], Some(add))), &[], Z::Off, false, false)),
            tone: Box::new(|| make(post, &l_post, "vs", Some(("tone", &[LDR], None)), &[], Z::Off, false, false)),
            fxaa: Box::new(|| make(post, &l_post, "vs", Some(("fxaa", &last, None)), &[], Z::Off, false, false)),
            slide: Box::new(|| make(scene, &l_main, "vs_move", Some(("fs_move", &[SLIDE], None)), &moved, Z::Again, true, false)),
            blend: Box::new(|| make(post, &l_blend, "vs", Some(("blend", &[HDR, HDR], None)), &[], Z::Off, false, false)),
            crisp: Box::new(|| make(post, &l_post, "vs", Some(("crisp", &last, None)), &[], Z::Off, false, false)),
        };
        let mut list = vec![];
        let jobs = jobs.map(|j| {
            list.push(j);
            list.len() - 1
        });
        let one = |j: &Job| {
            let p = j();
            if let Some(n) = done {
                n.fetch_add(1, Ordering::Relaxed);
            }
            Some(p)
        };
        // 玩着的时候换，一个一个来，不和画面抢
        let mut ready: Vec<_> = if done.is_some() { together(|| list.par_iter().with_max_len(1).map(one).collect()) } else { list.iter().map(one).collect() };
        drop(list);
        jobs.map(|k| ready[k].take().unwrap())
    }
}
impl Renderer {
    pub fn new(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>) -> Result<Renderer, String> {
        Renderer::open(surface, inst, out, None)
    }
    /// store 是放显卡程序存盘的文件夹。出了画面以后要调用 `keep`，才会存下来
    pub fn open(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>, store: Option<&std::path::Path>) -> Result<Renderer, String> {
        Ok(Boot::open(surface, inst, out, store)?.wait())
    }
    /// 开机的后半截：在后台跑，done 记编好了几个显卡程序
    pub(super) fn build(hands: Hands, cache: Option<Cache>, done: &AtomicUsize) -> Renderer {
        let Hands { dev, queue, ad, fmt, post, post_l, tex_l, .. } = hands.clone();
        let info = ad.get_info();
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
        let globals = buf(gs, U::UNIFORM);
        let (field, liquid) = (buf(N * N * 32, U::STORAGE), buf(N * N * 16, U::STORAGE));
        let zone = buf(N * N * 4, U::STORAGE);
        let tread = buf((crate::view::tread::N * crate::view::tread::N) as usize * 8, U::STORAGE);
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
        let ub = uniform();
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
        let ft = picture();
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
            e(8, sb),
        ]);
        let shadow_l = lay(&[e(0, ub), e(1, sb)]);
        let depth_l = lay(&[e(0, dt)]);
        let slide_l = lay(&[e(0, dt), e(1, ft)]);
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
                tread.as_entire_binding(),
            ],
        );
        let bg_shadow = bind(&shadow_l, vec![globals.as_entire_binding(), field.as_entire_binding()]);
        let bg_post = bind(&post_l, vec![globals.as_entire_binding()]);
        let forms = Forms { main: main_l, shadow: shadow_l, depth: depth_l.clone(), slide: slide_l.clone(), post: post_l, tex: tex_l };
        let p = forms.pipes(&dev, fmt, &module(&dev, CODE[0]), &post, cache.as_ref(), Some(done));
        let (mut mv, mut mi) = (vec![], vec![]);
        let [cube, tube, ball] = share(meshes(18, 5, 4), &mut mv, &mut mi);
        let [_, _, mid] = share(meshes(18, 5, 3), &mut mv, &mut mi);
        let [_, _, small] = share(meshes(18, 5, 2), &mut mv, &mut mi);
        let low = share(meshes(7, 1, 1), &mut mv, &mut mi);
        let ranges = [cube, tube, ball, mid, small, low[1].clone()];
        let corners = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&mi),
            usage: U::INDEX,
        });
        let mesh = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&mv),
            usage: U::VERTEX,
        });
        let grid = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&cells(1)),
            usage: U::INDEX,
        });
        let sparse = dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&cells(2)),
            usage: U::INDEX,
        });
        let moves = buf(steady::MAX_MOVES * 112, U::VERTEX);
        let r = Renderer {
            adapter: format!("{}（{:?}）", info.name, info.backend),
            adapter_h: ad,
            format: fmt,
            p,
            field,
            liquid,
            zone,
            vista,
            tread,
            laid: false,
            low,
            shadow,
            wide,
            bg,
            bg_shadow,
            bg_post,
            mesh,
            corners,
            ranges,
            grid,
            sparse,
            seen: (0, 0),
            corner: (0, 0),
            blocks: vec![(0.0, 0.0, false); NB * NB],
            late: vec![true; NB * NB],
            basin: (std::sync::Arc::new(vec![false; N * N]), 0),
            sent: vec![Vec4::ZERO; N * N * 3],
            relay: None,
            pack: vec![],
            copies: vec![],
            cursor: 0,
            ticks: 0,
            inst: buf(MAX_INST * 80, U::VERTEX),
            fx: buf(MAX_FX * 64, U::VERTEX),
            thick: false,
            hulls: buf((HULL_VERTS + SOFT_VERTS) * 36, U::VERTEX),
            hull_at: 0,
            hull_map: HashMap::new(),
            target: None,
            ui: Ui::empty(),
            scale: 1.0,
            tier: None,
            clock: Clock::new(&dev, &queue),
            kept: cache.as_ref().is_some_and(|c| c.hit()),
            cache,
            gpu: Meter::default(),
            every: 2,
            turn: 0,
            took: vec![],
            smooth: false,
            coming: None,
            fitted: (0, 0),
            spare: None,
            dry: false,
            extra: vec![],
            strands: vec![],
            sheets: vec![],
            breeze: Default::default(),
            reveal: None,
            nudge: Default::default(),
            veins: Default::default(),
            tint: Default::default(),
            wobble: Default::default(),
            dim: 0.0,
            air: [0.0; 4],
            scorch: 0.0,
            fall: Vec4::ZERO,
            globals,
            hands,
            depth_l,
            slide_l,
            forms,
            redo: None,
            coded: recode::code(),
            steady: false,
            trail: Trail::default(),
            moves,
            dev,
            queue,
        };
        // 开头传的一大批东西当场传完、收拾干净，不留到出画面以后的头几帧
        r.queue.submit(None);
        r.settle();
        r
    }
    /// 显卡掉线了、显存用完了：这个 Renderer 已经画不出东西，要重新开一个
    pub fn fault(&self) -> Option<&Fault> {
        self.hands.alarm.get()
    }
    /// 这块显卡有多大力气
    pub fn power(&self) -> Power {
        match self.adapter_h.get_info().device_type {
            wgpu::DeviceType::Cpu => Power::None,
            wgpu::DeviceType::IntegratedGpu => Power::Weak,
            _ => Power::Strong,
        }
    }
    /// 等显卡把交过去的都做完，用过的内存还回去
    pub fn settle(&self) {
        if self.fault().is_some() {
            return;
        }
        let _ = self.dev.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
    }
    /// 画面出来以后调用：在后台把编好的显卡程序存盘。没有可存的就是 None
    pub fn keep(&mut self) -> Option<std::thread::JoinHandle<()>> {
        let c = self.cache.take()?;
        let job = move || {
            crate::base::os::later();
            c.keep();
        };
        std::thread::Builder::new().name("keep".into()).spawn(job).ok()
    }
    /// 按窗口大小和内部分辨率备好画布，返回这一帧实际画多大
    pub(super) fn fit_target(&mut self, ow: u32, oh: u32) -> (u32, u32) {
        let (w, h) = (((ow as f32 * self.scale) as u32).max(64), ((oh as f32 * self.scale) as u32).max(64));
        let fits = |t: &Target| t.w == w && t.h == h;
        if !self.target.as_ref().is_some_and(fits) {
            // 窗口大小没变，只是内部分辨率变了，才能先凑合用旧的
            let wait = self.smooth && self.target.is_some() && self.fitted == (ow, oh);
            match self.coming.as_ref().map(|c| c.try_recv()) {
                Some(Ok(t)) if fits(&t) => (self.target, self.coming) = (Some(t), None),
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) if wait => {}
                None | Some(Ok(_)) if wait && self.coming_target(w, h) => {}
                _ => {
                    self.target = Some(self.forge().target(w, h, self.steady));
                    self.coming = None;
                }
            }
            self.fitted = (ow, oh);
        }
        self.make_still();
        self.target.as_ref().map_or((w, h), |t| (t.w, t.h))
    }
    /// 叫后台去备一套画布。叫不动就返回 false
    fn coming_target(&mut self, w: u32, h: u32) -> bool {
        let (f, steady, queue) = (self.forge(), self.steady, self.queue.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let job = move || {
            let t = f.target(w, h, steady);
            f.warm(&t, &queue);
            let _ = tx.send(t);
        };
        self.coming = Some(rx);
        std::thread::Builder::new().name("target".into()).spawn(job).is_ok()
    }
    /// 显卡那边现在有多少东西，一行字
    pub fn stock(&self) -> String {
        let c = self.dev.get_internal_counters().hal;
        let mb = |n: isize| n as f32 / 1048576.0;
        format!(
            "显卡上 缓冲 {} 个 {:.0} 兆　贴图 {} 张 {:.0} 兆　绑定组 {}　管线 {}　录制器 {}",
            c.buffers.read(),
            mb(c.buffer_memory.read()),
            c.textures.read(),
            mb(c.texture_memory.read()),
            c.bind_groups.read(),
            c.render_pipelines.read(),
            c.command_encoders.read()
        )
    }
    pub(super) fn forge(&self) -> Forge {
        Forge { dev: self.dev.clone(), tex_l: self.hands.tex_l.clone(), depth_l: self.depth_l.clone(), slide_l: self.slide_l.clone(), smp: self.hands.smp.clone() }
    }
}
/// 造画布要用的东西，可以带到后台去
pub(super) struct Forge {
    pub dev: wgpu::Device,
    tex_l: wgpu::BindGroupLayout,
    depth_l: wgpu::BindGroupLayout,
    pub slide_l: wgpu::BindGroupLayout,
    smp: wgpu::Sampler,
}
impl Forge {
    pub fn view(&self, w: u32, h: u32, f: wgpu::TextureFormat) -> wgpu::TextureView {
        self.dev.create_texture(&tex(w.max(1), h.max(1), f)).create_view(&Default::default())
    }
    pub fn bind_tex(&self, a: &wgpu::TextureView, b: &wgpu::TextureView) -> wgpu::BindGroup {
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
    fn target(&self, w: u32, h: u32, steady: bool) -> Target {
        let depth = self.view(w, h, DEPTH);
        let hdr = self.view(w, h, HDR);
        let ao = self.view(w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm);
        let shaft = self.view(w / 4, h / 4, HDR);
        let haze = self.view(w.div_ceil(2), h.div_ceil(2), HDR);
        let ldr = self.view(w, h, LDR);
        let bloom: Vec<_> = (0..BLOOM).map(|i| self.view(w >> (i + 1), h >> (i + 1), HDR)).collect();
        let mut t = Target {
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
            haze_bg: self.bind_tex(&haze, &haze),
            ldr_bg: self.bind_tex(&ldr, &ldr),
            tone_bg: self.bind_tex(&hdr, &bloom[0]),
            still: None,
            bloom_bg: bloom.iter().map(|b| self.bind_tex(b, b)).collect(),
            depth,
            hdr,
            ao,
            shaft,
            haze,
            ldr,
            bloom,
        };
        t.still = steady.then(|| self.still(&t));
        t
    }
    /// 每张都清一遍交给显卡：新画布第一次用时驱动要做的准备，在这里就做掉
    fn warm(&self, t: &Target, queue: &wgpu::Queue) {
        let mut enc = self.dev.create_command_encoder(&Default::default());
        let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
        let mut all: Vec<&wgpu::TextureView> = vec![&t.hdr, &t.ao, &t.shaft, &t.haze, &t.ldr];
        all.extend(&t.bloom);
        all.extend(t.still.iter().flat_map(|s| s.all()));
        for view in all {
            let one = Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops });
            enc.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[one], ..Default::default() });
        }
        let depth = wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store };
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &t.depth, depth_ops: Some(depth), stencil_ops: None }),
            ..Default::default()
        });
        queue.submit([enc.finish()]);
    }
}
pub(super) fn tex(w: u32, h: u32, f: wgpu::TextureFormat) -> wgpu::TextureDescriptor<'static> {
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
