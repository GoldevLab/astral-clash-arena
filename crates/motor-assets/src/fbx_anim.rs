//! Skeletal animation from an FBX file, retargeted to the VRM humanoid.
//!
//! Written against Mixamo exports: the bones are named `mixamorig:Hips` and so on, the
//! file's default pose is the T-pose, and the hips hang from the scene root. Other FBX
//! rigs would need their own bone-name table.
//!
//! The conversion is the one `.vrma` uses. For a bone with world rest rotation `W` whose
//! parent has world rest rotation `P`, a local rotation `q` becomes `P * q * W⁻¹`: the
//! same turn expressed in axes that line up with the world in the T-pose.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, ensure, Context, Result};
use glam::{DQuat, DVec3, Quat, Vec3};
use motor_core::{HumanBone, HumanoidClip};

use crate::fbx::{self, Node, Property};

/// FBX measures time in these units.
const TICKS_PER_SECOND: f64 = 46_186_158_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipOptions {
    /// Time past the end wraps around instead of holding the last frame.
    pub looping: bool,
    /// Remove the horizontal travel of the hips, keeping their sway. For walks and runs
    /// that move forward in the file but are moved by the game.
    pub in_place: bool,
    /// Keep the hips at standing height. For jumps and falls, whose height comes from
    /// the game's physics.
    pub hold_height: bool,
    /// Keep only this span, in seconds from the start of the animation.
    pub range: Option<(f32, f32)>,
}

pub fn load_fbx_clip(path: &Path, options: &ClipOptions) -> Result<HumanoidClip> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse_fbx_clip(&bytes, &name, options)
        .with_context(|| format!("cannot load animation {}", path.display()))
}

pub fn parse_fbx_clip(bytes: &[u8], name: &str, options: &ClipOptions) -> Result<HumanoidClip> {
    let document = fbx::parse(bytes)?;
    let scene = Scene::read(&document.root)?;
    let mut clip = scene.clip(name)?;
    apply_options(&mut clip, options)?;
    Ok(clip)
}

struct Model {
    name: String,
    parent: Option<i64>,
    pre_rotation: DQuat,
    post_rotation_inverse: DQuat,
    rotation_order: i64,
    /// `Lcl Rotation` and `Lcl Translation` as stored on the model: the default pose.
    rotation: [f64; 3],
    translation: [f64; 3],
    rotation_curves: Option<i64>,
    translation_curves: Option<i64>,
}

/// An `AnimationCurveNode`: up to three curves driving one vector property.
#[derive(Default)]
struct CurveNode {
    defaults: [Option<f64>; 3],
    curves: [Option<i64>; 3],
}

struct Curve {
    times: Vec<i64>,
    values: Vec<f32>,
}

impl Curve {
    fn sample(&self, time: i64) -> f64 {
        let after = self.times.partition_point(|t| *t <= time);
        if after == 0 {
            return self.values[0] as f64;
        }
        if after == self.times.len() {
            return self.values[after - 1] as f64;
        }
        let (t0, t1) = (self.times[after - 1], self.times[after]);
        let (v0, v1) = (self.values[after - 1] as f64, self.values[after] as f64);
        let blend = (time - t0) as f64 / (t1 - t0).max(1) as f64;
        v0 + (v1 - v0) * blend
    }
}

struct Scene {
    models: HashMap<i64, Model>,
    curve_nodes: HashMap<i64, CurveNode>,
    curves: HashMap<i64, Curve>,
}

