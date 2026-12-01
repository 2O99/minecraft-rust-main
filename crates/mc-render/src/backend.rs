//! wgpu backend: device, surface, pipelines and chunk drawing.
//!
//! Vanilla 1.7.10 renders through LWJGL 2 immediate-mode OpenGL: `Tessellator`
//! accumulates vertices into a buffer and `WorldRenderer` issues draw calls
//! per 16³ render chunk, with display lists caching the geometry.
//!
//! There is no modern equivalent for any of that, so this is a rewrite rather
//! than a port. What is preserved is the observable result: the same face
//! culling and shading (in [`crate::mesh`]), the same texture atlas (in
//! [`crate::atlas`]), the same camera transforms (in [`crate::camera`]), the
//! same lightmap curve and fog (in `block.wgsl`), `GL_LEQUAL` depth
//! testing, alpha testing at 0.1 for pass 0 and alpha blending for pass 1.
//!
//! # Frames
//!
//! A frame is begun with [`Renderer::begin_frame`] (on screen) or
//! [`Renderer::begin_capture`] (offscreen, for screenshots), drawn into with
//! [`Renderer::draw_world`] and the GUI layer, and ended with
//! [`Renderer::finish`].
//!
//! # Not yet implemented
//!
//! Sorting of translucent faces, frustum culling. Each changes the image and
//! is tracked in `docs/COMPATIBILITY.md`.

use crate::atlas::TextureAtlas;
use crate::camera::Camera;
use crate::mesh::BlockVertex;
use crate::tess::FogMode;

/// Errors from initialising or using the renderer.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("no GPU adapter supports the required features")]
    NoAdapter,
    #[error("failed to request a device: {0}")]
    DeviceRequest(#[from] wgpu::RequestDeviceError),
    #[error("failed to configure the surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("surface was lost and could not be recovered")]
    SurfaceLost,
}

/// Uniform data shared by every draw call in a frame.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    /// Combined view-projection matrix (camera at the origin).
    pub view_proj: [[f32; 4]; 4],
    /// Atlas tile grid: `(cols, rows, tile_size_px, atlas_size_px)`.
    pub atlas_grid: [f32; 4],
    /// Fog colour (RGB); alpha 1 for radial fog (`GL_EYE_RADIAL_NV`), 0
    /// for the depth along the view.
    pub fog_color: [f32; 4],
    /// `(night vision brightness or 0, 0, sun_brightness, gamma)`.
    pub params: [f32; 4],
    /// Inverse of `view_proj`, for reconstructing view rays (sky pass).
    pub inv_view_proj: [[f32; 4]; 4],
    /// `World.getSkyColor` (RGB).
    pub sky_color: [f32; 4],
    /// `(camera height above the horizon, 1 for a short render distance,
    /// lightning flash, the sky planes drawn: 1 above, 2 at the horizon, 4
    /// the void)`.
    pub sky_params: [f32; 4],
    /// The modelview matrix alone (camera-relative world → eye space), for
    /// the fog distance.
    pub view: [[f32; 4]; 4],
    /// The terrain's fog: `(mode, start, end, density)`, mode 0 for
    /// `GL_FOG` off, 1 for `GL_LINEAR`, 2 for `GL_EXP`.
    pub terrain_fog: [f32; 4],
    /// The sky's fog (`setupFog(-1)`), as `terrain_fog`.
    pub sky_fog: [f32; 4],
}

/// A fog as the shader reads it: `(mode, start, end, density)`.
fn fog_uniform(fog: Option<FogMode>) -> [f32; 4] {
    match fog {
        None => [0.0; 4],
        Some(FogMode::Linear { start, end }) => [1.0, start, end, 0.0],
        Some(FogMode::Exp { density }) => [2.0, 0.0, 0.0, density],
    }
}

/// The camera of one frame, as `EntityRenderer.setupCameraTransform` leaves
/// the GL matrices: a projection and a modelview that is relative to
/// `origin` (vanilla's `renderPosX/Y/Z`, the interpolated position of the
/// view entity). The modelview carries everything else: view bobbing, the
/// hurt tilt, the third-person offset and the look rotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Projection, in wgpu clip space (z in 0..w).
    pub projection: glam::Mat4,
    pub modelview: glam::Mat4,
    pub origin: glam::DVec3,
}

impl View {
    /// Where the eye is in the world: `origin` moved by the modelview's
    /// own offset (the third-person camera's distance, view bobbing).
    pub fn eye(&self) -> glam::DVec3 {
        let offset = self.modelview.inverse().w_axis.truncate();
        self.origin + offset.as_dvec3()
    }

    /// The view of a plain first-person [`Camera`].
    pub fn from_camera(camera: &Camera, aspect: f32) -> Self {
        View {
            projection: camera.projection_matrix(aspect),
            modelview: camera.view_rotation(),
            origin: camera.position.as_dvec3(),
        }
    }
}

