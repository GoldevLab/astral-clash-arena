//! Epic 3D fighting stage ("Astral Colosseum") + 2D collision geometry (main deck,
//! two drop-through platforms, four blast zones).

use glam::{Mat4, Quat, Vec3, Vec4};
use motor_core::{
    beveled_slab_mesh, crystal_mesh, cube_mesh, empty_mesh, mesh_instance, prism_mesh, Emitter,
    Instance, MeshBatch, Scene, SkyStyle, Sun,
};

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
    pub main_floor: Platform,
    pub platforms: [Platform; 2],
    pub blast: BlastZones,
}

impl Default for StageGeometry {
    fn default() -> Self {
        Self {
            main_floor: Platform {
                min_x: -7.6,
                max_x: 7.6,
                y: 0.0,
            },
            platforms: [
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
        }
    }
}

/// Builds the Astral Colosseum: sculpted obsidian main deck, two floating rune platforms,
/// corner flame braziers, colossal temple arches, floating crystals, and twilight atmosphere.
pub fn build_epic_stage(geom: &StageGeometry) -> Scene {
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

    // --- 1. Main Battle Deck (top surface sits cleanly at y = 0.0) ---
    let deck_w = geom.main_floor.max_x - geom.main_floor.min_x;
    let obsidian_top = Vec4::new(0.11, 0.12, 0.16, 1.0);
    let basalt_mid = Vec4::new(0.075, 0.08, 0.11, 1.0);
    let gold_trim = Vec4::new(0.85, 0.62, 0.22, 1.0);
    let cyan_glow = Vec4::new(0.16, 0.82, 1.0, 3.6);
    let gold_glow = Vec4::new(1.0, 0.68, 0.18, 3.4);
    let violet_glow = Vec4::new(0.62, 0.34, 1.0, 3.5);

    // Main solid platform deck
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -0.34, 0.0),
        Vec3::new(deck_w + 0.2, 0.68, 5.2),
        obsidian_top,
    );
    // Stepped lower hull
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -1.02, 0.0),
        Vec3::new(deck_w - 2.4, 0.72, 4.1),
        basalt_mid,
    );
    add_slab(
        &mut slab_instances,
        Vec3::new(0.0, -1.72, 0.0),
        Vec3::new(deck_w - 6.8, 0.72, 2.8),
        Vec4::new(0.055, 0.06, 0.085, 1.0),
    );
    // Glowing rune inlays & center arena divider
    for &z in &[-2.42, 2.42] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(deck_w - 0.5, 0.09, 0.14),
                Quat::IDENTITY,
                Vec3::new(0.0, -0.10, z),
            ),
            cyan_glow,
        ));
    }
    // Center duel line & arena edge markers (help players gauge ledge distance)
    cube_instances.push(mesh_instance(
        &cube,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.14, 0.02, 4.6),
            Quat::IDENTITY,
            Vec3::new(0.0, 0.002, 0.0),
        ),
        gold_glow,
    ));
    for &edge_x in &[geom.main_floor.min_x + 0.12, geom.main_floor.max_x - 0.12] {
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.24, 0.035, 4.8),
                Quat::IDENTITY,
                Vec3::new(edge_x, -0.01, 0.0),
            ),
            gold_trim,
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
        cyan_glow,
    ));

    // --- 2. Two Drop-Through Platforms (top surface cleanly at plat.y) ---
    for plat in geom.platforms {
        let pw = plat.max_x - plat.min_x;
        let cx = (plat.min_x + plat.max_x) * 0.5;
        add_slab(
            &mut slab_instances,
            Vec3::new(cx, plat.y - 0.13, 0.0),
            Vec3::new(pw, 0.26, 2.2),
            Vec4::new(0.16, 0.19, 0.26, 1.0),
        );
        // Glowing astral rail underneath so players read pass-through height clearly
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(pw - 0.3, 0.07, 2.0),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.25, 0.0),
            ),
            violet_glow,
        ));
        crystal_instances.push(mesh_instance(
            &crystal,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.55, 0.9, 0.55),
                Quat::IDENTITY,
                Vec3::new(cx, plat.y - 0.65, 0.0),
            ),
            cyan_glow,
        ));
    }

    // --- 3. Four Corner Braziers on Rear & Outer Edge ---
    let mut emitters = Vec::new();
    let brazier_positions = [Vec3::new(-7.0, 0.0, -2.25), Vec3::new(7.0, 0.0, -2.25)];
    for pos in brazier_positions {
        pillar_instances.push(mesh_instance(
            &pillar_mesh,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.75, 1.05, 0.75),
                Quat::IDENTITY,
                pos + Vec3::Y * 0.52,
            ),
            Vec4::new(0.14, 0.13, 0.17, 1.0),
        ));
        add_slab(
            &mut slab_instances,
            pos + Vec3::Y * 1.12,
            Vec3::new(0.95, 0.18, 0.95),
            gold_trim,
        );
        let flame_pos = pos + Vec3::Y * 1.24;
        emitters.push(Emitter::astral_fire(
            flame_pos,
            0.22,
            Vec3::new(0.30, 0.85, 1.0),
            Vec3::new(0.45, 0.18, 0.95),
        ));
        emitters.push(Emitter::embers(flame_pos, 0.24));
    }

    // --- 4. Monumental Temple Colosseum Backdrop (z <= -5.5, clear of 2D fight plane) ---
    let stone_dark = Vec4::new(0.09, 0.10, 0.14, 1.0);
    let stone_warm = Vec4::new(0.14, 0.13, 0.18, 1.0);

    // Grand sanctuary arch behind center stage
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
        // Glowing vertical rune strip on the colossal pillars
        cube_instances.push(mesh_instance(
            &cube,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.18, 8.2, 0.18),
                Quat::IDENTITY,
                Vec3::new(px, 2.6, -7.02),
            ),
            gold_glow,
        ));
    }
    // Broken lintel & crown arch high above the center backdrop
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
    // Suspended astral sanctuary crystal in the arch keystone
    crystal_instances.push(mesh_instance(
        &crystal,
        Mat4::from_scale_rotation_translation(
            Vec3::new(1.3, 2.2, 1.3),
            Quat::from_rotation_y(0.7),
            Vec3::new(0.0, 6.2, -7.5),
        ),
        violet_glow,
    ));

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
        (-9.8, 4.6, -5.8, 0.7, 2.1, cyan_glow),
        (9.8, 4.6, -5.8, 0.7, 2.1, cyan_glow),
        (-14.2, 6.8, -11.5, 0.95, 2.8, violet_glow),
        (14.2, 6.8, -11.5, 0.95, 2.8, violet_glow),
        (-5.5, 10.6, -13.0, 0.8, 2.4, gold_glow),
        (5.5, 10.6, -13.0, 0.8, 2.4, gold_glow),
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

    // Ambient floating arena motes & distant torch embers
    emitters.push(Emitter::motes(
        Vec3::new(0.0, 2.2, -1.5),
        8.5,
        Vec3::new(0.35, 0.85, 1.0),
        90,
    ));
    emitters.push(Emitter::motes(
        Vec3::new(0.0, 3.0, -6.5),
        10.0,
        Vec3::new(1.0, 0.65, 0.25),
        70,
    ));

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
        sun: Sun {
            direction: Vec3::new(0.38, 0.76, 0.52).normalize(),
            color: Vec3::new(1.0, 0.88, 0.76),
            intensity: 3.1,
        },
        sky: SkyStyle {
            horizon: Vec3::new(0.46, 0.22, 0.34),
            zenith: Vec3::new(0.04, 0.08, 0.22),
            abyss: Vec3::new(0.018, 0.020, 0.045),
            sun_glow: 0.75,
            floor_fog: false,
        },
        emitters,
    }
}
