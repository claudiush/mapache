use bytemuck::{Pod, Zeroable};
use eframe::egui;
use egui_wgpu::wgpu;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vert {
    pub pos: [f32; 3],
    pub color: [u8; 4],
}

impl Vert {
    pub fn new(pos: [f32; 3], c: eframe::egui::Color32) -> Vert {
        Vert { pos, color: [c.r(), c.g(), c.b(), 255] }
    }
}

const SHADER: &str = r#"
struct U { m: mat4x4<f32> };
@group(0) @binding(0) var<uniform> u: U;
struct VO { @builtin(position) p: vec4<f32>, @location(0) c: vec4<f32> };
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) c: vec4<f32>) -> VO {
    var o: VO;
    o.p = u.m * vec4<f32>(p, 1.0);
    o.c = c;
    return o;
}
// Lines a hair nearer than the faces they run along, so they show.
@vertex fn vs_line(@location(0) p: vec3<f32>, @location(1) c: vec4<f32>) -> VO {
    var o: VO;
    o.p = u.m * vec4<f32>(p, 1.0);
    // Depth runs reversed (1 near, 0 far): a little more is a little nearer.
    o.p.z = o.p.z * 1.0004;
    o.c = c;
    return o;
}
@fragment fn fs(i: VO) -> @location(0) vec4<f32> { return i.c; }
"#;

const TEX_SHADER: &str = r#"
struct U { m: mat4x4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
struct VT { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>) -> VT {
    var o: VT;
    o.p = u.m * vec4<f32>(p, 1.0);
    o.uv = uv;
    return o;
}
// The tiles hold their colours as egui keeps them (gamma), as the target does.
@fragment fn fs(i: VT) -> @location(0) vec4<f32> { return vec4<f32>(textureSample(tex, samp, i.uv).rgb, 1.0); }
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TexVert {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
}

const SAMPLES: u32 = 4;
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[derive(Default)]
struct TileBufs {
    ground: Option<(wgpu::Buffer, u32)>,
    flat: Vec<(i32, wgpu::Buffer, u32)>,
    tris: Option<(wgpu::Buffer, u32)>,
    lines: Option<(wgpu::Buffer, u32)>,
    lit: Option<(wgpu::Buffer, u32)>,
}

pub type TileId = (i32, i32);

struct Targets {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
    id: egui::TextureId,
}

pub struct Gpu {
    tris: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    back_tris: wgpu::RenderPipeline,
    back_lines: wgpu::RenderPipeline,
    flat_tested: wgpu::RenderPipeline,
    lit_tris: wgpu::RenderPipeline,
    back_tri_buf: Option<(wgpu::Buffer, u32)>,
    back_line_buf: Option<(wgpu::Buffer, u32)>,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    tiles: std::collections::HashMap<TileId, TileBufs>,
    targets: Option<Targets>,
    ground: wgpu::RenderPipeline,
    ground_tested: wgpu::RenderPipeline,
    tex_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    ground_buf: Option<wgpu::Buffer>,
    ground_draws: Vec<(egui::TextureId, std::ops::Range<u32>)>,
    tex_binds: std::collections::HashMap<egui::TextureId, wgpu::BindGroup>,
}

pub fn rgba(c: eframe::egui::Color32) -> [f32; 4] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
}

