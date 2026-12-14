use glam::{Mat4, Quat, Vec3, Vec4};

use crate::vfx::Emitter;

/// Tightly packed vertex. This layout is for the vertex buffer only, not a storage struct.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// Linear RGBA multiplied into the instance color. White leaves the instance color alone;
    /// baked meshes (stages) store their painted albedo here.
    pub color: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// One drawable. `sphere` is `(center.xyz, radius)` in world space, used by the GPU cull.
/// `color.w <= 1.0` is non-emissive albedo; `color.w > 1.0` adds emissive glow `(color.w - 1.0)`.
#[derive(Clone, Debug)]
pub struct Instance {
    pub model: Mat4,
    pub color: Vec4,
    pub sphere: Vec4,
}

/// An arbitrary static mesh drawn for one or more instances alongside the scene's cubes.
#[derive(Clone, Debug)]
pub struct MeshBatch {
    pub mesh: Mesh,
    pub instances: Vec<Instance>,
}

/// Sky gradient and horizon look.
#[derive(Clone, Copy, Debug)]
pub struct SkyStyle {
    pub horizon: Vec3,
    pub zenith: Vec3,
    pub abyss: Vec3,
    pub sun_glow: f32,
    /// When true, directions below the horizon blend smoothly into `horizon * 0.8` (ground fog).
    /// When false, directions below the horizon blend into `abyss` (for floating sky arenas).
    pub floor_fog: bool,
    /// Distance where scene fog begins, in world units. 0 keeps the historical curve
    /// (start at 40, a very light density) so existing stages stay as they are.
    pub fog_start: f32,
}

impl Default for SkyStyle {
    fn default() -> Self {
        Self {
            horizon: Vec3::new(0.95, 0.60, 0.38),
            zenith: Vec3::new(0.14, 0.27, 0.56),
            abyss: Vec3::new(0.03, 0.035, 0.07),
            sun_glow: 1.0,
            floor_fog: true,
            fog_start: 0.0,
        }
    }
}

/// Directional light. `direction` points from the ground toward the sun.
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
}

/// What the renderer needs from the camera and the clock for one frame.
#[derive(Clone, Copy, Debug)]
pub struct FrameView {
    pub view: Mat4,
    pub proj: Mat4,
    pub eye: Vec3,
    /// Simulation seconds. Also seeds the particle randomness for this frame.
    pub time: f32,
    /// Seconds the particle simulation advances this frame. 0 redraws without moving them.
    pub dt: f32,
}

/// Local fill light for braziers / crystals. Intensity 0 disables the slot.
#[derive(Clone, Copy, Debug, Default)]
pub struct FillLight {
    pub position: Vec3,
    pub color: Vec3,
    pub intensity: f32,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub cube: Mesh,
    pub ground: Mesh,
    pub instances: Vec<Instance>,
    pub batches: Vec<MeshBatch>,
    pub sun: Sun,
    pub sky: SkyStyle,
    pub emitters: Vec<Emitter>,
    /// Sphere `(center.xyz, radius)` the shadow map should cover. `None` covers every
    /// instance; stages with far scenery set it so the shadow stays sharp around the fight.
    pub shadow_bounds: Option<Vec4>,
    /// Up to two local lights uploaded into the frame uniform.
    pub fill_lights: [FillLight; 2],
}

impl Scene {
    /// Sphere `(center.xyz, radius)` that contains every instance sphere.
    pub fn bounds(&self) -> Vec4 {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let mut any = false;
        for instance in self
            .instances
            .iter()
            .chain(self.batches.iter().flat_map(|b| b.instances.iter()))
        {
            any = true;
            let center = instance.sphere.truncate();
            min = min.min(center - instance.sphere.w);
            max = max.max(center + instance.sphere.w);
        }
        if !any {
            return Vec4::new(0.0, 0.0, 0.0, 1.0);
        }
        let center = (min + max) * 0.5;
        let radius = self
            .instances
            .iter()
            .chain(self.batches.iter().flat_map(|b| b.instances.iter()))
            .map(|i| i.sphere.truncate().distance(center) + i.sphere.w)
            .fold(0.0, f32::max);
        center.extend(radius)
    }
}

/// Builds an [`Instance`] for `mesh` at `model` with a tight world bounding sphere.
pub fn mesh_instance(mesh: &Mesh, model: Mat4, color: Vec4) -> Instance {
    if mesh.vertices.is_empty() {
        let center = model.w_axis.truncate();
        return Instance {
            model,
            color,
            sphere: center.extend(0.5),
        };
    }
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for v in &mesh.vertices {
        let p = model.transform_point3(Vec3::from_array(v.position));
        min = min.min(p);
        max = max.max(p);
    }
    let center = (min + max) * 0.5;
    let mut radius = 0.0_f32;
    for v in &mesh.vertices {
        let p = model.transform_point3(Vec3::from_array(v.position));
        radius = radius.max(p.distance(center));
    }
    Instance {
        model,
        color,
        sphere: center.extend(radius.max(0.01)),
    }
}