/// World-pass settings that vanilla derives from `EntityRenderer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldParams {
    /// `EntityRenderer.fogColorRed/Green/Blue`; also the clear colour.
    pub fog_color: [f32; 3],
    /// `setupFog(0)`: the terrain's and the entities' fog, or `None` while
    /// `GL_FOG` is off for them (OptiFine's Fog: OFF).
    pub fog: Option<FogMode>,
    /// `setupFog(-1)`: the sky's fog, which OptiFine never turns off.
    pub sky_fog: FogMode,
    /// `GL_FOG_DISTANCE_MODE_NV` is `GL_EYE_RADIAL_NV` (Fancy fog).
    pub fog_radial: bool,
    /// `World.getSunBrightness`: 1 at noon, 0.2 at midnight.
    pub sun_brightness: f32,
    /// `GameSettings.gammaSetting` (0 = Moody, 1 = Bright).
    pub gamma: f32,
    /// `World.getSkyColor`.
    pub sky_color: [f32; 3],
    /// Eye height minus `World.getHorizon()` (63 for normal worlds).
    pub above_horizon: f32,
    /// `renderSky`'s overworld branch runs (`isSurfaceWorld`, and one of
    /// OptiFine's Sky, Sun & Moon or Stars on): the void under the horizon.
    pub sky_void: bool,
    /// `glSkyList`, the plane above (OptiFine's Sky option).
    pub sky_top: bool,
    /// `glSkyList2`, the plane at the horizon (OptiFine's Sky option and
    /// CheatBreaker's "Show Bottom Sky Layer").
    pub sky_bottom: bool,
    /// `renderDistanceChunks <= 4`: the horizon plane takes the fog colour.
    pub short_render_distance: bool,
    /// `World.lastLightningBolt > 0`: the lightmap ignores the sun.
    pub lightning_flash: bool,
    /// `EntityRenderer.getNightVisionBrightness` while the client player
    /// has night vision, else 0.
    pub night_vision: f32,
}

impl Default for WorldParams {
    fn default() -> Self {
        // A clear day at a 12-chunk render distance with OptiFine's
        // default Fast fog (farPlane = 192 × 0.83, starting at 0.8 of it).
        let far = 192.0 * 0.83;
        Self {
            fog_color: [0.66, 0.8, 1.0],
            fog: Some(FogMode::Linear {
                start: far * 0.8,
                end: far,
            }),
            sky_fog: FogMode::Linear {
                start: 0.0,
                end: far,
            },
            fog_radial: false,
            sun_brightness: 1.0,
            gamma: 0.0,
            sky_color: [0.47, 0.65, 1.0],
            above_horizon: 8.0,
            sky_void: true,
            sky_top: true,
            sky_bottom: true,
            short_render_distance: false,
            lightning_flash: false,
            night_vision: 0.0,
        }
    }
}

/// Per-draw chunk origin relative to the camera, fed as an instance
/// attribute.
///
/// This used to be a field of [`Uniforms`] rewritten with
/// `queue.write_buffer` before each draw. wgpu executes every queued write
/// before the submitted command buffer runs, so all chunks were drawn with
/// the *last* chunk's offset, stacked on top of each other. Instance data is
/// recorded into the command stream, so each draw gets its own offset.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ChunkInstance {
    pub offset: [f32; 3],
}

impl ChunkInstance {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ChunkInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                offset: 0,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x3,
            }],
        }
    }

    /// Offset of chunk `(cx, cz)` relative to `camera`, computed in `f64` so
    /// it stays exact far from the origin (vanilla: `posX - renderPosX`).
    pub fn relative(cx: i32, cz: i32, camera: glam::DVec3) -> Self {
        Self {
            offset: [
                (cx as f64 * 16.0 - camera.x) as f32,
                (-camera.y) as f32,
                (cz as f64 * 16.0 - camera.z) as f32,
            ],
        }
    }
}

impl Uniforms {
    pub fn new(camera: &Camera, aspect: f32, atlas: &TextureAtlas, p: &WorldParams) -> Self {
        Self::from_view(&View::from_camera(camera, aspect), atlas, p)
    }

    pub fn from_view(view: &View, atlas: &TextureAtlas, p: &WorldParams) -> Self {
        let vp = view.projection * view.modelview;
        Self {
            view: view.modelview.to_cols_array_2d(),
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            sky_color: [p.sky_color[0], p.sky_color[1], p.sky_color[2], 1.0],
            sky_params: [
                p.above_horizon,
                if p.short_render_distance { 1.0 } else { 0.0 },
                if p.lightning_flash { 1.0 } else { 0.0 },
                (p.sky_top as u32 | (p.sky_bottom as u32) << 1 | (p.sky_void as u32) << 2) as f32,
            ],
            atlas_grid: [
                atlas.cols as f32,
                atlas.rows as f32,
                atlas.tile_size as f32,
                atlas.width() as f32,
            ],
            fog_color: [
                p.fog_color[0],
                p.fog_color[1],
                p.fog_color[2],
                if p.fog_radial { 1.0 } else { 0.0 },
            ],
            params: [p.night_vision, 0.0, p.sun_brightness, p.gamma],
            terrain_fog: fog_uniform(p.fog),
            sky_fog: fog_uniform(Some(p.sky_fog)),
        }
    }
}

/// One uploaded mesh.
pub use crate::chunk_arena::ChunkBuffer;

