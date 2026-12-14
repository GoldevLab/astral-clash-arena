//! "Sky Island": the floating-island battlefield built from a Tripo-generated model that was
//! cleaned up, decimated and baked to vertex colors in Blender (`assets/stages/*.mstage`).
//! The same model drives the collision (`island_collision.json`), so the fighters stand on
//! exactly the rock the camera sees.

use std::collections::{HashMap, HashSet};

use glam::{Mat4, Quat, Vec3, Vec4};
use motor_core::{
    beveled_slab_mesh, crystal_mesh, cube_mesh, empty_mesh, mesh_instance, Emitter, FillLight,
    Mesh, MeshBatch, Scene, SkyStyle, Sun, Vertex,
};

use crate::solid::SolidProfile;
use crate::stage::StageGeometry;

static ISLAND_MESH: &[u8] = include_bytes!("../../../assets/stages/island.mstage");
static ISLAND_GLOW_MESH: &[u8] = include_bytes!("../../../assets/stages/island_glow.mstage");
static ISLAND_COLLISION: &str = include_str!("../../../assets/stages/island_collision.json");

/// Close hairline cracks left by the bake. Large silhouette openings stay open.
const PLAY_CRACK_PERIMETER: f32 = 1.6;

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

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

#[cfg(test)]
fn boundary_edge_count(mesh: &Mesh) -> usize {
    let mut counts: HashMap<(u32, u32), u32> = HashMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        for i in 0..3 {
            *counts
                .entry(edge_key(tri[i], tri[(i + 1) % 3]))
                .or_insert(0) += 1;
        }
    }
    counts.values().filter(|&&n| n == 1).count()
}

/// Fan-fill boundary loops whose perimeter is at most `max_perimeter`.
fn seal_cracks(mesh: &mut Mesh, max_perimeter: f32) {
    let mut counts: HashMap<(u32, u32), u32> = HashMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        for i in 0..3 {
            *counts
                .entry(edge_key(tri[i], tri[(i + 1) % 3]))
                .or_insert(0) += 1;
        }
    }

    let mut outgoing: HashMap<u32, Vec<u32>> = HashMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        for i in 0..3 {
            let a = tri[i];
            let b = tri[(i + 1) % 3];
            if counts.get(&edge_key(a, b)) == Some(&1) {
                outgoing.entry(a).or_default().push(b);
            }
        }
    }

    let starts: Vec<(u32, u32)> = outgoing
        .iter()
        .flat_map(|(&a, ends)| ends.iter().map(move |&b| (a, b)))
        .collect();
    let mut used: HashSet<(u32, u32)> = HashSet::new();
    let walk_limit = mesh.indices.len().max(3);
    let mut loops = Vec::new();
    for (start, next) in starts {
        if !used.insert((start, next)) {
            continue;
        }
        let mut loop_ids = vec![start];
        let mut cur = next;
        let mut closed = false;
        for _ in 0..walk_limit {
            if cur == start {
                closed = true;
                break;
            }
            loop_ids.push(cur);
            let Some(cands) = outgoing.get(&cur) else {
                break;
            };
            let Some(&nxt) = cands.iter().find(|n| !used.contains(&(cur, **n))) else {
                break;
            };
            used.insert((cur, nxt));
            cur = nxt;
        }
        if closed && loop_ids.len() >= 3 {
            loops.push(loop_ids);
        }
    }

    for loop_ids in loops {
        let mut perimeter = 0.0;
        for i in 0..loop_ids.len() {
            let a = Vec3::from_array(mesh.vertices[loop_ids[i] as usize].position);
            let b = Vec3::from_array(
                mesh.vertices[loop_ids[(i + 1) % loop_ids.len()] as usize].position,
            );
            perimeter += a.distance(b);
        }
        if perimeter > max_perimeter {
            continue;
        }

        let mut center = Vec3::ZERO;
        let mut normal = Vec3::ZERO;
        let mut color = [0.0; 4];
        for &id in &loop_ids {
            let v = mesh.vertices[id as usize];
            center += Vec3::from_array(v.position);
            normal += Vec3::from_array(v.normal);
            for (dst, src) in color.iter_mut().zip(v.color) {
                *dst += src;
            }
        }
        let n = loop_ids.len() as f32;
        center /= n;
        normal = normal.normalize_or_zero();
        for c in &mut color {
            *c /= n;
        }
        let center_id = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            position: center.to_array(),
            normal: normal.to_array(),
            uv: [0.0, 0.0],
            color,
        });
        // Boundary walks follow the existing face, so the fill uses the opposite edge.
        for i in 0..loop_ids.len() {
            let a = loop_ids[i];
            let b = loop_ids[(i + 1) % loop_ids.len()];
            mesh.indices.extend_from_slice(&[b, a, center_id]);
        }
    }
}

