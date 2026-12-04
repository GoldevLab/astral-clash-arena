//! Skeletons, humanoid clips and the retargeting that puts one clip on any avatar.
//!
//! A clip stores each humanoid bone's rotation in "normalized" space: the avatar stands
//! in a T-pose facing +Z and every bone's axes line up with the world's. That is the
//! convention of VRM humanoid animation (`.vrma`), and it is what makes a clip independent
//! of how a particular avatar's bones are oriented. [`Rig`] converts to the real bones.

use glam::{Mat4, Quat, Vec3};

use crate::human::HumanBone;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    pub fn from_matrix(matrix: Mat4) -> Self {
        let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
        Self {
            translation,
            rotation,
            scale,
        }
    }
}

/// A node hierarchy with its rest pose.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub names: Vec<String>,
    pub parents: Vec<Option<usize>>,
    pub rest: Vec<Transform>,
    /// Node indices with every parent before its children.
    order: Vec<usize>,
}

impl Skeleton {
    /// Fails when a parent index is out of range or the hierarchy has a cycle.
    pub fn new(
        names: Vec<String>,
        parents: Vec<Option<usize>>,
        rest: Vec<Transform>,
    ) -> Result<Self, String> {
        let count = parents.len();
        if names.len() != count || rest.len() != count {
            return Err(format!(
                "skeleton arrays differ in length: {} names, {count} parents, {} transforms",
                names.len(),
                rest.len()
            ));
        }
        let mut children = vec![Vec::new(); count];
        let mut order = Vec::with_capacity(count);
        for (node, parent) in parents.iter().enumerate() {
            match parent {
                Some(parent) if *parent >= count => {
                    return Err(format!("node {node} has parent {parent} of {count}"));
                }
                Some(parent) => children[*parent].push(node),
                None => order.push(node),
            }
        }
        let mut next = 0;
        while next < order.len() {
            order.extend_from_slice(&children[order[next]]);
            next += 1;
        }
        if order.len() != count {
            return Err("the node hierarchy has a cycle".into());
        }
        Ok(Self {
            names,
            parents,
            rest,
            order,
        })
    }

    pub fn len(&self) -> usize {
        self.parents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parents.is_empty()
    }

    /// World matrix of every node for the given local transforms, under `root`.
    pub fn world_matrices(&self, locals: &[Transform], root: Mat4, out: &mut Vec<Mat4>) {
        out.clear();
        out.resize(self.len(), Mat4::IDENTITY);
        for &node in &self.order {
            let parent = match self.parents[node] {
                Some(parent) => out[parent],
                None => root,
            };
            out[node] = parent * locals[node].matrix();
        }
    }

    pub fn rest_world(&self) -> Vec<Mat4> {
        let mut out = Vec::new();
        self.world_matrices(&self.rest, Mat4::IDENTITY, &mut out);
        out
    }
}

/// One instant of a humanoid animation, in normalized space.
#[derive(Clone, Debug, PartialEq)]
pub struct HumanoidPose {
    /// Rotation of each bone relative to its humanoid parent. Identity is the T-pose.
    pub rotations: [Quat; HumanBone::COUNT],
    /// Hips position in units of the avatar's own hips height: `(0, 1, 0)` is standing.
    pub hips: Vec3,
}

impl HumanoidPose {
    /// The T-pose.
    pub fn rest() -> Self {
        Self {
            rotations: [Quat::IDENTITY; HumanBone::COUNT],
            hips: Vec3::Y,
        }
    }

    /// Move this pose toward `target`. 0 leaves it alone, 1 makes it equal.
    pub fn blend_toward(&mut self, target: &HumanoidPose, amount: f32) {
        let amount = amount.clamp(0.0, 1.0);
        for (rotation, goal) in self.rotations.iter_mut().zip(&target.rotations) {
            *rotation = rotation.slerp(*goal, amount);
        }
        self.hips = self.hips.lerp(target.hips, amount);
    }
}

