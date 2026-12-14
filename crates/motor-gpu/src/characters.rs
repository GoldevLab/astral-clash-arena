//! Skinned characters. Each avatar has a palette of joint matrices, rewritten every frame,
//! plus a per-character style uniform for team rim aura and impact flashes.

use anyhow::{ensure, Result};
use glam::Mat4;
use motor_core::{AlphaMode, Avatar, SkinVertex};
use wgpu::util::DeviceExt;

use crate::helpers::{shader, DEPTH_FORMAT, HDR_FORMAT, SAMPLES};
use crate::texture::TextureUploader;

/// Matches the `Material` struct in `shaders/character.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialGpu {
    base_color: [f32; 4],
    shade_color: [f32; 4],
    /// x: 0 opaque, 1 cutout, 2 blended. y: cutout threshold.
    params: [f32; 4],
}

/// Matches the `CharStyle` struct in `shaders/character.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CharStyleGpu {
    flash: [f32; 4],
    rim: [f32; 4],
    outline: [f32; 4],
    morph: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlinkGpu {
    position: [f32; 4],
    normal: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<MaterialGpu>() == 48);
const _: () = assert!(std::mem::size_of::<CharStyleGpu>() == 64);
const _: () = assert!(std::mem::size_of::<BlinkGpu>() == 32);
const _: () = assert!(std::mem::size_of::<Mat4>() == 64);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Solid,
    Cutout,
    Blend,
}

struct Part {
    phase: Phase,
    /// 0 culls back faces, 1 draws both. Hair and skirts are usually both.
    sided: usize,
    material: usize,
    first_index: u32,
    index_count: u32,
}

struct Character {
    visible: bool,
    joints: usize,
    palette: wgpu::Buffer,
    style: wgpu::Buffer,
    palette_bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    ids: wgpu::Buffer,
    indices: wgpu::Buffer,
    materials: Vec<wgpu::BindGroup>,
    parts: Vec<Part>,
    /// Default outline from MToon (rgb + width). Updated each frame with combat style.
    outline: [f32; 4],
    flash: [f32; 4],
    rim: [f32; 4],
    blink: f32,
    mouth: f32,
}

pub struct Characters {
    /// `[phase][sided]`.
    color: [[wgpu::RenderPipeline; 2]; 3],
    outline: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    palette_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::Texture,
    white_ready: bool,
    textures: TextureUploader,
    list: Vec<Character>,
}

