//! P4-A glass material — real GPU pass via `egui_wgpu::CallbackTrait` on the
//! existing wgpu backend (D22-4: renderer is never swapped).
//!
//! Pipeline (per frame, all on GPU):
//!   1. cover source texture (512×512 RGBA, event-driven upload — never created
//!      inside a frame) → horizontal 9-tap Gaussian pass → 256×256 temp
//!   2. temp → vertical 9-tap Gaussian pass → 256×256 blurred backdrop
//!   3. `BackdropCallback` paints the blurred cover full-screen behind the
//!      immersive now-playing page.
//!   4. `PanelCallback` paints a rounded glass panel: samples the blurred
//!      backdrop at screen UV, mixes the theme `surface` tint with the
//!      token opacity (dark 0.55 / light 0.35 / HC flat) + subtle noise.
//!
//! Degradation chain (token-driven, unit-tested in ui-kit and kittest-covered
//! in app): 玻璃 → 平面纯色 on software adapters / old GPUs / user off / HC.
//! Blur radius & opacity come from `ThemeState::glass_params()` — no literals.

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackTrait};
use eframe::wgpu;
use kordwin_ui_kit::tokens::{resolve_glass, FlatReason, GlassMode, ThemeState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

// ---- P4-D perf smoke: glass callback CPU timings (nanoseconds) ----
static PERF_SUM_NS: AtomicU64 = AtomicU64::new(0);
static PERF_MAX_NS: AtomicU64 = AtomicU64::new(0);
static PERF_CALLS: AtomicU64 = AtomicU64::new(0);

/// Snapshot of glass-callback CPU timings recorded so far.
/// On llvmpipe this is a *smoke* number (software rasterizer + CPU submit);
/// the 0.3ms glass-pass budget is judged on real Windows GPU hardware (G2/G3).
#[derive(Clone, Copy, Debug, Default)]
pub struct GlassPerfSnapshot {
    /// Number of recorded glass callback invocations (prepare + paint calls).
    pub frames: u64,
    pub sum_ns: u64,
    pub max_ns: u64,
}

impl GlassPerfSnapshot {
    pub fn mean_us(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            self.sum_ns as f64 / self.frames as f64 / 1000.0
        }
    }
    pub fn max_us(&self) -> f64 {
        self.max_ns as f64 / 1000.0
    }
}

/// Read accumulated glass callback timings.
pub fn perf_snapshot() -> GlassPerfSnapshot {
    GlassPerfSnapshot {
        frames: PERF_CALLS.load(Ordering::Relaxed),
        sum_ns: PERF_SUM_NS.load(Ordering::Relaxed),
        max_ns: PERF_MAX_NS.load(Ordering::Relaxed),
    }
}

#[cfg(test)]
fn perf_reset() {
    PERF_SUM_NS.store(0, Ordering::Relaxed);
    PERF_MAX_NS.store(0, Ordering::Relaxed);
    PERF_CALLS.store(0, Ordering::Relaxed);
}

fn perf_record(ns: u64) {
    PERF_SUM_NS.fetch_add(ns, Ordering::Relaxed);
    PERF_CALLS.fetch_add(1, Ordering::Relaxed);
    PERF_MAX_NS.fetch_max(ns, Ordering::Relaxed);
}

pub const PANEL_SLOTS: usize = 6;
const SRC_SIZE: u32 = 512;
const BLUR_SIZE: u32 = 256;
const TEX_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PanelUniform {
    screen: [f32; 2],
    _p0: [f32; 2],
    rect: [f32; 4],
    tint_op: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BackdropUniform {
    screen: [f32; 2],
    mixv: [f32; 2],
    tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct BlurUniform {
    step: [f32; 2],
    _pad: [f32; 2],
}

fn as_bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// sRGB 8-bit channel → linear f32 in [0,1] (shader mixes in linear space).
fn srgb_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_tint(c: egui::Color32) -> [f32; 3] {
    [
        srgb_to_linear(c.r()),
        srgb_to_linear(c.g()),
        srgb_to_linear(c.b()),
    ]
}

fn make_tex(
    device: &wgpu::Device,
    label: &str,
    size: u32,
    usage: wgpu::TextureUsages,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TEX_FORMAT,
        usage,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

struct GlassGpu {
    panel_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    _src_tex: wgpu::Texture,
    _tmp_tex: wgpu::Texture,
    _blur_tex: wgpu::Texture,
    tmp_view: wgpu::TextureView,
    blur_view: wgpu::TextureView,
    _sampler: wgpu::Sampler,
    panel_uniforms: Vec<wgpu::Buffer>,
    panel_bgs: Vec<wgpu::BindGroup>,
    blur_uniform_h: wgpu::Buffer,
    blur_uniform_v: wgpu::Buffer,
    blur_bg_h: wgpu::BindGroup,
    blur_bg_v: wgpu::BindGroup,
    backdrop_uniform: wgpu::Buffer,
    backdrop_bg: wgpu::BindGroup,
    /// Set when the cover source changed (uploaded outside a frame); the next
    /// `prepare` runs the two blur passes on the GPU.
    blur_dirty: bool,
}

fn tex_bgl(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn make_bg(
    device: &wgpu::Device,
    label: &str,
    bgl: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform.as_entire_binding(),
            },
        ],
    })
}

