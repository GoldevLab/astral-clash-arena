//! "Sky Island": the floating-island battlefield built from a Tripo-generated model that was
//! cleaned up, decimated and baked to vertex colors in Blender (`assets/stages/*.mstage`).
//! The same model drives the collision (`island_collision.json`), so the fighters stand on
//! exactly the rock the camera sees.

use glam::{Mat4, Quat, Vec3, Vec4};
use motor_core::{
    beveled_slab_mesh, crystal_mesh, cube_mesh, empty_mesh, mesh_instance, Emitter, Instance,
    Mesh, MeshBatch, Scene, SkyStyle, Sun, Vertex,
};

use crate::solid::SolidProfile;
use crate::stage::StageGeometry;

static ISLAND_MESH: &[u8] = include_bytes!("../../../assets/stages/island.mstage");
static ISLAND_GLOW_MESH: &[u8] = include_bytes!("../../../assets/stages/island_glow.mstage");
static ISLAND_LOD_MESH: &[u8] = include_bytes!("../../../assets/stages/island_lod.mstage");
static ISLAND_COLLISION: &str = include_str!("../../../assets/stages/island_collision.json");

/// Collision profile of the island deck, hull and tips.
pub fn solid_profile() -> SolidProfile {
    SolidProfile::from_json(ISLAND_COLLISION).expect("embedded island collision profile")
}

