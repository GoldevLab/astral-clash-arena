// Bloom without a threshold: blur the whole HDR image through a mip chain, then blend a
// little of it back. Bright things glow because they are bright, not because of a cutoff.
// Filters from Jimenez, "Next Generation Post Processing in Call of Duty: Advanced Warfare".

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_samp: sampler;

struct Fullscreen {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> Fullscreen {
    var corners = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let xy = corners[vi];
    var out: Fullscreen;
    out.clip = vec4f(xy, 0.0, 1.0);
    // Clip y is up, texture v is down.
    out.uv = vec2f(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

fn tap(uv: vec2f, offset: vec2f) -> vec3f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    // The clamp keeps one runaway pixel from flooding the whole chain.
    return min(textureSampleLevel(source, source_samp, uv + offset * texel, 0.0).rgb, vec3f(256.0));
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// 13 taps arranged as five overlapping 2x2 boxes. With `karis`, each box is weighted
// down by its brightness, which stops single hot pixels from flickering ("fireflies").
fn downsample(uv: vec2f, karis: bool) -> vec3f {
    let a = tap(uv, vec2f(-2.0, -2.0));
    let b = tap(uv, vec2f(0.0, -2.0));
    let c = tap(uv, vec2f(2.0, -2.0));
    let d = tap(uv, vec2f(-2.0, 0.0));
    let e = tap(uv, vec2f(0.0, 0.0));
    let f = tap(uv, vec2f(2.0, 0.0));
    let g = tap(uv, vec2f(-2.0, 2.0));
    let h = tap(uv, vec2f(0.0, 2.0));
    let i = tap(uv, vec2f(2.0, 2.0));
    let j = tap(uv, vec2f(-1.0, -1.0));
    let k = tap(uv, vec2f(1.0, -1.0));
    let l = tap(uv, vec2f(-1.0, 1.0));
    let m = tap(uv, vec2f(1.0, 1.0));

    let center = (j + k + l + m) * 0.25;
    let top_left = (a + b + d + e) * 0.25;
    let top_right = (b + c + e + f) * 0.25;
    let bottom_left = (d + e + g + h) * 0.25;
    let bottom_right = (e + f + h + i) * 0.25;
    if (!karis) {
        return center * 0.5 + (top_left + top_right + bottom_left + bottom_right) * 0.125;
    }
    let wc = 0.5 / (1.0 + luma(center));
    let w0 = 0.125 / (1.0 + luma(top_left));
    let w1 = 0.125 / (1.0 + luma(top_right));
    let w2 = 0.125 / (1.0 + luma(bottom_left));
    let w3 = 0.125 / (1.0 + luma(bottom_right));
    let sum = center * wc + top_left * w0 + top_right * w1 + bottom_left * w2 + bottom_right * w3;
    return sum / (wc + w0 + w1 + w2 + w3);
}

@fragment
fn fs_downsample_first(in: Fullscreen) -> @location(0) vec4f {
    return vec4f(downsample(in.uv, true), 1.0);
}

@fragment
fn fs_downsample(in: Fullscreen) -> @location(0) vec4f {
    return vec4f(downsample(in.uv, false), 1.0);
}

// 3x3 tent. The pipeline blends this over the larger mip, so each level keeps part of
// its own detail and takes the rest from the wider blur below it.
@fragment
fn fs_upsample(in: Fullscreen) -> @location(0) vec4f {
    let sum = tap(in.uv, vec2f(0.0, 0.0)) * 4.0
        + (tap(in.uv, vec2f(-1.0, 0.0)) + tap(in.uv, vec2f(1.0, 0.0))
            + tap(in.uv, vec2f(0.0, -1.0)) + tap(in.uv, vec2f(0.0, 1.0))) * 2.0
        + tap(in.uv, vec2f(-1.0, -1.0)) + tap(in.uv, vec2f(1.0, -1.0))
        + tap(in.uv, vec2f(-1.0, 1.0)) + tap(in.uv, vec2f(1.0, 1.0));
    return vec4f(sum / 16.0, 1.0);
}
