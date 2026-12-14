//! Three distinct 3D fighting stages ("Astral Colosseum", "Sky Sanctum", "Solar Forge")
//! with matching 2D platform collision geometry (main deck, 0/2/3 drop-through platforms, blast zones).

use crate::solid::SolidProfile;
use glam::{Mat4, Quat, Vec3, Vec4};
use motor_core::{
    beveled_slab_mesh, crystal_mesh, cube_mesh, empty_mesh, mesh_instance, prism_mesh, Emitter,
    FillLight, Instance, MeshBatch, Scene, SkyStyle, Sun,
};
use motor_gpu::PostSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StageKind {
    #[default]
    Colosseum,
    Sanctum,
    Forge,
    Island,
}

impl StageKind {
    /// Number of selectable stages.
    pub const COUNT: usize = 4;

    pub fn name(self) -> &'static str {
        match self {
            StageKind::Colosseum => "Astral Colosseum",
            StageKind::Sanctum => "Sky Sanctum",
            StageKind::Forge => "Solar Forge",
            StageKind::Island => "Sky Island",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            StageKind::Colosseum => "COLOSSEUM",
            StageKind::Sanctum => "SANCTUM",
            StageKind::Forge => "FORGE",
            StageKind::Island => "ISLAND",
        }
    }

    pub fn index(self) -> u8 {
        match self {
            StageKind::Colosseum => 0,
            StageKind::Sanctum => 1,
            StageKind::Forge => 2,
            StageKind::Island => 3,
        }
    }

    pub fn from_index(index: u8) -> Self {
        match index {
            1 => StageKind::Sanctum,
            2 => StageKind::Forge,
            3 => StageKind::Island,
            _ => StageKind::Colosseum,
        }
    }

    pub fn next(self) -> Self {
        match self {
            StageKind::Colosseum => StageKind::Sanctum,
            StageKind::Sanctum => StageKind::Forge,
            StageKind::Forge => StageKind::Island,
            StageKind::Island => StageKind::Colosseum,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Platform {
    pub min_x: f32,
    pub max_x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BlastZones {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
}

#[derive(Clone, Debug)]
pub struct StageGeometry {
    pub kind: StageKind,
    pub main_floor: Platform,
    pub platforms: Vec<Platform>,
    pub blast: BlastZones,
    /// Exact rock collision for stages built from a 3D model. When present it replaces the
    /// flat `main_floor` for walking, landing, walls and head bumps; `main_floor` then only
    /// describes the walkable deck for the AI.
    pub solid: Option<SolidProfile>,
}

impl Default for StageGeometry {
    fn default() -> Self {
        Self::for_kind(StageKind::Colosseum)
    }
}

impl StageGeometry {
    /// Smash-style ledge lips: `(edge_x, inward_dir, top_y)`.
    /// `inward_dir` points onto the stage (+1 = stage is to the right).
    /// Uses the solid collision tips exactly — hang snaps hands onto these points.
    pub fn ledges(&self) -> Vec<(f32, f32, f32)> {
        let mut out = Vec::with_capacity(4);
        if let Some(solid) = self.solid.as_ref() {
            let left = solid.min_x();
            let right = solid.max_x();
            // Tip columns on rock meshes can sit below the walkable deck. Take the highest
            // surface among the tip and a few inward samples so climb/hang land on the lip.
            let left_top = [left, left + 0.15, left + 0.35, left + 0.55]
                .into_iter()
                .filter_map(|x| solid.top_at(x))
                .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if let Some(top) = left_top {
                out.push((left, 1.0, top));
            }
            let right_top = [right, right - 0.15, right - 0.35, right - 0.55]
                .into_iter()
                .filter_map(|x| solid.top_at(x))
                .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if let Some(top) = right_top {
                out.push((right, -1.0, top));
            }
        } else {
            let floor = self.main_floor;
            out.push((floor.min_x, 1.0, floor.y));
            out.push((floor.max_x, -1.0, floor.y));
        }
        out
    }

    pub fn for_kind(kind: StageKind) -> Self {
        match kind {
            StageKind::Colosseum => Self {
                kind,
                main_floor: Platform {
                    min_x: -7.6,
                    max_x: 7.6,
                    y: 0.0,
                },
                platforms: vec![
                    Platform {
                        min_x: -5.6,
                        max_x: -2.0,
                        y: 2.15,
                    },
                    Platform {
                        min_x: 2.0,
                        max_x: 5.6,
                        y: 2.15,
                    },
                ],
                blast: BlastZones {
                    left: -14.8,
                    right: 14.8,
                    bottom: -8.6,
                    top: 11.8,
                },
                solid: None,
            },
            StageKind::Sanctum => Self {
                kind,
                main_floor: Platform {
                    min_x: -7.2,
                    max_x: 7.2,
                    y: 0.0,
                },
                platforms: vec![
                    Platform {
                        min_x: -5.5,
                        max_x: -2.1,
                        y: 1.90,
                    },
                    Platform {
                        min_x: 2.1,
                        max_x: 5.5,
                        y: 1.90,
                    },
                    Platform {
                        min_x: -1.85,
                        max_x: 1.85,
                        y: 3.70,
                    },
                ],
                blast: BlastZones {
                    left: -14.8,
                    right: 14.8,
                    bottom: -8.6,
                    top: 12.4,
                },
                solid: None,
            },
            StageKind::Forge => Self {
                kind,
                main_floor: Platform {
                    min_x: -8.2,
                    max_x: 8.2,
                    y: 0.0,
                },
                platforms: Vec::new(),
                blast: BlastZones {
                    left: -15.2,
                    right: 15.2,
                    bottom: -8.6,
                    top: 11.8,
                },
                solid: None,
            },
            StageKind::Island => Self {
                kind,
                // Flat part of the deck, used by the AI to judge edges and recovery.
                main_floor: Platform {
                    min_x: -8.0,
                    max_x: 8.0,
                    y: 0.0,
                },
                platforms: vec![
                    Platform {
                        min_x: -5.9,
                        max_x: -2.7,
                        y: 2.15,
                    },
                    Platform {
                        min_x: 2.7,
                        max_x: 5.9,
                        y: 2.15,
                    },
                    Platform {
                        min_x: -1.7,
                        max_x: 1.7,
                        y: 3.95,
                    },
                ],
                blast: BlastZones {
                    left: -16.0,
                    right: 16.0,
                    bottom: -13.5,
                    top: 12.6,
                },
                solid: Some(crate::island::solid_profile()),
            },
        }
    }
}

/// Builds the selected 3D arena with distinct deck silhouette, platforms, monument backdrop,
/// fire braziers, crystals, lighting, and starry sky atmosphere.
pub fn build_epic_stage(geom: &StageGeometry) -> Scene {
    if geom.kind == StageKind::Island {
        return crate::island::build_island_scene(geom);
    }
    let slab_mesh = beveled_slab_mesh(0.06, 0.16);
    let pillar_mesh = prism_mesh(8, 0.84);
    let spire_mesh = prism_mesh(6, 0.25);
    let crystal = crystal_mesh();
    let cube = cube_mesh();

    let mut slab_instances = Vec::new();
    let mut pillar_instances = Vec::new();
    let mut spire_instances = Vec::new();
    let mut crystal_instances = Vec::new();
    let mut cube_instances = Vec::new();

    let add_slab = |out: &mut Vec<Instance>, center: Vec3, scale: Vec3, color: Vec4| {
        let model = Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, center);
        out.push(mesh_instance(&slab_mesh, model, color));
    };

    let (
        deck_top,
        deck_mid,
        deck_low,
        edge_trim,
        primary_glow,
        secondary_glow,
        tertiary_glow,
        stone_dark,
        stone_warm,
        flame_inner,
        flame_outer,
        mote_col_a,
        mote_col_b,
        sun,
        sky,
    ) = match geom.kind {
        StageKind::Colosseum => (
            Vec4::new(0.11, 0.12, 0.16, 1.0),
            Vec4::new(0.075, 0.08, 0.11, 1.0),
            Vec4::new(0.055, 0.06, 0.085, 1.0),
            Vec4::new(0.85, 0.62, 0.22, 1.0),
            Vec4::new(0.16, 0.82, 1.0, 3.6),
            Vec4::new(1.0, 0.68, 0.18, 3.4),
            Vec4::new(0.62, 0.34, 1.0, 3.5),
            Vec4::new(0.09, 0.10, 0.14, 1.0),
            Vec4::new(0.14, 0.13, 0.18, 1.0),
            Vec3::new(0.30, 0.85, 1.0),
            Vec3::new(0.45, 0.18, 0.95),
            Vec3::new(0.35, 0.85, 1.0),
            Vec3::new(1.0, 0.65, 0.25),
            Sun {
                direction: Vec3::new(0.38, 0.76, 0.52).normalize(),
                color: Vec3::new(1.0, 0.88, 0.76),
                intensity: 3.1,
            },
            SkyStyle {
                horizon: Vec3::new(0.46, 0.22, 0.34),
                zenith: Vec3::new(0.04, 0.08, 0.22),
                abyss: Vec3::new(0.018, 0.020, 0.045),
                sun_glow: 0.75,
                floor_fog: false,
                fog_start: 36.0,
            },
        ),
        StageKind::Sanctum => (
            Vec4::new(0.13, 0.17, 0.23, 1.0),
            Vec4::new(0.09, 0.12, 0.18, 1.0),
            Vec4::new(0.06, 0.085, 0.13, 1.0),
            Vec4::new(0.58, 0.84, 0.96, 1.0),
            Vec4::new(0.28, 0.94, 1.0, 3.8),
            Vec4::new(0.75, 0.92, 1.0, 3.4),
            Vec4::new(0.24, 0.55, 1.0, 3.6),
            Vec4::new(0.10, 0.14, 0.21, 1.0),
            Vec4::new(0.16, 0.21, 0.29, 1.0),
            Vec3::new(0.55, 0.96, 1.0),
            Vec3::new(0.15, 0.52, 1.0),
            Vec3::new(0.45, 0.94, 1.0),
            Vec3::new(0.75, 0.60, 1.0),
            Sun {
                direction: Vec3::new(-0.32, 0.80, 0.50).normalize(),
                color: Vec3::new(0.84, 0.94, 1.0),
                intensity: 3.25,
            },
            SkyStyle {
                horizon: Vec3::new(0.18, 0.34, 0.52),
                zenith: Vec3::new(0.03, 0.08, 0.24),
                abyss: Vec3::new(0.014, 0.024, 0.060),
                sun_glow: 0.68,
                floor_fog: false,
                fog_start: 34.0,
            },
        ),
        StageKind::Forge | StageKind::Island => (
            Vec4::new(0.12, 0.10, 0.11, 1.0),
            Vec4::new(0.085, 0.065, 0.070, 1.0),
            Vec4::new(0.055, 0.040, 0.045, 1.0),
            Vec4::new(0.95, 0.56, 0.18, 1.0),
            Vec4::new(1.0, 0.44, 0.12, 3.8),
            Vec4::new(1.0, 0.78, 0.24, 3.6),
            Vec4::new(1.0, 0.22, 0.18, 3.7),
            Vec4::new(0.10, 0.075, 0.08, 1.0),
            Vec4::new(0.17, 0.12, 0.11, 1.0),
            Vec3::new(1.0, 0.76, 0.24),
            Vec3::new(1.0, 0.24, 0.08),
            Vec3::new(1.0, 0.62, 0.18),
            Vec3::new(1.0, 0.30, 0.14),
            Sun {
                direction: Vec3::new(0.42, 0.72, 0.55).normalize(),
                color: Vec3::new(1.0, 0.80, 0.62),
                intensity: 3.3,
            },
            SkyStyle {
                horizon: Vec3::new(0.56, 0.20, 0.14),
                zenith: Vec3::new(0.07, 0.04, 0.12),
                abyss: Vec3::new(0.030, 0.014, 0.018),
                sun_glow: 0.88,
                floor_fog: true,
                fog_start: 32.0,
            },
        ),
    };

    // --- 1. Main Battle Deck (top surface sits cleanly at y = 0.0) ---
    let deck_w = geom.main_floor.max_x - geom.main_floor.min_x;
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -0.34, 0.0),
        Vec3::new(deck_w + 0.2, 0.68, 5.2),
        deck_top,
    );
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -1.02, 0.0),
        Vec3::new(deck_w - 2.4, 0.72, 4.1),
        deck_mid,
    );
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -1.72, 0.0),
        Vec3::new(deck_w - 6.8, 0.72, 2.8),
        deck_low,
    );
    for &z in &[-2.42, 2.42] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(deck_w - 0.5, 0.09, 0.14),
                Quat::IDENTITY,
                Vec3::new(0.0, -0.10, z),
            ),
            primary_glow,
        ));
    }
    // Center duel line & arena edge markers
    cube_instances.push(mesh_instance(
        &cube,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.14, 0.02, 4.6),
            Quat::IDENTITY,
            Vec3::new(0.0, 0.002, 0.0),
        ),
        secondary_glow,
    ));
    for &edge_x in &[geom.main_floor.min_x + 0.12, geom.main_floor.max_x - 0.12] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.24, 0.035, 4.8),
                Quat::IDENTITY,
                Vec3::new(edge_x, -0.01, 0.0),
            ),
            edge_trim,
        ));
    }
    // Under-stage glowing core crystal
    crystal_instances.push(mesh_instance(
        &crystal,
        Mat4::from_scale_rotation_translation(
            Vec3::new(1.8, 2.5, 1.8),
            Quat::from_rotation_y(0.4),
            Vec3::new(0.0, -2.9, 0.0),
        ),
        primary_glow,
    ));

    // --- 2. Drop-Through Platforms (0, 2, or 3 depending on StageKind) ---
    for plat in &geom.platforms {
        let pw = plat.max_x - plat.min_x;
        let cx = (plat.min_x + plat.max_x) * 0.5;
        add_slab(
            &mut slab_instances,
            Vec3::new(cx, plat.y - 0.13, 0.0),
            Vec3::new(pw, 0.26, 2.2),
            Vec4::new(deck_top.x + 0.05, deck_top.y + 0.07, deck_top.z + 0.10, 1.0),
        );
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(pw - 0.3, 0.07, 2.0),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.25, 0.0),
            ),
            tertiary_glow,
        ));
        crystal_instances.push(mesh_instance(
            &crystal,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.55, 0.9, 0.55),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.65, 0.0),
            ),
            primary_glow,
        ));
    }

    // --- 3. Outer Corner Braziers ---
    let mut emitters = Vec::new();
    let bx = geom.main_floor.max_x - 0.6;
    for pos in [Vec3::new(-bx, 0.0, -2.25), Vec3::new(bx, 0.0, -2.25)] {
        pillar_instances.push(mesh_instance(
            &pillar_mesh,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.75, 1.05, 0.75),
                Quat::IDENTITY,
                pos + Vec3::Y * 0.52,
            ),
            stone_warm,
        ));
        add_slab(
            &mut slab_instances,
            pos + Vec3::Y * 1.12,
            Vec3::new(0.95, 0.18, 0.95),
            edge_trim,
        );
        let flame_pos = pos + Vec3::Y * 1.24;
        emitters.push(Emitter::astral_fire(
            flame_pos,
            0.22,
            flame_inner,
            flame_outer,
        ));
        emitters.push(Emitter::embers(flame_pos, 0.24));
    }

    // --- 4. Monumental Backdrop tailored to StageKind (z <= -5.5) ---
    match geom.kind {
        StageKind::Colosseum => {
            for &side in &[-1.0_f32, 1.0] {
                let px = side * 6.2;
                pillar_instances.push(mesh_instance(
                    &pillar_mesh,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(1.6, 11.5, 1.6),
                        Quat::IDENTITY,
                        Vec3::new(px, 2.0, -7.8),
                    ),
                    stone_dark,
                ));
                add_slab(
                    &mut slab_instances,
                    Vec3::new(px, -3.5, -7.8),
                    Vec3::new(2.4, 0.9, 2.4),
                    stone_warm,
                );
                cube_instances.push(mesh_instance(
                    &cube,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(0.18, 8.2, 0.18),
                        Quat::IDENTITY,
                        Vec3::new(px, 2.6, -7.02),
                    ),
                    secondary_glow,
                ));
            }
            add_slab(
                &mut slab_instances,
                Vec3::new(0.0, 8.2, -7.8),
                Vec3::new(14.8, 1.1, 1.9),
                stone_warm,
            );
            add_slab(
                &mut slab_instances,
                Vec3::new(-4.8, 9.2, -7.8),
                Vec3::new(3.8, 0.85, 1.6),
                stone_dark,
            );
            add_slab(
                &mut slab_instances,
                Vec3::new(4.8, 9.2, -7.8),
                Vec3::new(3.8, 0.85, 1.6),
                stone_dark,
            );
            crystal_instances.push(mesh_instance(
                &crystal,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(1.3, 2.2, 1.3),
                    Quat::from_rotation_y(0.7),
                    Vec3::new(0.0, 6.2, -7.5),
                ),
                tertiary_glow,
            ));
        }
        StageKind::Sanctum => {
            // Triple crystal obelisks & halo sky-bridge
            for (px, h) in [(-7.2_f32, 10.5_f32), (0.0, 12.8), (7.2, 10.5)] {
                spire_instances.push(mesh_instance(
                    &spire_mesh,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(1.5, h, 1.5),
                        Quat::IDENTITY,
                        Vec3::new(px, 1.2, -8.8),
                    ),
                    stone_dark,
                ));
                crystal_instances.push(mesh_instance(
                    &crystal,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(0.95, 1.9, 0.95),
                        Quat::from_rotation_y(px * 0.25),
                        Vec3::new(px, h * 0.5 + 2.4, -8.4),
                    ),
                    if px == 0.0 {
                        primary_glow
                    } else {
                        tertiary_glow
                    },
                ));
            }
            add_slab(
                &mut slab_instances,
                Vec3::new(0.0, 5.2, -9.2),
                Vec3::new(16.2, 0.65, 1.4),
                stone_warm,
            );
            cube_instances.push(mesh_instance(
                &cube,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(15.6, 0.14, 0.22),
                    Quat::IDENTITY,
                    Vec3::new(0.0, 5.56, -8.5),
                ),
                primary_glow,
            ));
        }
        StageKind::Forge | StageKind::Island => {
            // Monumental twin furnace towers + glowing magma core monolith
            for &side in &[-1.0_f32, 1.0] {
                let px = side * 5.6;
                pillar_instances.push(mesh_instance(
                    &pillar_mesh,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(1.9, 10.2, 1.9),
                        Quat::from_rotation_z(-side * 0.06),
                        Vec3::new(px, 1.5, -8.4),
                    ),
                    stone_dark,
                ));
                cube_instances.push(mesh_instance(
                    &cube,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(0.28, 7.6, 0.22),
                        Quat::from_rotation_z(-side * 0.06),
                        Vec3::new(px, 2.2, -7.4),
                    ),
                    primary_glow,
                ));
                emitters.push(Emitter::embers(Vec3::new(px, 6.7, -8.2), 0.35));
            }
            // Stepped monumental forge anvil & glowing crucible channel
            add_slab(
                &mut slab_instances,
                Vec3::new(0.0, -1.2, -9.0),
                Vec3::new(5.8, 6.2, 2.4),
                stone_dark,
            );
            add_slab(
                &mut slab_instances,
                Vec3::new(0.0, 2.2, -9.0),
                Vec3::new(8.2, 1.1, 2.6),
                stone_warm,
            );
            cube_instances.push(mesh_instance(
                &cube,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(6.8, 0.16, 0.24),
                    Quat::IDENTITY,
                    Vec3::new(0.0, 2.42, -7.68),
                ),
                secondary_glow,
            ));
            crystal_instances.push(mesh_instance(
                &crystal,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(1.75, 2.8, 1.75),
                    Quat::from_rotation_y(0.5),
                    Vec3::new(0.0, 5.2, -8.6),
                ),
                tertiary_glow,
            ));
        }
    }

    // Outer colosseum colonnade ring & distant floating spires
    let ring_pillars = [
        (-13.5, -2.5, -10.5, 1.5, 13.0, 0.14),
        (13.5, -2.5, -10.5, 1.5, 13.0, -0.14),
        (-11.0, -4.5, -15.5, 1.8, 16.0, 0.08),
        (11.0, -4.5, -15.5, 1.8, 16.0, -0.08),
        (-18.5, -5.0, -14.0, 2.1, 18.0, 0.22),
        (18.5, -5.0, -14.0, 2.1, 18.0, -0.22),
        (0.0, -8.5, -22.0, 3.0, 20.0, 0.0),
    ];
    for (x, y, z, w, h, tilt) in ring_pillars {
        let rot = Quat::from_rotation_z(tilt);
        spire_instances.push(mesh_instance(
            &spire_mesh,
            Mat4::from_scale_rotation_translation(Vec3::new(w, h, w), rot, Vec3::new(x, y, z)),
            stone_dark,
        ));
    }

    // Floating crystal monoliths orbiting in the sky
    let floaters = [
        (-9.8, 4.6, -5.8, 0.7, 2.1, primary_glow),
        (9.8, 4.6, -5.8, 0.7, 2.1, primary_glow),
        (-14.2, 6.8, -11.5, 0.95, 2.8, tertiary_glow),
        (14.2, 6.8, -11.5, 0.95, 2.8, tertiary_glow),
        (-5.5, 10.6, -13.0, 0.8, 2.4, secondary_glow),
        (5.5, 10.6, -13.0, 0.8, 2.4, secondary_glow),
    ];
    for (x, y, z, w, h, col) in floaters {
        crystal_instances.push(mesh_instance(
            &crystal,
            Mat4::from_scale_rotation_translation(
                Vec3::new(w, h, w),
                Quat::from_rotation_y(x * 0.3),
                Vec3::new(x, y, z),
            ),
            col,
        ));
    }

    emitters.push(Emitter::motes(
        Vec3::new(0.0, 2.2, -1.5),
        8.5,
        mote_col_a,
        90,
    ));
    emitters.push(Emitter::motes(
        Vec3::new(0.0, 3.0, -6.5),
        10.0,
        mote_col_b,
        70,
    ));

    // Deck surface grain: inlaid runes / seams so procedural slabs read less flat.
    for &x in &[-4.8_f32, -2.4, 0.0, 2.4, 4.8] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.55, 0.018, 0.55),
                Quat::from_rotation_y(x * 0.2),
                Vec3::new(x, 0.01, 0.0),
            ),
            Vec4::new(secondary_glow.x, secondary_glow.y, secondary_glow.z, 2.0),
        ));
    }
    for z in [-1.6_f32, 1.6] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(deck_w - 1.2, 0.015, 0.08),
                Quat::IDENTITY,
                Vec3::new(0.0, 0.008, z),
            ),
            Vec4::new(edge_trim.x, edge_trim.y, edge_trim.z, 0.85),
        ));
    }

    Scene {
        cube,
        ground: empty_mesh(),
        instances: cube_instances,
        batches: vec![
            MeshBatch {
                mesh: slab_mesh,
                instances: slab_instances,
            },
            MeshBatch {
                mesh: pillar_mesh,
                instances: pillar_instances,
            },
            MeshBatch {
                mesh: spire_mesh,
                instances: spire_instances,
            },
            MeshBatch {
                mesh: crystal,
                instances: crystal_instances,
            },
        ],
        sun,
        sky,
        emitters,
        shadow_bounds: None,
        fill_lights: epic_fill_lights(geom.kind, bx, flame_inner, flame_outer),
    }
}

