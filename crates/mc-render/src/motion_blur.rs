//! CheatBreaker's Motion Blur (`ModuleMotionBlur`): `EntityRenderer`'s
//! shader group `shaders/post/lunar_motionblur.json` (or `motionblur.json`
//! with "Old Blur") run over the world after it is drawn, before the HUD.
//!
//! The world is drawn into [`MotionBlur::scene_view`]; one pass then mixes
//! it with the last blurred frame and writes the result both to the frame
//! and to the history the next frame reads (the group's `phosphor`, then
//! its two `blit`s). The history starts black, as the group's new
//! framebuffers do, whenever the blur starts or the size changes.

use std::sync::atomic::{AtomicUsize, Ordering};

/// What the world's post pass does this frame: the motion blur, the
/// Color Saturation mod's colour change and the Container Blur's blur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostParams {
    /// The motion blur's `Phosphor` uniform, `None` with the blur off.
    pub phosphor: Option<[f32; 3]>,
    /// "Old Blur"'s shader.
    pub old: bool,
    /// Hue (degrees), saturation, brightness and contrast (identity:
    /// `[0, 1, 1, 1]`).
    pub color: [f32; 4],
    /// The blur's radius in pixels (0: none).
    pub blur: f32,
}

impl Default for PostParams {
    fn default() -> Self {
        PostParams {
            phosphor: None,
            old: false,
            color: [0.0, 1.0, 1.0, 1.0],
            blur: 0.0,
        }
    }
}

impl PostParams {
    /// Whether the pass changes anything.
    pub fn is_active(&self) -> bool {
        self.phosphor.is_some() || self.color != [0.0, 1.0, 1.0, 1.0] || self.blur > 0.0
    }
}

/// The targets and pipeline of the blur.
pub struct MotionBlur {
    size: (u32, u32),
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    scene: wgpu::TextureView,
    history: [wgpu::TextureView; 2],
    /// `bind_groups[i]` reads the scene and `history[i]`.
    bind_groups: [wgpu::BindGroup; 2],
    /// The history the last frame wrote.
    current: AtomicUsize,
}

impl MotionBlur {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("motion blur shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("motion_blur.wgsl").into()),
        });
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("motion blur bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("motion blur pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let target = Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("motion blur pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[target.clone(), target],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("motion blur uniforms"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let target = |label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let scene = target("motion blur scene");
        let history = [
            target("motion blur history 0"),
            target("motion blur history 1"),
        ];
        let bind_group = |previous: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("motion blur bind group"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&scene),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(previous),
                    },
                ],
            })
        };
        let bind_groups = [bind_group(&history[0]), bind_group(&history[1])];
        MotionBlur {
            size,
            pipeline,
            uniforms,
            scene,
            history,
            bind_groups,
            current: AtomicUsize::new(0),
        }
    }

    /// The size its targets were made for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Where the world is drawn while the blur is on.
    pub fn scene_view(&self) -> &wgpu::TextureView {
        &self.scene
    }

    /// Draw the scene into `out` through the post pass.
    pub fn record(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        p: &PostParams,
    ) {
        let phosphor = p.phosphor.unwrap_or([1.0; 3]);
        let mode = match (p.phosphor, p.old) {
            (None, _) => 0.0,
            (Some(_), false) => 1.0,
            (Some(_), true) => 2.0,
        };
        let params: [f32; 12] = [
            phosphor[0],
            phosphor[1],
            phosphor[2],
            mode,
            p.color[0].to_radians(),
            p.color[1],
            p.color[2],
            p.color[3],
            p.blur,
            0.0,
            0.0,
            0.0,
        ];
        queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&params));
        let prev = self.current.load(Ordering::Relaxed);
        let next = 1 - prev;
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("motion blur pass"),
            color_attachments: &[attachment(out), attachment(&self.history[next])],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_groups[prev], &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.current.store(next, Ordering::Relaxed);
    }
}
