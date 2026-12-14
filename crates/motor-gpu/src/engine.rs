//! The frame, in one command buffer and one submit:
//!
//! 1. `compute`: frustum-test every mesh batch on GPU, append survivors to camera & shadow
//!    indirect draw lists, then advance continuous and one-shot burst particles.
//! 2. `shadow`: depth only, from the sun, drawing the shadow lists + characters.
//! 3. `scene`: all static mesh batches, optional ground, skinned characters, then the sky,
//!    into a linear HDR target with 4x MSAA.
//! 4. `vfx`: particles over the same MSAA target, reading scene depth for soft fading,
//!    resolving to single-sample HDR.
//! 5. `bloom`: the resolved HDR image blurred through a mip chain.
//! 6. `tonemap`: resolved HDR + bloom → the display view.
//! 7. `ui`: optional crisp 2D HUD, menus, portraits, and text over the display view.

use anyhow::{anyhow, Result};
use glam::{Mat4, Vec3, Vec4};
use motor_core::{
    directional_light_matrix, frustum_planes, Avatar, Burst, FillLight, FrameView, Instance, Mesh,
    Scene, SkyStyle, Sun, Vertex,
};
use wgpu::util::{DeviceExt, DrawIndexedIndirectArgs};

use crate::bloom::Bloom;
use crate::characters::Characters;
use crate::helpers::{
    buffer_entry, color_attachment, color_target, extent, sampler_bind, sampler_entry, shader,
    storage_entry, texture_entry, uniform_entry, view_entry, DEPTH_FORMAT, HDR_FORMAT, SAMPLES,
};
use crate::layout::{FrameGpu, InstanceGpu, PostGpu};
use crate::particles::Particles;
use crate::ui::{UiList, UiRenderer, UiTextureId};

const SHADOW_SIZE: u32 = 2048;
const DRAW_ARGS_SIZE: u64 = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;

/// Look of the final image. Change it between frames; it costs nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostSettings {
    /// Scene-linear multiplier before the tonemap curve.
    pub exposure: f32,
    /// How much of the image is replaced by its blurred copy. 0 turns the glow off.
    pub bloom: f32,
    /// Linear RGB tint multiplied into the scene after bloom (before ACES).
    pub grade: [f32; 3],
    /// 0 keeps the original look; 1 fully applies `grade`.
    pub grade_mix: f32,
    /// Edge soften span in pixels (0 = off). ~1.0 is a light FXAA stand-in.
    pub fxaa: f32,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            exposure: 0.6,
            bloom: 0.1,
            grade: [1.0, 1.0, 1.0],
            grade_mix: 0.0,
            fxaa: 1.0,
        }
    }
}

struct CullBatch {
    instance_count: u32,
    index_count: u32,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    draws: wgpu::Buffer,
    view_instances: wgpu::Buffer,
    light_instances: wgpu::Buffer,
    cull_bind: wgpu::BindGroup,
}

pub struct Engine {
    pub sun: Sun,
    pub sky: SkyStyle,
    pub fill_lights: [FillLight; 2],
    pub post: PostSettings,
    pub wall_occlusion_height: f32,
    bounds: Vec4,
    width: u32,
    height: u32,
    display_format: wgpu::TextureFormat,
    total_instances: u32,
    ground_index_count: u32,

    frame_buf: wgpu::Buffer,
    post_buf: wgpu::Buffer,
    ground_vb: wgpu::Buffer,
    ground_ib: wgpu::Buffer,
    batches: Vec<CullBatch>,

    targets: SceneTargets,
    shadow_view: wgpu::TextureView,
    particles: Particles,
    characters: Characters,
    bloom: Bloom,
    ui: UiRenderer,
    portrait_textures: Vec<wgpu::Texture>,

    frame_bind: wgpu::BindGroup,
    frame_layout: wgpu::BindGroupLayout,
    shadow_bind: wgpu::BindGroup,
    cull_layout: wgpu::BindGroupLayout,
    tonemap_layout: wgpu::BindGroupLayout,
    tonemap_bind: wgpu::BindGroup,

    cull_pipe: wgpu::ComputePipeline,
    shadow_pipe: wgpu::RenderPipeline,
    ground_pipe: wgpu::RenderPipeline,
    mesh_pipe: wgpu::RenderPipeline,
    sky_pipe: wgpu::RenderPipeline,
    tonemap_pipe: wgpu::RenderPipeline,
}

