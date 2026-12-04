//! VRM animation (`.vrma`, glTF `VRMC_vrm_animation`) loader.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, ensure, Context, Result};
use glam::{Quat, Vec3};
use motor_core::{HumanBone, HumanoidClip};

use crate::fbx_anim::ClipOptions;
use crate::gltf::Glb;

pub fn load_vrma_clip(path: &Path, options: &ClipOptions) -> Result<HumanoidClip> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse_vrma_clip(&bytes, &name, options)
        .with_context(|| format!("cannot load vrma {}", path.display()))
}

pub fn parse_vrma_clip(bytes: &[u8], name: &str, options: &ClipOptions) -> Result<HumanoidClip> {
    let glb = Glb::parse(bytes)?;
    let vrma = &glb.json["extensions"]["VRMC_vrm_animation"];
    ensure!(
        vrma.is_object(),
        "not a VRMA file (missing VRMC_vrm_animation)"
    );

    let mut node_to_bone: HashMap<usize, HumanBone> = HashMap::new();
    if let Some(bones) = vrma["humanoid"]["humanBones"].as_object() {
        for (bone_name, entry) in bones {
            if let (Some(bone), Some(node)) = (
                HumanBone::from_name(bone_name),
                entry["node"].as_u64().map(|n| n as usize),
            ) {
                node_to_bone.insert(node, bone);
            }
        }
    }
    let hips_node = node_to_bone
        .iter()
        .find_map(|(&node, &bone)| (bone == HumanBone::Hips).then_some(node));

    let anim = glb
        .array("animations")
        .first()
        .ok_or_else(|| anyhow!("VRMA has no animations"))?;
    let samplers = anim["samplers"]
        .as_array()
        .ok_or_else(|| anyhow!("VRMA animation has no samplers"))?;
    let channels = anim["channels"]
        .as_array()
        .ok_or_else(|| anyhow!("VRMA animation has no channels"))?;

    #[derive(Clone)]
    struct Track<T> {
        times: Vec<f32>,
        values: Vec<T>,
    }
    let mut rot_tracks: Vec<Option<Track<Quat>>> = vec![None; HumanBone::COUNT];
    let mut hips_track: Option<Track<Vec3>> = None;
    let mut duration = 0.0f32;

    for ch in channels {
        let target = &ch["target"];
        let Some(node) = target["node"].as_u64().map(|n| n as usize) else {
            continue;
        };
        let Some(path) = target["path"].as_str() else {
            continue;
        };
        let Some(sampler_idx) = ch["sampler"].as_u64().map(|s| s as usize) else {
            continue;
        };
        let Some(sampler) = samplers.get(sampler_idx) else {
            continue;
        };
        let Some(in_acc) = sampler["input"].as_u64().map(|i| i as usize) else {
            continue;
        };
        let Some(out_acc) = sampler["output"].as_u64().map(|i| i as usize) else {
            continue;
        };
        let times = glb.floats(in_acc, 1)?;
        if let Some(&last) = times.last() {
            duration = duration.max(last);
        }
        match path {
            "rotation" => {
                if let Some(&bone) = node_to_bone.get(&node) {
                    let raw = glb.floats(out_acc, 4)?;
                    let values = raw
                        .chunks_exact(4)
                        .map(|c| Quat::from_xyzw(c[0], c[1], c[2], c[3]).normalize())
                        .collect();
                    rot_tracks[bone.index()] = Some(Track { times, values });
                }
            }
            "translation" if Some(node) == hips_node => {
                let raw = glb.floats(out_acc, 3)?;
                let values = raw
                    .chunks_exact(3)
                    .map(|c| Vec3::new(c[0], c[1], c[2]))
                    .collect();
                hips_track = Some(Track { times, values });
            }
            _ => {}
        }
    }

    let fps = 30.0f32;
    let (start_t, end_t) = match options.range {
        Some((s, e)) => (s.max(0.0), e.min(duration).max(s)),
        None => (0.0, duration),
    };
    let span = (end_t - start_t).max(0.0);
    let frames = ((span * fps).round() as usize + 1).max(2);

    let mut rotations = vec![None; HumanBone::COUNT];
    for (bone_idx, track) in rot_tracks.iter().enumerate() {
        let Some(tr) = track else { continue };
        let mut samples = Vec::with_capacity(frames);
        for f in 0..frames {
            let t = start_t + (f as f32 / (frames - 1) as f32) * span;
            let idx = tr.times.partition_point(|&x| x <= t);
            let q = if idx == 0 {
                tr.values[0]
            } else if idx >= tr.times.len() {
                tr.values[tr.values.len() - 1]
            } else {
                let t0 = tr.times[idx - 1];
                let t1 = tr.times[idx];
                let a = (t - t0) / (t1 - t0).max(1.0e-6);
                tr.values[idx - 1].slerp(tr.values[idx], a)
            };
            samples.push(q);
        }
        rotations[bone_idx] = Some(samples);
    }

    let hips_rest_y = hips_node
        .and_then(|n| glb.array("nodes").get(n))
        .and_then(|n| n["translation"].as_array())
        .and_then(|a| a.get(1).and_then(|v| v.as_f64()))
        .map(|y| y as f32)
        .filter(|&y| y > 0.05)
        .unwrap_or(1.0);

    let mut hips = Vec::with_capacity(frames);
    let mut base_xz = Vec3::ZERO;
    for f in 0..frames {
        let t = start_t + (f as f32 / (frames - 1) as f32) * span;
        let p = match &hips_track {
            Some(tr) if !tr.values.is_empty() => {
                let idx = tr.times.partition_point(|&x| x <= t);
                let v = if idx == 0 {
                    tr.values[0]
                } else if idx >= tr.times.len() {
                    tr.values[tr.values.len() - 1]
                } else {
                    let t0 = tr.times[idx - 1];
                    let t1 = tr.times[idx];
                    let a = (t - t0) / (t1 - t0).max(1.0e-6);
                    tr.values[idx - 1].lerp(tr.values[idx], a)
                };
                v / hips_rest_y
            }
            _ => Vec3::Y,
        };
        if f == 0 {
            base_xz = Vec3::new(p.x, 0.0, p.z);
        }
        let mut out = p;
        if options.in_place {
            out.x -= base_xz.x;
            out.z -= base_xz.z;
        }
        if options.hold_height {
            out.y = 1.0;
        }
        hips.push(out);
    }

    Ok(HumanoidClip {
        name: name.to_owned(),
        fps,
        rotations,
        hips,
        looping: options.looping,
    })
}