fn srgb_to_linear(byte: u8) -> f32 {
    let c = byte as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Parses a `.mstage` blob: `MSTG`, version, vertex count, index count, then per vertex
/// `pos f32x3, normal i8x4, sRGB color u8x4`, then `u32` indices.
pub fn parse_mstage(bytes: &[u8]) -> Result<Mesh, String> {
    const HEADER: usize = 16;
    const VERTEX: usize = 20;
    if bytes.len() < HEADER || &bytes[0..4] != b"MSTG" {
        return Err("not an MSTG file".into());
    }
    let word =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    if word(4) != 1 {
        return Err("unsupported MSTG version".into());
    }
    let vertex_count = word(8) as usize;
    let index_count = word(12) as usize;
    let need = HEADER + vertex_count * VERTEX + index_count * 4;
    if bytes.len() < need {
        return Err("truncated MSTG file".into());
    }
    let float =
        |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let mut vertices = Vec::with_capacity(vertex_count);
    for i in 0..vertex_count {
        let at = HEADER + i * VERTEX;
        let n = |k: usize| bytes[at + 12 + k] as i8 as f32 / 127.0;
        let normal = Vec3::new(n(0), n(1), n(2)).normalize_or_zero();
        vertices.push(Vertex {
            position: [float(at), float(at + 4), float(at + 8)],
            normal: normal.to_array(),
            uv: [0.0, 0.0],
            color: [
                srgb_to_linear(bytes[at + 16]),
                srgb_to_linear(bytes[at + 17]),
                srgb_to_linear(bytes[at + 18]),
                1.0,
            ],
        });
    }
    let base = HEADER + vertex_count * VERTEX;
    let indices: Vec<u32> = (0..index_count).map(|i| word(base + i * 4)).collect();
    if indices.iter().any(|&i| i as usize >= vertex_count) {
        return Err("MSTG index out of range".into());
    }
    Ok(Mesh { vertices, indices })
}

/// Smooth ellipsoid (unit sphere, scaled per instance) for clouds.
fn sphere_mesh(rings: u32, segments: u32) -> Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let theta = u * std::f32::consts::TAU;
            let n = Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin());
            vertices.push(Vertex {
                position: (n * 0.5).to_array(),
                normal: n.to_array(),
                uv: [u, v],
                color: [1.0; 4],
            });
        }
    }
    let stride = segments + 1;
    for r in 0..rings {
        for s in 0..segments {
            let a = r * stride + s;
            let b = a + stride;
            indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    Mesh { vertices, indices }
}

fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// Builds the island stage: the baked model, three floating platforms, distant islands,
/// a sea of clouds and a bright sky.
pub fn build_island_scene(geom: &StageGeometry) -> Scene {
    let island = parse_mstage(ISLAND_MESH).expect("embedded island mesh");
    let glow = parse_mstage(ISLAND_GLOW_MESH).expect("embedded island glow mesh");
    let lod = parse_mstage(ISLAND_LOD_MESH).expect("embedded island lod mesh");
    let slab = beveled_slab_mesh(0.06, 0.2);
    let crystal = crystal_mesh();
    let cube = cube_mesh();
    let cloud = sphere_mesh(10, 18);

    let mut slab_instances = Vec::new();
    let mut crystal_instances = Vec::new();
    let mut cube_instances = Vec::new();

    // --- Soft platforms: pale stone with a gold rim and a glowing underside. ---
    let stone = Vec4::new(0.46, 0.50, 0.56, 1.0);
    let gold = Vec4::new(0.95, 0.72, 0.28, 1.0);
    let glow_blue = Vec4::new(0.30, 0.80, 1.0, 3.2);
    for plat in &geom.platforms {
        let width = plat.max_x - plat.min_x;
        let cx = (plat.min_x + plat.max_x) * 0.5;
        slab_instances.push(mesh_instance(
            &slab,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width, 0.3, 2.4),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.15, 0.0),
            ),
            stone,
        ));
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width + 0.06, 0.06, 2.46),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.06, 0.0),
            ),
            gold,
        ));
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width - 0.5, 0.06, 2.0),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.33, 0.0),
            ),
            glow_blue,
        ));
        crystal_instances.push(mesh_instance(
            &crystal,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.5, 0.85, 0.5),
                Quat::from_rotation_y(cx),
                Vec3::new(cx, plat.y - 0.8, 0.0),
            ),
            glow_blue,
        ));
    }

    // --- Distant floating islands (low-poly copies of the same model). ---
    let mut lod_instances = Vec::new();
    let far = [
        // x, y, z, scale, yaw, tint
        (-27.0, -3.0, -42.0, 0.85, 0.35, 0.92),
        (31.0, 5.0, -52.0, 1.15, -0.5, 0.88),
        (-48.0, 13.0, -78.0, 1.5, 0.8, 0.8),
        (14.0, -16.0, -66.0, 1.0, -0.2, 0.82),
        (56.0, -6.0, -96.0, 1.9, 0.25, 0.74),
        (-12.0, 21.0, -104.0, 1.4, -0.6, 0.72),
        (-62.0, -14.0, -100.0, 1.7, 0.1, 0.72),
        (-34.0, 6.0, -60.0, 0.55, 0.9, 0.86),
        (44.0, 15.0, -84.0, 1.1, -0.9, 0.78),
        (2.0, 11.0, -125.0, 2.4, 0.4, 0.66),
        (74.0, 4.0, -128.0, 2.2, -0.3, 0.64),
        (-84.0, 4.0, -122.0, 2.0, 0.7, 0.64),
        (26.0, -9.0, -34.0, 0.45, 0.2, 0.94),
    ];
    for (x, y, z, scale, yaw, tint) in far {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::from_rotation_y(yaw),
            Vec3::new(x, y, z),
        );
        lod_instances.push(mesh_instance(
            &lod,
            model,
            Vec4::new(tint * 0.96, tint, tint * 1.08, 1.0),
        ));
    }

    // --- Layered cloud banks: multi-lobe volumes with shaded undersides. ---
    let mut cloud_instances = Vec::new();
    let push_cloud = |out: &mut Vec<Instance>,
                      mesh: &Mesh,
                      pos: Vec3,
                      scale: Vec3,
                      yaw: f32,
                      tint: Vec3,
                      emissive: f32| {
        out.push(mesh_instance(
            mesh,
            Mat4::from_scale_rotation_translation(scale, Quat::from_rotation_y(yaw), pos),
            Vec4::new(tint.x, tint.y, tint.z, 1.0 + emissive),
        ));
    };
    // Deep sea of soft cumulus under / behind the deck.
    for bank in 0..58_u32 {
        let h = |k: u32| hash01(bank.wrapping_mul(131).wrapping_add(k));
        let cx = (h(1) - 0.5) * 165.0;
        let cz = -18.0 - h(2) * 105.0;
        let cy = -14.5 - h(3) * 14.0 + cz * 0.035;
        let puffs = 4 + (h(4) * 4.0) as u32;
        let bank_cool = 0.78 + h(5) * 0.14;
        for p in 0..puffs {
            let k = 10 + p * 9;
            let w = 11.0 + h(k) * 22.0;
            let thick = 2.4 + h(k + 1) * 5.2;
            let shade = 0.82 + h(k + 2) * 0.16;
            // Lower lobes are cooler / dimmer so banks read as volumes, not white blobs.
            let underside = p == 0;
            let tint = if underside {
                Vec3::new(0.62 * bank_cool, 0.70 * bank_cool, 0.84)
            } else {
                Vec3::new(0.88 * shade, 0.93 * shade, 1.0)
            };
            push_cloud(
                &mut cloud_instances,
                &cloud,
                Vec3::new(
                    cx + (h(k + 3) - 0.5) * w * 0.85,
                    cy + if underside {
                        -thick * 0.35
                    } else {
                        (h(k + 4) - 0.25) * thick * 0.55
                    },
                    cz + (h(k + 5) - 0.5) * w * 0.45,
                ),
                Vec3::new(
                    w * (0.75 + h(k + 6) * 0.45),
                    thick * if underside { 0.7 } else { 1.0 },
                    w * (0.45 + h(k + 7) * 0.35),
                ),
                h(k + 8) * 3.1,
                tint,
                if underside { 0.02 } else { 0.12 + h(k + 9) * 0.1 },
            );
        }
    }
    // Mid-altitude ribbons between deck and skybox.
    for bank in 0..18_u32 {
        let h = |k: u32| hash01(9000u32.wrapping_add(bank.wrapping_mul(97)).wrapping_add(k));
        let cx = (h(1) - 0.5) * 140.0;
        let cz = -40.0 - h(2) * 90.0;
        let cy = 6.0 + h(3) * 14.0;
        let w = 16.0 + h(4) * 26.0;
        for lobe in 0..3_u32 {
            let k = 20 + lobe * 5;
            push_cloud(
                &mut cloud_instances,
                &cloud,
                Vec3::new(
                    cx + (h(k) - 0.5) * w * 0.7,
                    cy + (h(k + 1) - 0.5) * 2.2,
                    cz + (h(k + 2) - 0.5) * w * 0.35,
                ),
                Vec3::new(w * (0.55 + h(k + 3) * 0.35), 2.0 + h(k + 4) * 2.8, w * 0.4),
                h(k) * 2.4,
                Vec3::new(0.94, 0.97, 1.0),
                0.18,
            );
        }
    }
    // High thin pancakes catching sun (cirrus-like plates).
    for (x, y, z, w, yaw) in [
        (-42.0, 22.0, -78.0, 34.0, 0.4),
        (18.0, 28.0, -98.0, 40.0, -0.7),
        (56.0, 14.0, -70.0, 26.0, 1.1),
        (-12.0, 34.0, -118.0, 48.0, 0.2),
        (38.0, 26.0, -140.0, 36.0, -0.35),
        (-68.0, 18.0, -108.0, 30.0, 0.85),
    ] {
        push_cloud(
            &mut cloud_instances,
            &cloud,
            Vec3::new(x, y, z),
            Vec3::new(w, w * 0.11, w * 0.42),
            yaw,
            Vec3::new(1.0, 0.99, 0.97),
            0.22,
        );
        // Soft shadow plate underneath for thickness.
        push_cloud(
            &mut cloud_instances,
            &cloud,
            Vec3::new(x, y - w * 0.04, z + 2.0),
            Vec3::new(w * 0.85, w * 0.07, w * 0.36),
            yaw + 0.3,
            Vec3::new(0.72, 0.78, 0.9),
            0.04,
        );
    }

    let island_instance = mesh_instance(&island, Mat4::IDENTITY, Vec4::new(1.0, 1.0, 1.0, 1.0));
    let glow_instance = mesh_instance(&glow, Mat4::IDENTITY, Vec4::new(1.1, 1.2, 1.5, 1.7));

    let mut emitters = vec![
        // Pollen and light motes drifting over the deck.
        Emitter::motes(
            Vec3::new(0.0, 1.6, -1.0),
            8.5,
            Vec3::new(1.0, 0.96, 0.78),
            70,
        ),
        // Crystal sparkle around the glowing formation at the back of the deck.
        Emitter::motes(
            Vec3::new(4.8, 1.8, -3.6),
            3.2,
            Vec3::new(0.35, 0.85, 1.0),
            40,
        ),
        // Mist rising from under the island.
        Emitter::motes(
            Vec3::new(0.0, -6.0, -2.0),
            9.0,
            Vec3::new(0.85, 0.93, 1.0),
            40,
        ),
    ];
    // Waterfalls spilling off the rim of the deck into the cloud sea.
    emitters.push(waterfall(Vec3::new(-7.6, -0.2, 2.4), 0.25, 80));
    emitters.push(waterfall(Vec3::new(4.9, -0.4, 3.3), 0.3, 90));
    emitters.push(waterfall(Vec3::new(8.1, -0.3, -0.9), 0.2, 60));

    Scene {
        cube,
        ground: empty_mesh(),
        instances: cube_instances,
        batches: vec![
            MeshBatch {
                mesh: island,
                instances: vec![island_instance],
            },
            MeshBatch {
                mesh: glow,
                instances: vec![glow_instance],
            },
            MeshBatch {
                mesh: lod,
                instances: lod_instances,
            },
            MeshBatch {
                mesh: cloud,
                instances: cloud_instances,
            },
            MeshBatch {
                mesh: slab,
                instances: slab_instances,
            },
            MeshBatch {
                mesh: crystal,
                instances: crystal_instances,
            },
        ],
        sun: Sun {
            direction: Vec3::new(-0.28, 0.78, 0.56).normalize(),
            color: Vec3::new(1.0, 0.94, 0.82),
            intensity: 3.55,
        },
        sky: SkyStyle {
            // Warm horizon rim into a deeper overhead blue for clearer cloud silhouette.
            horizon: Vec3::new(0.62, 0.78, 0.98),
            zenith: Vec3::new(0.06, 0.28, 0.78),
            abyss: Vec3::new(0.28, 0.48, 0.82),
            sun_glow: 1.05,
            floor_fog: false,
        },
        emitters,
        shadow_bounds: Some(Vec4::new(0.0, -2.0, -2.0, 13.5)),
    }
}

