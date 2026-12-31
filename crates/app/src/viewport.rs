use crate::camera::Camera;
use eframe::egui;
use eframe::egui_wgpu;
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};use eframe::wgpu;
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// Everything GPU-side for the 3D viewport. Lives in egui_wgpu's
/// `CallbackResources`, accessed from prepare/paint and from the UI thread.
/// Shared constructor for the three line-list pipelines (edges, sketch,
/// highlight): same vertex layout, different fragment color and depth rule.
#[allow(clippy::too_many_arguments)]
fn make_line_pipeline(
    device: &wgpu::Device,
    render_state: &egui_wgpu::RenderState,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    depth_format: wgpu::TextureFormat,
    label: &str,
    fragment_entry: &str,
    depth_compare: wgpu::CompareFunction,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_line"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                }],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format: render_state.target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(depth_compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub struct ViewportState {
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    sketch_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    mesh_vb: wgpu::Buffer,
    mesh_ib: wgpu::Buffer,
    mesh_index_count: u32,
    edge_vb: wgpu::Buffer,
    edge_count: u32,
    sketch_vb: wgpu::Buffer,
    sketch_count: u32,
    highlight_pipeline: wgpu::RenderPipeline,
    highlight_vb: wgpu::Buffer,
    highlight_count: u32,
    hover_pipeline: wgpu::RenderPipeline,
    hover_vb: wgpu::Buffer,
    hover_count: u32,
    dimension_pipeline: wgpu::RenderPipeline,
    dimension_vb: wgpu::Buffer,
    dimension_count: u32,
    dimension_highlight_pipeline: wgpu::RenderPipeline,
    dimension_highlight_vb: wgpu::Buffer,
    dimension_highlight_count: u32,
    plane_pipeline: wgpu::RenderPipeline,
    plane_edge_pipeline: wgpu::RenderPipeline,
    plane_vb: wgpu::Buffer,
    plane_count: u32,
    plane_edge_vb: wgpu::Buffer,
    plane_edge_count: u32,
    uploaded_version: u64,
}