impl Gpu {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("view3d"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = mapache_render::gpu::uniform_layout(device, "view3d");
        let (uniform, bind) = mapache_render::gpu::uniform(device, &layout, "view3d_u", 64);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
        let pipeline_with = |topology, cull, entry: &str, write: bool, test: bool, bias: wgpu::DepthBiasState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("view3d"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs })] },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
                primitive: wgpu::PrimitiveState { topology, front_face: wgpu::FrontFace::Ccw, cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(if test { wgpu::CompareFunction::GreaterEqual } else { wgpu::CompareFunction::Always }), stencil: Default::default(), bias }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = |topology, cull, entry: &str, depth: bool| pipeline_with(topology, cull, entry, depth, depth, Default::default());
        let flat_tested = pipeline_with(wgpu::PrimitiveTopology::TriangleList, None, "vs", false, true, Default::default());
        let lit_tris = pipeline_with(wgpu::PrimitiveTopology::TriangleList, Some(wgpu::Face::Back), "vs", false, true, wgpu::DepthBiasState { constant: 8, slope_scale: 2.0, clamp: 0.0 });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view3d_tex"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let tex_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("view3d_ground"), source: wgpu::ShaderSource::Wgsl(TEX_SHADER.into()) });
        let tex_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout), Some(&tex_layout)], ..Default::default() });
        let tex_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
        let ground_pipe = |test: bool| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("view3d_ground"),
            layout: Some(&tex_pl),
            vertex: wgpu::VertexState { module: &tex_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<TexVert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &tex_attrs })] },
            fragment: Some(wgpu::FragmentState { module: &tex_module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(false), depth_compare: Some(if test { wgpu::CompareFunction::GreaterEqual } else { wgpu::CompareFunction::Always }), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let (ground, ground_tested) = (ground_pipe(false), ground_pipe(true));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("view3d_ground"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, address_mode_u: wgpu::AddressMode::ClampToEdge, address_mode_v: wgpu::AddressMode::ClampToEdge, ..Default::default() });
        Gpu {
            ground,
            ground_tested,
            flat_tested,
            tex_layout,
            sampler,
            ground_buf: None,
            ground_draws: Vec::new(),
            tex_binds: Default::default(),
            tris: pipeline(wgpu::PrimitiveTopology::TriangleList, Some(wgpu::Face::Back), "vs", true),
            lit_tris,
            lines: pipeline(wgpu::PrimitiveTopology::LineList, None, "vs_line", true),
            back_tris: pipeline(wgpu::PrimitiveTopology::TriangleList, None, "vs", false),
            back_lines: pipeline(wgpu::PrimitiveTopology::LineList, None, "vs", false),
            back_tri_buf: None,
            back_line_buf: None,
            uniform,
            bind,
            tiles: Default::default(),
            targets: None,
        }
    }

    pub fn set_back(&mut self, device: &wgpu::Device, tris: &[Vert], lines: &[Vert]) {
        self.back_tri_buf = buffer(device, tris);
        self.back_line_buf = buffer(device, lines);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_tile(&mut self, device: &wgpu::Device, id: TileId, ground: &[Vert], flat: &[(i32, Vec<Vert>)], tris: &[Vert], lines: &[Vert], lit: &[Vert]) {
        let flat = flat.iter().filter_map(|(order, v)| buffer(device, v).map(|(b, n)| (*order, b, n))).collect();
        self.tiles.insert(id, TileBufs { ground: buffer(device, ground), flat, tris: buffer(device, tris), lines: buffer(device, lines), lit: buffer(device, lit) });
    }

    pub fn set_ground(&mut self, rs: &egui_wgpu::RenderState, quads: &[(egui::TextureId, Vec<TexVert>)]) -> bool {
        let device = &rs.device;
        let renderer = rs.renderer.read();
        let mut verts: Vec<TexVert> = Vec::with_capacity(quads.len() * 6);
        self.ground_draws.clear();
        let mut used = std::collections::HashSet::new();
        let mut whole = true;
        for (id, q) in quads {
            if !self.tex_binds.contains_key(id) {
                let Some(t) = renderer.texture(id).and_then(|t| t.texture.as_ref()) else {
                    whole = false;
                    continue;
                };
                let view = t.create_view(&Default::default());
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("view3d_tex"),
                    layout: &self.tex_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }],
                });
                self.tex_binds.insert(*id, bind);
            }
            used.insert(*id);
            let start = verts.len() as u32;
            verts.extend_from_slice(q);
            self.ground_draws.push((*id, start..verts.len() as u32));
        }
        self.tex_binds.retain(|id, _| used.contains(id));
        self.ground_buf = mapache_render::gpu::buffer(device, "view3d_ground", bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX);
        whole
    }

    pub fn tiles_clear(&mut self) {
        self.tiles.clear();
    }

    pub fn drop_tile(&mut self, id: TileId) {
        self.tiles.remove(&id);
    }

    pub fn release(&mut self, rs: &egui_wgpu::RenderState) {
        if let Some(t) = self.targets.take() {
            rs.renderer.write().free_texture(&t.id);
        }
        self.tiles.clear();
        self.back_tri_buf = None;
        self.back_line_buf = None;
        self.ground_buf = None;
        self.ground_draws.clear();
        self.tex_binds.clear();
    }

    pub fn render(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2], mvp: [[f32; 4]; 4], clear: [f32; 4], shown: &[TileId], relief: bool) -> egui::TextureId {
        let device = &rs.device;
        let max = device.limits().max_texture_dimension_2d.max(1);
        let size = [size[0].clamp(1, max), size[1].clamp(1, max)];
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let tex = |format, samples, usage| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("view3d_target"),
                        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let msaa = tex(COLOR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let depth = tex(DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let resolve = tex(COLOR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
            let mut r = rs.renderer.write();
            let id = match &self.targets {
                Some(t) => {
                    r.update_egui_texture_from_wgpu_texture(device, &resolve, wgpu::FilterMode::Linear, t.id);
                    t.id
                }
                None => r.register_native_texture(device, &resolve, wgpu::FilterMode::Linear),
            };
            self.targets = Some(Targets { size, msaa, depth, resolve, id });
        }
        let t = self.targets.as_ref().unwrap();
        rs.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&mvp));
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view3d"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    resolve_target: Some(&t.resolve),
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0] as f64, g: clear[1] as f64, b: clear[2] as f64, a: clear[3] as f64 }), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &t.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            for (pipeline, buf) in [(&self.back_tris, &self.back_tri_buf), (&self.back_lines, &self.back_line_buf)] {
                if let Some((b, n)) = buf {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..*n, 0..1);
                }
            }
            let tiles: Vec<&TileBufs> = shown.iter().filter_map(|id| self.tiles.get(id)).collect();
            pass.set_pipeline(&self.tris);
            for (b, n) in tiles.iter().filter_map(|t| t.ground.as_ref()) {
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
            if let Some(b) = &self.ground_buf {
                pass.set_pipeline(if relief { &self.ground_tested } else { &self.ground });
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, b.slice(..));
                for (id, range) in &self.ground_draws {
                    if let Some(bg) = self.tex_binds.get(id) {
                        pass.set_bind_group(1, bg, &[]);
                        pass.draw(range.clone(), 0..1);
                    }
                }
            }
            let mut orders: Vec<i32> = tiles.iter().flat_map(|t| t.flat.iter().map(|f| f.0)).collect();
            orders.sort_unstable();
            orders.dedup();
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_pipeline(if relief { &self.flat_tested } else { &self.back_tris });
            for o in orders {
                for (_, b, n) in tiles.iter().flat_map(|t| &t.flat).filter(|f| f.0 == o) {
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..*n, 0..1);
                }
            }
            pass.set_pipeline(&self.tris);
            for (b, n) in tiles.iter().filter_map(|t| t.tris.as_ref()) {
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
            pass.set_pipeline(&self.lit_tris);
            for (b, n) in tiles.iter().filter_map(|t| t.lit.as_ref()) {
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
            pass.set_pipeline(&self.lines);
            for (b, n) in tiles.iter().filter_map(|t| t.lines.as_ref()) {
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        rs.queue.submit([enc.finish()]);
        t.id
    }
}

fn buffer(device: &wgpu::Device, v: &[Vert]) -> Option<(wgpu::Buffer, u32)> {
    mapache_render::gpu::buffer(device, "view3d_v", bytemuck::cast_slice(v), wgpu::BufferUsages::VERTEX).map(|b| (b, v.len() as u32))
}