/// A humanoid animation sampled at a fixed rate.
#[derive(Clone, Debug)]
pub struct HumanoidClip {
    pub name: String,
    /// Frames per second of the stored samples.
    pub fps: f32,
    /// Per `HumanBone`: one rotation per frame, or `None` if the clip leaves the bone alone.
    pub rotations: Vec<Option<Vec<Quat>>>,
    /// Hips position per frame, in units of hips height. Never empty.
    pub hips: Vec<Vec3>,
    /// Whether time past the end wraps to the start instead of holding the last frame.
    pub looping: bool,
}

impl HumanoidClip {
    pub fn frames(&self) -> usize {
        self.hips.len()
    }

    /// Seconds from the first frame to the last.
    pub fn duration(&self) -> f32 {
        (self.frames().saturating_sub(1)) as f32 / self.fps
    }

    pub fn sample(&self, time: f32, out: &mut HumanoidPose) {
        let last = self.frames() - 1;
        let duration = self.duration();
        let time = if last == 0 || duration <= 0.0 {
            0.0
        } else if self.looping {
            time.rem_euclid(duration)
        } else {
            time.clamp(0.0, duration)
        };
        let position = time * self.fps;
        let frame = (position.floor() as usize).min(last);
        let next = (frame + 1).min(last);
        let blend = position - frame as f32;

        for (bone, track) in self.rotations.iter().enumerate() {
            out.rotations[bone] = match track {
                Some(frames) => frames[frame].slerp(frames[next], blend),
                None => Quat::IDENTITY,
            };
        }
        out.hips = self.hips[frame].lerp(self.hips[next], blend);
    }
}

/// Binds the humanoid to one avatar's skeleton.
#[derive(Clone, Debug)]
pub struct Rig {
    bones: Vec<RigBone>,
    hips_node: usize,
    /// Model space to the space of the hips' parent node.
    hips_parent_inverse: Mat4,
    /// Rest position of the hips in model space.
    hips_rest: Vec3,
    hips_height: f32,
    faces_negative_z: bool,
}

#[derive(Clone, Debug)]
struct RigBone {
    bone: HumanBone,
    node: usize,
    /// Rest rotation of the node's parent in model space, and its inverse.
    parent_rest: Quat,
    parent_rest_inverse: Quat,
    /// Rest rotation of the node relative to its parent.
    rest: Quat,
    /// Humanoid ancestors this avatar lacks, between the nearest one it has and this bone,
    /// outermost first. Their rotations are applied here so they are not lost.
    missing_ancestors: Vec<HumanBone>,
}

impl Rig {
    /// `humanoid[bone]` is the skeleton node of that bone, if the avatar has it.
    /// `faces_negative_z` is true for VRM 0.x avatars, which look down -Z in their file.
    /// Returns `None` when the avatar has no hips.
    pub fn new(
        skeleton: &Skeleton,
        humanoid: &[Option<usize>; HumanBone::COUNT],
        faces_negative_z: bool,
    ) -> Option<Self> {
        let hips_node = humanoid[HumanBone::Hips.index()]?;
        let rest_world = skeleton.rest_world();
        let parent_world = |node: usize| match skeleton.parents[node] {
            Some(parent) => rest_world[parent],
            None => Mat4::IDENTITY,
        };
        let rotation_of = |matrix: Mat4| matrix.to_scale_rotation_translation().1;

        let mut bones = Vec::new();
        for bone in HumanBone::all() {
            let Some(node) = humanoid[bone.index()] else {
                continue;
            };
            let mut missing_ancestors = Vec::new();
            let mut ancestor = bone.parent();
            while let Some(above) = ancestor {
                if humanoid[above.index()].is_some() {
                    break;
                }
                missing_ancestors.push(above);
                ancestor = above.parent();
            }
            missing_ancestors.reverse();
            let parent_rest = rotation_of(parent_world(node));
            bones.push(RigBone {
                bone,
                node,
                parent_rest,
                parent_rest_inverse: parent_rest.inverse(),
                rest: skeleton.rest[node].rotation,
                missing_ancestors,
            });
        }

        let hips_rest = rest_world[hips_node].w_axis.truncate();
        let hips_height = hips_rest.y;
        Some(Self {
            bones,
            hips_node,
            hips_parent_inverse: parent_world(hips_node).inverse(),
            hips_rest,
            hips_height: if hips_height > 1.0e-4 {
                hips_height
            } else {
                1.0
            },
            faces_negative_z,
        })
    }

