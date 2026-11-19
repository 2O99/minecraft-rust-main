//! GPU side of the GUI: a texture registry (vanilla's `TextureManager` for
//! screens), offscreen render targets (`Framebuffer` / the panorama
//! viewport) and the pipelines that draw a [`DrawList`].

use crate::gui::{Blend, DrawList, GuiVertex, TextureId};

/// Texture filtering (`GL_TEXTURE_MIN/MAG_FILTER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    Linear,
}

struct GuiTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    size: (u32, u32),
    filter: Filter,
    /// `GL_TEXTURE_WRAP_S/T` is `GL_CLAMP` rather than `GL_REPEAT`.
    clamp: bool,
    /// Created as a render target in the surface format.
    target: bool,
}

/// Draws [`DrawList`]s and owns the textures they reference.
pub struct GuiRenderer {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    nearest: wgpu::Sampler,
    linear: wgpu::Sampler,
    nearest_clamp: wgpu::Sampler,
    linear_clamp: wgpu::Sampler,
    /// Indexed by (blend, write_alpha, alpha_test).
    pipelines: Vec<wgpu::RenderPipeline>,
    textures: Vec<Option<GuiTexture>>,
    /// The frame's vertices (drawn through `&self`, so behind a lock).
    vertices: std::sync::Mutex<crate::frame_vertices::FrameVertices>,
    /// What [`Self::pipelines`] are made from, for [`Self::depth_pipelines`].
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    /// The pipelines again for a pass with the world's depth buffer
    /// (neither tested nor written), made when first needed.
    depth_pipelines: Vec<std::sync::OnceLock<wgpu::RenderPipeline>>,
    /// The vertices of the list [`Self::prepare_in_pass`] readied.
    pass_vertices: crate::frame_vertices::FrameVertices,
    pass_range: Option<std::ops::Range<u64>>,
}

const BLENDS: [Blend; 11] = [
    Blend::Alpha,
    Blend::Replace,
    Blend::Invert,
    Blend::Additive,
    Blend::Crosshair,
    Blend::SrcColor,
    Blend::Darken,
    Blend::ClearAlpha,
    Blend::DstAlphaAdd,
    Blend::InvDstAlphaAdd,
    Blend::MaskedAdd,
];

fn pipeline_index(blend: Blend, write_alpha: bool, alpha_test: bool) -> usize {
    let b = BLENDS.iter().position(|x| *x == blend).unwrap_or(0);
    b * 4 + (write_alpha as usize) * 2 + alpha_test as usize
}

fn blend_state(blend: Blend) -> Option<wgpu::BlendState> {
    let comp = |src, dst| wgpu::BlendComponent {
        src_factor: src,
        dst_factor: dst,
        operation: wgpu::BlendOperation::Add,
    };
    use wgpu::BlendFactor as F;
    let alpha = comp(F::One, F::Zero);
    match blend {
        Blend::Replace => None,
        Blend::Alpha => Some(wgpu::BlendState {
            color: comp(F::SrcAlpha, F::OneMinusSrcAlpha),
            alpha,
        }),
        Blend::Invert => Some(wgpu::BlendState {
            color: comp(F::OneMinusDst, F::Zero),
            alpha: comp(F::Zero, F::One),
        }),
        Blend::Additive => Some(wgpu::BlendState {
            color: comp(F::One, F::One),
            alpha: comp(F::Zero, F::One),
        }),
        Blend::Crosshair => Some(wgpu::BlendState {
            color: comp(F::OneMinusDst, F::OneMinusSrc),
            alpha: comp(F::Zero, F::One),
        }),
        Blend::SrcColor => Some(wgpu::BlendState {
            color: comp(F::Src, F::OneMinusSrc),
            alpha: comp(F::Zero, F::One),
        }),
        Blend::Darken => Some(wgpu::BlendState {
            color: comp(F::Zero, F::OneMinusSrc),
            alpha,
        }),
        Blend::ClearAlpha => Some(wgpu::BlendState {
            color: comp(F::Zero, F::One),
            alpha: comp(F::Zero, F::Zero),
        }),
        Blend::DstAlphaAdd => Some(wgpu::BlendState {
            color: comp(F::DstAlpha, F::One),
            alpha: comp(F::Zero, F::Zero),
        }),
        Blend::InvDstAlphaAdd => Some(wgpu::BlendState {
            color: comp(F::OneMinusDstAlpha, F::One),
            alpha: comp(F::Zero, F::Zero),
        }),
        Blend::MaskedAdd => Some(wgpu::BlendState {
            color: comp(F::DstAlpha, F::One),
            alpha: comp(F::Zero, F::One),
        }),
    }
}