/// `DrawIndexedIndirectArgs`: one terrain draw, as the GPU reads it from
/// an indirect buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
struct IndexedDraw {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

/// The draws of `b` (chunk `instance` of the frame's list) for its runs of
/// sections `visible` keeps, and of quads facing `eye` (chunk-local).
fn push_draws(
    b: &ChunkBuffer,
    instance: u32,
    visible: impl FnMut(i32) -> bool,
    eye: Option<[f32; 3]>,
    out: &mut Vec<IndexedDraw>,
) {
    b.visible_runs(visible, eye, |r| {
        out.push(IndexedDraw {
            index_count: r.end - r.start,
            instance_count: 1,
            first_index: b.first_index + r.start,
            base_vertex: b.vertices.start as i32,
            first_instance: instance,
        })
    });
}

/// Every chunk's whole mesh in one pass, drawn one by one.
fn whole_draws<'a>(
    chunks: &[DrawChunk<'a>],
    buffer: impl Fn(&DrawChunk<'a>) -> Option<&'a ChunkBuffer>,
) -> PassDraws {
    let mut draws = Vec::new();
    for (i, c) in chunks.iter().enumerate() {
        if let Some(b) = buffer(c) {
            push_draws(b, i as u32, |_| true, None, &mut draws);
        }
    }
    PassDraws {
        draws,
        indirect: None,
    }
}

/// The terrain draws of one pass for a frame.
#[derive(Debug, Clone, Default)]
struct PassDraws {
    draws: Vec<IndexedDraw>,
    /// Where `draws` were written in the indirect buffer, when they are
    /// drawn with one `multi_draw_indexed_indirect`.
    indirect: Option<std::ops::Range<u64>>,
}

/// A chunk column to draw: its position and its two passes.
#[derive(Debug, Clone, Copy)]
pub struct DrawChunk<'a> {
    pub pos: (i32, i32),
    pub solid: Option<&'a ChunkBuffer>,
    pub translucent: Option<&'a ChunkBuffer>,
}

/// The world's frame data written by [`Renderer::prepare_world`], for the
/// terrain recorded into [`Renderer::begin_world_pass`]'s pass.
#[derive(Debug, Clone)]
pub struct WorldPrep {
    /// The chunks' offsets in `instances`.
    instances: Option<std::ops::Range<u64>>,
    /// Pass 0's and pass 1's draws: the sections in view of each chunk.
    solid: PassDraws,
    translucent: PassDraws,
}

/// An in-progress frame.
pub struct Frame {
    pub encoder: wgpu::CommandEncoder,
    pub view: wgpu::TextureView,
    target: FrameTarget,
    width: u32,
    height: u32,
}

enum FrameTarget {
    Surface(wgpu::SurfaceTexture),
    Capture(wgpu::Texture),
}

impl Frame {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// The rendering backend.
///
/// The `'window` lifetime ties the surface to the window it was created from,
/// which `wgpu` requires: dropping the window first would leave the surface
/// dangling.
pub struct Renderer<'window> {
    /// The chosen adapter (backend, vendor, name, driver).
    pub adapter_info: wgpu::AdapterInfo,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: wgpu::Surface<'window>,
    pub config: wgpu::SurfaceConfiguration,
    /// `renderSky`'s plane above the eye.
    sky_top_pipeline: wgpu::RenderPipeline,
    /// `renderSky`'s void and plane at the horizon.
    sky_bottom_pipeline: wgpu::RenderPipeline,
    solid_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniform_buffer: wgpu::Buffer,
    /// Depth buffer, recreated on resize to match the surface.
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    atlas_texture: Option<wgpu::Texture>,
    atlas_bind_group: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    /// Fog, daylight and gamma for the world pass.
    pub world: WorldParams,
    /// Present modes the surface supports.
    present_modes: Vec<wgpu::PresentMode>,
    /// The frames handed to the GPU, for [`Self::wait_for_gpu`].
    in_flight: InFlight<wgpu::SubmissionIndex>,
    /// `MCRS_NO_GPU_WAIT` leaves [`Self::wait_for_gpu`] out.
    gpu_wait: bool,
    /// The frame's chunk offsets, and what was last written there.
    instances: crate::frame_vertices::FrameVertices,
    last_instances: Option<(Vec<ChunkInstance>, std::ops::Range<u64>)>,
    /// Every chunk mesh, in two shared buffers.
    arena: crate::chunk_arena::ChunkArena,
    /// The terrain's draws for `multi_draw_indexed_indirect`, while the
    /// device has it (`MCRS_NO_MULTI_DRAW` turns it off).
    indirect: Option<crate::frame_vertices::FrameVertices>,
    /// The terrain's quads facing away from the eye are left out of the
    /// draws ([`crate::mesh::Facings`]); `MCRS_NO_FACING_CULL` draws them
    /// for the GPU to cull, as before.
    facing_cull: bool,
    /// CheatBreaker's motion blur while it is on: the world pass draws
    /// into its scene.
    motion_blur: Option<crate::motion_blur::MotionBlur>,
}

/// The graphics APIs to try in turn: `WGPU_BACKEND` (vulkan, dx12, metal,
/// gl) when it is set, otherwise whichever wgpu prefers (Vulkan where there
/// is a Vulkan driver). Direct3D 12 by default drew far fewer frames than
/// Vulkan in a visible window on an RTX 5060 (2500–2700 fps against
/// 3700–4300); it only looked faster with the hidden window of capture mode.
fn backend_order() -> Vec<wgpu::Backends> {
    match wgpu::util::backend_bits_from_env() {
        Some(b) => vec![b],
        None => vec![wgpu::Backends::all()],
    }
}

/// The present mode for `Display.setVSyncEnabled(vsync)`: with VSync off the
/// frame rate is not tied to the display. `Immediate` first, as wgpu's
/// `AutoNoVsync` orders them: each frame goes to the display as soon as it
/// is drawn, tearing where the display is midway through the last one.
/// `Mailbox` only ever shows whole frames, which a recorder capturing the
/// screen may want; it comes first with `whole_frames`. `Fifo` is always
/// supported.
fn present_mode(
    supported: &[wgpu::PresentMode],
    vsync: bool,
    whole_frames: bool,
) -> wgpu::PresentMode {
    use wgpu::PresentMode::{Immediate, Mailbox};
    if !vsync {
        let order = if whole_frames {
            [Mailbox, Immediate]
        } else {
            [Immediate, Mailbox]
        };
        for mode in order {
            if supported.contains(&mode) {
                return mode;
            }
        }
    }
    wgpu::PresentMode::Fifo
}

/// The frames the surface may queue ahead of the display: one with VSync,
/// so a frame shows at the refresh after the input it was drawn from, two
/// without.
fn frame_latency(vsync: bool) -> u32 {
    if vsync { 1 } else { 2 }
}

/// The last frames handed to the GPU, oldest first. The GPU finishes them
/// in order, so waiting for one waits for those before it too.
#[derive(Debug)]
struct InFlight<T> {
    frames: std::collections::VecDeque<T>,
}

impl<T> Default for InFlight<T> {
    fn default() -> Self {
        Self {
            frames: std::collections::VecDeque::with_capacity(Self::CAP),
        }
    }
}

impl<T> InFlight<T> {
    /// More than a few are never waited for: the oldest are let go.
    const CAP: usize = 8;

