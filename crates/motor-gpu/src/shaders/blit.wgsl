// Copies a texture into a target of another size with bilinear filtering.
// Used to build mip chains: each level is drawn from the one above it.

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
    out.uv = vec2f(xy.x * 0.5 + 0.5, 0.5 - xy.y * 0.5);
    return out;
}

@fragment
fn fs_blit(in: Fullscreen) -> @location(0) vec4f {
    return textureSampleLevel(source, source_samp, in.uv, 0.0);
}