impl GuiRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let sampler = |filter, clamp: bool| {
            // GL_REPEAT, or GL_CLAMP (`TextureUtil.setTextureClamped`),
            // which samples the edge texels as clamping to the edge does.
            let wrap = if clamp {
                wgpu::AddressMode::ClampToEdge
            } else {
                wgpu::AddressMode::Repeat
            };
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("gui sampler"),
                address_mode_u: wrap,
                address_mode_v: wrap,
                address_mode_w: wrap,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::FilterMode::Nearest,
                ..Default::default()
            })
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gui bind group layout"),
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
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gui shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gui.wgsl").into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gui pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        // In `pipeline_index` order.
        let variants: Vec<(Blend, bool, bool)> = BLENDS
            .iter()
            .flat_map(|&mode| {
                [(false, false), (false, true), (true, false), (true, true)]
                    .map(|(write_alpha, alpha_test)| (mode, write_alpha, alpha_test))
            })
            .collect();
        let pipelines = crate::build_in_parallel(&variants, |&(mode, write_alpha, alpha_test)| {
            gui_pipeline(
                device,
                &shader,
                &pl,
                format,
                (mode, write_alpha, alpha_test),
                false,
            )
        });
        let depth_pipelines = (0..variants.len())
            .map(|_| std::sync::OnceLock::new())
            .collect();
        let mut r = GuiRenderer {
            format,
            layout,
            nearest: sampler(wgpu::FilterMode::Nearest, false),
            linear: sampler(wgpu::FilterMode::Linear, false),
            nearest_clamp: sampler(wgpu::FilterMode::Nearest, true),
            linear_clamp: sampler(wgpu::FilterMode::Linear, true),
            pipelines,
            textures: Vec::new(),
            vertices: std::sync::Mutex::new(crate::frame_vertices::FrameVertices::new(
                "gui vertices",
            )),
            shader,
            pipeline_layout: pl,
            depth_pipelines,
            pass_vertices: crate::frame_vertices::FrameVertices::new("gui pass vertices"),
            pass_range: None,
        };
        let white = r.create_texture(device, queue, 1, 1, &[255; 4], Filter::Nearest);
        debug_assert_eq!(white, TextureId::WHITE);
        r
    }
}

/// A GUI pipeline for `(blend, write_alpha, alpha_test)`; with `depth`, for
/// a pass that has the world's depth buffer.
fn gui_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pl: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    (mode, write_alpha, alpha_test): (Blend, bool, bool),
    depth: bool,
) -> wgpu::RenderPipeline {
    const ATTRS: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Unorm8x4];
    let blend = blend_state(mode);
    let mask = if write_alpha {
        wgpu::ColorWrites::ALL
    } else {
        wgpu::ColorWrites::COLOR
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gui pipeline"),
        layout: Some(pl),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: "vs_main",
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<GuiVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &ATTRS,
            }],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: if alpha_test {
                "fs_alpha_test"
            } else {
                "fs_main"
            },
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: mask,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth.then(|| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
    })
}