/// A falling sheet of water: streaks of pale light that fall off a rim and fade into the mist.
fn waterfall(origin: Vec3, radius: f32, count: u32) -> Emitter {
    Emitter {
        origin,
        radius,
        velocity: Vec3::new(0.0, -1.2, 0.0),
        speed_jitter: 0.35,
        force: Vec3::new(0.0, -7.5, 0.0),
        drag: 0.08,
        life: 1.6,
        size_start: 0.11,
        size_end: 0.2,
        stretch: 0.6,
        turbulence: 0.12,
        emissive: 2.2,
        opacity: 0.9,
        breakup: 0.35,
        bounce: 0.0,
        color_start: Vec3::new(0.82, 0.94, 1.0),
        color_end: Vec3::new(0.55, 0.78, 1.0),
        count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_meshes_parse() {
        for (name, bytes) in [
            ("island", ISLAND_MESH),
            ("glow", ISLAND_GLOW_MESH),
            ("lod", ISLAND_LOD_MESH),
        ] {
            let mesh = parse_mstage(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!mesh.indices.is_empty(), "{name} has triangles");
            assert_eq!(mesh.indices.len() % 3, 0);
        }
    }

    #[test]
    fn collision_profile_matches_the_model_footprint() {
        let solid = solid_profile();
        assert!(solid.min_x() < -8.0 && solid.max_x() > 8.0);
        // The deck is flat enough to stand on at the middle of the fight.
        let top = solid.top_at(0.0).unwrap();
        assert!(
            top.abs() < 0.3,
            "deck at x=0 should sit near y=0, got {top}"
        );
        // The hull hangs well below the deck.
        assert!(solid.bottom_at(0.0).unwrap() < -4.0);
    }

    #[test]
    fn bad_mstage_is_rejected() {
        assert!(parse_mstage(b"nope").is_err());
        assert!(parse_mstage(&ISLAND_MESH[..32]).is_err());
    }
}
