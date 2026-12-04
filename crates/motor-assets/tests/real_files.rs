//! Loads real avatars and Mixamo animations when they are on this machine.
//!
//! Set `MOTOR_TEST_ASSETS` to a folder holding `avatar.vrm` and `clip.fbx`.
//! Without it the tests print a notice and pass.

use std::path::PathBuf;

use glam::{Mat4, Quat, Vec3};
use motor_assets::{load_fbx_clip, load_vrm, ClipOptions};
use motor_core::{AlphaMode, HumanBone, HumanoidPose, Rig};

fn asset(name: &str) -> Option<PathBuf> {
    let Some(folder) = std::env::var_os("MOTOR_TEST_ASSETS") else {
        eprintln!("skipped: MOTOR_TEST_ASSETS is not set");
        return None;
    };
    let path = PathBuf::from(folder).join(name);
    assert!(path.exists(), "{} does not exist", path.display());
    Some(path)
}

#[test]
fn loads_a_vrm_avatar() {
    let Some(path) = asset("avatar.vrm") else {
        return;
    };
    let start = std::time::Instant::now();
    let avatar = load_vrm(&path).expect("avatar");
    println!(
        "{}: {} nodes, {} palette joints, {} vertices, {} triangles, {} parts, {} materials, {} images, {:.2} m tall, loaded in {:.0} ms",
        avatar.name,
        avatar.skeleton.len(),
        avatar.joints.len(),
        avatar.vertices.len(),
        avatar.indices.len() / 3,
        avatar.parts.len(),
        avatar.materials.len(),
        avatar.images.len(),
        avatar.height(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    assert!(
        (0.3..3.0).contains(&avatar.height()),
        "height {}",
        avatar.height()
    );
    assert!(
        avatar.bounds_min.y.abs() < 0.1,
        "feet are at {}",
        avatar.bounds_min.y
    );
    for bone in [
        HumanBone::Hips,
        HumanBone::Head,
        HumanBone::LeftHand,
        HumanBone::RightFoot,
    ] {
        assert!(
            avatar.humanoid[bone.index()].is_some(),
            "no {}",
            bone.name()
        );
    }

    // Every index, joint, material and texture reference lands inside its array.
    assert!(avatar
        .indices
        .iter()
        .all(|i| (*i as usize) < avatar.vertices.len()));
    assert_eq!(avatar.joints.len(), avatar.inverse_bind.len());
    for vertex in &avatar.vertices {
        let total: f32 = vertex.weights.iter().sum();
        assert!((total - 1.0).abs() < 1.0e-3, "weights sum to {total}");
        assert!(vertex
            .joints
            .iter()
            .all(|j| (*j as usize) < avatar.joints.len()));
    }
    let mut covered = 0;
    for part in &avatar.parts {
        assert!((part.first_index + part.index_count) as usize <= avatar.indices.len());
        let material = &avatar.materials[part.material];
        if let Some(texture) = material.texture {
            assert!(texture < avatar.images.len());
        }
        covered += part.index_count as usize;
    }
    assert_eq!(covered, avatar.indices.len());
    for image in &avatar.images {
        assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    }
    let blended = avatar
        .materials
        .iter()
        .filter(|m| m.alpha == AlphaMode::Blend)
        .count();
    println!("{blended} blended materials of {}", avatar.materials.len());

    // In the rest pose the skinning matrices leave every vertex where it is.
    let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z).expect("rig");
    let mut locals = Vec::new();
    rig.apply(&avatar.skeleton, &HumanoidPose::rest(), &mut locals);
    let mut world = Vec::new();
    avatar
        .skeleton
        .world_matrices(&locals, Mat4::IDENTITY, &mut world);
    let mut palette = Vec::new();
    avatar.palette(&world, &mut palette);
    for vertex in avatar.vertices.iter().step_by(97) {
        let position = Vec3::from_array(vertex.position);
        let mut skinned = Vec3::ZERO;
        for slot in 0..4 {
            let matrix = palette[vertex.joints[slot] as usize];
            skinned += matrix.transform_point3(position) * vertex.weights[slot];
        }
        assert!(
            skinned.distance(position) < 1.0e-3,
            "{position} moved to {skinned}"
        );
    }
}

#[test]
fn loads_a_mixamo_animation() {
    let Some(path) = asset("clip.fbx") else {
        return;
    };
    let clip = load_fbx_clip(&path, &ClipOptions::default()).expect("clip");
    let animated = clip.rotations.iter().flatten().count();
    let (low, high) = clip
        .hips
        .iter()
        .fold((f32::MAX, f32::MIN), |(low, high), hips| {
            (low.min(hips.y), high.max(hips.y))
        });
    println!(
        "{}: {} frames at {} fps ({:.2} s), {animated} bones, hips height {low:.3}..{high:.3}",
        clip.name,
        clip.frames(),
        clip.fps,
        clip.duration()
    );
    assert!(clip.frames() > 1);
    // A Mixamo rig drives the whole body.
    assert!(animated >= 50, "only {animated} bones are animated");
    // Standing is 1.0 by definition; a real clip stays near it.
    assert!(low > 0.2 && high < 3.0, "hips height {low}..{high}");
    for track in clip.rotations.iter().flatten() {
        assert_eq!(track.len(), clip.frames());
        for pair in track.windows(2) {
            assert!(pair[0].is_normalized());
            assert!(
                pair[0].dot(pair[1]) >= 0.0,
                "a track flips sign between frames"
            );
        }
    }
    // The spine of a standing clip stays roughly upright in normalized space.
    let spine = clip.rotations[HumanBone::Spine.index()]
        .as_ref()
        .expect("spine");
    assert!(spine[0].angle_between(Quat::IDENTITY) < 1.2);
}