impl Scene {
    fn read(root: &Node) -> Result<Self> {
        let objects = root
            .child("Objects")
            .ok_or_else(|| anyhow!("the FBX file has no Objects"))?;
        let mut scene = Scene {
            models: HashMap::new(),
            curve_nodes: HashMap::new(),
            curves: HashMap::new(),
        };
        for object in &objects.children {
            let Some(id) = object.properties.first().and_then(Property::as_i64) else {
                continue;
            };
            match object.name.as_str() {
                "Model" => {
                    scene.models.insert(id, read_model(object));
                }
                "AnimationCurveNode" => {
                    let mut node = CurveNode::default();
                    for (axis, key) in ["d|X", "d|Y", "d|Z"].into_iter().enumerate() {
                        node.defaults[axis] = object
                            .property70(key)
                            .and_then(|values| values.first())
                            .and_then(Property::as_f64);
                    }
                    scene.curve_nodes.insert(id, node);
                }
                "AnimationCurve" => {
                    if let Some(curve) = read_curve(object) {
                        scene.curves.insert(id, curve);
                    }
                }
                _ => {}
            }
        }

        let connections = root
            .child("Connections")
            .ok_or_else(|| anyhow!("the FBX file has no Connections"))?;
        for connection in connections.children_named("C") {
            let p = &connection.properties;
            let (Some(kind), Some(child), Some(parent)) = (
                p.first().and_then(Property::as_str),
                p.get(1).and_then(Property::as_i64),
                p.get(2).and_then(Property::as_i64),
            ) else {
                continue;
            };
            let property = p.get(3).and_then(Property::as_str);
            match (kind, property) {
                ("OO", _) => {
                    if scene.models.contains_key(&parent) {
                        if let Some(model) = scene.models.get_mut(&child) {
                            model.parent = Some(parent);
                        }
                    }
                }
                ("OP", Some(property)) => {
                    if let Some(model) = scene.models.get_mut(&parent) {
                        if scene.curve_nodes.contains_key(&child) {
                            match property {
                                "Lcl Rotation" => model.rotation_curves = Some(child),
                                "Lcl Translation" => model.translation_curves = Some(child),
                                _ => {}
                            }
                        }
                    } else if let Some(node) = scene.curve_nodes.get_mut(&parent) {
                        let axis = match property {
                            "d|X" => 0,
                            "d|Y" => 1,
                            "d|Z" => 2,
                            _ => continue,
                        };
                        if scene.curves.contains_key(&child) {
                            node.curves[axis] = Some(child);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(scene)
    }

    /// Value of a curve node's three channels at `time`. A channel without a curve uses
    /// the node's default, then `fallback`.
    fn channels(&self, node: Option<i64>, fallback: [f64; 3], time: i64) -> [f64; 3] {
        let Some(node) = node.and_then(|id| self.curve_nodes.get(&id)) else {
            return fallback;
        };
        std::array::from_fn(|axis| {
            node.curves[axis]
                .and_then(|id| self.curves.get(&id))
                .map(|curve| curve.sample(time))
                .or(node.defaults[axis])
                .unwrap_or(fallback[axis])
        })
    }

    fn local_rotation(&self, model: &Model, euler_degrees: [f64; 3]) -> DQuat {
        model.pre_rotation
            * euler_rotation(euler_degrees, model.rotation_order)
            * model.post_rotation_inverse
    }

    /// World rotation and position of a model in the file's default pose.
    fn rest_world(&self, id: i64, depth: usize) -> Result<(DQuat, DVec3)> {
        ensure!(depth < 256, "the FBX bone hierarchy has a cycle");
        let model = &self.models[&id];
        let (parent_rotation, parent_position) = match model.parent {
            Some(parent) => self.rest_world(parent, depth + 1)?,
            None => (DQuat::IDENTITY, DVec3::ZERO),
        };
        Ok((
            parent_rotation * self.local_rotation(model, model.rotation),
            parent_position + parent_rotation * DVec3::from_array(model.translation),
        ))
    }

    fn clip(&self, name: &str) -> Result<HumanoidClip> {
        // The humanoid bones this file drives.
        let mut bones: Vec<(HumanBone, i64)> = Vec::new();
        for (id, model) in &self.models {
            let short = model.name.rsplit(':').next().unwrap_or(&model.name);
            if let Some(bone) = HumanBone::from_mixamo_name(short) {
                ensure!(
                    !bones.iter().any(|(other, _)| *other == bone),
                    "two bones in the file map to {}",
                    bone.name()
                );
                bones.push((bone, *id));
            }
        }
        bones.sort();
        let hips = bones
            .iter()
            .find(|(bone, _)| *bone == HumanBone::Hips)
            .map(|(_, id)| *id)
            .ok_or_else(|| anyhow!("no hips bone found (expected a Mixamo rig)"))?;

        // Time span and frame rate, from the keys themselves.
        let animated: Vec<&Curve> = self.curves.values().filter(|c| c.times.len() > 1).collect();
        ensure!(!animated.is_empty(), "the FBX file has no animation keys");
        // `animated` is non-empty and every curve in it has more than one key.
        let start = animated
            .iter()
            .map(|c| c.times[0])
            .min()
            .expect("animated is non-empty");
        let end = animated
            .iter()
            .map(|c| *c.times.last().expect("a curve with keys has a last time"))
            .max()
            .expect("animated is non-empty");
        let step = animated
            .iter()
            .flat_map(|c| c.times.windows(2).map(|pair| pair[1] - pair[0]))
            .filter(|step| *step > 0)
            .min()
            .ok_or_else(|| anyhow!("the animation keys do not advance in time"))?;
        let fps = (TICKS_PER_SECOND / step as f64).round().clamp(1.0, 240.0);
        let frames = ((end - start) as f64 / TICKS_PER_SECOND * fps).round() as usize + 1;
        ensure!(frames <= 100_000, "the animation has {frames} frames");

        // How far below the hips the lowest bone is in the T-pose: the hips height.
        // Measured this way because the hips' own default position may be the first
        // frame of the animation instead of the standing height.
        let (_, hips_rest) = self.rest_world(hips, 0)?;
        let mut hips_height: f64 = 0.0;
        for id in self.models.keys() {
            if self.descends_from(*id, hips) {
                let (_, position) = self.rest_world(*id, 0)?;
                hips_height = hips_height.max(hips_rest.y - position.y);
            }
        }
        ensure!(
            hips_height > 1.0e-6,
            "cannot measure the rig: no legs under the hips"
        );
        let hips_model = &self.models[&hips];
        let hips_parent_rotation = match hips_model.parent {
            Some(parent) => self.rest_world(parent, 0)?.0,
            None => DQuat::IDENTITY,
        };

        let mut clip = HumanoidClip {
            name: name.to_owned(),
            fps: fps as f32,
            rotations: vec![None; HumanBone::COUNT],
            hips: Vec::with_capacity(frames),
            looping: false,
        };
        let time_of = |frame: usize| start + (frame as f64 / fps * TICKS_PER_SECOND).round() as i64;

        for frame in 0..frames {
            let position = self.channels(
                hips_model.translation_curves,
                hips_model.translation,
                time_of(frame),
            );
            let world = hips_parent_rotation * DVec3::from_array(position) / hips_height;
            clip.hips.push(world.as_vec3());
        }

        for (bone, id) in bones {
            let model = &self.models[&id];
            if model.rotation_curves.is_none() {
                continue;
            }
            let (rest_world, _) = self.rest_world(id, 0)?;
            let rest_world_inverse = rest_world.inverse();
            let parent_rest = match model.parent {
                Some(parent) => self.rest_world(parent, 0)?.0,
                None => DQuat::IDENTITY,
            };
            let mut track: Vec<Quat> = Vec::with_capacity(frames);
            for frame in 0..frames {
                let euler = self.channels(model.rotation_curves, model.rotation, time_of(frame));
                let local = self.local_rotation(model, euler);
                let mut rotation = (parent_rest * local * rest_world_inverse)
                    .normalize()
                    .as_quat();
                // q and -q are the same rotation; keep neighbours on the same side so
                // interpolating between them takes the short way.
                if track
                    .last()
                    .is_some_and(|previous| previous.dot(rotation) < 0.0)
                {
                    rotation = -rotation;
                }
                track.push(rotation);
            }
            clip.rotations[bone.index()] = Some(track);
        }
        Ok(clip)
    }

    fn descends_from(&self, mut id: i64, ancestor: i64) -> bool {
        for _ in 0..256 {
            if id == ancestor {
                return true;
            }
            match self.models[&id].parent {
                Some(parent) => id = parent,
                None => return false,
            }
        }
        false
    }
}

fn read_model(object: &Node) -> Model {
    let vector = |name: &str| -> Option<[f64; 3]> {
        let values = object.property70(name)?;
        Some([
            values.first()?.as_f64()?,
            values.get(1)?.as_f64()?,
            values.get(2)?.as_f64()?,
        ])
    };
    // "mixamorig:Hips\0\x01Model": the name ends at the first NUL.
    let name = object
        .properties
        .get(1)
        .and_then(Property::as_str)
        .unwrap_or("")
        .split('\0')
        .next()
        .unwrap_or("")
        .to_owned();
    // Pre- and post-rotation are always in XYZ order, whatever the model's own order.
    let fixed = |name: &str| vector(name).map_or(DQuat::IDENTITY, |v| euler_rotation(v, 0));
    Model {
        name,
        parent: None,
        pre_rotation: fixed("PreRotation"),
        post_rotation_inverse: fixed("PostRotation").inverse(),
        rotation_order: object
            .property70("RotationOrder")
            .and_then(|values| values.first())
            .and_then(Property::as_i64)
            .unwrap_or(0),
        rotation: vector("Lcl Rotation").unwrap_or([0.0; 3]),
        translation: vector("Lcl Translation").unwrap_or([0.0; 3]),
        rotation_curves: None,
        translation_curves: None,
    }
}

fn read_curve(object: &Node) -> Option<Curve> {
    let times = match object.child("KeyTime")?.properties.first()? {
        Property::I64s(times) => times.clone(),
        _ => return None,
    };
    let values = match object.child("KeyValueFloat")?.properties.first()? {
        Property::F32s(values) => values.clone(),
        Property::F64s(values) => values.iter().map(|v| *v as f32).collect(),
        _ => return None,
    };
    (!times.is_empty() && times.len() == values.len()).then_some(Curve { times, values })
}

/// FBX Euler angles in degrees. The order names which axis turns first, so order
/// XYZ (0) is the matrix product `Rz * Ry * Rx`.
fn euler_rotation(degrees: [f64; 3], order: i64) -> DQuat {
    let x = DQuat::from_rotation_x(degrees[0].to_radians());
    let y = DQuat::from_rotation_y(degrees[1].to_radians());
    let z = DQuat::from_rotation_z(degrees[2].to_radians());
    match order {
        1 => y * z * x, // XZY
        2 => x * z * y, // YZX
        3 => z * x * y, // YXZ
        4 => y * x * z, // ZXY
        5 => x * y * z, // ZYX
        _ => z * y * x, // XYZ, and spheric XYZ which Mixamo does not use
    }
}

fn apply_options(clip: &mut HumanoidClip, options: &ClipOptions) -> Result<()> {
    if let Some((from, to)) = options.range {
        ensure!(from >= 0.0 && to > from, "bad clip range {from}..{to}");
        let last = clip.frames() - 1;
        let first = ((from * clip.fps).round() as usize).min(last);
        let end = ((to * clip.fps).round() as usize).clamp(first, last);
        clip.hips = clip.hips[first..=end].to_vec();
        for track in clip.rotations.iter_mut().flatten() {
            *track = track[first..=end].to_vec();
        }
    }
    let last = clip.frames() - 1;
    if options.in_place {
        // Subtract the straight line from the first frame to the last. What is left is
        // the sway around that line, which starts and ends at zero.
        let (from, to) = (clip.hips[0], clip.hips[last]);
        for (frame, hips) in clip.hips.iter_mut().enumerate() {
            let along = if last == 0 {
                0.0
            } else {
                frame as f32 / last as f32
            };
            let line = from.lerp(to, along);
            *hips = Vec3::new(hips.x - line.x, hips.y, hips.z - line.z);
        }
    }
    if options.hold_height {
        for hips in &mut clip.hips {
            hips.y = 1.0;
        }
    }
    clip.looping = options.looping;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fbx::tests::{p_f32s, p_f64, p_i64, p_i64s, p_str, Writer};

    const SECOND: i64 = TICKS_PER_SECOND as i64;

    fn vector_property(w: &mut Writer, name: &str, value: [f64; 3]) {
        w.node(
            "P",
            &[
                p_str(name),
                p_str(""),
                p_str(""),
                p_str("A"),
                p_f64(value[0]),
                p_f64(value[1]),
                p_f64(value[2]),
            ],
            |_| {},
        );
    }

    fn model(w: &mut Writer, id: i64, name: &str, pre: [f64; 3], translation: [f64; 3]) {
        let full = format!("mixamorig:{name}\0\u{1}Model");
        w.node(
            "Model",
            &[p_i64(id), p_str(&full), p_str("LimbNode")],
            |w| {
                w.node("Properties70", &[], |w| {
                    vector_property(w, "PreRotation", pre);
                    vector_property(w, "Lcl Translation", translation);
                });
            },
        );
    }

    fn curve(w: &mut Writer, id: i64, values: &[f32]) {
        let times: Vec<i64> = (0..values.len() as i64).map(|i| i * SECOND / 30).collect();
        w.node("AnimationCurve", &[p_i64(id)], |w| {
            w.node("KeyTime", &[p_i64s(&times, true)], |_| {});
            w.node("KeyValueFloat", &[p_f32s(values, true)], |_| {});
        });
    }

    fn connect(w: &mut Writer, kind: &str, child: i64, parent: i64, property: Option<&str>) {
        let mut properties = vec![p_str(kind), p_i64(child), p_i64(parent)];
        if let Some(property) = property {
            properties.push(p_str(property));
        }
        w.node("C", &properties, |_| {});
    }

    /// Hips 100 up with a leg 90 long and a foot 10 below it. The leg bone is stored
    /// pointing along its own +Y while hanging down, as Mixamo does: a pre-rotation of
    /// half a turn around Z. Over three frames the leg swings a quarter turn around
    /// its own X, and the hips drift forward and bob.
    fn sample() -> Vec<u8> {
        let mut w = Writer::new(7700);
        w.node("Objects", &[], |w| {
            model(w, 1, "Hips", [0.0; 3], [0.0, 100.0, 0.0]);
            model(w, 2, "LeftUpLeg", [0.0, 0.0, 180.0], [10.0, 0.0, 0.0]);
            model(w, 3, "LeftLeg", [0.0; 3], [0.0, 90.0, 0.0]);
            model(w, 4, "LeftFoot", [0.0; 3], [0.0, 10.0, 0.0]);
            // Rotation of the leg, then translation of the hips, with their defaults.
            for (id, default_y) in [(10, 0.0), (11, 100.0)] {
                w.node("AnimationCurveNode", &[p_i64(id)], |w| {
                    w.node("Properties70", &[], |w| {
                        for (key, value) in [("d|X", 0.0), ("d|Y", default_y), ("d|Z", 0.0)] {
                            w.node(
                                "P",
                                &[p_str(key), p_str(""), p_str(""), p_str("A"), p_f64(value)],
                                |_| {},
                            );
                        }
                    });
                });
            }
            curve(w, 20, &[0.0, 45.0, 90.0]); // leg rotation X
            curve(w, 21, &[100.0, 50.0, 100.0]); // hips Y
            curve(w, 22, &[0.0, 30.0, 60.0]); // hips Z
        });
        w.node("Connections", &[], |w| {
            connect(w, "OO", 1, 0, None);
            connect(w, "OO", 2, 1, None);
            connect(w, "OO", 3, 2, None);
            connect(w, "OO", 4, 3, None);
            connect(w, "OP", 10, 2, Some("Lcl Rotation"));
            connect(w, "OP", 11, 1, Some("Lcl Translation"));
            connect(w, "OP", 20, 10, Some("d|X"));
            connect(w, "OP", 21, 11, Some("d|Y"));
            connect(w, "OP", 22, 11, Some("d|Z"));
        });
        w.end_list();
        w.bytes
    }

    #[test]
    fn retargets_a_mixamo_style_rig_to_world_aligned_axes() {
        let clip = parse_fbx_clip(&sample(), "swing", &ClipOptions::default()).expect("clip");
        assert_eq!(clip.frames(), 3);
        assert_eq!(clip.fps, 30.0);

        // Hips height is the 100 units from the hips down to the foot.
        assert!(clip.hips[0].distance(Vec3::Y) < 1.0e-5);
        assert!(clip.hips[1].distance(Vec3::new(0.0, 0.5, 0.3)) < 1.0e-5);

        // Only the leg is animated.
        let leg = clip.rotations[HumanBone::LeftUpperLeg.index()]
            .as_ref()
            .expect("leg track");
        assert!(clip.rotations[HumanBone::Hips.index()].is_none());
        assert!(leg[0].angle_between(Quat::IDENTITY) < 1.0e-5);
        // The bone turns +90° around its own X, which points along world -X because of
        // the half turn in its rest pose. Seen from the world that is -90° around X:
        // the leg, hanging along -Y, swings forward to point at +Z.
        let swung = leg[2] * Vec3::NEG_Y;
        assert!(swung.distance(Vec3::Z) < 1.0e-5, "leg points at {swung}");
        assert!(leg[1].angle_between(Quat::from_rotation_x(-45f32.to_radians())) < 1.0e-5);
    }

    #[test]
    fn options_cut_pin_and_loop() {
        let options = ClipOptions {
            looping: true,
            in_place: true,
            hold_height: false,
            range: None,
        };
        let clip = parse_fbx_clip(&sample(), "swing", &options).expect("clip");
        assert!(clip.looping);
        // The forward drift is gone, the bob stays.
        for hips in &clip.hips {
            assert!(hips.z.abs() < 1.0e-5);
        }
        assert!((clip.hips[1].y - 0.5).abs() < 1.0e-5);

        let held = ClipOptions {
            hold_height: true,
            range: Some((1.0 / 30.0, 2.0 / 30.0)),
            ..ClipOptions::default()
        };
        let clip = parse_fbx_clip(&sample(), "swing", &held).expect("clip");
        assert_eq!(clip.frames(), 2);
        assert_eq!(clip.hips[0].y, 1.0);
        assert!((clip.hips[0].z - 0.3).abs() < 1.0e-5);
        let leg = clip.rotations[HumanBone::LeftUpperLeg.index()]
            .as_ref()
            .unwrap();
        assert_eq!(leg.len(), 2);
    }

    #[test]
    fn euler_orders_apply_the_named_axis_first() {
        // XYZ: turn around X first, then Y. +Z goes to -Y, and stays there under Y.
        let xyz = euler_rotation([90.0, 90.0, 0.0], 0);
        assert!((xyz * DVec3::Z).distance(DVec3::NEG_Y) < 1.0e-9);
        // ZYX: turn around Y first, then X. +Z goes to +X, and stays there under X.
        let zyx = euler_rotation([90.0, 90.0, 0.0], 5);
        assert!((zyx * DVec3::Z).distance(DVec3::X) < 1.0e-9);
    }
}
