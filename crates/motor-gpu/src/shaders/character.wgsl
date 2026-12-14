// Skinned characters with toon shading + outline + dynamic hit flash & player rim aura.
// Comes after frame.wgsl and lighting.wgsl.

struct SkinIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) joints: vec4u,
    @location(4) weights: vec4f,
    @location(5) vertex: u32,
}

struct CharacterOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

struct ShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

struct CharStyle {
    // rgb: impact flash / invuln color, a: blend weight 0..1
    flash: vec4f,
    // rgb: fighter team rim aura color, a: strength (0 = default sun rim only)
    rim: vec4f,
    // rgb: outline color, a: world-space extrusion width (0 disables)
    outline: vec4f,
    // x: blink weight 0..1. y: mouth weight 0..1, from the VRM a expression
    morph: vec4f,
}

// Matches `MaterialGpu` in characters.rs.
struct Material {
    base_color: vec4f,
    shade_color: vec4f,
    // x: alpha mode, y: cutoff, z: shade shift (-1..1), w: unused
    params: vec4f,
}

struct BlinkDelta {
    position: vec4f,
    normal: vec4f,
}

// Group 2: per-character bone palette + per-character combat style.
@group(2) @binding(0) var<storage, read> palette: array<mat4x4f>;
@group(2) @binding(1) var<uniform> char_style: CharStyle;
@group(2) @binding(2) var<storage, read> blink: array<BlinkDelta>;
@group(2) @binding(3) var<storage, read> mouth: array<BlinkDelta>;
@group(3) @binding(0) var<uniform> material: Material;
@group(3) @binding(1) var base_tex: texture_2d<f32>;
@group(3) @binding(2) var base_samp: sampler;

const REFERENCE_EXPOSURE = 0.6;

fn skin_matrix(in: SkinIn) -> mat4x4f {
    return palette[in.joints.x] * in.weights.x
        + palette[in.joints.y] * in.weights.y
        + palette[in.joints.z] * in.weights.z
        + palette[in.joints.w] * in.weights.w;
}

fn morph_position(position: vec3f, vertex: u32) -> vec3f {
    var moved = position;
    let blink_weight = char_style.morph.x;
    if (blink_weight > 0.0 && vertex < arrayLength(&blink)) {
        moved += blink[vertex].position.xyz * blink_weight;
    }
    let mouth_weight = char_style.morph.y;
    if (mouth_weight > 0.0 && vertex < arrayLength(&mouth)) {
        moved += mouth[vertex].position.xyz * mouth_weight;
    }
    return moved;
}

fn morph_normal(normal: vec3f, vertex: u32) -> vec3f {
    var moved = normal;
    let blink_weight = char_style.morph.x;
    if (blink_weight > 0.0 && vertex < arrayLength(&blink)) {
        moved += blink[vertex].normal.xyz * blink_weight;
    }
    let mouth_weight = char_style.morph.y;
    if (mouth_weight > 0.0 && vertex < arrayLength(&mouth)) {
        moved += mouth[vertex].normal.xyz * mouth_weight;
    }
    return normalize(moved);
}

@vertex
fn vs_character(in: SkinIn) -> CharacterOut {
    let skin = skin_matrix(in);
    let position = morph_position(in.position, in.vertex);
    let normal = morph_normal(in.normal, in.vertex);
    let world = skin * vec4f(position, 1.0);
    var out: CharacterOut;
    out.clip = frame.view_proj * world;
    out.world = world.xyz;
    out.normal = (skin * vec4f(normal, 0.0)).xyz;
    out.uv = in.uv;
    return out;
}

