// Particles as camera-facing quads, one instance each, six vertices built from the index.

struct ParticleIn {
    @builtin(vertex_index) vertex: u32,
    @location(0) pos_age: vec4f,
    @location(1) vel_life: vec4f,
    @location(2) misc: vec4f,
}

struct ParticleOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
    @location(2) @interpolate(flat) params: vec4f,
    @location(3) view_distance: f32,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<storage, read> emitters: array<Emitter>;
@group(1) @binding(1) var scene_depth: texture_depth_multisampled_2d;

@vertex
fn vs_particle(in: ParticleIn) -> ParticleOut {
    var corners = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
    );
    var out: ParticleOut;
    let age = in.pos_age.w;
    if (age < 0.0) {
        out.clip = vec4f(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    let corner = corners[in.vertex];
    let e = emitters[u32(in.misc.y)];
    let t = clamp(age / in.vel_life.w, 0.0, 1.0);
    let size = mix(e.shape.y, e.shape.z, t);
    let center = in.pos_age.xyz;
    let speed = length(in.vel_life.xyz);

    var world: vec3f;
    if (e.shape.w > 0.0 && speed > 1.0e-4) {
        let along = in.vel_life.xyz / speed;
        let to_camera = normalize(frame.camera_pos.xyz - center);
        let side = normalize(cross(along, to_camera) + vec3f(1.0e-6));
        let half_length = size * 0.5 + speed * e.shape.w;
        world = center + side * (corner.x * size * 0.5) + along * (corner.y * half_length);
    } else {
        let angle = in.misc.x * TAU + age * (in.misc.x - 0.5) * 1.2;
        let c = cos(angle);
        let s = sin(angle);
        let turned = vec2f(corner.x * c - corner.y * s, corner.x * s + corner.y * c);
        world = center
            + (frame.camera_right.xyz * turned.x + frame.camera_up.xyz * turned.y) * (size * 0.5);
    }

    let fade = smoothstep(0.0, 0.1, t) * (1.0 - smoothstep(0.55, 1.0, t));
    out.clip = frame.view_proj * vec4f(world, 1.0);
    out.uv = corner;
    out.color = vec4f(mix(e.color_start.rgb, e.color_end.rgb, t), e.look.z * fade);
    out.params = vec4f(e.look.y, in.misc.x, size * 0.5, e.color_start.w);
    out.view_distance = out.clip.w;
    return out;
}

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453);
}

fn value_noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(cell), hash(cell + vec2f(1.0, 0.0)), u.x),
        mix(hash(cell + vec2f(0.0, 1.0)), hash(cell + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn billow(p: vec2f) -> f32 {
    return value_noise(p) * 0.6 + value_noise(p * 2.1 + 7.3) * 0.3 + value_noise(p * 4.3 + 1.7) * 0.1;
}

@fragment
fn fs_particle(in: ParticleOut) -> @location(0) vec4f {
    let radius = length(in.uv);
    if (radius >= 1.0) {
        discard;
    }
    let scene_ndc = textureLoad(scene_depth, vec2i(in.clip.xy), 0);
    let scene_distance = frame.clock.w / (scene_ndc + frame.clock.z);
    let soft = clamp((scene_distance - in.view_distance) / max(in.params.z, 1.0e-3), 0.0, 1.0);
    let falloff = 1.0 - radius;

    let puff = billow(in.uv * 1.6 + in.params.y * 40.0);
    let emissive = in.params.x;
    if (emissive > 0.0) {
        let torn = smoothstep(0.25, 0.8, puff + falloff * 0.35) * 1.6;
        let glow = falloff * falloff * mix(1.0, torn, in.params.w);
        let amount = glow * in.color.a * soft;
        return vec4f(in.color.rgb * (emissive * amount * (1.0 + 2.0 * glow)), 0.0);
    }

    let coverage = smoothstep(0.0, 0.6, falloff * (0.45 + puff)) * in.color.a * soft;
    let light = vec3f(0.20, 0.27, 0.42) + frame.sun_color.rgb * (frame.sun_dir.w * 0.3);
    return vec4f(in.color.rgb * light * coverage, coverage);
}
