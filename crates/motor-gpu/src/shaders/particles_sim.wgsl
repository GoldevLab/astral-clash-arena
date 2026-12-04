// Particle simulation: continuous emitters + one-shot combat bursts in one pass.

@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(1) var<storage, read> emitters: array<Emitter>;
@group(0) @binding(2) var<uniform> frame: Frame;

fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn next(state: ptr<function, u32>) -> f32 {
    *state = pcg(*state);
    return f32(*state >> 8u) * (1.0 / 16777216.0);
}

fn spawn(index: u32, e: Emitter, lived: f32, misc: vec4f) -> Particle {
    var rng = pcg(index + pcg(bitcast<u32>(frame.clock.x)));
    let angle = next(&rng) * TAU;
    let distance = sqrt(next(&rng)) * e.origin.w;
    let height = next(&rng) * 2.0 - 1.0;
    let around = next(&rng) * TAU;
    let speed = 0.6 + 0.8 * next(&rng);
    let life = e.shape.x * (0.7 + 0.6 * next(&rng));

    let ring = sqrt(max(1.0 - height * height, 0.0));
    let any_direction = vec3f(ring * cos(around), height, ring * sin(around));
    let velocity = e.velocity.xyz * speed + any_direction * e.velocity.w;
    let position = e.origin.xyz + vec3f(cos(angle), 0.0, sin(angle)) * distance;

    var p: Particle;
    p.pos_age = vec4f(position + velocity * lived, lived);
    p.vel_life = vec4f(velocity, life);
    p.misc = misc;
    return p;
}

@compute @workgroup_size(64)
fn simulate(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= frame.counts.y) {
        return;
    }
    let p = particles[index];
    // Dead one-shot burst slots stay inactive until overwritten by CPU spawn_burst.
    if (p.pos_age.w <= -500.0) {
        return;
    }
    let dt = frame.clock.y;
    let e = emitters[u32(p.misc.y)];
    let age = p.pos_age.w + dt;

    if (age < 0.0) {
        particles[index].pos_age.w = age;
        return;
    }
    let unborn = p.pos_age.w < 0.0;
    let is_burst = p.misc.z > 0.5;
    if (age >= p.vel_life.w) {
        if (is_burst) {
            particles[index].pos_age.w = -1000.0;
            return;
        }
        let lived = age - p.vel_life.w;
        particles[index] = spawn(index, e, min(lived, dt), p.misc);
        return;
    }
    if (unborn) {
        particles[index] = spawn(index, e, min(age, dt), p.misc);
        return;
    }

    var position = p.pos_age.xyz;
    var velocity = p.vel_life.xyz;
    let time = frame.clock.x;
    let q = position * 0.8 + p.misc.x * 31.0;
    let swirl = vec3f(
        sin(q.y * 1.3 + time * 1.7) + cos(q.z * 1.1 - time * 1.3),
        0.5 * sin(q.x * 1.2 + time * 0.9),
        sin(q.x * 1.5 - time * 1.1) + cos(q.y * 0.9 + time * 1.9),
    );
    velocity = velocity + (e.force.xyz + swirl * e.look.x) * dt;
    velocity = velocity * exp(-e.force.w * dt);
    position = position + velocity * dt;

    let bounce = e.look.w;
    if (bounce > 0.0 && position.y < 0.0) {
        position.y = -position.y * bounce;
        velocity = vec3f(velocity.x * 0.7, -velocity.y * bounce, velocity.z * 0.7);
    }

    particles[index].pos_age = vec4f(position, age);
    particles[index].vel_life = vec4f(velocity, p.vel_life.w);
}