@vertex
fn vs_character_outline(in: SkinIn) -> @builtin(position) vec4f {
    let skin = skin_matrix(in);
    let width = max(char_style.outline.a, 0.0);
    let position = morph_position(in.position, in.vertex);
    let normal = morph_normal(in.normal, in.vertex);
    let world_pos = (skin * vec4f(position, 1.0)).xyz;
    let world_n = normalize((skin * vec4f(normal, 0.0)).xyz);
    // Inflate along the normal; a tiny view-space bias keeps thin limbs readable.
    let view = normalize(frame.camera_pos.xyz - world_pos);
    let extruded = world_pos + world_n * width + view * (width * 0.15);
    return frame.view_proj * vec4f(extruded, 1.0);
}

@fragment
fn fs_character_outline() -> @location(0) vec4f {
    // Near-black outline in HDR so bloom does not wash it out.
    let rgb = char_style.outline.rgb * 0.045;
    return vec4f(rgb, 1.0);
}

@vertex
fn vs_character_shadow(in: SkinIn) -> ShadowOut {
    var out: ShadowOut;
    let position = morph_position(in.position, in.vertex);
    out.clip = frame.light_view_proj * (skin_matrix(in) * vec4f(position, 1.0));
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_character_shadow(in: ShadowOut) {
    if (material.params.x > 0.5) {
        let alpha = textureSample(base_tex, base_samp, in.uv).a * material.base_color.a;
        if (alpha < material.params.y) {
            discard;
        }
    }
}

fn aces_inverse(y: vec3f) -> vec3f {
    let a = 2.51 - 2.43 * y;
    let b = 0.03 - 0.59 * y;
    let c = -0.14 * y;
    return (-b + sqrt(b * b - 4.0 * a * c)) / (2.0 * a);
}

@fragment
fn fs_character(in: CharacterOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let texel = textureSample(base_tex, base_samp, in.uv) * material.base_color;
    var alpha = 1.0;
    if (material.params.x > 1.5) {
        alpha = texel.a;
    } else if (material.params.x > 0.5) {
        alpha = clamp((texel.a - material.params.y) / max(fwidth(texel.a), 1.0e-4) + 0.5, 0.0, 1.0);
        if (alpha <= 0.0) {
            discard;
        }
    }

    var normal = normalize(in.normal);
    if (!front) {
        normal = -normal;
    }
    let light = normalize(frame.sun_dir.xyz);
    let view_dir = normalize(frame.camera_pos.xyz - in.world);

    let shade_shift = material.params.z;
    let facing = dot(normal, light) + shade_shift;
    // Three-band MToon-style ramp: deep shade → mid → lit.
    let deep = smoothstep(-0.22, -0.02, facing);
    let mid = smoothstep(0.02, 0.18, facing);
    var lit = mix(0.0, 0.55, deep);
    lit = mix(lit, 1.0, mid);
    if (lit > 0.0) {
        lit = lit * mix(0.55, 1.0, shadow_factor(in.world, normal));
    }

    let shade = texel.rgb * material.shade_color.rgb;
    var color = mix(shade, texel.rgb, lit);
    let local = point_fill(in.world, normal);
    color = color + texel.rgb * local * 0.35;
    let sun_tint = frame.sun_color.rgb / max(max(frame.sun_color.r, frame.sun_color.g), frame.sun_color.b);
    let sky_tint = vec3f(0.80, 0.86, 1.0);
    color = color * mix(sky_tint, mix(vec3f(1.0), sun_tint, 0.35), lit);
    let fresnel = pow(1.0 - max(dot(normal, view_dir), 0.0), 3.2);
    let rim = fresnel * smoothstep(-0.2, 0.5, facing);
    color = color + sun_tint * rim * 0.18;

    let base_scene = aces_inverse(clamp(color, vec3f(0.0), vec3f(0.97))) / REFERENCE_EXPOSURE;
    // Team rim aura + bright hitlag/impact flash live in HDR linear space so bloom catches them.
    let aura = char_style.rim.rgb * (fresnel * char_style.rim.a * 1.4);
    let flash_hdr = char_style.flash.rgb * 2.8;
    let final_hdr = mix(base_scene + aura, flash_hdr, clamp(char_style.flash.a, 0.0, 1.0));
    return vec4f(final_hdr, alpha);
}