    /// Height of the hips above the avatar's origin in its rest pose, in model units.
    pub fn hips_height(&self) -> f32 {
        self.hips_height
    }

    /// Turns the avatar's model space so it faces +Z, like the clips do.
    /// Multiply it on the right of the avatar's world matrix.
    pub fn facing_fix(&self) -> Mat4 {
        if self.faces_negative_z {
            Mat4::from_rotation_y(std::f32::consts::PI)
        } else {
            Mat4::IDENTITY
        }
    }

    /// Local transform of every skeleton node for `pose`. Nodes outside the humanoid
    /// (hair, skirt, accessories) keep their rest transform.
    pub fn apply(&self, skeleton: &Skeleton, pose: &HumanoidPose, locals: &mut Vec<Transform>) {
        locals.clear();
        locals.extend_from_slice(&skeleton.rest);
        for bone in &self.bones {
            let mut rotation = Quat::IDENTITY;
            for ancestor in &bone.missing_ancestors {
                rotation *= pose.rotations[ancestor.index()];
            }
            rotation *= pose.rotations[bone.bone.index()];
            if self.faces_negative_z {
                // The same rotation seen from a model turned half a turn around Y.
                rotation = Quat::from_xyzw(-rotation.x, rotation.y, -rotation.z, rotation.w);
            }
            // From world-aligned axes to the axes this node really has.
            locals[bone.node].rotation =
                (bone.parent_rest_inverse * rotation * bone.parent_rest * bone.rest).normalize();
        }
        // Displacement from standing, so an avatar whose hips rest slightly off its
        // center line keeps that offset.
        let mut moved = (pose.hips - Vec3::Y) * self.hips_height;
        if self.faces_negative_z {
            moved = Vec3::new(-moved.x, moved.y, -moved.z);
        }
        locals[self.hips_node].translation = self
            .hips_parent_inverse
            .transform_point3(self.hips_rest + moved);
    }
}

/// Runtime Verlet simulation for VRM hair/skirt spring bones.
#[derive(Clone, Debug, Default)]
pub struct SpringSim {
    joints: Vec<SpringJoint>,
}

#[derive(Clone, Debug)]
struct SpringJoint {
    node: usize,
    parent: Option<usize>,
    bone_axis: Vec3,
    bone_len: f32,
    stiffness: f32,
    gravity_power: f32,
    gravity_dir: Vec3,
    drag: f32,
    hit_radius: f32,
    collider_groups: Vec<usize>,
    prev_tail: Vec3,
    curr_tail: Vec3,
    initialized: bool,
}

