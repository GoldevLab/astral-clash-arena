// Resolved HDR + bloom → display.
//
// `target_is_srgb` is 1 when the target view is `*Srgb`: the hardware then encodes on
// store, so this shader must hand it linear values. It is 0 when the shader has to
// write encoded values itself.

override target_is_srgb: f32 = 1.0;

@group(0) @binding(0) var hdr_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var bloom_samp: sampler;
// exposure, bloom amount (0..1), unused x2. Matches `PostGpu` in layout.rs.
@group(0) @binding(3) var<uniform> post: vec4f;

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    var corners = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(corners[vi], 0.0, 1.0);
}

// ACES filmic fit (Narkowicz).
fn aces(x: vec3f) -> vec3f {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

fn srgb_encode(linear: vec3f) -> vec3f {
    let low = linear * 12.92;
    let high = 1.055 * pow(linear, vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, linear <= vec3f(0.0031308));
}

fn srgb_decode(encoded: vec3f) -> vec3f {
    let low = encoded / 12.92;
    let high = pow((encoded + 0.055) / 1.055, vec3f(2.4));
    return select(high, low, encoded <= vec3f(0.04045));
}

@fragment
fn fs_tonemap(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    // The HDR image is the size of the target: one texel per pixel, no filtering.
    let hdr = textureLoad(hdr_tex, vec2i(pixel.xy), 0).rgb;
    // The bloom image is half that size and is stretched over it.
    let uv = pixel.xy / vec2f(textureDimensions(hdr_tex));
    let bloom = textureSampleLevel(bloom_tex, bloom_samp, uv, 0.0).rgb;
    // A blend, not a sum: bloom moves light around without adding any.
    let scene = mix(hdr, bloom, post.y);
    let mapped = aces(max(scene, vec3f(0.0)) * post.x);

    // Dither by half a step of the 8-bit output so smooth gradients (the sky) do not band.
    // Interleaved gradient noise, Jimenez 2014.
    let noise = fract(52.9829189 * fract(dot(pixel.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
    let encoded = clamp(srgb_encode(mapped) + noise / 255.0, vec3f(0.0), vec3f(1.0));
    if (target_is_srgb > 0.5) {
        return vec4f(srgb_decode(encoded), 1.0);
    }
    return vec4f(encoded, 1.0);
}
