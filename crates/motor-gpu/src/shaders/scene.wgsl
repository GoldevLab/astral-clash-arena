// Shadow, lit geometry, emissive trims, and sky. All color here is linear HDR.
// Comes after frame.wgsl and lighting.wgsl.

struct MeshIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    // Per instance: model matrix columns, then color (a <= 1 non-emissive, a > 1 emissive gain = a - 1).
    @location(3) c0: vec4f,
    @location(4) c1: vec4f,
    @location(5) c2: vec4f,
    @location(6) c3: vec4f,
    @location(7) color: vec4f,
    // Per vertex linear albedo, multiplied into the instance color (white for plain meshes).
    @location(8) vcolor: vec4f,
}

struct GroundIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

struct LitOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
}

struct SkyOut {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
}

// `occlusion` scales the ambient term only (1 = open sky).
fn shade(world: vec3f, normal: vec3f, albedo: vec3f, occlusion: f32) -> vec3f {
    let n = normalize(normal);
    let light = normalize(frame.sun_dir.xyz);
    let ndotl = max(dot(n, light), 0.0);
    var shadow = 0.0;
    if (ndotl > 0.0) {
        shadow = shadow_factor(world, n);
    }
    let sky_fill = mix(frame.sky_abyss.rgb * 1.4 + vec3f(0.06), frame.sky_zenith.rgb * 0.75 + vec3f(0.08), n.y * 0.5 + 0.5);
    let sun = frame.sun_color.rgb * frame.sun_dir.w * ndotl * shadow;
    let view_dir = normalize(frame.camera_pos.xyz - world);
    let half_dir = normalize(light + view_dir);
    let spec = pow(max(dot(n, half_dir), 0.0), 64.0) * shadow * ndotl;
    let rgb = albedo * (sky_fill * occlusion + sun) + frame.sun_color.rgb * spec * 0.35;
    let dist = length(world - frame.camera_pos.xyz);
    let fog = 1.0 - exp(-max(dist - 40.0, 0.0) * 0.006);
    let fog_color = select(frame.sky_abyss.rgb, frame.sky_horizon.rgb * 0.8, frame.sky_horizon.w > 0.5);
    return mix(rgb, fog_color, fog);
}

fn instance_model(in: MeshIn) -> mat4x4f {
    return mat4x4f(in.c0, in.c1, in.c2, in.c3);
}

@vertex
fn vs_mesh(in: MeshIn) -> LitOut {
    let model = instance_model(in);
    let world = model * vec4f(in.position, 1.0);
    // Inverse transpose for a matrix with orthogonal columns: divide each by its squared length.
    let normal_matrix = mat3x3f(
        model[0].xyz / dot(model[0].xyz, model[0].xyz),
        model[1].xyz / dot(model[1].xyz, model[1].xyz),
        model[2].xyz / dot(model[2].xyz, model[2].xyz),
    );
    var out: LitOut;
    out.clip = frame.view_proj * world;
    out.world = world.xyz;
    out.normal = normal_matrix * in.normal;
    out.color = vec4f(in.color.rgb * in.vcolor.rgb, in.color.a);
    return out;
}

@vertex
fn vs_mesh_shadow(in: MeshIn) -> @builtin(position) vec4f {
    return frame.light_view_proj * (instance_model(in) * vec4f(in.position, 1.0));
}

@vertex
fn vs_ground(in: GroundIn) -> LitOut {
    var out: LitOut;
    out.clip = frame.view_proj * vec4f(in.position, 1.0);
    out.world = in.position;
    out.normal = in.normal;
    out.color = vec4f(0.0, 0.0, 0.0, 1.0);
    return out;
}

@fragment
fn fs_mesh(in: LitOut) -> @location(0) vec4f {
    // Walls darken toward the street over `frame.shadow.w` units of height (0 turns
    // it off). Roofs stay open to the sky.
    var occlusion = 1.0;
    if (frame.shadow.w > 0.0) {
        let wall = 1.0 - abs(normalize(in.normal).y);
        occlusion = mix(1.0, mix(0.45, 1.0, smoothstep(0.0, frame.shadow.w, in.world.y)), wall);
    }
    let emissive = max(in.color.a - 1.0, 0.0);
    let lit = shade(in.world, in.normal, in.color.rgb, occlusion);
    return vec4f(lit + in.color.rgb * emissive, 1.0);
}