impl SpringSim {
    pub fn new(skeleton: &Skeleton, springs: &[crate::skin::SpringGroup]) -> Self {
        let mut children = vec![Vec::new(); skeleton.len()];
        for (node, parent) in skeleton.parents.iter().enumerate() {
            if let Some(p) = *parent {
                children[p].push(node);
            }
        }
        let mut visited = vec![false; skeleton.len()];
        let mut joints = Vec::new();
        let mut stack = Vec::new();

        for group in springs {
            let stiffness = group.stiffness.clamp(0.0, 4.0);
            let gravity_power = group.gravity_power.clamp(0.0, 2.0);
            let gravity_dir = group.gravity_dir.normalize_or(Vec3::NEG_Y);
            let drag = group.drag_force.clamp(0.0, 0.95);
            let hit_radius = group.hit_radius.max(0.0);

            for &root_bone in &group.bones {
                if root_bone >= skeleton.len() || visited[root_bone] {
                    continue;
                }
                stack.clear();
                stack.push(root_bone);
                while let Some(node) = stack.pop() {
                    if visited[node] {
                        continue;
                    }
                    visited[node] = true;
                    let (bone_axis, bone_len) = match children[node].first().copied() {
                        Some(child) => {
                            let offset = skeleton.rest[child].translation;
                            let len = offset.length();
                            if len > 1.0e-4 {
                                (offset / len, len)
                            } else {
                                (Vec3::NEG_Y, 0.07)
                            }
                        }
                        None => (Vec3::NEG_Y, 0.07),
                    };
                    joints.push(SpringJoint {
                        node,
                        parent: skeleton.parents[node],
                        bone_axis,
                        bone_len,
                        stiffness,
                        gravity_power,
                        gravity_dir,
                        drag,
                        hit_radius,
                        collider_groups: group.collider_groups.clone(),
                        prev_tail: Vec3::ZERO,
                        curr_tail: Vec3::ZERO,
                        initialized: false,
                    });
                    // Push in reverse so children[0] pops first (preorder).
                    for &child in children[node].iter().rev() {
                        stack.push(child);
                    }
                }
            }
        }
        Self { joints }
    }

    pub fn reset(&mut self) {
        for joint in &mut self.joints {
            joint.initialized = false;
        }
    }