    fn push(&mut self, frame: T) {
        if self.frames.len() == Self::CAP {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    /// Lets go of all but the last `keep` frames, and gives the newest of
    /// those let go: once it is done, at most `keep` are left to the GPU.
    fn beyond(&mut self, keep: usize) -> Option<T> {
        let mut newest = None;
        while self.frames.len() > keep {
            newest = self.frames.pop_front();
        }
        newest
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.frames.len()
    }
}

/// A submitted frame: an on-screen one still to be presented, or a
/// capture's pixels.
pub struct Submitted(Option<wgpu::SurfaceTexture>, Option<Vec<u8>>);

impl Submitted {
    /// Show an on-screen frame (`Display.update`); a capture returns its
    /// tightly packed RGBA8 rows, top row first.
    pub fn present(self) -> Option<Vec<u8>> {
        if let Some(tex) = self.0 {
            tex.present();
        }
        self.1
    }
}

impl<'window> Renderer<'window> {
    /// Create the surface, pick an adapter and build the block pipelines.
    pub async fn new(
        window: &'window (
                     impl raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + Sync
                 ),
        width: u32,
        height: u32,
        vsync: bool,
        whole_frames: bool,
    ) -> Result<Self, RenderError> {
        let mut picked = None;
        let mut surface_error = None;
        for backends in backend_order() {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            });
            let surface = match instance.create_surface(window) {
                Ok(s) => s,
                Err(e) => {
                    surface_error = Some(e);
                    continue;
                }
            };
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await;
            if let Some(adapter) = adapter {
                picked = Some((surface, adapter));
                break;
            }
        }
        let Some((surface, adapter)) = picked else {
            return Err(surface_error.map_or(RenderError::NoAdapter, RenderError::Surface));
        };

        // The whole terrain pass in one call, where the GPU can take the
        // chunk offsets' instance from the indirect buffer.
        let indirect_features =
            wgpu::Features::MULTI_DRAW_INDIRECT | wgpu::Features::INDIRECT_FIRST_INSTANCE;
        let multi_draw = adapter.features().contains(indirect_features)
            && std::env::var_os("MCRS_NO_MULTI_DRAW").is_none();
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("mc-render device"),
                    required_features: if multi_draw {
                        indirect_features
                    } else {
                        wgpu::Features::empty()
                    },
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await?;
        // wgpu's default answer to a validation error is a panic, which
        // closes the game: a display mode switch (a fullscreen resolution
        // such as 1280x720) can leave the surface a frame behind the
        // window. Logged instead; the next resize puts it right.
        device.on_uncaptured_error(Box::new(|e| {
            use std::sync::atomic::{AtomicU32, Ordering};
            static LOGGED: AtomicU32 = AtomicU32::new(0);
            if LOGGED.fetch_add(1, Ordering::Relaxed) < 20 {
                tracing::error!("gpu: {e}");
            }
        }));

        let adapter_info = adapter.get_info();
        let surface_caps = surface.get_capabilities(&adapter);
        let format = surface_caps
            .formats
            .iter()
            .copied()
            // Vanilla blends and multiplies colours in gamma space (no sRGB
            // framebuffer), so pick a linear-encoded (non-sRGB) format.
            .find(|f| !f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: present_mode(&surface_caps.present_modes, vsync, whole_frames),
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: Vec::new(),
            desired_maximum_frame_latency: frame_latency(vsync),
        };
        surface.configure(&device, &config);

        // TextureUtil.func_147954_b(false, mipmapped): GL_NEAREST, and
        // GL_NEAREST_MIPMAP_LINEAR between the levels of a mipmapped atlas
        // (OptiFine's Mipmap Type doesn't reach the block atlas).
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("block bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("block shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("block.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("block pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let make_pipeline = |label: &str, entry: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[BlockVertex::desc(), ChunkInstance::desc()],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: entry,
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    // Culling makes the face winding in `mesh::FACE_CORNERS`
                    // observable; plants are emitted double-sided instead.
                    cull_mode: Some(wgpu::Face::Back),
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    // GL_LEQUAL, vanilla's depth function: overlays drawn in
                    // the same plane (fancy grass sides) must pass.
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        };
        let solid_pipeline = make_pipeline("solid pipeline", "fs_solid", wgpu::BlendState::REPLACE);
        let translucent_pipeline = make_pipeline(
            "translucent pipeline",
            "fs_translucent",
            wgpu::BlendState::ALPHA_BLENDING,
        );

        // RenderGlobal.renderSky's planes: drawn without depth, the upper
        // one first, the lower ones after the sun, moon and stars.
        let make_sky_pipeline = |label: &str, entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_sky",
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: entry,
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        };
        let sky_top_pipeline = make_sky_pipeline("sky top pipeline", "fs_sky_top");
        let sky_bottom_pipeline = make_sky_pipeline("sky bottom pipeline", "fs_sky_bottom");

        let (depth_texture, depth_view) =
            create_depth_texture(&device, config.width, config.height);

