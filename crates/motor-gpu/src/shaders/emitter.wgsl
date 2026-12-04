// Shared by the particle simulation and the particle draw. Matches `EmitterGpu` and
// `ParticleGpu` in layout.rs.
struct Emitter {
    origin: vec4<f32>,      // xyz, w = radius of the spawn disc
    velocity: vec4<f32>,    // xyz at birth, w = extra speed in a random direction
    force: vec4<f32>,       // xyz acceleration, w = drag rate
    shape: vec4<f32>,       // life, size at birth, size at death, stretch
    look: vec4<f32>,        // turbulence, emissive gain (0 = smoke), opacity, bounce
    color_start: vec4<f32>, // rgb at birth, w = breakup (0 clean glow, 1 flame wisps)
    color_end: vec4<f32>,   // rgb at death, w unused
}

struct Particle {
    pos_age: vec4<f32>,     // xyz, w = age in seconds. < -500: dead one-shot slot.
    vel_life: vec4<f32>,    // xyz, w = age at which it dies
    misc: vec4<f32>,        // random seed in 0..1, emitter index, one-shot (0/1), unused
}

const TAU = 6.2831853;
