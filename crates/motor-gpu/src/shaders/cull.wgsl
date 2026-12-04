// Frustum cull on the GPU. One thread per instance. Survivors are appended to two lists:
// what the camera sees, and what can cast a shadow. Each list has its own indirect draw.

struct Instance {
    model: mat4x4<f32>,
    color: vec4<f32>,
    sphere: vec4<f32>,
}

// Same bytes as wgpu's DrawIndexedIndirectArgs. Only instance_count is written here.
struct DrawIndexed {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

@group(0) @binding(0) var<storage, read> src: array<Instance>;
@group(0) @binding(1) var<storage, read_write> view_out: array<Instance>;
@group(0) @binding(2) var<storage, read_write> light_out: array<Instance>;
@group(0) @binding(3) var<storage, read_write> draws: array<DrawIndexed, 2>;
@group(0) @binding(4) var<uniform> frame: Frame;

fn outside(plane: vec4f, sphere: vec4f) -> bool {
    return dot(plane.xyz, sphere.xyz) + plane.w < -sphere.w;
}

@compute @workgroup_size(64)
fn cull(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= arrayLength(&src)) {
        return;
    }
    let inst = src[id.x];
    var in_view = true;
    var in_light = true;
    for (var i = 0u; i < 6u; i = i + 1u) {
        if (outside(frame.planes[i], inst.sphere)) {
            in_view = false;
        }
        if (outside(frame.light_planes[i], inst.sphere)) {
            in_light = false;
        }
    }
    if (in_view) {
        let slot = atomicAdd(&draws[0].instance_count, 1u);
        view_out[slot] = inst;
    }
    if (in_light) {
        let slot = atomicAdd(&draws[1].instance_count, 1u);
        light_out[slot] = inst;
    }
}