        Ok(Self {
            adapter_info,
            device,
            queue,
            surface,
            config,
            sky_top_pipeline,
            sky_bottom_pipeline,
            solid_pipeline,
            translucent_pipeline,
            bind_group_layout,
            uniform_buffer,
            depth_texture,
            depth_view,
            atlas_texture: None,
            atlas_bind_group: None,
            sampler,
            world: WorldParams::default(),
            present_modes: surface_caps.present_modes.clone(),
            in_flight: InFlight::default(),
            gpu_wait: std::env::var_os("MCRS_NO_GPU_WAIT").is_none(),
            instances: crate::frame_vertices::FrameVertices::new("chunk instances"),
            last_instances: None,
            arena: crate::chunk_arena::ChunkArena::new(),
            indirect: multi_draw.then(|| {
                crate::frame_vertices::FrameVertices::with_usage(
                    "terrain draws",
                    wgpu::BufferUsages::INDIRECT,
                )
            }),
            facing_cull: std::env::var_os("MCRS_NO_FACING_CULL").is_none(),
            motion_blur: None,
        })
    }

    /// `Display.setVSyncEnabled`; with VSync off, `whole_frames` shows only
    /// whole frames (see [`present_mode`]).
    pub fn set_vsync(&mut self, vsync: bool, whole_frames: bool) {
        let mode = present_mode(&self.present_modes, vsync, whole_frames);
        if mode != self.config.present_mode {
            self.config.present_mode = mode;
            self.config.desired_maximum_frame_latency = frame_latency(vsync);
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Before a frame is begun: waits until at most `keep` of the frames
    /// handed to the GPU are unfinished, so the frame is drawn from input
    /// read no more than `keep` frames before the GPU gets to it, rather
    /// than the several the surface would let pile up. With VSync, `0`:
    /// the frame is begun with the GPU idle.
    pub fn wait_for_gpu(&mut self, keep: usize) {
        if !self.gpu_wait {
            return;
        }
        if let Some(frame) = self.in_flight.beyond(keep) {
            self.device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(frame));
        }
    }

    /// The present mode in use, for the log.
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }

    /// Whether frames wait for the display's vertical sync.
    pub fn vsync(&self) -> bool {
        self.config.present_mode == wgpu::PresentMode::Fifo
    }

