// Resolved HDR + bloom → display, with optional grade + edge soften (FXAA-lite).
//
// `target_is_srgb` is 1 when the target view is `*Srgb`: the hardware then encodes on
// store, so this shader must hand it linear values. It is 0 when the shader has to
// write encoded values itself.

override target_is_srgb: f32 = 1.0;

@group(0) @binding(0) var hdr_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var bloom_samp: sampler;
// params = (exposure, bloom amount, grade mix, fxaa span in pixels).
// grade  = rgb tint multiply (linear), w unused. Matches `PostGpu` in layout.rs.
@group(0) @binding(3) var<uniform> post: array<vec4f, 2>;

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

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

fn load_hdr(pixel: vec2f, dims: vec2f) -> vec3f {
    let p = clamp(pixel, vec2f(0.0), dims - 1.0);
    return textureLoad(hdr_tex, vec2i(p), 0).rgb;
}

// Edge-aware soften on HDR before tonemap (cheap FXAA stand-in for hair / silhouettes).
fn soften_edges(center: vec3f, pixel: vec2f, span: f32) -> vec3f {
    if (span < 0.01) {
        return center;
    }
    let dims = vec2f(textureDimensions(hdr_tex));
    let n = load_hdr(pixel + vec2f(0.0, -span), dims);
    let s = load_hdr(pixel + vec2f(0.0, span), dims);
    let e = load_hdr(pixel + vec2f(span, 0.0), dims);
    let w = load_hdr(pixel + vec2f(-span, 0.0), dims);
    let lc = luma(aces(center));
    let edge = abs(luma(aces(n)) - luma(aces(s))) + abs(luma(aces(e)) - luma(aces(w)));
    let blend = smoothstep(0.05, 0.28, edge);
    let blur = (n + s + e + w) * 0.25;
    return mix(center, blur, blend * 0.6);
}

@fragment
fn fs_tonemap(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let params = post[0];
    let grade = post[1];
    var hdr = textureLoad(hdr_tex, vec2i(pixel.xy), 0).rgb;
    hdr = soften_edges(hdr, pixel.xy, params.w);

    let uv = pixel.xy / vec2f(textureDimensions(hdr_tex));
    let bloom = textureSampleLevel(bloom_tex, bloom_samp, uv, 0.0).rgb;
    // A blend, not a sum: bloom moves light around without adding any.
    var scene = mix(hdr, bloom, params.y);
    scene = mix(scene, scene * max(grade.rgb, vec3f(0.01)), clamp(params.z, 0.0, 1.0));
    let mapped = aces(max(scene, vec3f(0.0)) * params.x);

    // Dither by half a step of the 8-bit output so smooth gradients (the sky) do not band.
    // Interleaved gradient noise, Jimenez 2014.
    let noise = fract(52.9829189 * fract(dot(pixel.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
    let encoded = clamp(srgb_encode(mapped) + noise / 255.0, vec3f(0.0), vec3f(1.0));
    if (target_is_srgb > 0.5) {
        return vec4f(srgb_decode(encoded), 1.0);
    }
    return vec4f(encoded, 1.0);
}