impl Characters {
    pub fn new(
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        shadow_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let palette_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("character palette"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    // Vertex needs outline width and blink; fragment needs flash/rim/outline color.
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("character material"),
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("character"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });

        let module = shader(
            device,
            "character",
            &[
                include_str!("shaders/frame.wgsl"),
                include_str!("shaders/lighting.wgsl"),
                include_str!("shaders/character.wgsl"),
            ],
        );
        let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("character"),
            bind_group_layouts: &[
                Some(frame_layout),
                Some(shadow_layout),
                Some(&palette_layout),
                Some(&material_layout),
            ],
            immediate_size: 0,
        });
        let shadow_layout_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("character shadow"),
            bind_group_layouts: &[
                Some(frame_layout),
                None,
                Some(&palette_layout),
                Some(&material_layout),
            ],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint16x4, 4 => Float32x4
        ];
        let id_attributes = wgpu::vertex_attr_array![5 => Uint32];
        let buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SkinVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: 4,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &id_attributes,
            }),
        ];

        let color_pipe = |label: &str, cull, blend: Option<wgpu::BlendState>, coverage: bool| {
            let targets = [Some(wgpu::ColorTargetState {
                format: HDR_FORMAT,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&color_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_character"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(blend.is_none()),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    alpha_to_coverage_enabled: coverage,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_character"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pair = |label: &str, blend, coverage| {
            [
                color_pipe(label, Some(wgpu::Face::Back), blend, coverage),
                color_pipe(label, None, blend, coverage),
            ]
        };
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
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("character shadow"),
            layout: Some(&shadow_layout_pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_character_shadow"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_character_shadow"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let outline_targets = [Some(wgpu::ColorTargetState {
            format: HDR_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let outline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("character outline"),
            layout: Some(&color_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_character_outline"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            // Draw back faces of the inflated hull so the silhouette rings the character.
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_character_outline"),
                compilation_options: Default::default(),
                targets: &outline_targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            color: [
                pair("character solid", None, false),
                pair("character cutout", None, true),
                pair("character blend", Some(over), false),
            ],
            outline,
            shadow,
            palette_layout,
            material_layout,
            sampler,
            white: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            white_ready: false,
            textures: TextureUploader::new(device),
            list: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn set_visible(&mut self, index: usize, visible: bool) {
        if let Some(c) = self.list.get_mut(index) {
            c.visible = visible;
        }
    }

    /// Upload one avatar. Returns its index.
    pub fn add(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        avatar: &Avatar,
    ) -> Result<usize> {
        ensure!(!avatar.vertices.is_empty(), "the avatar has no vertices");
        ensure!(!avatar.indices.is_empty(), "the avatar has no triangles");
        if !self.white_ready {
            queue.write_texture(
                self.white.as_image_copy(),
                &[255, 255, 255, 255],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                self.white.size(),
            );
            self.white_ready = true;
        }

        let joints = avatar.joints.len().max(1);
        let palette = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("character palette"),
            size: (joints * std::mem::size_of::<Mat4>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rest = vec![Mat4::IDENTITY; joints];
        queue.write_buffer(&palette, 0, bytemuck::cast_slice(&rest));

        let mut outline = [0.02f32, 0.02, 0.04, 0.014];
        for material in &avatar.materials {
            if material.outline_width > outline[3] {
                outline[3] = material.outline_width;
            }
            if material.outline_color != [0.0, 0.0, 0.0] {
                outline[0] = material.outline_color[0];
                outline[1] = material.outline_color[1];
                outline[2] = material.outline_color[2];
            }
        }
        let style = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character style"),
            contents: bytemuck::bytes_of(&CharStyleGpu {
                flash: [1.0, 1.0, 1.0, 0.0],
                rim: [1.0, 1.0, 1.0, 0.0],
                outline,
                morph: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let blink_data: Vec<BlinkGpu> = if avatar.blink.len() == avatar.vertices.len() {
            avatar
                .blink
                .iter()
                .map(|delta| BlinkGpu {
                    position: [delta[0], delta[1], delta[2], 0.0],
                    normal: [delta[3], delta[4], delta[5], 0.0],
                })
                .collect()
        } else {
            vec![BlinkGpu {
                position: [0.0; 4],
                normal: [0.0; 4],
            }]
        };
        let blink = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character blink"),
            contents: bytemuck::cast_slice(&blink_data),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let mouth_data: Vec<BlinkGpu> = if avatar.mouth.len() == avatar.vertices.len() {
            // The authored A shape is a few millimetres. At table distance that
            // barely moves the lips, so the open mouth is scaled to read while talking.
            const MOUTH_GAIN: f32 = 4.0;
            avatar
                .mouth
                .iter()
                .map(|delta| BlinkGpu {
                    position: [
                        delta[0] * MOUTH_GAIN,
                        delta[1] * MOUTH_GAIN,
                        delta[2] * MOUTH_GAIN,
                        0.0,
                    ],
                    normal: [delta[3], delta[4], delta[5], 0.0],
                })
                .collect()
        } else {
            vec![BlinkGpu {
                position: [0.0; 4],
                normal: [0.0; 4],
            }]
        };
        let mouth = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character mouth"),
            contents: bytemuck::cast_slice(&mouth_data),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let palette_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("character palette"),
            layout: &self.palette_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: palette.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: style.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: blink.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: mouth.as_entire_binding(),
                },
            ],
        });

        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character vertices"),
            contents: bytemuck::cast_slice(&avatar.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ids: Vec<u32> = (0..avatar.vertices.len() as u32).collect();
        let ids = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character vertex ids"),
            contents: bytemuck::cast_slice(&ids),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character indices"),
            contents: bytemuck::cast_slice(&avatar.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let white_view = self.white.create_view(&Default::default());
        let views: Vec<wgpu::TextureView> = avatar
            .images
            .iter()
            .enumerate()
            .map(|(index, image)| {
                self.textures
                    .upload(device, queue, &format!("avatar {index}"), image)
            })
            .collect();
        let materials: Vec<wgpu::BindGroup> = avatar
            .materials
            .iter()
            .map(|material| {
                let (mode, cutoff) = match material.alpha {
                    AlphaMode::Opaque => (0.0, 0.5),
                    AlphaMode::Mask(cutoff) => (1.0, cutoff),
                    AlphaMode::Blend => (2.0, 0.0),
                };
                let gpu = MaterialGpu {
                    base_color: material.base_color,
                    shade_color: [
                        material.shade_color[0],
                        material.shade_color[1],
                        material.shade_color[2],
                        1.0,
                    ],
                    params: [mode, cutoff, material.shade_shift, 0.0],
                };
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("character material"),
                    contents: bytemuck::bytes_of(&gpu),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let view = match material.texture {
                    Some(index) => &views[index],
                    None => &white_view,
                };
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("character material"),
                    layout: &self.material_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect();

        let parts = avatar
            .parts
            .iter()
            .filter(|part| part.index_count > 0 && part.material < materials.len())
            .map(|part| {
                let material = &avatar.materials[part.material];
                let phase = match material.alpha {
                    AlphaMode::Opaque => Phase::Solid,
                    AlphaMode::Mask(_) => Phase::Cutout,
                    AlphaMode::Blend => Phase::Blend,
                };
                Part {
                    phase,
                    sided: usize::from(material.double_sided),
                    material: part.material,
                    first_index: part.first_index,
                    index_count: part.index_count,
                }
            })
            .collect();

        self.list.push(Character {
            visible: true,
            joints,
            palette,
            style,
            palette_bind,
            vertices,
            ids,
            indices,
            materials,
            parts,
            outline,
            flash: [1.0, 1.0, 1.0, 0.0],
            rim: [1.0, 1.0, 1.0, 0.0],
            blink: 0.0,
            mouth: 0.0,
        });
        Ok(self.list.len() - 1)
    }

    /// `palette` has one matrix per joint, uploaded directly without copying.
    pub fn set_palette(&self, queue: &wgpu::Queue, index: usize, palette: &[Mat4]) {
        let Some(character) = self.list.get(index) else {
            return;
        };
        let count = character.joints.min(palette.len());
        if count == 0 {
            return;
        }
        queue.write_buffer(
            &character.palette,
            0,
            bytemuck::cast_slice(&palette[..count]),
        );
    }

    pub fn set_style(&mut self, queue: &wgpu::Queue, index: usize, flash: [f32; 4], rim: [f32; 4]) {
        let Some(character) = self.list.get_mut(index) else {
            return;
        };
        character.flash = flash;
        character.rim = rim;
        write_style(queue, character);
    }

    pub fn set_blink(&mut self, queue: &wgpu::Queue, index: usize, weight: f32) {
        let Some(character) = self.list.get_mut(index) else {
            return;
        };
        character.blink = weight.clamp(0.0, 1.0);
        write_style(queue, character);
    }

    pub fn set_mouth(&mut self, queue: &wgpu::Queue, index: usize, weight: f32) {
        let Some(character) = self.list.get_mut(index) else {
            return;
        };
        character.mouth = weight.clamp(0.0, 1.0);
        write_style(queue, character);
    }

    pub fn draw_shadow<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
        shadow_map: &'a wgpu::BindGroup,
    ) {
        self.draw(pass, frame, shadow_map, None);
    }

    /// Solids and cutouts, then blended parts. Call before the sky.
    pub fn draw_color<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
        shadow_map: &'a wgpu::BindGroup,
    ) {
        self.draw_outline(pass, frame, shadow_map);
        for phase in [Phase::Solid, Phase::Cutout, Phase::Blend] {
            self.draw(pass, frame, shadow_map, Some(phase));
        }
    }

    fn draw_outline<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
        shadow_map: &'a wgpu::BindGroup,
    ) {
        pass.set_pipeline(&self.outline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, shadow_map, &[]);
        for character in &self.list {
            if !character.visible || character.outline[3] <= 1.0e-4 {
                continue;
            }
            pass.set_bind_group(2, &character.palette_bind, &[]);
            pass.set_vertex_buffer(0, character.vertices.slice(..));
            pass.set_vertex_buffer(1, character.ids.slice(..));
            pass.set_index_buffer(character.indices.slice(..), wgpu::IndexFormat::Uint32);
            for part in &character.parts {
                // Skip translucent parts so hair alpha does not stamp a solid shell.
                if part.phase == Phase::Blend {
                    continue;
                }
                pass.set_bind_group(3, &character.materials[part.material], &[]);
                let end = part.first_index + part.index_count;
                pass.draw_indexed(part.first_index..end, 0, 0..1);
            }
        }
    }

    fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
        shadow_map: &'a wgpu::BindGroup,
        phase: Option<Phase>,
    ) {
        pass.set_bind_group(0, frame, &[]);
        let mut sided = usize::MAX;
        if phase.is_some() {
            pass.set_bind_group(1, shadow_map, &[]);
        } else {
            pass.set_pipeline(&self.shadow);
        }
        for character in &self.list {
            if !character.visible {
                continue;
            }
            pass.set_bind_group(2, &character.palette_bind, &[]);
            pass.set_vertex_buffer(0, character.vertices.slice(..));
            pass.set_vertex_buffer(1, character.ids.slice(..));
            pass.set_index_buffer(character.indices.slice(..), wgpu::IndexFormat::Uint32);
            for part in &character.parts {
                if let Some(phase) = phase {
                    if part.phase != phase {
                        continue;
                    }
                    if part.sided != sided {
                        pass.set_pipeline(&self.color[phase.index()][part.sided]);
                        sided = part.sided;
                    }
                }
                pass.set_bind_group(3, &character.materials[part.material], &[]);
                let end = part.first_index + part.index_count;
                pass.draw_indexed(part.first_index..end, 0, 0..1);
            }
        }
    }
}

fn write_style(queue: &wgpu::Queue, character: &Character) {
    let gpu = CharStyleGpu {
        flash: character.flash,
        rim: character.rim,
        outline: character.outline,
        morph: [character.blink, character.mouth, 0.0, 0.0],
    };
    queue.write_buffer(&character.style, 0, bytemuck::bytes_of(&gpu));
}

impl Phase {
    fn index(self) -> usize {
        match self {
            Phase::Solid => 0,
            Phase::Cutout => 1,
            Phase::Blend => 2,
        }
    }
}