fn make_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader_src: &str,
    fs_entry: &str,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(shader_src.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fs_entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn make_uniform(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target_format: wgpu::TextureFormat,
) -> GlassGpu {
    let bgl = tex_bgl(device, "glass-bgl");
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glass-layout"),
        bind_group_layouts: &[&bgl],
        push_constant_ranges: &[],
    });
    let panel_pipeline = make_pipeline(
        device,
        "glass-panel",
        &layout,
        include_str!("shaders/panel.wgsl"),
        "fs_panel",
        target_format,
        wgpu::BlendState::ALPHA_BLENDING,
    );
    let backdrop_pipeline = make_pipeline(
        device,
        "glass-backdrop",
        &layout,
        include_str!("shaders/backdrop.wgsl"),
        "fs_backdrop",
        target_format,
        wgpu::BlendState::REPLACE,
    );
    let blur_pipeline = make_pipeline(
        device,
        "glass-blur",
        &layout,
        include_str!("shaders/blur.wgsl"),
        "fs_blur",
        TEX_FORMAT,
        wgpu::BlendState::REPLACE,
    );

    let (_src_tex, src_view) = make_tex(
        device,
        "glass-src",
        SRC_SIZE,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let (_tmp_tex, tmp_view) = make_tex(
        device,
        "glass-tmp",
        BLUR_SIZE,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let (_blur_tex, blur_view) = make_tex(
        device,
        "glass-blur",
        BLUR_SIZE,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("glass-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    // Initial backdrop: soft procedural ambient so glass never samples garbage
    // before a cover arrives (startup work, not per-frame).
    let mut init = Vec::with_capacity((SRC_SIZE * SRC_SIZE * 4) as usize);
    for y in 0..SRC_SIZE {
        for x in 0..SRC_SIZE {
            let fx = x as f32 / SRC_SIZE as f32;
            let fy = y as f32 / SRC_SIZE as f32;
            let r = 34.0 + 70.0 * (fx * 3.1 + fy * 1.7).sin().abs();
            let g = 30.0 + 58.0 * (fy * 2.7 + fx * 1.3).cos().abs();
            let b = 52.0 + 86.0 * ((fx + fy) * 2.2).sin().abs();
            init.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &_src_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &init,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SRC_SIZE * 4),
            rows_per_image: Some(SRC_SIZE),
        },
        wgpu::Extent3d {
            width: SRC_SIZE,
            height: SRC_SIZE,
            depth_or_array_layers: 1,
        },
    );

    let blur_uniform_h = make_uniform(device, "glass-blur-uh", std::mem::size_of::<BlurUniform>());
    let blur_uniform_v = make_uniform(device, "glass-blur-uv", std::mem::size_of::<BlurUniform>());
    let blur_bg_h = make_bg(
        device,
        "glass-blur-h",
        &bgl,
        &src_view,
        &sampler,
        &blur_uniform_h,
    );
    let blur_bg_v = make_bg(
        device,
        "glass-blur-v",
        &bgl,
        &tmp_view,
        &sampler,
        &blur_uniform_v,
    );

    let backdrop_uniform = make_uniform(
        device,
        "glass-backdrop-u",
        std::mem::size_of::<BackdropUniform>(),
    );
    let backdrop_bg = make_bg(
        device,
        "glass-backdrop",
        &bgl,
        &blur_view,
        &sampler,
        &backdrop_uniform,
    );

    let mut panel_uniforms = Vec::with_capacity(PANEL_SLOTS);
    let mut panel_bgs = Vec::with_capacity(PANEL_SLOTS);
    for i in 0..PANEL_SLOTS {
        let u = make_uniform(device, "glass-panel-u", std::mem::size_of::<PanelUniform>());
        let bg = make_bg(
            device,
            &format!("glass-panel-bg-{i}"),
            &bgl,
            &blur_view,
            &sampler,
            &u,
        );
        panel_uniforms.push(u);
        panel_bgs.push(bg);
    }

    GlassGpu {
        panel_pipeline,
        backdrop_pipeline,
        blur_pipeline,
        _src_tex,
        _tmp_tex,
        _blur_tex,
        tmp_view,
        blur_view,
        _sampler: sampler,
        panel_uniforms,
        panel_bgs,
        blur_uniform_h,
        blur_uniform_v,
        blur_bg_h,
        blur_bg_v,
        backdrop_uniform,
        backdrop_bg,
        blur_dirty: true,
    }
}

impl GlassGpu {
    fn run_blur(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        blur_radius_px: f32,
    ) {
        let step = (blur_radius_px.max(1.0) * 0.35 / BLUR_SIZE as f32).clamp(0.002, 0.08);
        let uh = BlurUniform {
            step: [step, 0.0],
            _pad: [0.0; 2],
        };
        let uv = BlurUniform {
            step: [0.0, step],
            _pad: [0.0; 2],
        };
        queue.write_buffer(&self.blur_uniform_h, 0, as_bytes(&uh));
        queue.write_buffer(&self.blur_uniform_v, 0, as_bytes(&uv));

        // Horizontal pass: src → tmp.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass-blur-h"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.tmp_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.blur_pipeline);
            pass.set_bind_group(0, &self.blur_bg_h, &[]);
            pass.draw(0..3, 0..1);
        }
        // Vertical pass: tmp → blur.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass-blur-v"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.blur_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.blur_pipeline);
            pass.set_bind_group(0, &self.blur_bg_v, &[]);
            pass.draw(0..3, 0..1);
        }
        self.blur_dirty = false;
    }
}

