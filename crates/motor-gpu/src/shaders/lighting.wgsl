// Bindings every lit shader shares, and the sun's shadow lookup.
// Comes after frame.wgsl.

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var shadow_tex: texture_depth_2d;
@group(1) @binding(1) var shadow_samp: sampler_comparison;

// 1 = lit, 0 = in shadow. Points outside the shadow box count as lit.
// 5x5 PCF with a slight Vogel spiral for softer contact.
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
    let texel = frame.shadow.x;
    for (var y = -2; y <= 2; y = y + 1) {
        for (var x = -2; x <= 2; x = x + 1) {
            let wobble = vec2f(f32(x), f32(y)) * 0.35;
            let offset = (vec2f(f32(x), f32(y)) + wobble * 0.15) * texel;
            lit = lit + textureSampleCompareLevel(shadow_tex, shadow_samp, uv + offset, reference);
        }
    }
    return lit / 25.0;
}

// Two local fill lights (braziers / crystals). Intensity 0 disables a slot.
fn point_fill(world: vec3f, normal: vec3f) -> vec3f {
    var rgb = vec3f(0.0);
    let n = normalize(normal);
    let lights = array<vec4f, 2>(frame.point0, frame.point1);
    let colors = array<vec4f, 2>(frame.point0_color, frame.point1_color);
    for (var i = 0; i < 2; i = i + 1) {
        let L = lights[i];
        if (L.w <= 1.0e-4) {
            continue;
        }
        let to_light = L.xyz - world;
        let dist2 = max(dot(to_light, to_light), 1.0e-3);
        let inv_dist = inverseSqrt(dist2);
        let dir = to_light * inv_dist;
        let ndotl = max(dot(n, dir), 0.0);
        // Soft inverse-square with a gentle falloff radius baked into intensity.
        let atten = L.w / (1.0 + dist2 * 0.085);
        rgb = rgb + colors[i].rgb * (ndotl * atten);
    }
    return rgb;
}