impl ViewportState {
    fn new(render_state: &egui_wgpu::RenderState) -> Self {
        let device = &render_state.device;
        let depth_format = wgpu::TextureFormat::Depth24Plus;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewport shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let uniform_buffer_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("uniform layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewport layout"),
            bind_group_layouts: &[Some(&uniform_buffer_layout)],
            immediate_size: 0,
        });

        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view_proj uniform"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniform bind group"),
            layout: &uniform_buffer_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });

        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_mesh"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 12,
                            shader_location: 1,
                        },
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_mesh"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: render_state.target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let line_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "line pipeline",
            "fs_line",
            wgpu::CompareFunction::LessEqual,
        );

        let sketch_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "sketch pipeline",
            "fs_sketch",
            wgpu::CompareFunction::Always,
        );

        let highlight_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "highlight pipeline",
            "fs_highlight",
            wgpu::CompareFunction::Always,
        );

        let hover_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "hover pipeline",
            "fs_hover",
            wgpu::CompareFunction::Always,
        );

        let dimension_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "dimension pipeline",
            "fs_dimension",
            wgpu::CompareFunction::Always,
        );

        let dimension_highlight_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "dimension highlight pipeline",
            "fs_dimension_highlight",
            wgpu::CompareFunction::Always,
        );

        // Plane fills: translucent triangles, depth-tested against the solid
        // (no depth write) so a part occludes the planes behind it.
        let plane_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("plane pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_line"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_plane"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: render_state.target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let plane_edge_pipeline = make_line_pipeline(device,
            render_state,
            &shader,
            &pipeline_layout,
            depth_format,
            "plane edge pipeline",
            "fs_plane_edge",
            wgpu::CompareFunction::LessEqual,
        );

        let empty = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("empty vb"),
            size: 1,
            usage: wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });

        Self {
            mesh_pipeline,
            line_pipeline,
            sketch_pipeline,
            highlight_pipeline,
            hover_pipeline,
            dimension_pipeline,
            dimension_highlight_pipeline,
            plane_pipeline,
            plane_edge_pipeline,
            bind_group,
            uniform,
            mesh_vb: empty.clone(),
            mesh_ib: empty.clone(),
            mesh_index_count: 0,
            edge_vb: empty.clone(),
            edge_count: 0,
            sketch_vb: empty.clone(),
            sketch_count: 0,
            plane_vb: empty.clone(),
            plane_count: 0,
            plane_edge_vb: empty.clone(),
            plane_edge_count: 0,
            highlight_vb: empty.clone(),
            highlight_count: 0,
            hover_vb: empty.clone(),
            hover_count: 0,
            dimension_vb: empty.clone(),
            dimension_count: 0,
            dimension_highlight_vb: empty.clone(),
            dimension_highlight_count: 0,
            uploaded_version: 0,
        }
    }

    fn upload_scene(
        &mut self,
        device: &wgpu::Device,
        mesh: Option<&kernel::Mesh>,
        edges: Option<&[[f32; 3]]>,
        version: u64,
    ) {
        if version == self.uploaded_version {
            return;
        }
        if let Some(m) = mesh {
            // Interleave position+normal per vertex: stride 24.
            let inter: Vec<f32> = m
                .positions
                .iter()
                .zip(&m.normals)
                .flat_map(|(p, n)| p.iter().chain(n.iter()).copied())
                .collect();
            self.mesh_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh vb"),
                contents: bytemuck::cast_slice(&inter),
                usage: wgpu::BufferUsages::VERTEX,
            });
            self.mesh_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh ib"),
                contents: bytemuck::cast_slice(&m.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            self.mesh_index_count = m.indices.len() as u32;
        } else {
            self.mesh_index_count = 0;
        }
        if let Some(e) = edges {
            self.edge_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("edge vb"),
                contents: bytemuck::cast_slice(e),
                usage: wgpu::BufferUsages::VERTEX,
            });
            self.edge_count = e.len() as u32;
        } else {
            self.edge_count = 0;
        }
        self.uploaded_version = version;
    }

    fn upload_sketch(&mut self, device: &wgpu::Device, segments: &[[f32; 3]]) {
        self.sketch_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sketch vb"),
            contents: bytemuck::cast_slice(segments),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.sketch_count = segments.len() as u32;
    }

    fn upload_hover(&mut self, device: &wgpu::Device, segments: &[[f32; 3]]) {
        self.hover_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hover vb"),
            contents: bytemuck::cast_slice(segments),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.hover_count = segments.len() as u32;
    }

    fn upload_dimension(&mut self, device: &wgpu::Device, segments: &[[f32; 3]], highlighted: &[[f32; 3]]) {
        self.dimension_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("dimension vb"),
            contents: bytemuck::cast_slice(segments),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.dimension_count = segments.len() as u32;
        self.dimension_highlight_vb =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dimension highlight vb"),
                contents: bytemuck::cast_slice(highlighted),
                usage: wgpu::BufferUsages::VERTEX,
            });
        self.dimension_highlight_count = highlighted.len() as u32;
    }

    fn upload_planes(&mut self, device: &wgpu::Device, fills: &[[f32; 3]], edges: &[[f32; 3]]) {
        self.plane_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plane vb"),
            contents: bytemuck::cast_slice(fills),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.plane_count = fills.len() as u32;
        self.plane_edge_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("plane edge vb"),
            contents: bytemuck::cast_slice(edges),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.plane_edge_count = edges.len() as u32;
    }

    fn upload_highlight(&mut self, device: &wgpu::Device, segments: &[[f32; 3]]) {
        self.highlight_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("highlight vb"),
            contents: bytemuck::cast_slice(segments),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.highlight_count = segments.len() as u32;
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
}

/// Per-frame draw call: immutable snapshot the render thread can read.
struct PaintJob {
    view_proj: [[f32; 4]; 4],
    draw_solid: bool,
    show_planes: bool,
}

impl CallbackTrait for PaintJob {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(state) = resources.get_mut::<ViewportState>() {
            queue.write_buffer(
                &state.uniform,
                0,
                bytemuck::bytes_of(&Uniforms {
                    view_proj: self.view_proj,
                }),
            );
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::epaint::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(state) = resources.get::<ViewportState>() else {
            return;
        };
        render_pass.set_bind_group(0, &state.bind_group, &[]);

