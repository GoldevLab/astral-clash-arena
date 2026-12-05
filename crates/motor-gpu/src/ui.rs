//! 2D GPU UI & HUD overlay renderer: SDF rounded rects, gradients, portraits, and
//! dynamic glyph atlas powered by `ab_glyph`.

use std::collections::HashMap;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

use crate::helpers::{
    extent, sampler_bind, sampler_entry, shader, texture_entry, uniform_entry, view_entry,
};

const FONT_BYTES: &[u8] = include_bytes!("../assets/font.ttf");
const ATLAS_SIZE: u32 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UiTextureId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct UiVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    border: [f32; 4],
    rect: [f32; 4],
    mode: f32,
}

#[derive(Clone)]
struct DrawBatch {
    texture: Option<UiTextureId>,
    first_index: u32,
    index_count: u32,
}

/// Immediate-mode 2D UI draw list for one frame. All coordinates are in screen pixels
/// matching the surface size (`0,0` top-left).
pub struct UiList {
    vertices: Vec<UiVertex>,
    indices: Vec<u32>,
    batches: Vec<DrawBatch>,
    texts: Vec<TextCmd>,
}

struct TextCmd {
    x: f32,
    y: f32,
    px: f32,
    color: [f32; 4],
    shadow: Option<[f32; 4]>,
    align: Align,
    text: String,
}

impl Default for UiList {
    fn default() -> Self {
        Self::new()
    }
}

