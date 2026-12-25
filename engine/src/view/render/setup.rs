//! 开机时建好的东西：缓冲、管线、网格，以及跟着窗口大小走的画布。
use super::*;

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
pub(super) struct Pipes {
    pub shadow: wgpu::RenderPipeline,
    pub wide: wgpu::RenderPipeline,
    pub wide_land: wgpu::RenderPipeline,
    pub near_land: wgpu::RenderPipeline,
    pub shaft: wgpu::RenderPipeline,
    pub shaft_add: wgpu::RenderPipeline,
    pub part: wgpu::RenderPipeline,
    pub ground: wgpu::RenderPipeline,
    pub far: wgpu::RenderPipeline,
    pub grass: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
    pub water: wgpu::RenderPipeline,
    pub glass: wgpu::RenderPipeline,
    pub fx: wgpu::RenderPipeline,
    /// 一半大小的烟和火，和贴回来的一步
    pub haze: wgpu::RenderPipeline,
    pub haze_up: wgpu::RenderPipeline,
    pub ao: wgpu::RenderPipeline,
    pub ao_apply: wgpu::RenderPipeline,
    pub first: wgpu::RenderPipeline,
    pub down: wgpu::RenderPipeline,
    pub up: wgpu::RenderPipeline,
    pub tone: wgpu::RenderPipeline,
    pub fxaa: wgpu::RenderPipeline,
    /// 多帧合成：东西挪了多少、叠起来、提一点锐度
    pub slide: wgpu::RenderPipeline,
    pub blend: wgpu::RenderPipeline,
    pub crisp: wgpu::RenderPipeline,
    pub ui: wgpu::RenderPipeline,
}
impl Renderer {
    pub fn new(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>) -> Result<Renderer, String> {
        Renderer::open(surface, inst, out, None)
    }
    /// store 是放显卡程序存盘的文件夹。出了画面以后要调用 `keep`，才会存下来
    pub fn open(surface: Option<&wgpu::Surface>, inst: &wgpu::Instance, out: Option<wgpu::TextureFormat>, store: Option<&std::path::Path>) -> Result<Renderer, String> {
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
        let open = |f: wgpu::Features| {
            pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor {
                required_features: f,
                required_limits: wgpu::Limits { max_texture_dimension_2d: 8192, ..Default::default() }
                    .using_resolution(ad.limits()),
                ..Default::default()
            }))
        };
        // 计时和存盘只是锦上添花，开不了就不要
        let (dev, queue) = open(Clock::wants(&ad) | Cache::wants(&ad)).or_else(|_| open(wgpu::Features::empty()))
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
            e(8, sb),
        ]);
        let shadow_l = lay(&[e(0, ub), e(1, sb)]);
        let post_l = lay(&[e(0, ub)]);
        let depth_l = lay(&[e(0, dt)]);
        let slide_l = lay(&[e(0, dt), e(1, ft)]);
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
                tread.as_entire_binding(),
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
        let tray = dev.create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..tex(SIDE as u32 * ui::TRAY, SIDE as u32 * ui::TRAY, wgpu::TextureFormat::Rgba8Unorm)
        });
        let tv = tray.create_view(&Default::default());
        let atlas_bg = bind(
            &tex_l,
            vec![
                wgpu::BindingResource::TextureView(&av),
                wgpu::BindingResource::Sampler(&smp),
                wgpu::BindingResource::TextureView(&tv),
            ],
        );

        // ── 管线 ──
        let module = |s: &str| {
            dev.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(s.to_string().into()),
            })
        };
        let code = [include_str!("../scene.wgsl"), include_str!("../post.wgsl")];
        let cache = store.and_then(|d| Cache::open(&dev, &info, &code, d));
        let (scene, post) = (module(code[0]), module(code[1]));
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
        let l_blend = pl(&[Some(&post_l), Some(&tex_l), Some(&slide_l)]);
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
        let pipe = |m: &wgpu::ShaderModule,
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
                cache: cache.as_ref().map(|c| &c.live),
            })
        };
        let rg8 = wgpu::TextureFormat::Rg8Unorm;
        let p = Pipes {
            shadow: pipe(&scene, &l_shadow, "vs_shadow", None, &geo, Z::Write, false, false),
            wide: pipe(&scene, &l_shadow, "vs_wide", None, &geo, Z::Write, false, false),
            wide_land: pipe(&scene, &l_shadow, "vs_wide_land", None, &[], Z::Write, false, false),
            near_land: pipe(&scene, &l_shadow, "vs_near_land", None, &[], Z::Write, false, false),
            shaft: pipe(&post, &l_ao, "vs", Some(("shaft", &[HDR], None)), &[], Z::Off, false, false),
            shaft_add: pipe(&post, &l_post, "vs", Some(("shaft_add", &[HDR], Some(add))), &[], Z::Off, false, false),
            part: pipe(&scene, &l_main, "vs_part", Some(("fs_part", &[HDR], None)), &geo, Z::Write, true, false),
            ground: pipe(&scene, &l_main, "vs_ground", Some(("fs_ground", &[HDR], None)), &[], Z::Write, false, false),
            far: pipe(&scene, &l_main, "vs_far", Some(("fs_far", &[HDR], None)), &nodes, Z::Write, false, false),
            grass: pipe(&scene, &l_main, "vs_grass", Some(("fs_grass", &[HDR], None)), &[], Z::Write, false, false),
            sky: pipe(&scene, &l_main, "vs_full", Some(("fs_sky", &[HDR], None)), &[], Z::Sky, false, false),
            water: pipe(&scene, &l_soft, "vs_water", Some(("fs_water", &[HDR], Some(veil))), &[], Z::Read, false, false),
            glass: pipe(&scene, &l_main, "vs_part", Some(("fs_glass", &[HDR], Some(veil))), &geo, Z::Read, true, false),
            fx: pipe(&scene, &l_soft, "vs_fx", Some(("fs_fx", &[HDR], Some(over))), &quads, Z::Read, false, true),
            haze: pipe(&scene, &l_soft, "vs_fx", Some(("fs_haze", &[HDR], Some(over))), &quads, Z::Off, false, true),
            haze_up: pipe(&post, &l_ao, "vs", Some(("haze_up", &[HDR], Some(over))), &[], Z::Off, false, false),
            ao: pipe(&post, &l_ao, "vs", Some(("ao", &[rg8], None)), &[], Z::Off, false, false),
            ao_apply: pipe(&post, &l_post, "vs", Some(("ao_apply", &[HDR], Some(mul))), &[], Z::Off, false, false),
            first: pipe(&post, &l_post, "vs", Some(("first", &[HDR], None)), &[], Z::Off, false, false),
            down: pipe(&post, &l_post, "vs", Some(("down", &[HDR], None)), &[], Z::Off, false, false),
            up: pipe(&post, &l_post, "vs", Some(("up", &[HDR], Some(add))), &[], Z::Off, false, false),
            tone: pipe(&post, &l_post, "vs", Some(("tone", &[LDR], None)), &[], Z::Off, false, false),
            fxaa: pipe(&post, &l_post, "vs", Some(("fxaa", &[fmt], None)), &[], Z::Off, false, false),
            slide: pipe(&scene, &l_main, "vs_move", Some(("fs_move", &[SLIDE], None)), &moved, Z::Again, true, false),
            blend: pipe(&post, &l_blend, "vs", Some(("blend", &[HDR, HDR], None)), &[], Z::Off, false, false),
            crisp: pipe(&post, &l_post, "vs", Some(("crisp", &[fmt], None)), &[], Z::Off, false, false),
            ui: pipe(&post, &l_post, "vs_ui", Some(("fs_ui", &[fmt], Some(over))), &quads, Z::Off, false, true),
        };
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
            low,
            shadow,
            wide,
            bg,
            bg_shadow,
            bg_post,
            bg_ui,
            smp,
            mesh,
            corners,
            ranges,
            grid,
            sparse,
            seen: (0, 0),
            corner: (0, 0),
            blocks: vec![(0.0, 0.0, false); NB * NB],
            late: vec![true; NB * NB],
            sent: vec![Vec4::ZERO; N * N * 3],
            cursor: 0,
            ticks: 0,
            inst: buf(MAX_INST * 80, U::VERTEX),
            fx: buf(MAX_FX * 64, U::VERTEX),
            thick: false,
            uib: buf(MAX_UI * 64, U::VERTEX),
            hulls: buf((HULL_VERTS + SOFT_VERTS) * 36, U::VERTEX),
            hull_at: 0,
            hull_map: HashMap::new(),
            atlas,
            tray,
            atlas_bg,
            target: None,
            ui: Ui { q: vec![], text: Text::new(), icons: Default::default(), size: Vec2::ONE, scale: 1.0 },
            scale: 1.0,
            tier: None,
            clock: Clock::new(&dev, &queue),
            kept: cache.as_ref().is_some_and(|c| c.hit()),
            cache,
            gpu: Meter::default(),
            every: 2,
            turn: 0,
            took: vec![],
            dry: false,
            extra: vec![],
            strands: vec![],
            sheets: vec![],
            reveal: None,
            dim: 0.0,
            air: [0.0; 4],
            scorch: 0.0,
            globals,
            globals_ui,
            tex_l,
            depth_l,
            slide_l,
            steady: false,
            trail: Trail::default(),
            moves,
            dev,
            queue,
        };
        // 开头传的一大批东西当场传完、收拾干净，不留到出画面以后的头几帧
        r.queue.submit(None);
        r.settle();
        Ok(r)
    }
    /// 等显卡把交过去的都做完，用过的内存还回去
    pub fn settle(&self) {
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
    pub(super) fn bind_tex(&self, a: &wgpu::TextureView, b: &wgpu::TextureView) -> wgpu::BindGroup {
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
    pub(super) fn make_target(&mut self, w: u32, h: u32) {
        let t = |w: u32, h: u32, f| {
            self.dev.create_texture(&tex(w.max(1), h.max(1), f)).create_view(&Default::default())
        };
        let depth = t(w, h, DEPTH);
        let hdr = t(w, h, HDR);
        let ao = t(w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm);
        let shaft = t(w / 4, h / 4, HDR);
        let haze = t(w.div_ceil(2), h.div_ceil(2), HDR);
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
        });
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
