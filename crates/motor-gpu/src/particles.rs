//! GPU particles: continuous emitters + dynamic one-shot combat bursts, simulated by
//! a compute shader and drawn in one instanced draw call.

use motor_core::{Burst, Emitter};
use wgpu::util::DeviceExt;

use crate::helpers::{
    buffer_entry, shader, storage_entry, storage_entry_stages, texture_entry, view_entry,
    DEPTH_FORMAT, HDR_FORMAT, SAMPLES,
};
use crate::layout::{EmitterGpu, ParticleGpu};

const BURST_PARTICLES: usize = 2048;
const BURST_EMITTERS: usize = 128;
const DEAD_AGE: f32 = -1000.0;

pub struct Particles {
    static_count: u32,
    total_count: u32,
    static_emitters: usize,
    /// Particle count of each static emitter, in the same smoke-then-light order
    /// used when the buffer was built. `sync_emitters` refuses a mismatch.
    static_counts: Vec<u32>,
    total_emitters: usize,
    burst_particle_cursor: usize,
    burst_emitter_cursor: usize,
    rng_state: u32,
    /// Reused when uploading one-shot bursts so each spawn does not allocate (`mem-reuse-collections`).
    spawn_scratch: Vec<ParticleGpu>,
    /// Prebuilt dead slots for `clear_bursts` so match reset does not allocate 2k particles.
    dead_burst_scratch: Vec<ParticleGpu>,
    buffer: wgpu::Buffer,
    emitters: wgpu::Buffer,
    sim_bind: wgpu::BindGroup,
    sim_pipe: wgpu::ComputePipeline,
    draw_layout: wgpu::BindGroupLayout,
    draw_bind: wgpu::BindGroup,
    draw_pipe: wgpu::RenderPipeline,
}