    /// The world's depth buffer, for passes drawn after the terrain.
    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }

    /// The surface's colour format (the GUI pipelines render to it too).
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Upload a stitched atlas to the GPU with the mip levels
    /// `GameSettings.mipmapLevels` asks for (`TextureMap.loadTextureAtlas`).
    pub fn set_atlas(&mut self, atlas: &TextureAtlas, mipmap_levels: u32) {
        let size = wgpu::Extent3d {
            width: atlas.width(),
            height: atlas.height(),
            depth_or_array_layers: 1,
        };
        let mips = atlas.mipmaps(atlas.mip_levels(mipmap_levels));
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("block atlas"),
            size,
            mip_level_count: 1 + mips.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for (level, pixels) in std::iter::once(&atlas.pixels).chain(&mips).enumerate() {
            let (w, h) = (atlas.width() >> level, atlas.height() >> level);
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas bind group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        self.atlas_texture = Some(texture);
        self.atlas_bind_group = Some(bind_group);
    }

    /// An animated texture's new frame into the block atlas, with its own
    /// mip levels (`TextureUtil.uploadTextureMipmap` at the sprite's
    /// origin).
    pub fn update_atlas_cell(&self, cell: &crate::atlas::AtlasCell) {
        let Some(texture) = &self.atlas_texture else {
            return;
        };
        let mips = crate::atlas::cell_mipmaps(
            cell.pixels,
            cell.size,
            texture.mip_level_count().saturating_sub(1),
        );
        for (level, pixels) in std::iter::once(cell.pixels)
            .chain(mips.iter().map(Vec::as_slice))
            .enumerate()
        {
            let size = cell.size >> level;
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d {
                        x: cell.x >> level,
                        y: cell.y >> level,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * size),
                    rows_per_image: Some(size),
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Upload a mesh to the GPU (into the chunk arena). `None` for an empty
    /// mesh.
    pub fn upload_chunk(&mut self, mesh: &crate::mesh::ChunkMesh) -> Option<ChunkBuffer> {
        self.arena.upload(&self.device, &self.queue, mesh)
    }

    /// Whether the terrain is drawn with one indirect call a pass.
    pub fn multi_draw(&self) -> bool {
        self.indirect.is_some()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            let (depth, view) = create_depth_texture(&self.device, width, height);
            self.depth_texture = depth;
            self.depth_view = view;
        }
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height.max(1) as f32
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Begin an on-screen frame.
    pub fn begin_frame(&mut self) -> Result<Frame, RenderError> {
        self.start_frame();
        let tex = match self.surface.get_current_texture() {
            Ok(t) => t,
            Err(_) => {
                // Outdated/lost: reconfigure once and retry.
                self.surface.configure(&self.device, &self.config);
                self.surface
                    .get_current_texture()
                    .map_err(|_| RenderError::SurfaceLost)?
            }
        };
        let view = tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.frame(view, FrameTarget::Surface(tex)))
    }

    /// Begin an offscreen frame of the surface's size, read back by
    /// [`Self::finish`].
    pub fn begin_capture(&mut self) -> Frame {
        self.start_frame();
        let (w, h) = self.size();
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.frame(view, FrameTarget::Capture(target))
    }

    fn frame(&self, view: wgpu::TextureView, target: FrameTarget) -> Frame {
        let encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame encoder"),
            });
        Frame {
            encoder,
            view,
            target,
            width: self.config.width,
            height: self.config.height,
        }
    }

    /// Clear the frame's colour (used by screens drawn without a world).
    pub fn clear(&self, frame: &mut Frame, color: [f32; 3]) {
        let _ = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: color[0] as f64,
                            g: color[1] as f64,
                            b: color[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
    }

    /// Draw the world: clears to the fog colour, then pass 0 for every chunk
    /// and pass 1 for every chunk, as `RenderGlobal.sortAndRender` does.
    pub fn draw_world(
        &mut self,
        frame: &mut Frame,
        camera: &Camera,
        atlas: &TextureAtlas,
        chunks: &[DrawChunk],
    ) {
        let view = View::from_camera(camera, self.aspect());
        self.draw_terrain(frame, &view, atlas, chunks);
        self.draw_translucent(frame, &view, chunks);
    }

    /// The frame's per-frame vertex data starts over.
    fn start_frame(&mut self) {
        self.instances.start_frame();
        self.last_instances = None;
        if let Some(i) = self.indirect.as_mut() {
            i.start_frame();
        }
    }

    /// The chunks' offsets from the camera, written for this frame (once
    /// for both terrain passes): their range in `self.instances`.
    fn chunk_instances(
        &mut self,
        view: &View,
        chunks: &[DrawChunk],
    ) -> Option<std::ops::Range<u64>> {
        if chunks.is_empty() {
            return None;
        }
        let instances: Vec<ChunkInstance> = chunks
            .iter()
            .map(|c| ChunkInstance::relative(c.pos.0, c.pos.1, view.origin))
            .collect();
        if let Some((last, range)) = &self.last_instances
            && bytemuck::cast_slice::<_, u8>(last) == bytemuck::cast_slice::<_, u8>(&instances)
        {
            return Some(range.clone());
        }
        let range =
            self.instances
                .push(&self.device, &self.queue, bytemuck::cast_slice(&instances));
        self.last_instances = Some((instances, range.clone()));
        Some(range)
    }

    /// The first half of `EntityRenderer.renderWorld`: the sky
    /// ([`draw_sky`](Self::draw_sky) and [`draw_sky_bottom`](Self::draw_sky_bottom),
    /// without the sun and moon) and terrain pass 0.
    pub fn draw_terrain(
        &mut self,
        frame: &mut Frame,
        view: &View,
        atlas: &TextureAtlas,
        chunks: &[DrawChunk],
    ) {
        self.draw_sky(frame, view, atlas);
        self.draw_sky_bottom(frame);
        self.draw_solid(frame, view, chunks);
    }

    /// A pass over the frame and the world's depth buffer that keeps what is
    /// there, with the frame's uniforms bound.
    fn load_pass<'f>(&'f self, frame: &'f mut Frame, label: &str) -> Option<wgpu::RenderPass<'f>> {
        let bind_group = self.atlas_bind_group.as_ref()?;
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        pass.set_bind_group(0, bind_group, &[]);
        Some(pass)
    }

    /// The world in one render pass, as a frame of `renderWorld` is one
    /// run of GL calls: each pass costs wgpu two command buffers, their
    /// barriers and a begin and end (a tenth of a frame at 2500 fps when the
    /// sky, the clouds, the terrain, the entities and the hand each had
    /// theirs). First the frame's uniforms and the chunks' offsets.
    pub fn prepare_world(
        &mut self,
        view: &View,
        atlas: &TextureAtlas,
        chunks: &[DrawChunk],
    ) -> WorldPrep {
        let uniforms = Uniforms::from_view(view, atlas, &self.world);
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        let instances = self.chunk_instances(view, chunks);
        // RenderGlobal.clipRenderersByFrustum, by vanilla's 16-block
        // render chunks: a column's sections out of view are left out.
        let frustum = crate::frustum::Frustum::new(view);
        // The quads facing away from the eye are left out too (where the
        // mesh has them grouped by facing).
        let eye = self.facing_cull.then(|| view.eye());
        let mut solid = PassDraws::default();
        let mut translucent = PassDraws::default();
        for (i, c) in chunks.iter().enumerate() {
            let visible = |sy| frustum.sees_section(c.pos.0, sy, c.pos.1);
            let corner = glam::DVec3::new(c.pos.0 as f64 * 16.0, 0.0, c.pos.1 as f64 * 16.0);
            let local = eye.map(|e| (e - corner).as_vec3().to_array());
            for (buf, out) in [(c.solid, &mut solid), (c.translucent, &mut translucent)] {
                if let Some(b) = buf {
                    push_draws(b, i as u32, visible, local, &mut out.draws);
                }
            }
        }
        if let Some(indirect) = self.indirect.as_mut() {
            for pass in [&mut solid, &mut translucent] {
                if !pass.draws.is_empty() {
                    pass.indirect = Some(indirect.push(
                        &self.device,
                        &self.queue,
                        bytemuck::cast_slice(&pass.draws),
                    ));
                }
            }
        }
        WorldPrep {
            instances,
            solid,
            translucent,
        }
    }

    /// Turn the motion blur on or off for the frames to come; on, its
    /// targets follow the surface's size (and start over when it changes).
    pub fn set_motion_blur(&mut self, on: bool) {
        let size = self.size();
        match (&self.motion_blur, on) {
            (Some(b), true) if b.size() == size => {}
            (_, true) => {
                self.motion_blur = Some(crate::motion_blur::MotionBlur::new(
                    &self.device,
                    self.config.format,
                    size,
                ));
            }
            (_, false) => self.motion_blur = None,
        }
    }

    /// Blur the world [`Self::begin_world_pass`] drew into the frame, while
    /// the motion blur is on (`ShaderGroup.loadShaderGroup`).
    pub fn record_motion_blur(&self, frame: &mut Frame, params: &crate::motion_blur::PostParams) {
        if let Some(b) = &self.motion_blur {
            b.record(&self.queue, &mut frame.encoder, &frame.view, params);
        }
    }

    /// The world's pass: `glClear` to the fog colour and of the depth. It
    /// draws into the frame, or into the motion blur's scene while that is
    /// on.
    pub fn begin_world_pass<'a>(&'a self, frame: &'a mut Frame) -> wgpu::RenderPass<'a> {
        let fog = self.world.fog_color;
        let view = self
            .motion_blur
            .as_ref()
            .map_or(&frame.view, |b| b.scene_view());
        frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: fog[0] as f64,
                            g: fog[1] as f64,
                            b: fog[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            })
    }

    /// `renderSky`'s plane above the eye (`glSkyList`), in the world's pass.
    pub fn record_sky_top<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(bind_group) = &self.atlas_bind_group else {
            return;
        };
        pass.set_pipeline(&self.sky_top_pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The void under the horizon and the plane at the horizon
    /// (`glSkyList2`), in the world's pass.
    pub fn record_sky_bottom<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(bind_group) = &self.atlas_bind_group else {
            return;
        };
        pass.set_pipeline(&self.sky_bottom_pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Terrain pass 0 in the world's pass (see [`draw_solid`](Self::draw_solid)).
    pub fn record_solid<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        prep: &WorldPrep,
        _chunks: &[DrawChunk<'a>],
    ) {
        self.record_chunks(pass, prep, &prep.solid, &self.solid_pipeline);
    }

    /// Terrain pass 1 in the world's pass (see
    /// [`draw_translucent`](Self::draw_translucent)).
    pub fn record_translucent<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        prep: &WorldPrep,
        _chunks: &[DrawChunk<'a>],
    ) {
        self.record_chunks(pass, prep, &prep.translucent, &self.translucent_pipeline);
    }

    /// One pass's terrain: the arena's buffers bound once, then one
    /// indirect call, or a draw for each run of sections in view.
    fn record_chunks<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        prep: &WorldPrep,
        draws: &PassDraws,
        pipeline: &'a wgpu::RenderPipeline,
    ) {
        if draws.draws.is_empty() {
            return;
        }
        let (Some(range), Some(instances), Some(bind_group)) = (
            prep.instances.clone(),
            self.instances.buffer(),
            &self.atlas_bind_group,
        ) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_vertex_buffer(1, instances.slice(range));
        self.record_draws(pass, draws);
    }

    /// `draws` with the arena bound (and the pipeline, bind group and
    /// instances set by the caller).
    fn record_draws<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &PassDraws) {
        let (Some(vertices), Some(indices)) =
            (self.arena.vertex_buffer(), self.arena.index_buffer())
        else {
            return;
        };
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        if let (Some(range), Some(buffer)) = (
            draws.indirect.clone(),
            self.indirect.as_ref().and_then(|i| i.buffer()),
        ) {
            pass.multi_draw_indexed_indirect(buffer, range.start, draws.draws.len() as u32);
            return;
        }
        for d in &draws.draws {
            pass.draw_indexed(
                d.first_index..d.first_index + d.index_count,
                d.base_vertex,
                d.first_instance..d.first_instance + 1,
            );
        }
    }

    /// The frame's uniforms, then `glClear` to the fog colour and
    /// `renderSky`'s plane above the eye (`glSkyList`).
    pub fn draw_sky(&mut self, frame: &mut Frame, view: &View, atlas: &TextureAtlas) {
        let uniforms = Uniforms::from_view(view, atlas, &self.world);
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        let fog = self.world.fog_color;
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: fog[0] as f64,
                            g: fog[1] as f64,
                            b: fog[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        let Some(bind_group) = &self.atlas_bind_group else {
            return;
        };
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_pipeline(&self.sky_top_pipeline);
        pass.draw(0..3, 0..1);
    }

    /// The end of `renderSky`, after the sun, moon and stars: the void under
    /// the horizon and the plane at the horizon (`glSkyList2`).
    pub fn draw_sky_bottom(&mut self, frame: &mut Frame) {
        let Some(mut pass) = self.load_pass(frame, "sky bottom pass") else {
            return;
        };
        pass.set_pipeline(&self.sky_bottom_pipeline);
        pass.draw(0..3, 0..1);
    }

    /// Terrain pass 0 (`sortAndRender(…, 0)`), over the sky.
    pub fn draw_solid(&mut self, frame: &mut Frame, view: &View, chunks: &[DrawChunk]) {
        let Some(range) = self.chunk_instances(view, chunks) else {
            return;
        };
        let Some(instances) = self.instances.buffer() else {
            return;
        };
        let Some(mut pass) = self.load_pass(frame, "solid pass") else {
            return;
        };
        pass.set_pipeline(&self.solid_pipeline);
        pass.set_vertex_buffer(1, instances.slice(range));
        let draws = whole_draws(chunks, |c| c.solid);
        self.record_draws(&mut pass, &draws);
    }

    /// Terrain pass 1 (`renderAllSortedRenderers(1, …)`): water, ice and
    /// stained glass, blended over what was drawn so far.
    pub fn draw_translucent(&mut self, frame: &mut Frame, view: &View, chunks: &[DrawChunk]) {
        let Some(range) = self.chunk_instances(view, chunks) else {
            return;
        };
        let (Some(bind_group), Some(instances)) = (&self.atlas_bind_group, self.instances.buffer())
        else {
            return;
        };
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("translucent pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_pipeline(&self.translucent_pipeline);
        pass.set_vertex_buffer(1, instances.slice(range));
        let draws = whole_draws(chunks, |c| c.translucent);
        self.record_draws(&mut pass, &draws);
    }

    /// Submit the frame. On-screen frames are presented and return `None`;
    /// captures return tightly packed RGBA8 rows, top row first.
    pub fn finish(&mut self, frame: Frame) -> Option<Vec<u8>> {
        self.submit(frame).present()
    }

    /// The first half of [`Self::finish`]: the frame's commands are handed
    /// to the GPU, and an on-screen frame waits for [`Submitted::present`].
    pub fn submit(&mut self, frame: Frame) -> Submitted {
        let Frame {
            mut encoder,
            target,
            width: w,
            height: h,
            ..
        } = frame;
        match target {
            FrameTarget::Surface(tex) => {
                let frame = self.queue.submit(std::iter::once(encoder.finish()));
                self.in_flight.push(frame);
                Submitted(Some(tex), None)
            }
            FrameTarget::Capture(texture) => {
                let padded = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                    * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
                let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("capture readback"),
                    size: (padded * h) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_texture_to_buffer(
                    wgpu::ImageCopyTexture {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::ImageCopyBuffer {
                        buffer: &readback,
                        layout: wgpu::ImageDataLayout {
                            offset: 0,
                            bytes_per_row: Some(padded),
                            rows_per_image: Some(h),
                        },
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                self.queue.submit(std::iter::once(encoder.finish()));
                let slice = readback.slice(..);
                slice.map_async(wgpu::MapMode::Read, |_| {});
                self.device.poll(wgpu::Maintain::Wait);
                let data = slice.get_mapped_range();
                let bgra = matches!(
                    self.config.format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                );
                let mut out = Vec::with_capacity((w * h * 4) as usize);
                for row in 0..h {
                    let start = (row * padded) as usize;
                    for px in data[start..start + (w * 4) as usize].as_chunks::<4>().0 {
                        if bgra {
                            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
                        } else {
                            out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                        }
                    }
                }
                drop(data);
                readback.unmap();
                Submitted(None, Some(out))
            }
        }
    }

    /// Render one on-screen world frame.
    pub fn render(
        &mut self,
        camera: &Camera,
        atlas: &TextureAtlas,
        chunks: &[DrawChunk],
    ) -> Result<(), RenderError> {
        let mut frame = self.begin_frame()?;
        self.draw_world(&mut frame, camera, atlas, chunks);
        self.finish(frame);
        Ok(())
    }

    /// Render one world frame offscreen and return it as RGBA8.
    pub fn capture(
        &mut self,
        camera: &Camera,
        atlas: &TextureAtlas,
        chunks: &[DrawChunk],
    ) -> Vec<u8> {
        let mut frame = self.begin_capture();
        self.draw_world(&mut frame, camera, atlas, chunks);
        self.finish(frame).unwrap_or_default()
    }
}

/// Vertex layout for [`BlockVertex`].
impl BlockVertex {
    /// The `wgpu` vertex buffer layout for block geometry.
    ///
    /// Attribute locations must match `block.wgsl`.
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
            0 => Float32x3, // position
            1 => Float32x2, // uv
            2 => Uint32,    // tile
            3 => Uint32,    // light
            5 => Unorm8x4,  // color
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BlockVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        }
    }
}

/// Create a depth buffer matching the surface dimensions.
fn create_depth_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth buffer"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_layout_matches_struct() {
        let d = BlockVertex::desc();
        assert_eq!(d.array_stride, 32);
        let offsets: Vec<u64> = d.attributes.iter().map(|a| a.offset).collect();
        assert_eq!(offsets, vec![0, 12, 20, 24, 28]);
    }

    #[test]
    fn uniforms_are_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<Uniforms>() % 16, 0);
    }

    #[test]
    fn instance_offset_is_relative_to_camera() {
        let i = ChunkInstance::relative(2, -1, glam::DVec3::new(30.0, 70.0, -10.0));
        assert_eq!(i.offset, [2.0, -70.0, -6.0]);
    }
}

