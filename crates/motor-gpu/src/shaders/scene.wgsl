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
    // Vertex alpha. Above 0.98 keeps the historical specular so older meshes are unchanged.
    @location(3) gloss: f32,
}

struct SkyOut {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
}

// `occlusion` scales the ambient term only (1 = open sky).
// `gloss` above 0.98 is the old single specular. Below that, low values are matte
// (grass, soil) and high values are a tight highlight (water).
fn detail_hash(p: vec3f) -> f32 {
    return fract(sin(dot(p, vec3f(127.1, 311.7, 74.7))) * 43758.5453);
}

fn detail_noise(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = detail_hash(i);
    let n100 = detail_hash(i + vec3f(1.0, 0.0, 0.0));
    let n010 = detail_hash(i + vec3f(0.0, 1.0, 0.0));
    let n110 = detail_hash(i + vec3f(1.0, 1.0, 0.0));
    let n001 = detail_hash(i + vec3f(0.0, 0.0, 1.0));
    let n101 = detail_hash(i + vec3f(1.0, 0.0, 1.0));
    let n011 = detail_hash(i + vec3f(0.0, 1.0, 1.0));
    let n111 = detail_hash(i + vec3f(1.0, 1.0, 1.0));
    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// Cheap cavity AO + albedo grain so procedural / vertex-colored stone reads less flat.
fn surface_detail(world: vec3f, normal: vec3f, albedo: vec3f, gloss: f32) -> vec3f {
    let n = normalize(normal);
    let grain = detail_noise(world * 2.4) * 0.55 + detail_noise(world * 7.1) * 0.45;
    let mottled = mix(0.86, 1.12, grain);
    // Contact darkening in crevices (down-facing / concave-ish normals).
    let cavity = mix(0.78, 1.0, smoothstep(-0.15, 0.55, n.y));
    let matte = select(1.0, mottled * cavity, gloss < 0.96);
    return albedo * matte;
}

fn shade(world: vec3f, normal: vec3f, albedo_in: vec3f, occlusion: f32, gloss: f32) -> vec3f {
    let n = normalize(normal);
    let albedo = surface_detail(world, n, albedo_in, gloss);
    let light = normalize(frame.sun_dir.xyz);
    let ndotl = max(dot(n, light), 0.0);
    var shadow = 0.0;
    if (ndotl > 0.0) {
        shadow = shadow_factor(world, n);
    }
    let legacy = gloss > 0.98;
    // Matte surfaces wrap a little light around the terminator so the form stays readable.
    let diffuse_ndl = select(ndotl, clamp(ndotl * 0.68 + 0.32, 0.0, 1.0), !legacy && gloss < 0.22);
    let sky_fill = mix(frame.sky_abyss.rgb * 1.4 + vec3f(0.06), frame.sky_zenith.rgb * 0.75 + vec3f(0.08), n.y * 0.5 + 0.5);
    let sun = frame.sun_color.rgb * frame.sun_dir.w * diffuse_ndl * shadow;
    let local = point_fill(world, n);
    let view_dir = normalize(frame.camera_pos.xyz - world);
    let half_dir = normalize(light + view_dir);
    let power = select(mix(14.0, 240.0, gloss), 64.0, legacy);
    let gain = select(mix(0.02, 0.72, gloss * gloss), 0.35, legacy);
    let spec = pow(max(dot(n, half_dir), 0.0), power) * shadow * ndotl;
    let facing = 1.0 - max(dot(n, view_dir), 0.0);
    let fresnel = select(0.0, pow(facing, 4.0), !legacy && gloss > 0.55);
    var rgb = albedo * (sky_fill * occlusion + sun + local) + frame.sun_color.rgb * spec * (gain + fresnel * 0.85);
    // A thin sky rim so the silhouette separates from the background.
    rgb = rgb + sky_fill * pow(facing, 3.0) * 0.07;
    let dist = length(world - frame.camera_pos.xyz);
    let custom_fog = frame.sky_abyss.w > 1.0;
    let fog_start = select(40.0, frame.sky_abyss.w, custom_fog);
    let fog_k = select(0.006, 0.02, custom_fog);
    let fog = 1.0 - exp(-max(dist - fog_start, 0.0) * fog_k);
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
    out.gloss = in.vcolor.a;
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
    out.gloss = 1.0;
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
    let lit = shade(in.world, in.normal, in.color.rgb, occlusion, in.gloss);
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
    return vec4f(shade(in.world, in.normal, albedo, 1.0, in.gloss), 1.0);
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

// Soft cumulus density with domain warp (billowy edges, not ovals / salt noise).
fn sky_cloud_field(uv: vec2f) -> f32 {
    let warp = sky_fbm(uv * 0.28 + vec2f(1.7, -0.9), 4);
    let q = uv + vec2f(warp * 1.9, warp * 1.25);
    let shape = sky_fbm(q * 0.82, 5);
    let detail = sky_fbm(q * 2.45 + 17.0, 3);
    let dens = shape * 0.80 + detail * 0.20;
    return smoothstep(0.54, 0.84, dens);
}

// High, wispy cirrus streaks (anisotropic stretch).
fn sky_cirrus_field(uv: vec2f) -> f32 {
    let streak = uv * vec2f(0.55, 2.8);
    let n = sky_fbm(streak + vec2f(3.1, -1.4), 4);
    return smoothstep(0.62, 0.88, n) * 0.55;
}

// Low sun warms the cloud lining.
fn sun_col_hint(sun_dir: vec3f) -> vec3f {
    let low = clamp(1.0 - sun_dir.y, 0.0, 1.0);
    return mix(vec3f(1.0, 0.98, 0.94), vec3f(1.0, 0.78, 0.48), low);
}

// Flat cloud slab with self-shadow; returns lit RGB + opacity for over-blend.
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
    dens = dens * smoothstep(threshold - 0.06, threshold + 0.14, dens);

    // Perspective: thicker banks near the horizon, airier overhead.
    let horizon_boost = 1.0 - smoothstep(0.10, 0.72, dir.y);
    dens = dens * mix(0.28, 1.12, horizon_boost);

    if (dens < 0.012) {
        return vec4f(0.0);
    }

    let sun_uv = (hit.xz + sun_dir.xz * 22.0) * scale + wind;
    let sun_d = sky_cloud_field(sun_uv);
    let shadow = exp(-sun_d * 3.4);
    let toward = clamp(dot(dir, sun_dir), 0.0, 1.0);
    // Darker cloud bases, brighter sunlit tops — reads as volume, not fog.
    let lit = mix(0.28, 1.12, shadow);
    let silver = pow(toward, 6.0) * dens * (0.40 + shadow * 0.70);

    let body = mix(vec3f(0.34, 0.44, 0.62), vec3f(0.98, 0.99, 1.0), lit);
    let lining = sun_col_hint(sun_dir) * silver * 0.58;
    let alpha = smoothstep(0.0, 1.0, dens * dens * 1.05);
    return vec4f(body + lining, alpha);
}

// Over-compositing stack: clouds occlude atmosphere instead of washing it out.
fn sky_apply_clouds(dir: vec3f, sun_dir: vec3f, day: f32, sun_col: vec3f) -> vec4f {
    if (day < 0.02 || dir.y < 0.015) {
        return vec4f(0.0);
    }
    let t = frame.clock.x;
    let wind_a = vec2f(t * 0.0078, t * 0.0016);
    let wind_b = vec2f(t * 0.013, -t * 0.0024);
    let wind_c = vec2f(-t * 0.0055, t * 0.0029);

    let lo = sky_cloud_layer(dir, sun_dir, 150.0, 0.0105, wind_a, 0.48);
    let mid = sky_cloud_layer(dir, sun_dir, 240.0, 0.0072, wind_b + 11.0, 0.60);
    let hi = sky_cloud_layer(dir, sun_dir, 380.0, 0.0045, wind_c + 29.0, 0.66);

    // Front-to-back over: low cumulus dominates, high sheets peek through.
    var rgb = lo.rgb;
    var a = lo.a;
    rgb = mix(mid.rgb, rgb, a);
    a = a + mid.a * (1.0 - a) * 0.85;
    rgb = mix(hi.rgb, rgb, a);
    a = a + hi.a * (1.0 - a) * 0.55;

    // Thin cirrus veil near zenith.
    if (dir.y > 0.22) {
        let t_hit = 520.0 / max(dir.y, 0.05);
        let uv = (dir * t_hit).xz * 0.0038 + wind_c * 0.6;
        let cir = sky_cirrus_field(uv) * smoothstep(0.22, 0.55, dir.y) * day;
        let cir_col = mix(vec3f(0.86, 0.90, 0.96), sun_col, 0.18);
        rgb = mix(rgb, cir_col, cir * (1.0 - a * 0.7));
        a = clamp(a + cir * 0.35 * (1.0 - a), 0.0, 1.0);
    }

    a = clamp(a * day, 0.0, 1.0);
    if (a < 0.004) {
        return vec4f(0.0);
    }
    let toward = clamp(dot(dir, sun_dir), 0.0, 1.0);
    rgb = rgb + sun_col * pow(toward, 12.0) * a * 0.10;
    return vec4f(rgb, a);
}

// Physically-inspired Rayleigh + Mie sky (clear daytime Earth look).
fn sky_atmosphere(dir: vec3f, sun_dir: vec3f, horizon: vec3f, zenith: vec3f, sun_col: vec3f, glow: f32) -> vec3f {
    let y = dir.y;
    let cos_theta = clamp(dot(dir, sun_dir), -1.0, 1.0);

    let airmass = 1.0 / max(y + 0.16, 0.08);
    // Blue scatter overhead, longer warm path toward the horizon.
    let rayleigh = exp(-airmass * vec3f(0.34, 0.14, 0.048)) * (0.62 + 0.38 * cos_theta * cos_theta);

    let g = 0.76;
    let g2 = g * g;
    let mie_phase = (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cos_theta, 1.0e-3), 1.5);
    let mie = exp(-airmass * 0.022) * mie_phase;

    let zenith_w = pow(clamp(y * 0.62 + 0.38, 0.0, 1.0), 0.78);
    var color = mix(horizon, zenith, zenith_w);
    // Ozone-ish deep blue lift near zenith.
    color = color + vec3f(0.01, 0.06, 0.18) * zenith_w * zenith_w;
    color = color * (0.42 + rayleigh * 1.05);
    color = color + vec3f(0.36, 0.52, 0.82) * rayleigh * 0.28;
    color = color + sun_col * mie * 0.055 * glow;

    let rim = smoothstep(0.42, -0.02, y);
    let warm_horizon = horizon * vec3f(1.16, 1.02, 0.88) + sun_col * vec3f(0.10, 0.05, 0.01);
    color = mix(color, warm_horizon, rim * 0.62);

    let toward = clamp(cos_theta, 0.0, 1.0);
    // A small bright disc, a limb, and a wide aureole. Soft enough not to sparkle.
    let disc = smoothstep(0.99942, 0.99990, toward);
    let limb = smoothstep(0.9984, 0.99942, toward);
    color = color + sun_col * (
        disc * 22.0
        + limb * 5.5
        + pow(toward, 70.0) * 1.15
        + pow(toward, 14.0) * 0.16
        + pow(toward, 4.0) * 0.025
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

    let clouds = sky_apply_clouds(dir, sun_dir, day, frame.sun_color.rgb);
    // Clouds occlude the sky (and soft-occlude the sun aureole) instead of adding fog.
    color = color * (1.0 - clouds.a * 0.62);
    color = mix(color, clouds.rgb, clouds.a);

    if (frame.sky_horizon.w < 0.5) {
        let toward_sun = clamp(dot(dir, sun_dir), 0.0, 1.0);
        let sky_mask = smoothstep(-0.18, 0.16, dir.y) * (1.0 - toward_sun) * night * (1.0 - clouds.a);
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