/// A flat floor and a sun, with no buildings. Useful for minimal tests and previews.
pub fn flat_stage() -> Scene {
    Scene {
        cube: cube_mesh(),
        ground: ground_mesh(40.0),
        instances: Vec::new(),
        batches: Vec::new(),
        sun: Sun {
            direction: Vec3::new(0.25, 0.82, 0.45).normalize(),
            color: Vec3::new(1.0, 0.93, 0.82),
            intensity: 3.0,
        },
        sky: SkyStyle::default(),
        emitters: Vec::new(),
        shadow_bounds: None,
        fill_lights: [FillLight::default(); 2],
    }
}

pub fn empty_mesh() -> Mesh {
    Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    }
}

pub fn cube_mesh() -> Mesh {
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(24),
        indices: Vec::with_capacity(36),
    };
    for normal in [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ] {
        push_face(&mut mesh, normal);
    }
    mesh
}

/// Polygonal prism/frustum centered at the origin (`y in [-0.5, 0.5]`, bottom radius `0.5`,
/// top radius `0.5 * top_scale`) with crisp flat-shaded facets and end caps.
pub fn prism_mesh(sides: u32, top_scale: f32) -> Mesh {
    let sides = sides.max(3);
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(sides as usize * 10),
        indices: Vec::with_capacity(sides as usize * 12),
    };
    let r_bot = 0.5_f32;
    let r_top = 0.5_f32 * top_scale.max(0.01);
    for i in 0..sides {
        let a0 = (i as f32 / sides as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / sides as f32) * std::f32::consts::TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let b0 = Vec3::new(c0 * r_bot, -0.5, s0 * r_bot);
        let b1 = Vec3::new(c1 * r_bot, -0.5, s1 * r_bot);
        let t1 = Vec3::new(c1 * r_top, 0.5, s1 * r_top);
        let t0 = Vec3::new(c0 * r_top, 0.5, s0 * r_top);
        push_quad(&mut mesh, b1, b0, t0, t1);
        push_tri(&mut mesh, Vec3::new(0.0, 0.5, 0.0), t1, t0);
        push_tri(&mut mesh, Vec3::new(0.0, -0.5, 0.0), b0, b1);
    }
    mesh
}

/// Box `[-0.5, 0.5]^3` with beveled top/bottom slopes so slabs catch key & rim light.
pub fn beveled_slab_mesh(inset: f32, bevel_h: f32) -> Mesh {
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(96),
        indices: Vec::with_capacity(144),
    };
    let inset = inset.clamp(0.02, 0.3);
    let bh = bevel_h.clamp(0.02, 0.35);
    let o = 0.5_f32;
    let i = 0.5 - inset;
    let yt = 0.5;
    let ytu = 0.5 - bh;
    let ybd = -0.5 + bh;
    let yb = -0.5;

    let ring = |r: f32, y: f32| {
        [
            Vec3::new(-r, y, r),
            Vec3::new(r, y, r),
            Vec3::new(r, y, -r),
            Vec3::new(-r, y, -r),
        ]
    };
    let top = ring(i, yt);
    let upper = ring(o, ytu);
    let lower = ring(o, ybd);
    let bot = ring(i, yb);

    push_quad(&mut mesh, top[0], top[1], top[2], top[3]);
    push_quad(&mut mesh, bot[3], bot[2], bot[1], bot[0]);
    for k in 0..4 {
        let n = (k + 1) % 4;
        push_quad(&mut mesh, upper[k], upper[n], top[n], top[k]);
        push_quad(&mut mesh, lower[k], lower[n], upper[n], upper[k]);
        push_quad(&mut mesh, bot[k], bot[n], lower[n], lower[k]);
    }
    mesh
}

/// Faceted diamond crystal centered at origin (`y in [-0.5, 0.5]`, waist radius `0.5`).
pub fn crystal_mesh() -> Mesh {
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(48),
        indices: Vec::with_capacity(48),
    };
    let sides = 6_u32;
    let top = Vec3::new(0.0, 0.5, 0.0);
    let bot = Vec3::new(0.0, -0.5, 0.0);
    for i in 0..sides {
        let a0 = (i as f32 / sides as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / sides as f32) * std::f32::consts::TAU;
        let p0 = Vec3::new(a0.cos() * 0.5, 0.0, a0.sin() * 0.5);
        let p1 = Vec3::new(a1.cos() * 0.5, 0.0, a1.sin() * 0.5);
        push_tri(&mut mesh, p1, p0, top);
        push_tri(&mut mesh, p0, p1, bot);
    }
    mesh
}

