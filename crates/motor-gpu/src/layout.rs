//! Structs that cross to the GPU. Sizes and offsets are asserted against the WGSL layout.

use motor_core::{Emitter, Instance};

/// Uniform block. Field order and size are the WGSL `Frame` struct in `shaders/frame.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FrameGpu {
    pub view_proj: [[f32; 4]; 4],
    pub light_view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub camera_right: [f32; 4],
    pub camera_up: [f32; 4],
    pub sun_dir: [f32; 4],
    pub sun_color: [f32; 4],
    pub shadow: [f32; 4],
    pub clock: [f32; 4],
    pub counts: [u32; 4],
    pub planes: [[f32; 4]; 6],
    pub light_planes: [[f32; 4]; 6],
    pub sky_horizon: [f32; 4],
    pub sky_zenith: [f32; 4],
    pub sky_abyss: [f32; 4],
    /// Local fill light 0: xyz world position, w intensity (0 = off).
    pub point0: [f32; 4],
    pub point0_color: [f32; 4],
    /// Local fill light 1: xyz world position, w intensity (0 = off).
    pub point1: [f32; 4],
    pub point1_color: [f32; 4],
}

/// Storage element written by the cull shader and read back as an instance vertex buffer.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceGpu {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub sphere: [f32; 4],
}

impl InstanceGpu {
    pub fn from_instance(instance: &Instance) -> Self {
        Self {
            model: instance.model.to_cols_array_2d(),
            color: instance.color.to_array(),
            sphere: instance.sphere.to_array(),
        }
    }
}

/// WGSL `Emitter` in `shaders/emitter.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct EmitterGpu {
    pub origin: [f32; 4],
    pub velocity: [f32; 4],
    pub force: [f32; 4],
    pub shape: [f32; 4],
    pub look: [f32; 4],
    pub color_start: [f32; 4],
    pub color_end: [f32; 4],
}

impl EmitterGpu {
    pub fn from_emitter(e: &Emitter) -> Self {
        Self {
            origin: e.origin.extend(e.radius).to_array(),
            velocity: e.velocity.extend(e.speed_jitter).to_array(),
            force: e.force.extend(e.drag).to_array(),
            shape: [e.life, e.size_start, e.size_end, e.stretch],
            look: [e.turbulence, e.emissive, e.opacity, e.bounce],
            color_start: e.color_start.extend(e.breakup).to_array(),
            color_end: e.color_end.extend(0.0).to_array(),
        }
    }
}

/// WGSL `Particle`. Simulated as a storage element and drawn as an instance vertex.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleGpu {
    /// xyz, w = age in seconds (negative until the first birth; <= -500 means dead burst).
    pub pos_age: [f32; 4],
    /// xyz, w = age at which it dies.
    pub vel_life: [f32; 4],
    /// Random seed in 0..1, emitter index, one-shot flag (0 continuous, 1 burst), unused.
    pub misc: [f32; 4],
}

/// The `post` uniform of `shaders/tonemap.wgsl`.
/// `params`: exposure, bloom (0..1), grade mix (0..1), FXAA span (0 = off).
/// `grade`: RGB multiply tint after ACES (linear), w unused.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PostGpu {
    pub params: [f32; 4],
    pub grade: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<FrameGpu>() == 624);
const _: () = assert!(std::mem::offset_of!(FrameGpu, camera_pos) == 192);
const _: () = assert!(std::mem::offset_of!(FrameGpu, sun_dir) == 240);
const _: () = assert!(std::mem::offset_of!(FrameGpu, clock) == 288);
const _: () = assert!(std::mem::offset_of!(FrameGpu, counts) == 304);
const _: () = assert!(std::mem::offset_of!(FrameGpu, light_planes) == 416);
const _: () = assert!(std::mem::offset_of!(FrameGpu, sky_horizon) == 512);
const _: () = assert!(std::mem::offset_of!(FrameGpu, point0) == 560);
const _: () = assert!(std::mem::size_of::<PostGpu>() == 32);
const _: () = assert!(std::mem::size_of::<InstanceGpu>() == 96);
const _: () = assert!(std::mem::offset_of!(InstanceGpu, color) == 64);
const _: () = assert!(std::mem::size_of::<EmitterGpu>() == 112);
const _: () = assert!(std::mem::size_of::<ParticleGpu>() == 48);
const _: () = assert!(std::mem::size_of::<wgpu::util::DrawIndexedIndirectArgs>() == 20);