impl Engine {
    /// `display_format` is the format of the view passed to [`Engine::render`].
    /// Shader or pipeline errors come back as `Err` with the wgpu message.
    pub async fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        display_format: wgpu::TextureFormat,
        scene: &Scene,
    ) -> Result<Self> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let engine = Self::build(device, width.max(1), height.max(1), display_format, scene);
        if let Some(error) = scope.pop().await {
            return Err(anyhow!("{error}"));
        }
        Ok(engine)
    }

    fn build(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        display_format: wgpu::TextureFormat,
        scene: &Scene,
    ) -> Self {
        let uniform_buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let frame_buf = uniform_buffer("frame", std::mem::size_of::<FrameGpu>() as u64);
        let post_buf = uniform_buffer("post", std::mem::size_of::<PostGpu>() as u64);

        let (ground_vb, ground_ib) = build_ground_buffers(device, &scene.ground);

        // Targets.
        let targets = SceneTargets::new(device, width, height);
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: extent(SHADOW_SIZE, SHADOW_SIZE),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Bind groups.
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[uniform_entry(
                0,
                wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            )],
        });
        let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &frame_layout,
            entries: &[buffer_entry(0, &frame_buf)],
        });

        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow map"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Depth, false),
                sampler_entry(1, wgpu::SamplerBindingType::Comparison),
            ],
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow compare"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow map"),
            layout: &shadow_layout,
            entries: &[
                view_entry(0, &shadow_view),
                sampler_bind(1, &shadow_sampler),
            ],
        });

        let cull_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull"),
            entries: &[
                storage_entry(0, true),
                storage_entry(1, false),
                storage_entry(2, false),
                storage_entry(3, false),
                uniform_entry(4, wgpu::ShaderStages::COMPUTE),
            ],
        });

        let (batches, total_instances) =
            build_scene_batches(device, &cull_layout, &frame_buf, scene);

        // Effects.
        let particles = Particles::new(
            device,
            &scene.emitters,
            &frame_buf,
            &frame_layout,
            &targets.depth,
        );
        let characters = Characters::new(device, &frame_layout, &shadow_layout);
        let bloom = Bloom::new(device, &targets.hdr, width, height);

        let tonemap_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap"),
            entries: &[
                texture_entry(
                    0,
                    wgpu::TextureSampleType::Float { filterable: false },
                    false,
                ),
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Float { filterable: true },
                    false,
                ),
                sampler_entry(2, wgpu::SamplerBindingType::Filtering),
                uniform_entry(3, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let tonemap_bind = bind_tonemap(device, &tonemap_layout, &targets.hdr, &bloom, &post_buf);

        // Shaders.
        let frame_wgsl = include_str!("shaders/frame.wgsl");
        let cull_shader = shader(
            device,
            "cull",
            &[frame_wgsl, include_str!("shaders/cull.wgsl")],
        );
        let scene_shader = shader(
            device,
            "scene",
            &[
                frame_wgsl,
                include_str!("shaders/lighting.wgsl"),
                include_str!("shaders/scene.wgsl"),
            ],
        );
        let tonemap_shader = shader(device, "tonemap", &[include_str!("shaders/tonemap.wgsl")]);

        // Pipelines.
        let pipeline_layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let cull_pl = pipeline_layout("cull", &[Some(&cull_layout)]);
        let depth_only_pl = pipeline_layout("frame", &[Some(&frame_layout)]);
        let lit_pl = pipeline_layout(
            "frame + shadow",
            &[Some(&frame_layout), Some(&shadow_layout)],
        );
        let tonemap_pl = pipeline_layout("tonemap", &[Some(&tonemap_layout)]);

        let cull_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("cull"),
            layout: Some(&cull_pl),
            module: &cull_shader,
            entry_point: Some("cull"),
            compilation_options: Default::default(),
            cache: None,
        });

        let instance_stride = std::mem::size_of::<InstanceGpu>() as u64;
        let vertex_attrs = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 8 => Float32x4
        ];
        let instance_attrs = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
        ];
        let per_vertex = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        };
        let per_instance = wgpu::VertexBufferLayout {
            array_stride: instance_stride,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &instance_attrs,
        };
        let mesh_buffers = [Some(per_vertex.clone()), Some(per_instance)];
        let ground_buffers = [Some(per_vertex)];

        let scene_pipe = |spec: ScenePipe<'_>| {
            let targets = [Some(color_target(HDR_FORMAT))];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(spec.label),
                layout: Some(spec.layout),
                vertex: wgpu::VertexState {
                    module: &scene_shader,
                    entry_point: Some(spec.vertex),
                    compilation_options: Default::default(),
                    buffers: spec.buffers,
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(spec.depth_write),
                    depth_compare: Some(spec.depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: spec.depth_bias,
                }),
                multisample: wgpu::MultisampleState {
                    count: spec.samples,
                    ..Default::default()
                },
                fragment: spec.fragment.map(|entry| wgpu::FragmentState {
                    module: &scene_shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let shadow_pipe = scene_pipe(ScenePipe {
            label: "shadow",
            layout: &depth_only_pl,
            vertex: "vs_mesh_shadow",
            fragment: None,
            buffers: &mesh_buffers,
            samples: 1,
            depth_write: true,
            depth_compare: wgpu::CompareFunction::Less,
            depth_bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 2.0,
                clamp: 0.0,
            },
        });
        let ground_pipe = scene_pipe(ScenePipe {
            label: "ground",
            layout: &lit_pl,
            vertex: "vs_ground",
            fragment: Some("fs_ground"),
            buffers: &ground_buffers,
            samples: SAMPLES,
            depth_write: true,
            depth_compare: wgpu::CompareFunction::Less,
            depth_bias: wgpu::DepthBiasState::default(),
        });
        let mesh_pipe = scene_pipe(ScenePipe {
            label: "mesh",
            layout: &lit_pl,
            vertex: "vs_mesh",
            fragment: Some("fs_mesh"),
            buffers: &mesh_buffers,
            samples: SAMPLES,
            depth_write: true,
            depth_compare: wgpu::CompareFunction::Less,
            depth_bias: wgpu::DepthBiasState::default(),
        });
        let sky_pipe = scene_pipe(ScenePipe {
            label: "sky",
            layout: &depth_only_pl,
            vertex: "vs_sky",
            fragment: Some("fs_sky"),
            buffers: &[],
            samples: SAMPLES,
            depth_write: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            depth_bias: wgpu::DepthBiasState::default(),
        });

        let target_is_srgb = if display_format.is_srgb() { 1.0 } else { 0.0 };
        let tonemap_options = wgpu::PipelineCompilationOptions {
            constants: &[("target_is_srgb", target_is_srgb)],
            ..Default::default()
        };
        let tonemap_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tonemap"),
            layout: Some(&tonemap_pl),
            vertex: wgpu::VertexState {
                module: &tonemap_shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: tonemap_options.clone(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &tonemap_shader,
                entry_point: Some("fs_tonemap"),
                compilation_options: tonemap_options,
                targets: &[Some(color_target(display_format))],
            }),
            multiview_mask: None,
            cache: None,
        });

        let ui = UiRenderer::new_deferred(device, display_format);

        Self {
            sun: scene.sun,
            sky: scene.sky,
            fill_lights: scene.fill_lights,
            post: PostSettings::default(),
            wall_occlusion_height: 0.0,
            bounds: scene.shadow_bounds.unwrap_or_else(|| scene.bounds()),
            width,
            height,
            display_format,
            total_instances,
            ground_index_count: scene.ground.indices.len() as u32,
            frame_buf,
            post_buf,
            ground_vb,
            ground_ib,
            batches,
            targets,
            shadow_view,
            particles,
            characters,
            bloom,
            ui,
            portrait_textures: Vec::new(),
            frame_bind,
            frame_layout,
            shadow_bind,
            cull_layout,
            tonemap_layout,
            tonemap_bind,
            cull_pipe,
            shadow_pipe,
            ground_pipe,
            mesh_pipe,
            sky_pipe,
            tonemap_pipe,
        }
    }

    /// Replace the static stage geometry, lighting, sky, and particle emitters in place
    /// while preserving uploaded characters, portraits, UI state, and GPU pipelines.
    /// Recreates the particle system, so in-flight bursts die. Prefer `set_stage`
    /// when only the meshes moved.
    pub fn set_scene(&mut self, device: &wgpu::Device, scene: &Scene) {
        self.upload_stage(device, scene);
        self.particles = Particles::new(
            device,
            &scene.emitters,
            &self.frame_buf,
            &self.frame_layout,
            &self.targets.depth,
        );
    }

    /// Same geometry and lighting upload as `set_scene`, but living particles stay.
    /// Emitter parameters (wind drift, colors) are written through. If the emitter
    /// list changed size, the particle system is rebuilt.
    pub fn set_stage(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        self.upload_stage(device, scene);
        if !self.particles.sync_emitters(queue, &scene.emitters) {
            self.particles = Particles::new(
                device,
                &scene.emitters,
                &self.frame_buf,
                &self.frame_layout,
                &self.targets.depth,
            );
        }
    }

    fn upload_stage(&mut self, device: &wgpu::Device, scene: &Scene) {
        let (ground_vb, ground_ib) = build_ground_buffers(device, &scene.ground);
        let (batches, total_instances) =
            build_scene_batches(device, &self.cull_layout, &self.frame_buf, scene);
        self.sun = scene.sun;
        self.sky = scene.sky;
        self.fill_lights = scene.fill_lights;
        self.bounds = scene.shadow_bounds.unwrap_or_else(|| scene.bounds());
        self.ground_index_count = scene.ground.indices.len() as u32;
        self.ground_vb = ground_vb;
        self.ground_ib = ground_ib;
        self.batches = batches;
        self.total_instances = total_instances;
    }

    pub fn instance_count(&self) -> u32 {
        self.total_instances
    }

    pub fn particle_count(&self) -> u32 {
        self.particles.static_count()
    }

    pub fn spawn_burst(&mut self, queue: &wgpu::Queue, burst: &Burst) {
        self.particles.spawn_burst(queue, burst);
    }

    pub fn clear_bursts(&mut self, queue: &wgpu::Queue) {
        self.particles.clear_bursts(queue);
    }

    /// Where the shadow map looks, and how wide it is.
    pub fn set_shadow_focus(&mut self, center: Vec3, radius: f32) {
        self.bounds = center.extend(radius.max(0.5));
    }

    /// Move the sun and sky without rebuilding the stage. Shadows follow on the next frame.
    pub fn set_lighting(&mut self, sun: Sun, sky: SkyStyle, fill_lights: [FillLight; 2]) {
        self.sun = sun;
        self.sky = sky;
        self.fill_lights = fill_lights;
    }

    /// Upload `avatar` and return its character index.
    pub fn add_character(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        avatar: &Avatar,
    ) -> Result<usize> {
        self.characters.add(device, queue, avatar)
    }

    pub fn set_character_visible(&mut self, index: usize, visible: bool) {
        self.characters.set_visible(index, visible);
    }

    pub fn set_character_style(
        &mut self,
        queue: &wgpu::Queue,
        index: usize,
        flash: [f32; 4],
        rim: [f32; 4],
    ) {
        self.characters.set_style(queue, index, flash, rim);
    }

    /// Close the VRM blink expression. 0 leaves the eyes open.
    pub fn set_character_blink(&mut self, queue: &wgpu::Queue, index: usize, weight: f32) {
        self.characters.set_blink(queue, index, weight);
    }

    /// Open the VRM `a` mouth expression. 0 leaves the mouth at rest.
    pub fn set_character_mouth(&mut self, queue: &wgpu::Queue, index: usize, weight: f32) {
        self.characters.set_mouth(queue, index, weight);
    }

    /// One matrix per joint, from [`Avatar::palette`].
    pub fn set_character_palette(&self, queue: &wgpu::Queue, index: usize, palette: &[Mat4]) {
        self.characters.set_palette(queue, index, palette);
    }

    pub fn measure_text(&self, px: f32, text: &str) -> f32 {
        self.ui.measure_text(px, text)
    }

    pub fn set_ui(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, list: &mut UiList) {
        self.ui
            .prepare(device, queue, self.width, self.height, list);
    }

    /// Renders a close-up 3D bust portrait of character `char_index` into an offscreen UI
    /// texture against a clean studio sky so menus and HUDs show crisp VRM portraits.
    pub fn render_character_portrait(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        char_index: usize,
        frame: &FrameView,
    ) -> UiTextureId {
        const PORTRAIT_SIZE: u32 = 160;
        let orig_w = self.width;
        let orig_h = self.height;
        let char_count = self.characters.len();
        for i in 0..char_count {
            self.characters.set_visible(i, i == char_index);
        }
        self.resize(device, PORTRAIT_SIZE, PORTRAIT_SIZE);

        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("character portrait"),
            size: extent(PORTRAIT_SIZE, PORTRAIT_SIZE),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.display_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let encoder = self.record_scene_inner(device, queue, frame, &view, false);
        queue.submit([encoder.finish()]);

        let id = self.ui.register_texture(device, &view);
        self.portrait_textures.push(tex);

        for i in 0..char_count {
            self.characters.set_visible(i, true);
        }
        self.resize(device, orig_w, orig_h);
        id
    }

    /// Sun view-projection.
    pub fn light_matrix(&self) -> Mat4 {
        directional_light_matrix(
            self.sun.direction,
            self.bounds.truncate(),
            self.bounds.w,
            self.bounds.w * 2.0,
        )
    }

    /// Two `DrawIndexedIndirectArgs` (camera list, shadow list) of the first batch.
    pub fn draw_args(&self) -> &wgpu::Buffer {
        &self.batches[0].draws
    }

    /// The live particles buffer.
    pub fn particle_buffer(&self) -> &wgpu::Buffer {
        self.particles.buffer()
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.width && height == self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        self.targets = SceneTargets::new(device, width, height);
        self.particles.set_scene_depth(device, &self.targets.depth);
        self.bloom.resize(device, &self.targets.hdr, width, height);
        self.tonemap_bind = bind_tonemap(
            device,
            &self.tonemap_layout,
            &self.targets.hdr,
            &self.bloom,
            &self.post_buf,
        );
    }

    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &FrameView,
        target: &wgpu::TextureView,
    ) {
        let mut encoder = self.record_scene_inner(device, queue, frame, target, true);
        self.ui.draw(&mut encoder, target);
        queue.submit([encoder.finish()]);
    }

    fn record_scene_inner(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &FrameView,
        target: &wgpu::TextureView,
        include_stage: bool,
    ) -> wgpu::CommandEncoder {
        let view_proj = frame.proj * frame.view;
        let light = self.light_matrix();
        let shadow_texel_world = self.bounds.w * 2.0 / SHADOW_SIZE as f32;
        let uniforms = FrameGpu {
            view_proj: view_proj.to_cols_array_2d(),
            light_view_proj: light.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_pos: frame.eye.extend(1.0).to_array(),
            camera_right: frame.view.row(0).truncate().extend(0.0).to_array(),
            camera_up: frame.view.row(1).truncate().extend(0.0).to_array(),
            sun_dir: self
                .sun
                .direction
                .normalize()
                .extend(self.sun.intensity)
                .to_array(),
            sun_color: self.sun.color.extend(1.0).to_array(),
            shadow: [
                1.0 / SHADOW_SIZE as f32,
                shadow_texel_world * 2.0,
                1.5 / SHADOW_SIZE as f32,
                self.wall_occlusion_height,
            ],
            clock: [
                frame.time,
                frame.dt,
                frame.proj.z_axis.z,
                frame.proj.w_axis.z,
            ],
            counts: [self.total_instances, self.particles.count(), 0, 0],
            planes: frustum_planes(view_proj),
            light_planes: frustum_planes(light),
            sky_horizon: self
                .sky
                .horizon
                .extend(if self.sky.floor_fog { 1.0 } else { 0.0 })
                .to_array(),
            sky_zenith: self.sky.zenith.extend(self.sky.sun_glow).to_array(),
            sky_abyss: self.sky.abyss.extend(self.sky.fog_start).to_array(),
            // Fill lights stay off until a stage asks for them. Intensity 0 skips the slot.
            point0: self.fill_lights[0]
                .position
                .extend(self.fill_lights[0].intensity)
                .to_array(),
            point0_color: self.fill_lights[0].color.extend(1.0).to_array(),
            point1: self.fill_lights[1]
                .position
                .extend(self.fill_lights[1].intensity)
                .to_array(),
            point1_color: self.fill_lights[1].color.extend(1.0).to_array(),
        };
        queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&uniforms));
        let post = PostGpu {
            params: [
                self.post.exposure.max(0.0),
                self.post.bloom.clamp(0.0, 1.0),
                self.post.grade_mix.clamp(0.0, 1.0),
                self.post.fxaa.max(0.0),
            ],
            grade: [
                self.post.grade[0],
                self.post.grade[1],
                self.post.grade[2],
                0.0,
            ],
        };
        queue.write_buffer(&self.post_buf, 0, bytemuck::bytes_of(&post));

        if include_stage {
            for batch in &self.batches {
                let empty_draw = DrawIndexedIndirectArgs {
                    index_count: batch.index_count,
                    instance_count: 0,
                    first_index: 0,
                    base_vertex: 0,
                    first_instance: 0,
                };
                queue.write_buffer(
                    &batch.draws,
                    0,
                    bytemuck::bytes_of(&[empty_draw, empty_draw]),
                );
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });
        if include_stage {
            self.compute_pass(&mut encoder);
        }
        self.shadow_pass(&mut encoder, include_stage);
        self.scene_pass(&mut encoder, include_stage);
        self.vfx_pass(&mut encoder, include_stage);
        self.bloom.record(&mut encoder);
        self.tonemap_pass(&mut encoder, target);
        encoder
    }

    fn compute_pass(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cull + particles"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.cull_pipe);
        for batch in &self.batches {
            pass.set_bind_group(0, &batch.cull_bind, &[]);
            pass.dispatch_workgroups(batch.instance_count.div_ceil(64), 1, 1);
        }
        self.particles.simulate(&mut pass);
    }

    fn shadow_pass(&self, encoder: &mut wgpu::CommandEncoder, include_stage: bool) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(clear_depth(&self.shadow_view)),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if include_stage {
            pass.set_pipeline(&self.shadow_pipe);
            pass.set_bind_group(0, &self.frame_bind, &[]);
            for batch in &self.batches {
                draw_batch(&mut pass, batch, &batch.light_instances, DRAW_ARGS_SIZE);
            }
        }
        if !self.characters.is_empty() {
            self.characters
                .draw_shadow(&mut pass, &self.frame_bind, &self.shadow_bind);
        }
    }

    fn scene_pass(&self, encoder: &mut wgpu::CommandEncoder, include_stage: bool) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(color_attachment(
                &self.targets.msaa,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            ))],
            depth_stencil_attachment: Some(clear_depth(&self.targets.depth)),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.frame_bind, &[]);
        pass.set_bind_group(1, &self.shadow_bind, &[]);

        if include_stage {
            pass.set_pipeline(&self.mesh_pipe);
            for batch in &self.batches {
                draw_batch(&mut pass, batch, &batch.view_instances, 0);
            }

            if self.ground_index_count > 0 {
                pass.set_pipeline(&self.ground_pipe);
                pass.set_vertex_buffer(0, self.ground_vb.slice(..));
                pass.set_index_buffer(self.ground_ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.ground_index_count, 0, 0..1);
            }
        }

        if !self.characters.is_empty() {
            self.characters
                .draw_color(&mut pass, &self.frame_bind, &self.shadow_bind);
        }

        pass.set_pipeline(&self.sky_pipe);
        pass.draw(0..3, 0..1);
    }

    fn vfx_pass(&self, encoder: &mut wgpu::CommandEncoder, include_stage: bool) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vfx"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.targets.msaa,
                resolve_target: Some(&self.targets.hdr),
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if include_stage && self.particles.count() > 0 {
            pass.set_bind_group(0, &self.frame_bind, &[]);
            self.particles.draw(&mut pass);
        }
    }

    fn tonemap_pass(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tonemap"),
            color_attachments: &[Some(color_attachment(
                target,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            ))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.tonemap_pipe);
        pass.set_bind_group(0, &self.tonemap_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn build_cull_batch(
    device: &wgpu::Device,
    label: &str,
    cull_layout: &wgpu::BindGroupLayout,
    frame_buf: &wgpu::Buffer,
    mesh: &Mesh,
    instances_src: &[Instance],
) -> CullBatch {
    let instance_count = instances_src.len() as u32;
    let instances: Vec<InstanceGpu> = instances_src
        .iter()
        .map(InstanceGpu::from_instance)
        .collect();
    let list_size = (std::mem::size_of::<InstanceGpu>() * instances.len()) as u64;
    let draws = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(&format!("{label} draws")),
        size: DRAW_ARGS_SIZE * 2,
        usage: wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let all_instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label} instances")),
        contents: bytemuck::cast_slice(&instances),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let survivor = |kind: &str| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{label} {kind}")),
            size: list_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        })
    };
    let view_instances = survivor("view");
    let light_instances = survivor("shadow");
    let (vb, ib) = upload_mesh(device, label, mesh);
    let cull_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(&format!("{label} cull")),
        layout: cull_layout,
        entries: &[
            buffer_entry(0, &all_instances),
            buffer_entry(1, &view_instances),
            buffer_entry(2, &light_instances),
            buffer_entry(3, &draws),
            buffer_entry(4, frame_buf),
        ],
    });
    CullBatch {
        instance_count,
        index_count: mesh.indices.len() as u32,
        vb,
        ib,
        draws,
        view_instances,
        light_instances,
        cull_bind,
    }
}