/// Builds the island stage: the baked model, three floating platforms, distant islands,
/// and a procedural atmospheric sky (no mesh cloud ovals).
pub fn build_island_scene(geom: &StageGeometry) -> Scene {
    let mut island = parse_mstage(ISLAND_MESH).expect("embedded island mesh");
    seal_cracks(&mut island, PLAY_CRACK_PERIMETER);
    let glow = parse_mstage(ISLAND_GLOW_MESH).expect("embedded island glow mesh");
    let slab = beveled_slab_mesh(0.06, 0.2);
    let crystal = crystal_mesh();
    let cube = cube_mesh();

    let mut slab_instances = Vec::new();
    let mut crystal_instances = Vec::new();
    let mut cube_instances = Vec::new();

    // --- Soft platforms: rock/moss matching the island bake (no blown-out white slabs). ---
    let rock = Vec4::new(0.34, 0.36, 0.40, 0.55); // matte gloss via vertex alpha
    let moss = Vec4::new(0.28, 0.42, 0.26, 0.45);
    let rim = Vec4::new(0.72, 0.62, 0.38, 0.72);
    let underglow = Vec4::new(0.22, 0.62, 0.85, 2.6);
    for plat in &geom.platforms {
        let width = plat.max_x - plat.min_x;
        let cx = (plat.min_x + plat.max_x) * 0.5;
        // Layered rock deck with a mossy top strip so they sit in the same palette as the mesh.
        slab_instances.push(mesh_instance(
            &slab,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width, 0.34, 2.35),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.17, 0.0),
            ),
            rock,
        ));
        slab_instances.push(mesh_instance(
            &slab,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width - 0.35, 0.08, 2.05),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.02, 0.0),
            ),
            moss,
        ));
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width + 0.04, 0.05, 2.40),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.05, 0.0),
            ),
            rim,
        ));
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(width - 0.55, 0.05, 1.95),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.36, 0.0),
            ),
            underglow,
        ));
        crystal_instances.push(mesh_instance(
            &crystal,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.42, 0.72, 0.42),
                Quat::from_rotation_y(cx),
                Vec3::new(cx, plat.y - 0.78, 0.0),
            ),
            underglow,
        ));
    }

    // --- Distant copies of the fight island. Unique floating islands come later. ---
    let mut backdrop_instances = Vec::new();
    let mut backdrop_glow = Vec::new();
    for (x, y, z, scale, yaw, tint) in BACKDROP {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::from_rotation_y(yaw),
            Vec3::new(x, y, z),
        );
        backdrop_instances.push(mesh_instance(
            &island,
            model,
            Vec4::new(tint * 0.96, tint, tint * 1.08, 1.0),
        ));
        backdrop_glow.push(mesh_instance(
            &glow,
            model,
            Vec4::new(1.1 * tint, 1.2 * tint, 1.5 * tint, 1.7),
        ));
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
        // Soft mist rising from under the island (shader clouds handle the sky).
        Emitter::motes(
            Vec3::new(0.0, -6.0, -2.0),
            11.0,
            Vec3::new(0.78, 0.88, 1.0),
            55,
        ),
        Emitter::motes(
            Vec3::new(-5.0, -8.5, -6.0),
            14.0,
            Vec3::new(0.72, 0.84, 0.98),
            35,
        ),
    ];
    // Waterfalls spilling off the rim of the deck into the haze below.
    emitters.push(waterfall(Vec3::new(-7.6, -0.2, 2.4), 0.25, 80));
    emitters.push(waterfall(Vec3::new(4.9, -0.4, 3.3), 0.3, 90));
    emitters.push(waterfall(Vec3::new(8.1, -0.3, -0.9), 0.2, 60));

    Scene {
        cube,
        ground: empty_mesh(),
        instances: cube_instances,
        batches: vec![
            MeshBatch {
                mesh: island.clone(),
                instances: vec![island_instance],
            },
            MeshBatch {
                mesh: glow.clone(),
                instances: {
                    let mut instances = vec![glow_instance];
                    instances.extend(backdrop_glow);
                    instances
                },
            },
            MeshBatch {
                mesh: island.clone(),
                instances: backdrop_instances,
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
        sun: daylight(0.0).0,
        sky: daylight(0.0).1,
        emitters,
        shadow_bounds: Some(Vec4::new(0.0, -2.0, -2.0, 13.5)),
        fill_lights: daylight(0.0).2,
    }
}

/// Distant copies of the fight island: x, y, z, scale, yaw, tint.
/// Spaced so the fight camera sees separate silhouettes, with sky between them.
const BACKDROP: [(f32, f32, f32, f32, f32, f32); 10] = [
    (-40.0, 7.0, -58.0, 0.52, 0.35, 0.90),
    (-52.0, 19.0, -84.0, 0.66, -0.55, 0.78),
    (-66.0, -2.0, -78.0, 0.58, 0.15, 0.76),
    (-16.0, 23.0, -98.0, 0.64, 0.45, 0.72),
    (18.0, 21.0, -94.0, 0.62, -0.35, 0.74),
    (38.0, 9.0, -64.0, 0.52, 0.5, 0.86),
    (54.0, 3.0, -82.0, 0.60, -0.2, 0.76),
    (64.0, -11.0, -68.0, 0.46, 0.7, 0.84),
    (-32.0, -13.0, -68.0, 0.48, 0.25, 0.80),
    (12.0, -19.0, -88.0, 0.46, -0.15, 0.74),
];

/// Daytime sun and sky for the island. The sun travels a morning-to-late-day arc and
/// returns along the same path, staying above the horizon the whole time.
pub fn daylight(time: f32) -> (Sun, SkyStyle, [FillLight; 2]) {
    const CYCLE: f32 = 180.0;
    let u = (time / CYCLE).rem_euclid(1.0);
    // 0 at the ends of the arc, 1 in the middle. Ping-pong so the sun never jumps.
    let day = if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 };
    let noon = (day * std::f32::consts::PI).sin();
    let azimuth = -0.38 + day * 0.76;
    // The fight camera only sees a shallow band of sky. Keep the sun in that band:
    // about 6° at the ends of the day, about 11° at noon. Never night.
    let elevation = 0.11 + noon * 0.08;
    let direction = Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        -azimuth.cos() * elevation.cos(),
    )
    .normalize();

    let warm = 1.0 - noon;
    let sun = Sun {
        direction,
        color: Vec3::new(1.0, 0.97 - warm * 0.13, 0.92 - warm * 0.32),
        intensity: 2.05 + noon * 1.15,
    };
    let sky = SkyStyle {
        // The fight camera looks through the horizon band, so this has to stay blue.
        horizon: Vec3::new(0.30 - noon * 0.04, 0.48, 0.78 + noon * 0.06),
        zenith: Vec3::new(0.12 - noon * 0.04, 0.30 - noon * 0.02, 0.72 + noon * 0.06),
        abyss: Vec3::new(0.28, 0.44, 0.68),
        sun_glow: 0.82 + noon * 0.23,
        floor_fog: false,
        fog_start: 52.0,
    };
    let fills = [
        FillLight {
            position: Vec3::new(4.8, 1.6, -3.4),
            color: Vec3::new(0.35, 0.85, 1.0),
            intensity: 3.2,
        },
        // Camera-side fill so fighters stay readable while the sun crosses the sky behind them.
        FillLight {
            position: Vec3::new(-1.5, 2.6, 7.5),
            color: Vec3::new(0.95, 0.93 + noon * 0.04, 0.82 + noon * 0.12),
            intensity: 2.6 + warm * 0.5,
        },
    ];
    (sun, sky, fills)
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
        let lod = include_bytes!("../../../assets/stages/island_lod.mstage");
        for (name, bytes) in [
            ("island", ISLAND_MESH),
            ("glow", ISLAND_GLOW_MESH),
            ("lod", lod.as_slice()),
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
    fn sealing_closes_backdrop_cracks() {
        let mut mesh = parse_mstage(ISLAND_MESH).expect("island");
        let before = boundary_edge_count(&mesh);
        seal_cracks(&mut mesh, PLAY_CRACK_PERIMETER);
        let after = boundary_edge_count(&mesh);
        assert!(
            after < before,
            "sealing should close cracks: {before} -> {after}"
        );
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh
            .indices
            .iter()
            .all(|&i| (i as usize) < mesh.vertices.len()));
    }

    #[test]
    fn bad_mstage_is_rejected() {
        assert!(parse_mstage(b"nope").is_err());
        assert!(parse_mstage(&ISLAND_MESH[..32]).is_err());
    }

    #[test]
    fn daylight_moves_and_never_becomes_night() {
        let (morning, sky_m, _) = daylight(0.0);
        let (noon, sky_n, _) = daylight(45.0);
        let (later, _, _) = daylight(90.0);
        assert!(morning.direction.y > 0.08, "morning sun stays up");
        assert!(noon.direction.y > morning.direction.y, "noon sun climbs");
        assert!(morning.direction.y > 0.08 && noon.direction.y < 0.28);
        assert!(
            later.direction.distance(morning.direction) > 0.2,
            "sun moves"
        );
        assert!(sky_m.zenith.z > 0.45 && sky_n.zenith.z > sky_m.zenith.z);
        // Zenith stays bright enough that the sky shader keeps the daytime path.
        let luma = sky_n.zenith.x * 0.333 + sky_n.zenith.y * 0.333 + sky_n.zenith.z * 0.333;
        assert!(luma > 0.36, "day sky luma {luma}");
    }

    #[test]
    fn backdrop_islands_stay_apart_in_the_fight_view() {
        let mesh = parse_mstage(ISLAND_MESH).expect("island");
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for v in &mesh.vertices {
            let p = Vec3::from_array(v.position);
            min = min.min(p);
            max = max.max(p);
        }
        let corners = [
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, max.y, max.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(max.x, max.y, max.z),
        ];
        let eye = Vec3::new(0.0, 2.3, 12.2);
        let look = Vec3::new(0.0, 1.35, 0.0);
        let forward = (look - eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let ty = (34.0_f32.to_radians() * 0.5).tan();
        let tx = ty * (16.0 / 9.0);

        let mut rects = Vec::new();
        let mut visible = 0;
        for (x, y, z, scale, yaw, _) in BACKDROP {
            let rot = Quat::from_rotation_y(yaw);
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for corner in corners {
                let world = Vec3::new(x, y, z) + rot * (corner * scale);
                let rel = world - eye;
                let depth = rel.dot(forward);
                if depth <= 0.4 {
                    continue;
                }
                xs.push(rel.dot(right) / (depth * tx));
                ys.push(rel.dot(up) / (depth * ty));
            }
            let rect = (
                xs.iter().copied().fold(f32::MAX, f32::min),
                ys.iter().copied().fold(f32::MAX, f32::min),
                xs.iter().copied().fold(f32::MIN, f32::max),
                ys.iter().copied().fold(f32::MIN, f32::max),
            );
            let ix = (rect.2.min(1.05) - rect.0.max(-1.05)).max(0.0);
            let iy = (rect.3.min(0.95) - rect.1.max(-0.85)).max(0.0);
            let area = (rect.2 - rect.0).max(0.001) * (rect.3 - rect.1).max(0.001);
            if ix * iy / area > 0.25 {
                visible += 1;
            }
            rects.push(rect);
        }
        assert!(
            visible >= 7,
            "fight view should show a scattered skyline, saw {visible}"
        );
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let ix = (a.2.min(b.2) - a.0.max(b.0)).max(0.0);
                let iy = (a.3.min(b.3) - a.1.max(b.1)).max(0.0);
                let inter = ix * iy;
                let aa = (a.2 - a.0) * (a.3 - a.1);
                let bb = (b.2 - b.0) * (b.3 - b.1);
                let overlap = inter / aa.min(bb).max(0.001);
                assert!(
                    overlap < 0.08,
                    "backdrop islands {i} and {j} overlap by {overlap}"
                );
            }
        }
    }
}
