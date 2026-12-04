// 2D UI & HUD overlay pass: crisp SDF rounded rects, borders, font glyphs, and portrait textures.
// Coordinates are in physical screen pixels (0,0 top-left -> screen.xy bottom-right).

override target_is_srgb: f32 = 1.0;

struct UiUniform {
    screen: vec4f, // (width, height, 0, 0)
}

struct UiIn {
    @location(0) pos: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) border: vec4f,
    @location(4) rect: vec4f,   // (half_w, half_h, radius, border_w)
    @location(5) mode: f32,     // 0 = SDF rect, 1 = font glyph, 2 = RGBA texture (masked by radius)
}

struct UiOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) border: vec4f,
    @location(3) rect: vec4f,
    @location(4) @interpolate(flat) mode: f32,
}

@group(0) @binding(0) var<uniform> ui: UiUniform;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var ui_samp: sampler;
@group(1) @binding(0) var img_tex: texture_2d<f32>;

@vertex
fn vs_ui(in: UiIn) -> UiOut {
    let ndc = vec2f(
        in.pos.x / max(ui.screen.x, 1.0) * 2.0 - 1.0,
        1.0 - in.pos.y / max(ui.screen.y, 1.0) * 2.0,
    );
    var out: UiOut;
    out.clip = vec4f(ndc, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.border = in.border;
    out.rect = in.rect;
    out.mode = in.mode;
    return out;
}

fn srgb_decode(encoded: vec3f) -> vec3f {
    let low = encoded / 12.92;
    let high = pow((encoded + 0.055) / 1.055, vec3f(2.4));
    return select(high, low, encoded <= vec3f(0.04045));
}

fn sd_rounded_box(p: vec2f, half_size: vec2f, radius: f32) -> f32 {
    let r = min(radius, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_ui(in: UiOut) -> @location(0) vec4f {
    var out_color = in.color;
    if (in.mode > 0.5 && in.mode < 1.5) {
        // Font glyph from R8 atlas.
        let cov = textureSampleLevel(atlas_tex, ui_samp, in.uv, 0.0).r;
        out_color.a = out_color.a * cov;
    } else if (in.mode >= 1.5) {
        // Textured portrait / badge with optional SDF rounded border.
        let texel = textureSampleLevel(img_tex, ui_samp, in.uv, 0.0);
        out_color = vec4f(texel.rgb * in.color.rgb, texel.a * in.color.a);
        let half = in.rect.xy;
        if (half.x > 0.5 && half.y > 0.5) {
            let p = (in.uv - 0.5) * 2.0 * half;
            let d = sd_rounded_box(p, half, in.rect.z);
            let aa = 1.0 - smoothstep(-0.7, 0.7, d);
            let bw = in.rect.w;
            if (bw > 0.0) {
                let border_mix = smoothstep(-bw - 0.7, -bw + 0.5, d);
                out_color = mix(out_color, in.border, border_mix * in.border.a);
            }
            out_color.a = out_color.a * aa;
        }
    } else {
        // SDF rounded rectangle with optional border.
        let half = in.rect.xy;
        let p = (in.uv - 0.5) * 2.0 * half;
        let d = sd_rounded_box(p, half, in.rect.z);
        let aa = 1.0 - smoothstep(-0.7, 0.7, d);
        let bw = in.rect.w;
        if (bw > 0.0) {
            let border_mix = smoothstep(-bw - 0.7, -bw + 0.5, d);
            out_color = mix(out_color, in.border, border_mix * in.border.a);
        }
        out_color.a = out_color.a * aa;
    }

    if (out_color.a <= 0.001) {
        discard;
    }
    if (target_is_srgb > 0.5) {
        out_color = vec4f(srgb_decode(clamp(out_color.rgb, vec3f(0.0), vec3f(1.0))), out_color.a);
    }
    return out_color;
}
