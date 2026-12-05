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

fn sky_fbm(p: vec2f) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 5; i = i + 1) {
        v = v + a * sky_noise(q);
        q = q * 2.07 + vec2f(1.7, 9.2);
        a = a * 0.5;
    }
    return v;
}

// Domain-warped density so cloud edges look billowy instead of tiled.
fn sky_cloud_density(uv: vec2f) -> f32 {
    let warp = sky_fbm(uv * 0.55 + vec2f(2.1, -1.4));
    let q = uv + vec2f(warp * 1.15, warp * 0.85);
    let base = sky_fbm(q * 1.15);
    let detail = sky_fbm(q * 3.4 + 11.0) * 0.35;
    return clamp(base * 0.78 + detail, 0.0, 1.0);
}

fn sky_apply_clouds(dir: vec3f, toward_sun: f32, day: f32, sun_col: vec3f) -> vec3f {
    if (day < 0.01 || dir.y < -0.08) {
        return vec3f(0.0);
    }
    let height = clamp(dir.y, 0.0, 1.0);
    let p = dir.xz / (height + 0.18);
    let t = frame.clock.x;
    // Two wind layers at different speeds / altitudes.
    let drift_lo = vec2f(t * 0.011, t * 0.0025);
    let drift_hi = vec2f(t * 0.017, -t * 0.0035);
    let uv_lo = p * vec2f(0.72, 1.15) + drift_lo;
    let uv_hi = p * vec2f(1.05, 1.55) + drift_hi + 19.0;

    let dens_lo = sky_cloud_density(uv_lo);
    let dens_hi = sky_cloud_density(uv_hi * 1.35 + 5.5);
    // Soft cumulus near the horizon, thinner sheets higher up.
    let band_lo = smoothstep(0.42, 0.72, dens_lo)
        * smoothstep(-0.02, 0.18, dir.y)
        * (1.0 - smoothstep(0.42, 0.82, dir.y));
    let band_hi = smoothstep(0.55, 0.82, dens_hi)
        * smoothstep(0.18, 0.38, dir.y)
        * (1.0 - smoothstep(0.72, 0.98, dir.y));

    let cover = clamp(band_lo * 0.92 + band_hi * 0.55, 0.0, 1.0) * day;
    if (cover < 0.004) {
        return vec3f(0.0);
    }

    // Lit tops, cooler shaded undersides, silver lining toward the sun.
    let shade = mix(0.55, 1.0, pow(toward_sun, 1.6));
    let underside = mix(1.0, 0.62, smoothstep(0.35, 0.05, dir.y));
    let body = mix(vec3f(0.78, 0.84, 0.94), vec3f(1.0, 0.98, 0.95), shade) * underside;
    let lining = sun_col * pow(toward_sun, 4.0) * cover * 0.45;
    let glow = vec3f(1.0, 0.92, 0.82) * pow(toward_sun, 8.0) * cover * 0.18;
    return (body - vec3f(1.0)) * cover * 0.85 + lining + glow;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4f {
    let far = frame.inv_view_proj * vec4f(in.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - frame.camera_pos.xyz);
    let sun_dir = normalize(frame.sun_dir.xyz);
    let toward_sun = clamp(dot(dir, sun_dir), 0.0, 1.0);
    let glow = frame.sky_zenith.w;
    let y = clamp(dir.y, -1.0, 1.0);

    // Three-stop atmosphere: warm horizon rim → mid haze → deep zenith.
    let mid_sky = mix(frame.sky_horizon.rgb, frame.sky_zenith.rgb, 0.42)
        * vec3f(1.05, 1.02, 0.98) + vec3f(0.04, 0.03, 0.02);
    var color = mix(frame.sky_horizon.rgb, mid_sky, smoothstep(-0.05, 0.22, y));
    color = mix(color, frame.sky_zenith.rgb, pow(smoothstep(0.08, 0.95, y), 0.72));
    // Soft Rayleigh lift toward blue overhead.
    color = color + vec3f(0.02, 0.05, 0.12) * pow(max(y, 0.0), 1.4);

    // Sun disc + wide coronal haze.
    color = color + frame.sun_color.rgb
        * (pow(toward_sun, 2200.0) * 48.0 + pow(toward_sun, 14.0) * 0.55 + pow(toward_sun, 4.0) * 0.12)
        * glow;

    let night = 1.0 - smoothstep(0.12, 0.35, dot(frame.sky_zenith.rgb, vec3f(0.3333)));
    let day = 1.0 - night;

    if (frame.sky_horizon.w > 0.5) {
        // Grounded stages: horizon fog continues below eye level.
        color = mix(color, frame.sky_horizon.rgb * 0.82, smoothstep(0.0, -0.05, dir.y));
        let warm = pow(toward_sun, 5.0) * smoothstep(0.5, 0.0, dir.y) * day;
        color = color + vec3f(1.0, 0.78, 0.52) * warm * 0.22;
        color = color + sky_apply_clouds(dir, toward_sun, day, frame.sun_color.rgb);
    } else {
        // Floating arenas: abyss below the deck, richer day clouds, stars at night.
        let down = smoothstep(0.04, -0.38, dir.y);
        color = mix(color, frame.sky_abyss.rgb, down);
        let warm = pow(toward_sun, 5.0) * smoothstep(0.55, 0.0, dir.y) * day;
        color = color + vec3f(1.0, 0.80, 0.55) * warm * 0.30;
        color = color + sky_apply_clouds(dir, toward_sun, day, frame.sun_color.rgb);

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
    return vec4f(color, 1.0);
}