fn push_tri(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3) {
    let normal = (b - a).cross(c - a).normalize_or_zero();
    let base = mesh.vertices.len() as u32;
    for (p, uv) in [(a, [0.0, 0.0]), (b, [1.0, 0.0]), (c, [0.5, 1.0])] {
        mesh.vertices.push(Vertex {
            position: p.to_array(),
            normal: normal.to_array(),
            uv,
            color: [1.0; 4],
        });
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

fn push_quad(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
    let normal = (b - a).cross(c - a).normalize_or_zero();
    let base = mesh.vertices.len() as u32;
    for (p, uv) in [
        (a, [0.0, 0.0]),
        (b, [1.0, 0.0]),
        (c, [1.0, 1.0]),
        (d, [0.0, 1.0]),
    ] {
        mesh.vertices.push(Vertex {
            position: p.to_array(),
            normal: normal.to_array(),
            uv,
            color: [1.0; 4],
        });
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn push_face(mesh: &mut Mesh, normal: Vec3) {
    let up = if normal.y.abs() > 0.9 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let forward = -normal;
    let right = forward.cross(up).normalize();
    let bitangent = right.cross(forward).normalize();
    let center = normal * 0.5;
    let h = 0.5;
    let corners = [
        center - right * h - bitangent * h,
        center + right * h - bitangent * h,
        center + right * h + bitangent * h,
        center - right * h + bitangent * h,
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let base = mesh.vertices.len() as u32;
    for (corner, uv) in corners.into_iter().zip(uvs) {
        mesh.vertices.push(Vertex {
            position: corner.to_array(),
            normal: normal.to_array(),
            uv,
            color: [1.0; 4],
        });
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn ground_mesh(extent: f32) -> Mesh {
    let corner = |x: f32, z: f32, uv: [f32; 2]| Vertex {
        position: [x, 0.0, z],
        normal: [0.0, 1.0, 0.0],
        uv,
        color: [1.0; 4],
    };
    Mesh {
        vertices: vec![
            corner(-extent, -extent, [0.0, 0.0]),
            corner(extent, -extent, [1.0, 0.0]),
            corner(extent, extent, [1.0, 1.0]),
            corner(-extent, extent, [0.0, 1.0]),
        ],
        // Counter-clockwise seen from above.
        indices: vec![0, 2, 1, 0, 3, 2],
    }
}

fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// A downtown block: avenues every 7 cells, taller masses near the origin, low sun.
pub fn demo_city() -> Scene {
    const AXIS: i32 = 48;
    const SPACING: f32 = 1.55;
    let mut instances = Vec::new();
    for z in 0..AXIS {
        for x in 0..AXIS {
            if x % 7 == 0 || z % 7 == 0 {
                continue;
            }
            let id = (z as u32) * AXIS as u32 + x as u32;
            let h01 = hash01(id);
            let w01 = hash01(id.wrapping_add(97));
            let nx = x as f32 / AXIS as f32 - 0.5;
            let nz = z as f32 / AXIS as f32 - 0.5;
            let downtown = (1.0 - (nx.abs() + nz.abs()) * 1.6).clamp(0.0, 1.0);
            let height = 0.45 + h01 * h01 * (1.8 + downtown * 16.0);
            let width = 0.72 + w01 * 0.38;
            let px = (x - AXIS / 2) as f32 * SPACING;
            let pz = (z - AXIS / 2) as f32 * SPACING;
            let scale = Vec3::new(width, height, width);
            let model = Mat4::from_scale_rotation_translation(
                scale,
                Quat::IDENTITY,
                Vec3::new(px, height * 0.5, pz),
            );
            // Linear albedo: brick and sandstone at the edges, glass and steel downtown.
            let tone = 0.5 + w01 * 0.5;
            let warm = Vec3::new(0.60, 0.40, 0.28);
            let cool = Vec3::new(0.34, 0.42, 0.54);
            instances.push(Instance {
                model,
                color: (warm.lerp(cool, downtown) * tone).extend(1.0),
                sphere: Vec4::new(px, height * 0.5, pz, 0.5 * scale.length()),
            });
        }
    }
    let emitters = demo_emitters(&instances);
    Scene {
        cube: cube_mesh(),
        // Wide enough to reach the fogged-out distance in every direction.
        ground: ground_mesh(700.0),
        instances,
        batches: Vec::new(),
        sun: Sun {
            direction: Vec3::new(0.62, 0.46, 0.38).normalize(),
            color: Vec3::new(1.0, 0.82, 0.62),
            intensity: 3.0,
        },
        sky: SkyStyle::default(),
        emitters,
        shadow_bounds: None,
        fill_lights: [FillLight::default(); 2],
    }
}

/// Rooftop fires with smoke and embers, warning lamps on the tallest towers,
/// and two spark fountains at street level.
fn demo_emitters(instances: &[Instance]) -> Vec<Emitter> {
    // Every building is a unit cube scaled by (width, height, width) standing on y = 0.
    let roof = |i: &Instance| Vec3::new(i.sphere.x, i.sphere.y * 2.0, i.sphere.z);
    let width = |i: &Instance| i.model.x_axis.x;

    // Mid-rise roofs on the +x +z side, where the default camera looks from.
    let burning: Vec<&Instance> = instances
        .iter()
        .filter(|i| {
            let top = roof(i);
            (3.5..8.0).contains(&top.y) && top.x > 2.0 && top.z > 2.0
        })
        .collect();
    let mut emitters = Vec::new();
    const FIRES: usize = 5;
    for k in 0..FIRES.min(burning.len()) {
        let building = burning[(k * burning.len()) / FIRES];
        let top = roof(building);
        let radius = width(building) * 0.32;
        emitters.push(Emitter::fire(top, radius));
        emitters.push(Emitter::embers(top, radius));
        emitters.push(Emitter::smoke(top + Vec3::Y * 0.9, radius));
    }

    let mut by_height: Vec<&Instance> = instances.iter().collect();
    by_height.sort_by(|a, b| b.sphere.y.total_cmp(&a.sphere.y));
    for tower in by_height.iter().take(4) {
        emitters.push(Emitter::beacon(roof(tower) + Vec3::Y * 0.4));
    }

    // Avenue crossings (cells 28 and 35 of the grid are streets).
    emitters.push(Emitter::sparks(Vec3::new(6.2, 0.05, 17.05)));
    emitters.push(Emitter::sparks(Vec3::new(17.05, 0.05, 6.2)));
    emitters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_triangles_face_outward() {
        let mesh = cube_mesh();
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.vertices.len(), 24);
        for tri in mesh.indices.chunks(3) {
            let p0 = Vec3::from(mesh.vertices[tri[0] as usize].position);
            let p1 = Vec3::from(mesh.vertices[tri[1] as usize].position);
            let p2 = Vec3::from(mesh.vertices[tri[2] as usize].position);
            let normal = (p1 - p0).cross(p2 - p0);
            let center = (p0 + p1 + p2) / 3.0;
            assert!(
                normal.dot(center) > 0.0,
                "triangle faces inward: {center:?}"
            );
        }
    }

    #[test]
    fn custom_meshes_face_outward() {
        for mesh in [
            prism_mesh(8, 0.7),
            beveled_slab_mesh(0.1, 0.15),
            crystal_mesh(),
        ] {
            assert!(!mesh.indices.is_empty());
            for tri in mesh.indices.chunks(3) {
                let p0 = Vec3::from(mesh.vertices[tri[0] as usize].position);
                let p1 = Vec3::from(mesh.vertices[tri[1] as usize].position);
                let p2 = Vec3::from(mesh.vertices[tri[2] as usize].position);
                let normal = (p1 - p0).cross(p2 - p0);
                let center = (p0 + p1 + p2) / 3.0;
                assert!(
                    normal.dot(center) > 0.0,
                    "custom mesh triangle faces inward: {center:?}"
                );
            }
        }
    }

    #[test]
    fn ground_triangles_face_up() {
        let mesh = ground_mesh(10.0);
        for tri in mesh.indices.chunks(3) {
            let p0 = Vec3::from(mesh.vertices[tri[0] as usize].position);
            let p1 = Vec3::from(mesh.vertices[tri[1] as usize].position);
            let p2 = Vec3::from(mesh.vertices[tri[2] as usize].position);
            let normal = (p1 - p0).cross(p2 - p0).normalize();
            assert!(normal.dot(Vec3::Y) > 0.99, "triangle faces down");
        }
    }

    #[test]
    fn city_spheres_contain_their_boxes_and_fit_the_scene_bounds() {
        let scene = demo_city();
        assert!(scene.instances.len() > 1000);
        let bounds = scene.bounds();
        for instance in &scene.instances {
            let center = instance.sphere.truncate();
            for corner in [
                Vec3::splat(0.5),
                Vec3::new(-0.5, 0.5, -0.5),
                Vec3::splat(-0.5),
            ] {
                let world = instance.model.transform_point3(corner);
                assert!(world.distance(center) <= instance.sphere.w + 1.0e-4);
            }
            assert!(center.distance(bounds.truncate()) + instance.sphere.w <= bounds.w + 1.0e-3);
        }
    }
}