        if state.mesh_index_count > 0 && self.draw_solid {
            render_pass.set_pipeline(&state.mesh_pipeline);
            render_pass.set_vertex_buffer(0, state.mesh_vb.slice(..));
            render_pass.set_index_buffer(state.mesh_ib.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..state.mesh_index_count, 0, 0..1);
        }
        if state.edge_count > 0 && self.draw_solid {
            render_pass.set_pipeline(&state.line_pipeline);
            render_pass.set_vertex_buffer(0, state.edge_vb.slice(..));
            render_pass.draw(0..state.edge_count, 0..1);
        }
        // Origin planes: fills blend, then opaque edges — both before the
        // sketch/highlight/hover overlays so sketch lines stay on top.
        if self.show_planes && state.plane_count > 0 {
            render_pass.set_pipeline(&state.plane_pipeline);
            render_pass.set_vertex_buffer(0, state.plane_vb.slice(..));
            render_pass.draw(0..state.plane_count, 0..1);
        }
        if self.show_planes && state.plane_edge_count > 0 {
            render_pass.set_pipeline(&state.plane_edge_pipeline);
            render_pass.set_vertex_buffer(0, state.plane_edge_vb.slice(..));
            render_pass.draw(0..state.plane_edge_count, 0..1);
        }
        if state.sketch_count > 0 {
            render_pass.set_pipeline(&state.sketch_pipeline);
            render_pass.set_vertex_buffer(0, state.sketch_vb.slice(..));
            render_pass.draw(0..state.sketch_count, 0..1);
        }
        if state.highlight_count > 0 {
            render_pass.set_pipeline(&state.highlight_pipeline);
            render_pass.set_vertex_buffer(0, state.highlight_vb.slice(..));
            render_pass.draw(0..state.highlight_count, 0..1);
        }
        if state.hover_count > 0 {
            render_pass.set_pipeline(&state.hover_pipeline);
            render_pass.set_vertex_buffer(0, state.hover_vb.slice(..));
            render_pass.draw(0..state.hover_count, 0..1);
        }
        // Dimension connectors draw last: on top of sketch and hover.
        if state.dimension_count > 0 {
            render_pass.set_pipeline(&state.dimension_pipeline);
            render_pass.set_vertex_buffer(0, state.dimension_vb.slice(..));
            render_pass.draw(0..state.dimension_count, 0..1);
        }
        if state.dimension_highlight_count > 0 {
            render_pass.set_pipeline(&state.dimension_highlight_pipeline);
            render_pass.set_vertex_buffer(0, state.dimension_highlight_vb.slice(..));
            render_pass.draw(0..state.dimension_highlight_count, 0..1);
        }
    }
}

const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct MeshOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
};

@vertex
fn vs_mesh(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>) -> MeshOut {
    var out: MeshOut;
    out.clip = u.view_proj * vec4<f32>(pos, 1.0);
    out.normal = normal;
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let light = normalize(vec3<f32>(0.5, 1.0, 0.4));
    let diffuse = max(dot(n, light), 0.0);
    let base = vec3<f32>(0.345, 0.357, 0.439); // catppuccin surface2 #585b70
    let col = base * (0.35 + 0.65 * diffuse);
    return vec4<f32>(col, 1.0);
}

struct LineOut {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs_line(@location(0) pos: vec3<f32>) -> LineOut {
    var out: LineOut;
    out.clip = u.view_proj * vec4<f32>(pos, 1.0);
    return out;
}

@fragment
fn fs_line(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.424, 0.439, 0.525, 1.0); // overlay0 #6c7086
}

@fragment
fn fs_sketch(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.455, 0.780, 0.925, 1.0); // sapphire #74c7ec
}

@fragment
fn fs_highlight(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.980, 0.702, 0.529, 1.0); // peach #fab387
}

@fragment
fn fs_hover(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.976, 0.886, 0.686, 1.0); // yellow #f9e2af
}

@fragment
fn fs_dimension(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.796, 0.651, 0.969, 1.0); // mauve #cba6f7
}

@fragment
fn fs_dimension_highlight(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.706, 0.745, 0.996, 1.0); // lavender #b4befe
}

@fragment
fn fs_plane(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.192, 0.196, 0.267, 0.5); // surface0 #313244 translucent
}

@fragment
fn fs_plane_edge(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.424, 0.439, 0.525, 1.0); // overlay0 #6c7086
}
"#;

/// Fill + edge vertex lists for the static plane geometry.
type PlanePair = (Arc<Vec<[f32; 3]>>, Arc<Vec<[f32; 3]>>);

/// Owns the GPU viewport and draws it inside a central panel each frame.
#[derive(Default)]
pub struct Viewport {
    /// Pending scene: set by the UI thread, uploaded on next paint.
    pending_mesh: Option<Arc<kernel::Mesh>>,
    pending_edges: Option<Arc<Vec<[f32; 3]>>>,
    pending_version: u64,
    pending_sketch: Option<Arc<Vec<[f32; 3]>>>,
    pending_highlight: Option<Arc<Vec<[f32; 3]>>>,
    pending_hover: Option<Arc<Vec<[f32; 3]>>>,
    pending_dimension: Option<Arc<Vec<[f32; 3]>>>,
    pending_dimension_highlight: Option<Arc<Vec<[f32; 3]>>>,
    pending_planes: Option<PlanePair>,
    sketch_version: u64,
    /// Whether GPU state has been registered with the egui_wgpu renderer.
    ready: bool,
}