@fragment
fn fs_ground(in: LitOut) -> @location(0) vec4f {
    // Lane lines on the same 1.55 m grid as the buildings, faded out before they alias.
    let cell = in.world.xz / 1.55;
    let width = fwidth(cell);
    let nearest = abs(fract(cell - 0.5) - 0.5) / max(width, vec2f(1.0e-5));
    let fade = 1.0 - smoothstep(0.2, 0.6, max(width.x, width.y));
    let line = (1.0 - min(min(nearest.x, nearest.y), 1.0)) * fade;
    let albedo = mix(vec3f(0.115, 0.118, 0.125), vec3f(0.30, 0.29, 0.27), line * 0.5);
    return vec4f(shade(in.world, in.normal, albedo, 1.0), 1.0);
}

// Fullscreen triangle on the far plane. Drawn last: the depth test rejects it behind geometry.
@vertex
fn vs_sky(@builtin(vertex_index) vi: u32) -> SkyOut {
    var corners = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let xy = corners[vi];
    var out: SkyOut;
    out.clip = vec4f(xy, 1.0, 1.0);
    out.ndc = xy;
    return out;
}

fn sky_hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453);
}

fn sky_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(sky_hash(i), sky_hash(i + vec2f(1.0, 0.0)), u.x),
        mix(sky_hash(i + vec2f(0.0, 1.0)), sky_hash(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn sky_fbm(p: vec2f, octaves: i32) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < octaves; i = i + 1) {
        v = v + a * sky_noise(q);
        // Rotate each octave to break axis-aligned tiling.
        q = mat2x2f(vec2f(0.8, -0.6), vec2f(0.6, 0.8)) * q * 2.02;
        a = a * 0.5;
    }
    return v;
}

// Soft cumulus density with domain warp (billowy edges, not ovals).
fn sky_cloud_field(uv: vec2f) -> f32 {
    let warp = sky_fbm(uv * 0.35 + vec2f(1.7, -0.9), 4);
    let q = uv + vec2f(warp * 1.65, warp * 1.15);
    let shape = sky_fbm(q * 0.95, 5);
    let detail = sky_fbm(q * 3.1 + 17.0, 4);
    let dens = shape * 0.72 + detail * 0.34;
    return smoothstep(0.48, 0.78, dens);
}

// Approximate optical depth through a flat cloud slab + cheap self-shadow.
fn sky_cloud_layer(
    dir: vec3f,
    sun_dir: vec3f,
    altitude: f32,
    scale: f32,
    wind: vec2f,
    threshold: f32,
) -> vec4f {
    if (dir.y < 0.02) {
        return vec4f(0.0);
    }
    let t_hit = altitude / max(dir.y, 0.02);
    let hit = dir * t_hit;
    let uv = hit.xz * scale + wind;
    var dens = sky_cloud_field(uv);
    dens = dens * smoothstep(threshold - 0.08, threshold + 0.12, dens);

    // Perspective fade: denser near horizon, thinner overhead.
    let horizon_boost = 1.0 - smoothstep(0.12, 0.78, dir.y);
    dens = dens * mix(0.35, 1.15, horizon_boost);

    if (dens < 0.01) {
        return vec4f(0.0);
    }

    let sun_uv = (hit.xz + sun_dir.xz * 18.0) * scale + wind;
    let sun_d = sky_cloud_field(sun_uv);
    let shadow = exp(-sun_d * 2.8);
    let toward = clamp(dot(dir, sun_dir), 0.0, 1.0);
    let lit = mix(0.42, 1.05, shadow);
    let silver = pow(toward, 6.0) * dens * shadow;

    let body = mix(vec3f(0.62, 0.70, 0.82), vec3f(0.98, 0.97, 0.96), lit);
    let lining = vec3f(1.0, 0.93, 0.82) * silver * 0.55;
    let alpha = dens * dens * 0.92;
    return vec4f(body * dens + lining, alpha);
}

fn sky_apply_clouds(dir: vec3f, sun_dir: vec3f, day: f32, sun_col: vec3f) -> vec3f {
    if (day < 0.02 || dir.y < 0.015) {
        return vec3f(0.0);
    }
    let t = frame.clock.x;
    let wind_a = vec2f(t * 0.0085, t * 0.0018);
    let wind_b = vec2f(t * 0.014, -t * 0.0026);
    let wind_c = vec2f(-t * 0.006, t * 0.0031);

    let lo = sky_cloud_layer(dir, sun_dir, 140.0, 0.011, wind_a, 0.52);
    let mid = sky_cloud_layer(dir, sun_dir, 220.0, 0.0075, wind_b + 11.0, 0.58);
    let hi = sky_cloud_layer(dir, sun_dir, 360.0, 0.0048, wind_c + 29.0, 0.66);

    var rgb = lo.rgb * lo.a;
    rgb = rgb + mid.rgb * mid.a * (1.0 - lo.a * 0.65);
    rgb = rgb + hi.rgb * hi.a * 0.55 * (1.0 - lo.a * 0.4);
    let cover = clamp(lo.a * 0.9 + mid.a * 0.55 + hi.a * 0.28, 0.0, 1.0) * day;
    if (cover < 0.004) {
        return vec3f(0.0);
    }
    let toward = clamp(dot(dir, sun_dir), 0.0, 1.0);
    rgb = rgb + sun_col * pow(toward, 10.0) * cover * 0.12;
    return rgb * day;
}