fn draw_batch<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    batch: &'a CullBatch,
    list: &'a wgpu::Buffer,
    args_offset: u64,
) {
    pass.set_vertex_buffer(0, batch.vb.slice(..));
    pass.set_vertex_buffer(1, list.slice(..));
    pass.set_index_buffer(batch.ib.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed_indirect(&batch.draws, args_offset);
}

struct ScenePipe<'a> {
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    vertex: &'a str,
    fragment: Option<&'a str>,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    samples: u32,
    depth_write: bool,
    depth_compare: wgpu::CompareFunction,
    depth_bias: wgpu::DepthBiasState,
}

fn build_ground_buffers(device: &wgpu::Device, ground: &Mesh) -> (wgpu::Buffer, wgpu::Buffer) {
    if ground.indices.is_empty() {
        let empty_v = [Vertex {
            position: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            color: [1.0; 4],
        }];
        let empty_i = [0u32; 3];
        let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ground empty"),
            contents: bytemuck::cast_slice(&empty_v),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ground empty"),
            contents: bytemuck::cast_slice(&empty_i),
            usage: wgpu::BufferUsages::INDEX,
        });
        (vb, ib)
    } else {
        upload_mesh(device, "ground", ground)
    }
}

fn build_scene_batches(
    device: &wgpu::Device,
    cull_layout: &wgpu::BindGroupLayout,
    frame_buf: &wgpu::Buffer,
    scene: &Scene,
) -> (Vec<CullBatch>, u32) {
    let mut batches = Vec::with_capacity(1 + scene.batches.len());
    let mut total_instances = 0u32;
    if !scene.instances.is_empty() && !scene.cube.indices.is_empty() {
        total_instances += scene.instances.len() as u32;
        batches.push(build_cull_batch(
            device,
            "cube",
            cull_layout,
            frame_buf,
            &scene.cube,
            &scene.instances,
        ));
    }
    for (i, batch) in scene.batches.iter().enumerate() {
        if batch.instances.is_empty() || batch.mesh.indices.is_empty() {
            continue;
        }
        total_instances += batch.instances.len() as u32;
        batches.push(build_cull_batch(
            device,
            &format!("batch {i}"),
            cull_layout,
            frame_buf,
            &batch.mesh,
            &batch.instances,
        ));
    }
    (batches, total_instances)
}

fn upload_mesh(device: &wgpu::Device, label: &str, mesh: &Mesh) -> (wgpu::Buffer, wgpu::Buffer) {
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&mesh.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    (vertices, indices)
}

/// Targets that follow the display size. The views keep their textures alive.
struct SceneTargets {
    msaa: wgpu::TextureView,
    hdr: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl SceneTargets {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let target = |label, format, sample_count, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent(width, height),
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let sampled = attachment | wgpu::TextureUsages::TEXTURE_BINDING;
        Self {
            msaa: target("hdr msaa", HDR_FORMAT, SAMPLES, attachment),
            hdr: target("hdr", HDR_FORMAT, 1, sampled),
            depth: target("depth", DEPTH_FORMAT, SAMPLES, sampled),
        }
    }
}

fn bind_tonemap(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    hdr: &wgpu::TextureView,
    bloom: &Bloom,
    post: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tonemap"),
        layout,
        entries: &[
            view_entry(0, hdr),
            view_entry(1, bloom.output()),
            sampler_bind(2, bloom.sampler()),
            buffer_entry(3, post),
        ],
    })
}

/// Clear to the far plane and keep the result.
fn clear_depth(view: &wgpu::TextureView) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}