impl Viewport {
    /// Mocha workspace behind the 3D scene.
    pub const BACKGROUND: egui::Color32 = crate::theme::BASE;
    /// Registers pipelines and buffers with the renderer. Idempotent.
    pub fn init(&mut self, render_state: &egui_wgpu::RenderState) {
        if self.ready {
            return;
        }
        render_state
            .renderer
            .write()
            .callback_resources
            .insert(ViewportState::new(render_state));
        self.ready = true;
    }

    /// Swap in a new sketch overlay: normal and highlighted (selected)
    /// world-space line-list segments.
    pub fn set_sketch(&mut self, normal: Vec<[f32; 3]>, highlighted: Vec<[f32; 3]>) {
        self.pending_sketch = Some(Arc::new(normal));
        self.pending_highlight = Some(Arc::new(highlighted));
        self.sketch_version += 1;
    }

    /// Swap in the hover overlay (world-space line-list segments).
    pub fn set_hover(&mut self, segments: Vec<[f32; 3]>) {
        self.pending_hover = Some(Arc::new(segments));
        self.sketch_version += 1;
    }

    /// Swap in the dimension overlay (world-space line-list segments).
    pub fn set_dimension_overlay(
        &mut self,
        segments: Vec<[f32; 3]>,
        highlighted: Vec<[f32; 3]>,
    ) {
        self.pending_dimension = Some(Arc::new(segments));
        self.pending_dimension_highlight = Some(Arc::new(highlighted));
        self.sketch_version += 1;
    }

    /// Swap in the static origin-plane geometry (fill triangles, edge
    /// segments); the next paint uploads it. Constant geometry — set once.
    pub fn set_planes(&mut self, fills: Vec<[f32; 3]>, edges: Vec<[f32; 3]>) {
        self.pending_planes = Some((Arc::new(fills), Arc::new(edges)));
    }
    /// Swap in a new scene; the next paint uploads it to the GPU.
    /// Populates the 3D scene; currently only the future extrude pipeline
    /// will call it (the startup demo solid was removed).
    #[allow(dead_code)]
    pub fn set_scene(&mut self, mesh: Option<kernel::Mesh>, edges: Option<Vec<[f32; 3]>>) {
        self.pending_mesh = mesh.map(Arc::new);
        self.pending_edges = edges.map(Arc::new);
        self.pending_version += 1;
    }

    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        render_state: &egui_wgpu::RenderState,
        rect: egui::Rect,
        camera: &Camera,
        draw_solid: bool,
        show_planes: bool,
    ) {
        // The caller's viewport surface rect (after the side panels), not
        // ui.max_rect(): painting the full window would draw over the panels
        // and put the scene at a different scale than the pointer mapping.
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        // Opaque light-grey workspace background, behind everything the
        // callback draws (the callback is added after this rect).
        ui.painter()
            .rect_filled(rect, 0.0, Self::BACKGROUND);
        if let Some(state) = render_state
            .renderer
            .write()
            .callback_resources
            .get_mut::<ViewportState>()
        {
            if draw_solid {
                state.upload_scene(
                    &render_state.device,
                    self.pending_mesh.as_deref(),
                    self.pending_edges.as_deref().map(|v| v.as_slice()),
                    self.pending_version,
                );
            }
            if let Some((f, e)) = self.pending_planes.take() {
                state.upload_planes(&render_state.device, &f, &e);
            }
            if let Some(sk) = self.pending_sketch.take() {
                state.upload_sketch(&render_state.device, &sk);
            }
            if let Some(hl) = self.pending_highlight.take() {
                state.upload_highlight(&render_state.device, &hl);
            }
            if let Some(hv) = self.pending_hover.take() {
                state.upload_hover(&render_state.device, &hv);
            }
            if let Some(dm) = self.pending_dimension.take() {
                let hl = self.pending_dimension_highlight.take().unwrap_or_default();
                state.upload_dimension(&render_state.device, &dm, &hl);
            }
        }
        let view_proj = (camera.projection(rect.aspect_ratio()) * camera.view()).to_cols_array_2d();
        let callback = egui_wgpu::Callback::new_paint_callback(
            rect,
            PaintJob {
                view_proj,
                draw_solid,
                show_planes,
            },
        );
        ui.painter().add(callback);
    }
}