/// Full-screen blurred cover backdrop (painted behind the now-playing page).
#[derive(Clone)]
pub struct BackdropCallback {
    uniform: BackdropUniform,
    blur_radius_px: f32,
}

impl CallbackTrait for BackdropCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let t0 = std::time::Instant::now();
        if let Some(gpu) = callback_resources.get_mut::<GlassGpu>() {
            if gpu.blur_dirty {
                let _ = device;
                gpu.run_blur(queue, encoder, self.blur_radius_px);
            }
            queue.write_buffer(&gpu.backdrop_uniform, 0, as_bytes(&self.uniform));
        }
        perf_record(t0.elapsed().as_nanos() as u64);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        let t0 = std::time::Instant::now();
        if let Some(gpu) = callback_resources.get::<GlassGpu>() {
            render_pass.set_pipeline(&gpu.backdrop_pipeline);
            render_pass.set_bind_group(0, &gpu.backdrop_bg, &[]);
            render_pass.draw(0..3, 0..1);
        }
        perf_record(t0.elapsed().as_nanos() as u64);
    }
}

/// Rounded glass panel sampling the blurred backdrop.
#[derive(Clone)]
pub struct PanelCallback {
    slot: usize,
    uniform: PanelUniform,
    blur_radius_px: f32,
}