#[cfg(test)]
mod shader_tests {
    /// The shader must parse and validate; wgpu only reports errors at
    /// runtime, when the pipeline is created.
    #[test]
    fn block_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("block.wgsl")).expect("WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL validates");
    }

    #[test]
    fn post_shader_validates() {
        let module =
            naga::front::wgsl::parse_str(include_str!("motion_blur.wgsl")).expect("WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL validates");
    }
}

#[cfg(test)]
mod present_mode_tests {
    use super::{InFlight, frame_latency, present_mode};
    use wgpu::PresentMode::{Fifo, Immediate, Mailbox};

    #[test]
    fn frames_go_out_as_soon_as_drawn_with_vsync_off() {
        assert_eq!(
            present_mode(&[Fifo, Immediate, Mailbox], false, false),
            Immediate
        );
        assert_eq!(present_mode(&[Fifo, Mailbox], false, false), Mailbox);
        assert_eq!(present_mode(&[Fifo], false, false), Fifo);
        assert_eq!(present_mode(&[Fifo, Immediate, Mailbox], true, false), Fifo);
        // Whole frames, for a recorder.
        assert_eq!(
            present_mode(&[Fifo, Immediate, Mailbox], false, true),
            Mailbox
        );
        assert_eq!(present_mode(&[Fifo, Immediate], false, true), Immediate);
        assert_eq!(present_mode(&[Fifo, Immediate, Mailbox], true, true), Fifo);
    }

    #[test]
    fn vsync_queues_one_frame_ahead_of_the_display() {
        assert_eq!(frame_latency(true), 1);
        assert_eq!(frame_latency(false), 2);
    }

    #[test]
    fn the_frames_beyond_those_kept_are_waited_for_newest_first() {
        let mut f = InFlight::default();
        assert_eq!(f.beyond(1), None);
        f.push(1);
        assert_eq!(f.beyond(1), None);
        f.push(2);
        f.push(3);
        // Waiting for 2 waits for 1 too: the GPU finishes them in order.
        assert_eq!(f.beyond(1), Some(2));
        assert_eq!(f.beyond(1), None);
        assert_eq!(f.beyond(0), Some(3));
        assert_eq!(f.beyond(0), None);
    }

    #[test]
    fn only_the_last_frames_are_remembered() {
        let mut f = InFlight::default();
        for i in 0..20 {
            f.push(i);
        }
        assert_eq!(f.len(), InFlight::<u32>::CAP);
        assert_eq!(f.beyond(0), Some(19));
    }
}
