// Bindings every lit shader shares, and the sun's shadow lookup.
// Comes after frame.wgsl.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var shadow_tex: texture_depth_2d;
@group(1) @binding(1) var shadow_samp: sampler_comparison;

// 1 = lit, 0 = in shadow. Points outside the shadow box count as lit.
fn shadow_factor(world: vec3f, normal: vec3f) -> f32 {
    let shifted = world + normal * frame.shadow.y;
    let clip = frame.light_view_proj * vec4f(shifted, 1.0);
    let ndc = clip.xyz / clip.w;
    if (abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    // NDC y is up. Texture v is down.
    let uv = vec2f(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let reference = ndc.z - frame.shadow.z;
    var lit = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let offset = vec2f(f32(x), f32(y)) * frame.shadow.x;
            lit = lit + textureSampleCompareLevel(shadow_tex, shadow_samp, uv + offset, reference);
        }
    }
    return lit / 9.0;
}