impl CallbackTrait for PanelCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let t0 = std::time::Instant::now();
        if let Some(gpu) = callback_resources.get_mut::<GlassGpu>() {
            if gpu.blur_dirty {
                let _ = device;
                gpu.run_blur(queue, encoder, self.blur_radius_px);
            }
            if let Some(u) = gpu.panel_uniforms.get(self.slot) {
                queue.write_buffer(u, 0, as_bytes(&self.uniform));
            }
        }
        perf_record(t0.elapsed().as_nanos() as u64);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        let t0 = std::time::Instant::now();
        if let Some(gpu) = callback_resources.get::<GlassGpu>() {
            if let Some(bg) = gpu.panel_bgs.get(self.slot) {
                render_pass.set_pipeline(&gpu.panel_pipeline);
                render_pass.set_bind_group(0, bg, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
        perf_record(t0.elapsed().as_nanos() as u64);
    }
}

/// Runtime bridge owned by the UI: decides whether the GPU pass is active and
/// accepts cover uploads outside of the frame loop.
pub struct GlassRuntime {
    render_state: Option<egui_wgpu::RenderState>,
    pub decision: FlatReason,
    pub adapter_software: bool,
    pub adapter_desc: String,
}

impl GlassRuntime {
    /// Resolve the degradation chain and (when active) create GPU resources.
    pub fn init(cc: &eframe::CreationContext<'_>, theme: &ThemeState, mode: GlassMode) -> Self {
        let Some(rs) = cc.wgpu_render_state.as_ref() else {
            return Self {
                render_state: None,
                decision: FlatReason::SoftwareAdapter,
                adapter_software: true,
                adapter_desc: "no-wgpu-render-state".into(),
            };
        };
        let info = rs.adapter.get_info();
        let software = matches!(info.device_type, wgpu::DeviceType::Cpu)
            || ["llvmpipe", "lavapipe", "warp", "software", "swiftshader"]
                .iter()
                .any(|n| info.name.to_lowercase().contains(n));
        let decision = resolve_glass(theme, software, mode);
        let adapter_desc = format!(
            "{} | {:?} | {:?}",
            info.name, info.backend, info.device_type
        );
        if !decision.is_flat() {
            let gpu = create_gpu(&rs.device, &rs.queue, rs.target_format);
            rs.renderer.write().callback_resources.insert(gpu);
        }
        Self {
            render_state: Some(rs.clone()),
            decision,
            adapter_software: software,
            adapter_desc,
        }
    }

    /// GPU resources are installed (callback_resources holds GlassGpu).
    pub fn ready(&self) -> bool {
        !self.decision.is_flat() && self.render_state.is_some()
    }

    /// Upload a decoded cover (512×512 RGBA, box-resampled if needed) into the
    /// glass source texture. Called on image arrival, never per frame.
    pub fn upload_cover(&self, width: u32, height: u32, rgba: &[u8]) {
        if !self.ready() || width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize
        {
            return;
        }
        let Some(rs) = &self.render_state else {
            return;
        };
        let dst_size = SRC_SIZE as usize;
        let mut buf = vec![0u8; dst_size * dst_size * 4];
        // Nearest-neighbour box sample into SRC_SIZE×SRC_SIZE.
        for y in 0..dst_size {
            let sy = (y * height as usize / dst_size).min(height as usize - 1);
            for x in 0..dst_size {
                let sx = (x * width as usize / dst_size).min(width as usize - 1);
                let si = (sy * width as usize + sx) * 4;
                let di = (y * dst_size + x) * 4;
                buf[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            }
        }
        {
            let rend = rs.renderer.read();
            if let Some(gpu) = rend.callback_resources.get::<GlassGpu>() {
                rs.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &gpu._src_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &buf,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(SRC_SIZE * 4),
                        rows_per_image: Some(SRC_SIZE),
                    },
                    wgpu::Extent3d {
                        width: SRC_SIZE,
                        height: SRC_SIZE,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        if let Some(gpu) = rs.renderer.write().callback_resources.get_mut::<GlassGpu>() {
            gpu.blur_dirty = true;
        }
    }
}

/// Convenience wrapper around the runtime kept by the UI / tests.
pub type SharedGlass = Arc<GlassRuntime>;

fn rect_px(rect: egui::Rect, ppp: f32) -> [f32; 4] {
    [
        rect.min.x * ppp,
        rect.min.y * ppp,
        rect.width() * ppp,
        rect.height() * ppp,
    ]
}

/// Build the backdrop paint shape (full blur + dim tint tokens).
pub fn backdrop_shape(
    ui: &egui::Ui,
    rect: egui::Rect,
    theme: &ThemeState,
    font_scale: f32,
) -> egui::Shape {
    let ppp = ui.ctx().pixels_per_point();
    let screen = ui.ctx().screen_rect();
    let pal = theme.palette();
    let g = theme.glass_params();
    let tint = linear_tint(pal.background);
    let (dim, mix) = if theme.id == kordwin_ui_kit::tokens::ThemeId::Light {
        (0.94, 0.45)
    } else {
        (0.66, 0.12)
    };
    let uniform = BackdropUniform {
        screen: [screen.width() * ppp, screen.height() * ppp],
        mixv: [dim, mix],
        tint: [tint[0], tint[1], tint[2], 1.0],
    };
    let _ = font_scale;
    egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(
        rect,
        BackdropCallback {
            uniform,
            blur_radius_px: g.blur_radius_px,
        },
    ))
}

/// Build a rounded glass panel shape for `rect` (tint/opacity/corner from tokens).
pub fn panel_shape(
    ui: &egui::Ui,
    rect: egui::Rect,
    theme: &ThemeState,
    slot: usize,
) -> egui::Shape {
    let ppp = ui.ctx().pixels_per_point();
    let screen = ui.ctx().screen_rect();
    let pal = theme.palette();
    let g = theme.glass_params();
    let tint = linear_tint(pal.surface);
    let uniform = PanelUniform {
        screen: [screen.width() * ppp, screen.height() * ppp],
        _p0: [0.0; 2],
        rect: rect_px(rect, ppp),
        tint_op: [tint[0], tint[1], tint[2], g.opacity],
        params: [14.0 * ppp, 0.035, 0.0, 0.0],
    };
    egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(
        rect,
        PanelCallback {
            slot: slot % PANEL_SLOTS,
            uniform,
            blur_radius_px: g.blur_radius_px,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perf_snapshot_accumulates_calls() {
        perf_reset();
        perf_record(1_000);
        perf_record(3_000);
        perf_record(2_000);
        let s = perf_snapshot();
        assert_eq!(s.frames, 3);
        assert_eq!(s.sum_ns, 6_000);
        assert_eq!(s.max_ns, 3_000);
        assert!((s.mean_us() - 2.0).abs() < 1e-9);
        assert!((s.max_us() - 3.0).abs() < 1e-9);
        perf_reset();
        let z = perf_snapshot();
        assert_eq!(z.frames, 0);
        assert_eq!(z.mean_us(), 0.0);
        println!("GLASS_PERF accumulate=PASS mean_us=2.0 max_us=3.0");
    }
}