/// Per-stage post so Island stops washing out and Forge/Colosseum keep their mood.
pub fn post_for_stage(kind: StageKind) -> PostSettings {
    match kind {
        StageKind::Colosseum => PostSettings {
            exposure: 0.64,
            bloom: 0.16,
            grade: [1.05, 0.96, 1.08],
            grade_mix: 0.28,
            fxaa: 1.0,
        },
        StageKind::Sanctum => PostSettings {
            exposure: 0.62,
            bloom: 0.14,
            grade: [0.92, 1.02, 1.12],
            grade_mix: 0.32,
            fxaa: 1.0,
        },
        StageKind::Forge => PostSettings {
            exposure: 0.60,
            bloom: 0.18,
            grade: [1.14, 0.94, 0.86],
            grade_mix: 0.36,
            fxaa: 1.0,
        },
        StageKind::Island => PostSettings {
            // Bright sky + white slabs were blowing out; pull exposure and warm slightly.
            exposure: 0.52,
            bloom: 0.10,
            grade: [1.02, 1.00, 0.96],
            grade_mix: 0.22,
            fxaa: 1.0,
        },
    }
}

fn epic_fill_lights(
    kind: StageKind,
    bx: f32,
    flame_inner: Vec3,
    flame_outer: Vec3,
) -> [FillLight; 2] {
    let left = Vec3::new(-bx, 1.35, -2.25);
    let right = Vec3::new(bx, 1.35, -2.25);
    let (c0, c1, i0, i1) = match kind {
        StageKind::Colosseum => (flame_inner, flame_outer, 3.4, 3.1),
        StageKind::Sanctum => (flame_inner, flame_outer, 3.8, 3.2),
        StageKind::Forge | StageKind::Island => (flame_outer, flame_inner, 4.2, 3.6),
    };
    [
        FillLight {
            position: left,
            color: c0,
            intensity: i0,
        },
        FillLight {
            position: right,
            color: c1,
            intensity: i1,
        },
    ]
}