impl GuiRenderer {
    fn bind_group(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        filter: Filter,
        clamp: bool,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gui texture"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(match (filter, clamp) {
                        (Filter::Nearest, false) => &self.nearest,
                        (Filter::Linear, false) => &self.linear,
                        (Filter::Nearest, true) => &self.nearest_clamp,
                        (Filter::Linear, true) => &self.linear_clamp,
                    }),
                },
            ],
        })
    }

    /// The bind group layout of a texture (texture + sampler), shared with
    /// the world's immediate-mode pipelines.
    pub fn texture_layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The bind group of a registered texture.
    pub fn texture_bind_group(&self, id: TextureId) -> Option<&wgpu::BindGroup> {
        self.textures
            .get(id.0 as usize)?
            .as_ref()
            .map(|t| &t.bind_group)
    }

    fn insert(&mut self, t: GuiTexture) -> TextureId {
        if let Some(i) = self.textures.iter().position(Option::is_none) {
            self.textures[i] = Some(t);
            TextureId(i as u32)
        } else {
            self.textures.push(Some(t));
            TextureId(self.textures.len() as u32 - 1)
        }
    }

    /// Upload an RGBA8 image (`DynamicTexture` / `SimpleTexture`).
    pub fn create_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
        rgba: &[u8],
        filter: Filter,
    ) -> TextureId {
        let size = wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gui texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind_group = self.bind_group(device, &view, filter, false);
        let t = GuiTexture {
            texture,
            view,
            bind_group,
            size: (w, h),
            filter,
            clamp: false,
            target: false,
        };
        let id = self.insert(t);
        self.update_texture(queue, id, rgba);
        id
    }

    /// Replace a texture's pixels (`DynamicTexture.updateDynamicTexture`).
    pub fn update_texture(&self, queue: &wgpu::Queue, id: TextureId, rgba: &[u8]) {
        let Some(Some(t)) = self.textures.get(id.0 as usize) else {
            return;
        };
        let (w, h) = t.size;
        if t.target || rgba.len() < (w * h * 4) as usize {
            return;
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &t.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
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

    /// Replace a `w`×`h` block of a texture's pixels at `(x, y)`
    /// (`glTexSubImage2D`): an animation's next frame. A block that does
    /// not fit is left alone.
    #[allow(clippy::too_many_arguments)]
    pub fn update_texture_region(
        &self,
        queue: &wgpu::Queue,
        id: TextureId,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) {
        let Some(Some(t)) = self.textures.get(id.0 as usize) else {
            return;
        };
        let (tw, th) = t.size;
        if t.target || x + w > tw || y + h > th || rgba.len() < (w * h * 4) as usize {
            return;
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &t.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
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

    /// An offscreen colour target that can also be sampled and copied.
    pub fn create_target(
        &mut self,
        device: &wgpu::Device,
        w: u32,
        h: u32,
        filter: Filter,
    ) -> TextureId {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gui render target"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind_group = self.bind_group(device, &view, filter, false);
        self.insert(GuiTexture {
            texture,
            view,
            bind_group,
            size: (w, h),
            filter,
            clamp: false,
            target: true,
        })
    }

    /// `glTexParameteri(GL_TEXTURE_MIN/MAG_FILTER, ..)`.
    pub fn set_filter(&mut self, device: &wgpu::Device, id: TextureId, filter: Filter) {
        let Some(Some(t)) = self.textures.get(id.0 as usize) else {
            return;
        };
        if t.filter == filter {
            return;
        }
        let bg = self.bind_group(device, &t.view, filter, t.clamp);
        if let Some(Some(t)) = self.textures.get_mut(id.0 as usize) {
            t.bind_group = bg;
            t.filter = filter;
        }
    }

    /// `glTexParameteri(GL_TEXTURE_WRAP_S/T, clamp ? GL_CLAMP : GL_REPEAT)`
    /// (`TextureUtil.setTextureClamped`).
    pub fn set_clamp(&mut self, device: &wgpu::Device, id: TextureId, clamp: bool) {
        let Some(Some(t)) = self.textures.get(id.0 as usize) else {
            return;
        };
        if t.clamp == clamp {
            return;
        }
        let bg = self.bind_group(device, &t.view, t.filter, clamp);
        if let Some(Some(t)) = self.textures.get_mut(id.0 as usize) {
            t.bind_group = bg;
            t.clamp = clamp;
        }
    }

    pub fn size(&self, id: TextureId) -> Option<(u32, u32)> {
        self.textures.get(id.0 as usize)?.as_ref().map(|t| t.size)
    }

    /// Free a texture (`TextureManager.deleteTexture`). The white texture
    /// is permanent.
    pub fn delete(&mut self, id: TextureId) {
        if id != TextureId::WHITE
            && let Some(slot) = self.textures.get_mut(id.0 as usize)
        {
            *slot = None;
        }
    }

    /// A view of a render target, to draw into with [`Self::draw`].
    pub fn target_view(&self, id: TextureId) -> Option<&wgpu::TextureView> {
        self.textures
            .get(id.0 as usize)?
            .as_ref()
            .filter(|t| t.target)
            .map(|t| &t.view)
    }

    /// `glCopyTexSubImage2D`: copy `w × h` pixels from the top-left of
    /// render target `src` into `dst` (both render targets).
    pub fn copy(&self, encoder: &mut wgpu::CommandEncoder, src: TextureId, dst: TextureId) {
        let (Some(Some(s)), Some(Some(d))) = (
            self.textures.get(src.0 as usize),
            self.textures.get(dst.0 as usize),
        ) else {
            return;
        };
        if !(s.target && d.target) {
            return;
        }
        let w = s.size.0.min(d.size.0);
        let h = s.size.1.min(d.size.1);
        encoder.copy_texture_to_texture(
            s.texture.as_image_copy(),
            d.texture.as_image_copy(),
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }

    /// A new frame: its vertices go back to the start of the buffer.
    pub fn start_frame(&self) {
        self.frame_vertices().start_frame();
    }

    fn frame_vertices(&self) -> std::sync::MutexGuard<'_, crate::frame_vertices::FrameVertices> {
        self.vertices
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Ready `list` to be recorded into a pass that has the world's depth
    /// buffer ([`record_in_pass`](Self::record_in_pass)): its vertices
    /// written and its pipelines made. One list a frame.
    pub fn prepare_in_pass(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, list: &DrawList) {
        self.pass_vertices.start_frame();
        self.pass_range = (!list.vertices.is_empty()).then(|| {
            self.pass_vertices
                .push(device, queue, bytemuck::cast_slice(&list.vertices))
        });
        for cmd in &list.commands {
            let i = pipeline_index(cmd.blend, cmd.write_alpha, cmd.alpha_test);
            let key = (BLENDS[i / 4], i % 4 >= 2, i % 2 == 1);
            self.depth_pipelines[i].get_or_init(|| {
                gui_pipeline(
                    device,
                    &self.shader,
                    &self.pipeline_layout,
                    self.format,
                    key,
                    true,
                )
            });
        }
    }

    /// Record `list`, [`prepare_in_pass`](Self::prepare_in_pass)d, into
    /// `pass` (the world's, over the frame).
    pub fn record_in_pass<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, list: &DrawList) {
        let (Some(range), Some(vb)) = (self.pass_range.clone(), self.pass_vertices.buffer()) else {
            return;
        };
        pass.set_vertex_buffer(0, vb.slice(range));
        self.record_commands(pass, list, &self.depth_pipelines);
    }

    fn record_commands<'a, P: PipelineSlot>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        list: &DrawList,
        pipelines: &'a [P],
    ) {
        let (tw, th) = list.target;
        for cmd in &list.commands {
            let tex = match self.textures.get(cmd.texture.0 as usize) {
                Some(Some(t)) => t,
                _ => self.textures[0].as_ref().expect("white texture"),
            };
            match cmd.scissor {
                Some([x, y, w, h]) => {
                    let x = x.min(tw);
                    let y = y.min(th);
                    let w = w.min(tw - x);
                    let h = h.min(th - y);
                    if w == 0 || h == 0 {
                        continue;
                    }
                    pass.set_scissor_rect(x, y, w, h);
                }
                None => pass.set_scissor_rect(0, 0, tw.max(1), th.max(1)),
            }
            let Some(pipeline) =
                pipelines[pipeline_index(cmd.blend, cmd.write_alpha, cmd.alpha_test)].pipeline()
            else {
                continue;
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &tex.bind_group, &[]);
            pass.draw(cmd.first..cmd.first + cmd.count, 0..1);
        }
    }

    /// Record `list` into `view`, clearing it first when `clear` is given.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        list: &DrawList,
        clear: Option<[f32; 4]>,
    ) {
        let load = match clear {
            Some([r, g, b, a]) => wgpu::LoadOp::Clear(wgpu::Color {
                r: r as f64,
                g: g as f64,
                b: b as f64,
                a: a as f64,
            }),
            None => wgpu::LoadOp::Load,
        };
        let mut vertices = self.frame_vertices();
        let range = (!list.vertices.is_empty())
            .then(|| vertices.push(device, queue, bytemuck::cast_slice(&list.vertices)));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gui pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        let (Some(range), Some(vb)) = (range, vertices.buffer()) else {
            return;
        };
        pass.set_vertex_buffer(0, vb.slice(range));
        self.record_commands(&mut pass, list, &self.pipelines);
    }
}

/// A pipeline made up front, or one made when first needed.
trait PipelineSlot {
    fn pipeline(&self) -> Option<&wgpu::RenderPipeline>;
}

impl PipelineSlot for wgpu::RenderPipeline {
    fn pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        Some(self)
    }
}

impl PipelineSlot for std::sync::OnceLock<wgpu::RenderPipeline> {
    fn pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_indices_are_distinct() {
        let mut seen = std::collections::HashSet::new();
        for b in BLENDS {
            for w in [false, true] {
                for a in [false, true] {
                    assert!(seen.insert(pipeline_index(b, w, a)));
                }
            }
        }
        assert!(seen.iter().all(|i| *i < BLENDS.len() * 4));
    }

    #[test]
    fn gui_vertex_is_28_bytes() {
        assert_eq!(std::mem::size_of::<GuiVertex>(), 28);
    }

    #[test]
    fn gui_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("gui.wgsl")).expect("WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL validates");
    }
}