// Physically-inspired Rayleigh + Mie sky (clear daytime look).
fn sky_atmosphere(dir: vec3f, sun_dir: vec3f, horizon: vec3f, zenith: vec3f, sun_col: vec3f, glow: f32) -> vec3f {
    let y = dir.y;
    let cos_theta = clamp(dot(dir, sun_dir), -1.0, 1.0);

    let airmass = 1.0 / max(y + 0.15, 0.08);
    let rayleigh = exp(-airmass * vec3f(0.22, 0.10, 0.04)) * (0.75 + 0.25 * cos_theta * cos_theta);

    let g = 0.76;
    let g2 = g * g;
    let mie_phase = (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cos_theta, 1.0e-3), 1.5);
    let mie = exp(-airmass * 0.02) * mie_phase;

    let zenith_w = pow(clamp(y * 0.5 + 0.5, 0.0, 1.0), 0.85);
    var color = mix(horizon, zenith, zenith_w);
    color = color * (0.55 + rayleigh * 0.85);
    color = color + vec3f(0.55, 0.62, 0.78) * rayleigh * 0.18;
    color = color + sun_col * mie * 0.045 * glow;

    let rim = smoothstep(0.55, -0.05, y);
    color = mix(color, horizon * vec3f(1.08, 1.02, 0.96) + vec3f(0.08, 0.06, 0.04), rim * 0.55);

    let toward = clamp(cos_theta, 0.0, 1.0);
    color = color + sun_col * (
        pow(toward, 2600.0) * 55.0
        + pow(toward, 32.0) * 0.85
        + pow(toward, 8.0) * 0.22
        + pow(toward, 2.5) * 0.06
    ) * glow;

    return color;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4f {
    let far = frame.inv_view_proj * vec4f(in.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - frame.camera_pos.xyz);
    let sun_dir = normalize(frame.sun_dir.xyz);
    let glow = frame.sky_zenith.w;

    var color = sky_atmosphere(
        dir,
        sun_dir,
        frame.sky_horizon.rgb,
        frame.sky_zenith.rgb,
        frame.sun_color.rgb,
        glow,
    );

    let night = 1.0 - smoothstep(0.12, 0.35, dot(frame.sky_zenith.rgb, vec3f(0.3333)));
    let day = 1.0 - night;

    if (frame.sky_horizon.w > 0.5) {
        color = mix(color, frame.sky_horizon.rgb * 0.88, smoothstep(0.02, -0.12, dir.y));
    } else {
        // Floating arenas: distant blue haze under the deck (no mesh ovals).
        let down = smoothstep(0.06, -0.42, dir.y);
        let abyss = mix(frame.sky_abyss.rgb, frame.sky_horizon.rgb * 0.75, 0.35);
        color = mix(color, abyss, down);
        let under_haze = smoothstep(0.08, -0.18, dir.y) * (1.0 - down);
        color = mix(color, frame.sky_horizon.rgb * 0.9, under_haze * 0.45);
    }

    color = color + sky_apply_clouds(dir, sun_dir, day, frame.sun_color.rgb);

    if (frame.sky_horizon.w < 0.5) {
        let toward_sun = clamp(dot(dir, sun_dir), 0.0, 1.0);
        let sky_mask = smoothstep(-0.18, 0.16, dir.y) * (1.0 - toward_sun) * night;
        if (sky_mask > 0.01) {
            let cell_a = dir * 115.0;
            let id_a = floor(cell_a);
            let f_a = fract(cell_a) - 0.5;
            let h1 = fract(sin(dot(id_a, vec3f(127.1, 311.7, 74.7))) * 43758.5453);
            let h2 = fract(sin(dot(id_a, vec3f(269.5, 183.3, 246.1))) * 43758.5453);
            if (h1 > 0.972) {
                let jitter = (vec3f(h1, h2, fract(h1 * 17.3)) - 0.5) * 0.45;
                let d = length(f_a - jitter);
                let twinkle = 0.65 + 0.35 * sin(frame.clock.x * (1.8 + h2 * 2.4) + h1 * 62.8);
                let star = smoothstep(0.24, 0.02, d) * twinkle * sky_mask;
                let star_col = mix(vec3f(0.65, 0.85, 1.0), vec3f(1.0, 0.92, 0.72), h2);
                color = color + star_col * star * 1.35;
            }
        }
    }
    return vec4f(max(color, vec3f(0.0)), 1.0);
}