impl UiList {
    pub fn new() -> Self {
        Self {
            vertices: Vec::with_capacity(512),
            indices: Vec::with_capacity(768),
            batches: Vec::with_capacity(16),
            texts: Vec::with_capacity(64),
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
        self.texts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() && self.texts.is_empty()
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.rounded_rect(x, y, w, h, 0.0, color, 0.0, [0.0; 4]);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: [f32; 4],
        border_w: f32,
        border_color: [f32; 4],
    ) {
        self.gradient_rect(x, y, w, h, radius, color, color, border_w, border_color);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gradient_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        top_color: [f32; 4],
        bottom_color: [f32; 4],
        border_w: f32,
        border_color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let rect = [w * 0.5, h * 0.5, radius, border_w];
        self.push_quad_colors(
            None,
            [x, y, x + w, y + h],
            [0.0, 0.0, 1.0, 1.0],
            top_color,
            bottom_color,
            border_color,
            rect,
            0.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        border_w: f32,
        border_color: [f32; 4],
        texture: UiTextureId,
        tint: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let rect = [w * 0.5, h * 0.5, radius, border_w];
        self.push_quad_colors(
            Some(texture),
            [x, y, x + w, y + h],
            [0.0, 0.0, 1.0, 1.0],
            tint,
            tint,
            border_color,
            rect,
            2.0,
        );
    }

    pub fn text(&mut self, x: f32, y: f32, px: f32, color: [f32; 4], align: Align, text: &str) {
        if text.is_empty() {
            return;
        }
        self.texts.push(TextCmd {
            x,
            y,
            px,
            color,
            shadow: None,
            align,
            text: text.to_owned(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_shadow(
        &mut self,
        x: f32,
        y: f32,
        px: f32,
        color: [f32; 4],
        shadow: [f32; 4],
        align: Align,
        text: &str,
    ) {
        if text.is_empty() {
            return;
        }
        self.texts.push(TextCmd {
            x,
            y,
            px,
            color,
            shadow: Some(shadow),
            align,
            text: text.to_owned(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad_colors(
        &mut self,
        texture: Option<UiTextureId>,
        bounds: [f32; 4],
        uvs: [f32; 4],
        top_color: [f32; 4],
        bottom_color: [f32; 4],
        border: [f32; 4],
        rect: [f32; 4],
        mode: f32,
    ) {
        let [x0, y0, x1, y1] = bounds;
        let [u0, v0, u1, v1] = uvs;
        let base = self.vertices.len() as u32;
        self.vertices.extend([
            UiVertex {
                pos: [x0, y0],
                uv: [u0, v0],
                color: top_color,
                border,
                rect,
                mode,
            },
            UiVertex {
                pos: [x1, y0],
                uv: [u1, v0],
                color: top_color,
                border,
                rect,
                mode,
            },
            UiVertex {
                pos: [x1, y1],
                uv: [u1, v1],
                color: bottom_color,
                border,
                rect,
                mode,
            },
            UiVertex {
                pos: [x0, y1],
                uv: [u0, v1],
                color: bottom_color,
                border,
                rect,
                mode,
            },
        ]);
        let first_index = self.indices.len() as u32;
        self.indices
            .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
        if let Some(last) = self.batches.last_mut() {
            if last.texture == texture {
                last.index_count += 6;
                return;
            }
        }
        self.batches.push(DrawBatch {
            texture,
            first_index,
            index_count: 6,
        });
    }
}

#[derive(Clone, Copy)]
struct GlyphEntry {
    uv: [f32; 4],
    offset: [f32; 2],
    size: [f32; 2],
    advance: f32,
}

pub struct UiRenderer {
    font: FontRef<'static>,
    glyphs: HashMap<(char, u16), GlyphEntry>,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    atlas_tex: wgpu::Texture,
    atlas_data: Vec<u8>,
    atlas_dirty: bool,

    uniform_buf: wgpu::Buffer,
    global_bind: wgpu::BindGroup,
    img_layout: wgpu::BindGroupLayout,
    dummy_tex: wgpu::Texture,
    dummy_ready: bool,
    dummy_img_bind: wgpu::BindGroup,
    textures: Vec<wgpu::BindGroup>,

    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    vb_cap: usize,
    ib_cap: usize,
    batches: Vec<DrawBatch>,
    pipe: wgpu::RenderPipeline,
}

impl UiRenderer {
    pub fn new_deferred(device: &wgpu::Device, display_format: wgpu::TextureFormat) -> Self {
        let font =
            FontRef::try_from_slice(FONT_BYTES).expect("bundled ChakraPetch-Bold font is valid");
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui font atlas"),
            size: extent(ATLAS_SIZE, ATLAS_SIZE),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_tex.create_view(&Default::default());

        let dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui dummy"),
            size: extent(1, 1),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let dummy_view = dummy_tex.create_view(&Default::default());

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let global_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui global"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX),
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Float { filterable: true },
                    false,
                ),
                sampler_entry(2, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let global_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui global"),
            layout: &global_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                view_entry(1, &atlas_view),
                sampler_bind(2, &sampler),
            ],
        });

        let img_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui image"),
            entries: &[texture_entry(
                0,
                wgpu::TextureSampleType::Float { filterable: true },
                false,
            )],
        });
        let dummy_img_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui dummy image"),
            layout: &img_layout,
            entries: &[view_entry(0, &dummy_view)],
        });

        let module = shader(device, "ui", &[include_str!("shaders/ui.wgsl")]);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&global_layout), Some(&img_layout)],
            immediate_size: 0,
        });
        let target_is_srgb = if display_format.is_srgb() { 1.0 } else { 0.0 };
        let comp_opts = wgpu::PipelineCompilationOptions {
            constants: &[("target_is_srgb", target_is_srgb)],
            ..Default::default()
        };
        let attrs = wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Float32x2,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x4,
            5 => Float32
        ];
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_ui"),
                compilation_options: comp_opts.clone(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_ui"),
                compilation_options: comp_opts,
                targets: &[Some(wgpu::ColorTargetState {
                    format: display_format,
                    blend: Some(over),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let vb_cap = 2048;
        let ib_cap = 4096;
        let vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui vb"),
            size: (vb_cap * std::mem::size_of::<UiVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ib = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui ib"),
            size: (ib_cap * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            font,
            glyphs: HashMap::new(),
            cursor_x: 1,
            cursor_y: 1,
            row_h: 0,
            atlas_tex,
            atlas_data: vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize],
            atlas_dirty: false,
            uniform_buf,
            global_bind,
            img_layout,
            dummy_tex,
            dummy_ready: false,
            dummy_img_bind,
            textures: Vec::new(),
            vb,
            ib,
            vb_cap,
            ib_cap,
            batches: Vec::new(),
            pipe,
        }
    }

    pub fn register_texture(
        &mut self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> UiTextureId {
        let id = UiTextureId(self.textures.len());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui image"),
            layout: &self.img_layout,
            entries: &[view_entry(0, view)],
        });
        self.textures.push(bind);
        id
    }

    pub fn measure_text(&self, px: f32, text: &str) -> f32 {
        let scale = PxScale::from(px.max(8.0));
        let scaled = self.font.as_scaled(scale);
        let mut w = 0.0_f32;
        let mut prev = None;
        for ch in text.chars() {
            let gid = self.font.glyph_id(ch);
            if let Some(p) = prev {
                w += scaled.kern(p, gid);
            }
            w += scaled.h_advance(gid);
            prev = Some(gid);
        }
        w
    }

    fn glyph(&mut self, ch: char, px_key: u16) -> GlyphEntry {
        if let Some(&entry) = self.glyphs.get(&(ch, px_key)) {
            return entry;
        }
        let scale = PxScale::from(px_key as f32);
        let scaled = self.font.as_scaled(scale);
        let gid = self.font.glyph_id(ch);
        let advance = scaled.h_advance(gid);
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
        let Some(outlined) = self.font.outline_glyph(glyph) else {
            let entry = GlyphEntry {
                uv: [0.0; 4],
                offset: [0.0; 2],
                size: [0.0; 2],
                advance,
            };
            self.glyphs.insert((ch, px_key), entry);
            return entry;
        };
        let bb = outlined.px_bounds();
        let gw = (bb.width().ceil() as u32).max(1);
        let gh = (bb.height().ceil() as u32).max(1);

        if self.cursor_x + gw + 2 > ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.row_h + 2;
            self.row_h = 0;
        }
        if self.cursor_y + gh + 2 > ATLAS_SIZE {
            // Reset atlas if filled over many font sizes.
            self.glyphs.clear();
            self.atlas_data.fill(0);
            self.cursor_x = 1;
            self.cursor_y = 1;
            self.row_h = 0;
        }
        let ax = self.cursor_x;
        let ay = self.cursor_y;
        self.cursor_x += gw + 2;
        self.row_h = self.row_h.max(gh);

        outlined.draw(|lx, ly, cov| {
            let px = ax + lx;
            let py = ay + ly;
            if px < ATLAS_SIZE && py < ATLAS_SIZE {
                let idx = (py * ATLAS_SIZE + px) as usize;
                self.atlas_data[idx] = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        self.atlas_dirty = true;

        let inv = 1.0 / ATLAS_SIZE as f32;
        let entry = GlyphEntry {
            uv: [
                ax as f32 * inv,
                ay as f32 * inv,
                (ax + gw) as f32 * inv,
                (ay + gh) as f32 * inv,
            ],
            offset: [bb.min.x, bb.min.y],
            size: [gw as f32, gh as f32],
            advance,
        };
        self.glyphs.insert((ch, px_key), entry);
        entry
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        list: &mut UiList,
    ) {
        if !self.dummy_ready {
            queue.write_texture(
                self.dummy_tex.as_image_copy(),
                &[255, 255, 255, 255],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                self.dummy_tex.size(),
            );
            self.dummy_ready = true;
        }
        self.batches.clear();
        if list.is_empty() {
            return;
        }
        let screen = [width as f32, height as f32, 0.0, 0.0];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&screen));

        let font = self.font.clone();
        // Expand queued text commands into textured glyph quads.
        let texts = std::mem::take(&mut list.texts);
        for cmd in &texts {
            let px_key = (cmd.px.round() as u16).clamp(8, 180);
            let scale = PxScale::from(px_key as f32);
            let scaled = font.as_scaled(scale);
            let total_w = self.measure_text(px_key as f32, &cmd.text);
            let start_x = match cmd.align {
                Align::Left => cmd.x,
                Align::Center => cmd.x - total_w * 0.5,
                Align::Right => cmd.x - total_w,
            };
            let baseline_y = cmd.y + scaled.ascent();

            let passes: &[(f32, f32, [f32; 4])] = match cmd.shadow {
                Some(sc) => &[
                    (
                        (px_key as f32 * 0.06).max(1.5),
                        (px_key as f32 * 0.08).max(2.0),
                        sc,
                    ),
                    (0.0, 0.0, cmd.color),
                ],
                None => &[(0.0, 0.0, cmd.color)],
            };
            for &(ox, oy, col) in passes {
                let mut pen_x = start_x + ox;
                let mut prev = None;
                for ch in cmd.text.chars() {
                    let gid = font.glyph_id(ch);
                    if let Some(p) = prev {
                        pen_x += scaled.kern(p, gid);
                    }
                    let g = self.glyph(ch, px_key);
                    if g.size[0] > 0.0 && g.size[1] > 0.0 {
                        let gx = (pen_x + g.offset[0]).round();
                        let gy = (baseline_y + oy + g.offset[1]).round();
                        list.push_quad_colors(
                            None,
                            [gx, gy, gx + g.size[0], gy + g.size[1]],
                            g.uv,
                            col,
                            col,
                            [0.0; 4],
                            [0.0; 4],
                            1.0,
                        );
                    }
                    pen_x += g.advance;
                    prev = Some(gid);
                }
            }
        }
        list.texts = texts;

        if self.atlas_dirty {
            queue.write_texture(
                self.atlas_tex.as_image_copy(),
                &self.atlas_data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS_SIZE),
                    rows_per_image: Some(ATLAS_SIZE),
                },
                self.atlas_tex.size(),
            );
            self.atlas_dirty = false;
        }

        if list.vertices.len() > self.vb_cap {
            self.vb_cap = list.vertices.len().next_power_of_two();
            self.vb = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui vb"),
                size: (self.vb_cap * std::mem::size_of::<UiVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if list.indices.len() > self.ib_cap {
            self.ib_cap = list.indices.len().next_power_of_two();
            self.ib = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui ib"),
                size: (self.ib_cap * std::mem::size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(&self.vb, 0, bytemuck::cast_slice(&list.vertices));
        queue.write_buffer(&self.ib, 0, bytemuck::cast_slice(&list.indices));
        self.batches.clone_from(&list.batches);
        list.clear();
    }

    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        if self.batches.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui"),
            color_attachments: &[Some(crate::helpers::color_attachment(
                target,
                wgpu::LoadOp::Load,
            ))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(0, &self.global_bind, &[]);
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
        let mut bound_tex: Option<Option<UiTextureId>> = None;
        for batch in &self.batches {
            if bound_tex != Some(batch.texture) {
                let bind = batch
                    .texture
                    .and_then(|id| self.textures.get(id.0))
                    .unwrap_or(&self.dummy_img_bind);
                pass.set_bind_group(1, bind, &[]);
                bound_tex = Some(batch.texture);
            }
            pass.draw_indexed(
                batch.first_index..batch.first_index + batch.index_count,
                0,
                0..1,
            );
        }
    }
}