impl Particles {
    /// Unlimited continuous `emitters`, plus a GPU ring pool of `BURST_PARTICLES` for
    /// dynamic runtime combat bursts.
    pub fn new(
        device: &wgpu::Device,
        emitters: &[Emitter],
        frame_buf: &wgpu::Buffer,
        frame_layout: &wgpu::BindGroupLayout,
        scene_depth: &wgpu::TextureView,
    ) -> Self {
        // Smoke first, lights after: the draw follows buffer order, and light added on
        // top of smoke reads as fire inside it.
        let mut ordered: Vec<&Emitter> = emitters.iter().collect();
        ordered.sort_by_key(|e| e.emissive > 0.0);

        let static_emitters = ordered.len();
        let static_counts: Vec<u32> = ordered.iter().map(|e| e.count.max(1)).collect();
        let total_emitters = static_emitters + BURST_EMITTERS;
        let mut emitter_table = vec![<EmitterGpu as bytemuck::Zeroable>::zeroed(); total_emitters];
        let particle_cap: usize = ordered
            .iter()
            .map(|e| e.count.max(1) as usize)
            .sum::<usize>()
            + BURST_PARTICLES;
        let mut particles = Vec::with_capacity(particle_cap);
        for (index, emitter) in ordered.iter().enumerate() {
            emitter_table[index] = EmitterGpu::from_emitter(emitter);
            for k in 0..emitter.count.max(1) {
                let wait = emitter.life * (k as f32 + 1.0) / emitter.count.max(1) as f32;
                particles.push(ParticleGpu {
                    pos_age: [emitter.origin.x, emitter.origin.y, emitter.origin.z, -wait],
                    vel_life: [0.0, 0.0, 0.0, emitter.life],
                    misc: [seed01(particles.len() as u32), index as f32, 0.0, 0.0],
                });
            }
        }
        let static_count = particles.len() as u32;
        let dead_slot = ParticleGpu {
            pos_age: [0.0, 0.0, 0.0, DEAD_AGE],
            vel_life: [0.0, 0.0, 0.0, 1.0],
            misc: [0.0, 0.0, 1.0, 0.0],
        };
        particles.reserve(BURST_PARTICLES);
        for _ in 0..BURST_PARTICLES {
            particles.push(dead_slot);
        }
        let total_count = particles.len() as u32;
        let dead_burst_scratch = vec![dead_slot; BURST_PARTICLES];
        let spawn_scratch = Vec::with_capacity(256);

        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particles"),
            contents: bytemuck::cast_slice(&particles),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        });
        let emitters = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("emitters"),
            contents: bytemuck::cast_slice(&emitter_table),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let frame_wgsl = include_str!("shaders/frame.wgsl");
        let emitter_wgsl = include_str!("shaders/emitter.wgsl");

        // Simulation.
        let sim_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle sim"),
            entries: &[
                storage_entry(0, false),
                storage_entry(1, true),
                crate::helpers::uniform_entry(2, wgpu::ShaderStages::COMPUTE),
            ],
        });
        let sim_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle sim"),
            layout: &sim_layout,
            entries: &[
                buffer_entry(0, &buffer),
                buffer_entry(1, &emitters),
                buffer_entry(2, frame_buf),
            ],
        });
        let sim_shader = shader(
            device,
            "particle sim",
            &[
                frame_wgsl,
                emitter_wgsl,
                include_str!("shaders/particles_sim.wgsl"),
            ],
        );
        let sim_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("particle sim"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("particle sim"),
                    bind_group_layouts: &[Some(&sim_layout)],
                    immediate_size: 0,
                }),
            ),
            module: &sim_shader,
            entry_point: Some("simulate"),
            compilation_options: Default::default(),
            cache: None,
        });

        // Draw.
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle draw"),
            entries: &[
                storage_entry_stages(0, true, wgpu::ShaderStages::VERTEX),
                texture_entry(1, wgpu::TextureSampleType::Depth, true),
            ],
        });
        let draw_bind = bind_draw(device, &draw_layout, &emitters, scene_depth);
        let draw_shader = shader(
            device,
            "particle draw",
            &[
                frame_wgsl,
                emitter_wgsl,
                include_str!("shaders/particles_draw.wgsl"),
            ],
        );
        // Premultiplied "over". A fragment with alpha 0 is purely added.
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let draw_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particle draw"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("particle draw"),
                    bind_group_layouts: &[Some(frame_layout), Some(&draw_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &draw_shader,
                entry_point: Some("vs_particle"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ParticleGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32x4
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &draw_shader,
                entry_point: Some("fs_particle"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            static_count,
            total_count,
            static_emitters,
            static_counts,
            total_emitters,
            burst_particle_cursor: 0,
            burst_emitter_cursor: 0,
            rng_state: 0x6D2B_79F5,
            spawn_scratch,
            dead_burst_scratch,
            buffer,
            emitters,
            sim_bind,
            sim_pipe,
            draw_layout,
            draw_bind,
            draw_pipe,
        }
    }

    pub fn count(&self) -> u32 {
        self.total_count
    }

    /// Number of continuous particles (excluding the dynamic burst pool).
    pub fn static_count(&self) -> u32 {
        self.static_count
    }

    /// Write new emitter parameters without respawning particles.
    /// Returns false when the emitter list no longer matches the buffer, so the
    /// caller can rebuild. Counts and the smoke-then-light order must stay the same.
    pub fn sync_emitters(&mut self, queue: &wgpu::Queue, emitters: &[Emitter]) -> bool {
        let mut ordered: Vec<&Emitter> = emitters.iter().collect();
        ordered.sort_by_key(|e| e.emissive > 0.0);
        let counts: Vec<u32> = ordered.iter().map(|e| e.count.max(1)).collect();
        if counts != self.static_counts {
            return false;
        }
        let table: Vec<crate::layout::EmitterGpu> = ordered
            .iter()
            .map(|e| crate::layout::EmitterGpu::from_emitter(e))
            .collect();
        queue.write_buffer(&self.emitters, 0, bytemuck::cast_slice(&table));
        true
    }

    /// `count()` particles of 48 bytes: position + age, velocity + lifetime, seed + emitter.
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// The scene depth texture is recreated on resize. Point the draw at the new one.
    pub fn set_scene_depth(&mut self, device: &wgpu::Device, scene_depth: &wgpu::TextureView) {
        self.draw_bind = bind_draw(device, &self.draw_layout, &self.emitters, scene_depth);
    }

    /// Spawn a dynamic one-shot burst (sparks, dust, shockwaves, KO blast) into the GPU ring pool.
    pub fn spawn_burst(&mut self, queue: &wgpu::Queue, burst: &Burst) {
        let count = (burst.count as usize).min(BURST_PARTICLES);
        if count == 0 {
            return;
        }
        let emitter_idx = self.static_emitters + self.burst_emitter_cursor;
        self.burst_emitter_cursor = (self.burst_emitter_cursor + 1) % BURST_EMITTERS;
        let emitter_gpu = EmitterGpu::from_emitter(&burst.as_emitter());
        queue.write_buffer(
            &self.emitters,
            (emitter_idx * std::mem::size_of::<EmitterGpu>()) as u64,
            bytemuck::bytes_of(&emitter_gpu),
        );

        self.spawn_scratch.clear();
        self.spawn_scratch.reserve(count);
        for _ in 0..count {
            let angle = self.next_f32() * std::f32::consts::TAU;
            let dist = self.next_f32().sqrt() * burst.radius;
            let z_dir = self.next_f32() * 2.0 - 1.0;
            let around = self.next_f32() * std::f32::consts::TAU;
            let ring = (1.0 - z_dir * z_dir).max(0.0).sqrt();
            let dir = glam::Vec3::new(ring * around.cos(), z_dir, ring * around.sin());
            let speed = 0.65 + 0.75 * self.next_f32();
            let vel = burst.velocity * speed + dir * burst.speed_jitter;
            let pos = burst.origin + glam::Vec3::new(angle.cos(), 0.0, angle.sin()) * dist;
            let life = (burst.life * (0.75 + 0.5 * self.next_f32())).max(0.02);
            let seed = self.next_f32();
            self.spawn_scratch.push(ParticleGpu {
                pos_age: [pos.x, pos.y, pos.z, 0.0],
                vel_life: [vel.x, vel.y, vel.z, life],
                misc: [seed, emitter_idx as f32, 1.0, 0.0],
            });
        }

        let start = self.burst_particle_cursor;
        let first_len = count.min(BURST_PARTICLES - start);
        let stride = std::mem::size_of::<ParticleGpu>();
        let base = self.static_count as usize;
        queue.write_buffer(
            &self.buffer,
            ((base + start) * stride) as u64,
            bytemuck::cast_slice(&self.spawn_scratch[..first_len]),
        );
        if first_len < count {
            queue.write_buffer(
                &self.buffer,
                (base * stride) as u64,
                bytemuck::cast_slice(&self.spawn_scratch[first_len..]),
            );
        }
        self.burst_particle_cursor = (start + count) % BURST_PARTICLES;
    }

    pub fn clear_bursts(&mut self, queue: &wgpu::Queue) {
        let stride = std::mem::size_of::<ParticleGpu>();
        queue.write_buffer(
            &self.buffer,
            (self.static_count as usize * stride) as u64,
            bytemuck::cast_slice(&self.dead_burst_scratch),
        );
        self.burst_particle_cursor = 0;
        let _ = self.total_emitters;
    }

    fn next_f32(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x >> 8) as f32 / 16_777_216.0
    }

    /// Advance every particle by the frame's `dt`.
    pub fn simulate(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.sim_pipe);
        pass.set_bind_group(0, &self.sim_bind, &[]);
        pass.dispatch_workgroups(self.total_count.div_ceil(64), 1, 1);
    }

    /// One instanced draw for all particles. Bind group 0 (the frame) must already be set,
    /// and the pass must hold the scene depth read-only.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.draw_pipe);
        pass.set_bind_group(1, &self.draw_bind, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..self.total_count);
    }
}

fn bind_draw(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    emitters: &wgpu::Buffer,
    scene_depth: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("particle draw"),
        layout,
        entries: &[buffer_entry(0, emitters), view_entry(1, scene_depth)],
    })
}

/// Fixed pseudo-random number in 0..1 for particle `n`.
fn seed01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x >> 8) as f32 / 16_777_216.0
}