    /// Updates spring bone entries in `world` in place after `world_matrices`.
    pub fn step(
        &mut self,
        avatar: &crate::skin::Avatar,
        locals: &[Transform],
        root: Mat4,
        world: &mut [Mat4],
        scale: f32,
        dt: f32,
    ) {
        let skeleton = &avatar.skeleton;
        let collider_groups = &avatar.collider_groups;
        if self.joints.is_empty() || world.len() < skeleton.len() {
            return;
        }
        let step_scale = (dt * 60.0).clamp(0.0, 2.0);
        for joint in &mut self.joints {
            let parent_world = joint.parent.map_or(root, |p| world[p]);
            let base_world = parent_world * locals[joint.node].matrix();
            let head = base_world.w_axis.truncate();
            let len = (joint.bone_len * scale).max(1.0e-4);
            let rest_dir = base_world
                .transform_vector3(joint.bone_axis)
                .normalize_or(Vec3::NEG_Y);

            if !joint.initialized || dt <= 0.0 {
                let tail = head + rest_dir * len;
                joint.prev_tail = tail;
                joint.curr_tail = tail;
                joint.initialized = true;
                world[joint.node] = base_world;
                continue;
            }

            let inertia = (joint.curr_tail - joint.prev_tail).clamp_length_max(0.08 * scale)
                * (1.0 - joint.drag);
            let stiff = rest_dir * (joint.stiffness * step_scale * len * 0.25);
            let gravity = joint.gravity_dir * (joint.gravity_power * step_scale * len * 0.08);
            let mut next_tail = joint.curr_tail + inertia + stiff + gravity;
            next_tail = head + (next_tail - head).normalize_or(rest_dir) * len;

            for &group_idx in &joint.collider_groups {
                let Some(group) = collider_groups.get(group_idx) else {
                    continue;
                };
                for col in group {
                    if col.node >= world.len() {
                        continue;
                    }
                    let center = world[col.node].transform_point3(col.offset);
                    let r = (col.radius + joint.hit_radius) * scale;
                    let diff = next_tail - center;
                    let dist_sq = diff.length_squared();
                    if dist_sq < r * r {
                        let push_dir = diff.normalize_or(Vec3::Y);
                        next_tail = center + push_dir * r;
                        next_tail = head + (next_tail - head).normalize_or(rest_dir) * len;
                    }
                }
            }

            joint.prev_tail = joint.curr_tail;
            joint.curr_tail = next_tail;

            let new_dir = (next_tail - head).normalize_or(rest_dir);
            let delta = Quat::from_rotation_arc(rest_dir, new_dir);
            let (s, r, t) = base_world.to_scale_rotation_translation();
            world[joint.node] =
                Mat4::from_scale_rotation_translation(s, (delta * r).normalize(), t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn node(translation: Vec3) -> Transform {
        Transform {
            translation,
            ..Transform::IDENTITY
        }
    }

    /// root → hips (1 up) → chest (0.5 up) → neck (0.3 up). The avatar has no upper chest.
    /// Listed child-first to check the skeleton sorts them.
    fn avatar() -> (Skeleton, [Option<usize>; HumanBone::COUNT]) {
        let skeleton = Skeleton::new(
            vec!["neck".into(), "chest".into(), "hips".into(), "root".into()],
            vec![Some(1), Some(2), Some(3), None],
            vec![
                node(Vec3::Y * 0.3),
                node(Vec3::Y * 0.5),
                node(Vec3::Y),
                Transform::IDENTITY,
            ],
        )
        .expect("skeleton");
        let mut humanoid = [None; HumanBone::COUNT];
        humanoid[HumanBone::Neck.index()] = Some(0);
        humanoid[HumanBone::Chest.index()] = Some(1);
        humanoid[HumanBone::Hips.index()] = Some(2);
        (skeleton, humanoid)
    }

    fn posed(rig: &Rig, skeleton: &Skeleton, pose: &HumanoidPose) -> Vec<Mat4> {
        let mut locals = Vec::new();
        rig.apply(skeleton, pose, &mut locals);
        let mut world = Vec::new();
        skeleton.world_matrices(&locals, rig.facing_fix(), &mut world);
        world
    }

    fn position(world: &[Mat4], node: usize) -> Vec3 {
        world[node].w_axis.truncate()
    }

    fn assert_near(a: Vec3, b: Vec3) {
        assert!(a.distance(b) < 1.0e-4, "{a} is not {b}");
    }

    #[test]
    fn skeleton_rejects_cycles_and_orders_parents_first() {
        let (skeleton, _) = avatar();
        let world = skeleton.rest_world();
        assert_near(position(&world, 0), Vec3::Y * 1.8);
        let cycle = Skeleton::new(
            vec!["a".into(), "b".into()],
            vec![Some(1), Some(0)],
            vec![Transform::IDENTITY; 2],
        );
        assert!(cycle.is_err());
    }

    #[test]
    fn rest_pose_leaves_the_avatar_as_it_is() {
        let (skeleton, humanoid) = avatar();
        let rig = Rig::new(&skeleton, &humanoid, false).expect("rig");
        assert_eq!(rig.hips_height(), 1.0);
        let world = posed(&rig, &skeleton, &HumanoidPose::rest());
        assert_near(position(&world, 2), Vec3::Y);
        assert_near(position(&world, 0), Vec3::Y * 1.8);
    }

    #[test]
    fn bending_forward_goes_toward_plus_z_whichever_way_the_file_faces() {
        let (skeleton, humanoid) = avatar();
        let mut pose = HumanoidPose::rest();
        // A quarter turn around X tips +Y over to +Z: a bow, for a body facing +Z.
        pose.rotations[HumanBone::Hips.index()] = Quat::from_rotation_x(FRAC_PI_2);
        pose.hips = Vec3::new(0.25, 1.0, 0.5);
        for faces_negative_z in [false, true] {
            let rig = Rig::new(&skeleton, &humanoid, faces_negative_z).expect("rig");
            let world = posed(&rig, &skeleton, &pose);
            assert_near(position(&world, 2), Vec3::new(0.25, 1.0, 0.5));
            assert_near(position(&world, 0), Vec3::new(0.25, 1.0, 0.5 + 0.8));
        }
    }

    #[test]
    fn a_bone_the_avatar_lacks_still_turns_what_hangs_from_it() {
        let (skeleton, humanoid) = avatar();
        let rig = Rig::new(&skeleton, &humanoid, false).expect("rig");
        let mut pose = HumanoidPose::rest();
        // The clip bends at the upper chest, which this avatar does not have.
        pose.rotations[HumanBone::UpperChest.index()] = Quat::from_rotation_x(FRAC_PI_2);
        let mut locals = Vec::new();
        rig.apply(&skeleton, &pose, &mut locals);
        // The neck, next bone down, takes the bend.
        let neck_axis = locals[0].rotation * Vec3::Y;
        assert_near(neck_axis, Vec3::Z);
        assert_near(locals[1].rotation * Vec3::Y, Vec3::Y);
    }

    #[test]
    fn rig_handles_bones_whose_rest_axes_are_not_the_world_axes() {
        // Same avatar, but the chest node is stored rolled a quarter turn around Y,
        // and the neck's offset is expressed in those rolled axes.
        let (mut skeleton, humanoid) = avatar();
        skeleton.rest[1].rotation = Quat::from_rotation_y(FRAC_PI_2);
        let rig = Rig::new(&skeleton, &humanoid, false).expect("rig");
        let mut pose = HumanoidPose::rest();
        pose.rotations[HumanBone::Neck.index()] = Quat::from_rotation_x(FRAC_PI_2);
        let world = posed(&rig, &skeleton, &pose);
        // The neck still tips toward +Z in the world. Its own origin does not move.
        assert_near(position(&world, 0), Vec3::Y * 1.8);
        assert_near(world[0].transform_vector3(Vec3::Y), Vec3::Z);
    }

    #[test]
    fn clips_interpolate_hold_and_loop() {
        let turn = |angle: f32| Quat::from_rotation_z(angle);
        let mut rotations = vec![None; HumanBone::COUNT];
        rotations[HumanBone::Head.index()] = Some(vec![turn(0.0), turn(1.0), turn(0.0)]);
        let mut clip = HumanoidClip {
            name: "nod".into(),
            fps: 10.0,
            rotations,
            hips: vec![Vec3::Y, Vec3::Y * 2.0, Vec3::Y],
            looping: false,
        };
        assert!((clip.duration() - 0.2).abs() < 1.0e-6);
        let mut pose = HumanoidPose::rest();

        clip.sample(0.05, &mut pose);
        assert_near(pose.hips, Vec3::Y * 1.5);
        let head = pose.rotations[HumanBone::Head.index()];
        assert!(head.angle_between(turn(0.5)) < 1.0e-4);
        assert_eq!(pose.rotations[HumanBone::Hips.index()], Quat::IDENTITY);

        // Past the end: hold the last frame, or wrap around.
        clip.sample(0.25, &mut pose);
        assert_near(pose.hips, Vec3::Y);
        clip.looping = true;
        clip.sample(0.25, &mut pose);
        assert_near(pose.hips, Vec3::Y * 1.5);
    }

    #[test]
    fn blending_meets_the_target() {
        let mut pose = HumanoidPose::rest();
        let mut target = HumanoidPose::rest();
        target.rotations[HumanBone::Spine.index()] = Quat::from_rotation_y(1.0);
        target.hips = Vec3::new(0.0, 0.5, 0.0);
        pose.blend_toward(&target, 0.5);
        let spine = pose.rotations[HumanBone::Spine.index()];
        assert!(spine.angle_between(Quat::from_rotation_y(0.5)) < 1.0e-4);
        assert_near(pose.hips, Vec3::new(0.0, 0.75, 0.0));
        pose.blend_toward(&target, 1.0);
        let spine = pose.rotations[HumanBone::Spine.index()];
        assert!(spine.angle_between(Quat::from_rotation_y(1.0)) < 1.0e-4);
    }
}
