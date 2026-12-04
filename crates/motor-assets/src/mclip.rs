//! Compact zlib-compressed binary format (`.mclip`) for [`HumanoidClip`].
//! Turns 1–16 MB Mixamo FBX files into ~15–40 KB web-ready clips.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use glam::{Quat, Vec3};
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;
use motor_core::{HumanBone, HumanoidClip};

const MAGIC: &[u8; 8] = b"MCLIP01\0";

pub fn load_mclip(path: &Path) -> Result<HumanoidClip> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    parse_mclip(&bytes).with_context(|| format!("cannot decode {}", path.display()))
}

pub fn encode_mclip(clip: &HumanoidClip) -> Vec<u8> {
    let frames = clip.frames();
    let mut mask = 0u64;
    for (bone, track) in clip.rotations.iter().enumerate() {
        if track.is_some() && bone < 64 {
            mask |= 1u64 << bone;
        }
    }
    let name_bytes = clip.name.as_bytes();
    let name_len = name_bytes.len().min(u16::MAX as usize);
    let active_bones = mask.count_ones() as usize;
    let mut raw = Vec::with_capacity(19 + name_len + frames * (12 + active_bones * 8));
    raw.extend_from_slice(&clip.fps.to_le_bytes());
    raw.push(u8::from(clip.looping));
    raw.extend_from_slice(&(frames as u32).to_le_bytes());
    raw.extend_from_slice(&(name_len as u16).to_le_bytes());
    raw.extend_from_slice(&name_bytes[..name_len]);
    raw.extend_from_slice(&mask.to_le_bytes());

    for hip in &clip.hips {
        raw.extend_from_slice(&hip.x.to_le_bytes());
        raw.extend_from_slice(&hip.y.to_le_bytes());
        raw.extend_from_slice(&hip.z.to_le_bytes());
    }
    for (bone, track) in clip.rotations.iter().enumerate() {
        if bone >= 64 {
            continue;
        }
        let Some(samples) = track else { continue };
        for q in samples {
            let n = q.normalize();
            for c in [n.x, n.y, n.z, n.w] {
                let q16 = (c.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                raw.extend_from_slice(&q16.to_le_bytes());
            }
        }
    }

    let compressed = compress_to_vec_zlib(&raw, 6);
    let mut out = Vec::with_capacity(MAGIC.len() + compressed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&compressed);
    out
}

pub fn parse_mclip(bytes: &[u8]) -> Result<HumanoidClip> {
    ensure!(bytes.len() >= MAGIC.len(), "mclip header too short");
    ensure!(&bytes[..8] == MAGIC, "not an mclip file");
    let raw = decompress_to_vec_zlib(&bytes[8..])
        .map_err(|e| anyhow::anyhow!("mclip zlib corrupt: {e:?}"))?;

    let mut cur = 0usize;
    let take = |cur: &mut usize, n: usize| -> Result<&[u8]> {
        let end = cur.checked_add(n).context("mclip overflow")?;
        ensure!(end <= raw.len(), "mclip truncated");
        let slice = &raw[*cur..end];
        *cur = end;
        Ok(slice)
    };
    let read_f32 = |cur: &mut usize| -> Result<f32> {
        let s = take(cur, 4)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let read_u32 = |cur: &mut usize| -> Result<u32> {
        let s = take(cur, 4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let read_u16 = |cur: &mut usize| -> Result<u16> {
        let s = take(cur, 2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    };
    let read_i16 = |cur: &mut usize| -> Result<i16> {
        let s = take(cur, 2)?;
        Ok(i16::from_le_bytes([s[0], s[1]]))
    };

    let fps = read_f32(&mut cur)?;
    let looping = take(&mut cur, 1)?[0] != 0;
    let frames = read_u32(&mut cur)? as usize;
    ensure!(frames > 0, "mclip has zero frames");
    let name_len = read_u16(&mut cur)? as usize;
    let name = std::str::from_utf8(take(&mut cur, name_len)?)
        .context("invalid mclip name")?
        .to_owned();
    let mask_bytes = take(&mut cur, 8)?;
    let mask = u64::from_le_bytes(mask_bytes.try_into().context("mask")?);

    let mut hips = Vec::with_capacity(frames);
    for _ in 0..frames {
        hips.push(Vec3::new(
            read_f32(&mut cur)?,
            read_f32(&mut cur)?,
            read_f32(&mut cur)?,
        ));
    }
    let mut rotations = vec![None; HumanBone::COUNT];
    for (bone, slot) in rotations.iter_mut().enumerate().take(64) {
        if (mask & (1u64 << bone)) == 0 {
            continue;
        }
        let mut samples = Vec::with_capacity(frames);
        for _ in 0..frames {
            let x = read_i16(&mut cur)? as f32 / 32767.0;
            let y = read_i16(&mut cur)? as f32 / 32767.0;
            let z = read_i16(&mut cur)? as f32 / 32767.0;
            let w = read_i16(&mut cur)? as f32 / 32767.0;
            samples.push(Quat::from_xyzw(x, y, z, w).normalize());
        }
        *slot = Some(samples);
    }

    Ok(HumanoidClip {
        name,
        fps,
        rotations,
        hips,
        looping,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_clip_with_high_precision() {
        let mut rotations = vec![None; HumanBone::COUNT];
        rotations[HumanBone::Head.index()] = Some(vec![Quat::IDENTITY, Quat::from_rotation_y(0.8)]);
        rotations[HumanBone::RightUpperArm.index()] = Some(vec![
            Quat::from_rotation_x(-1.1),
            Quat::from_rotation_z(0.5),
        ]);
        let clip = HumanoidClip {
            name: "jab".into(),
            fps: 60.0,
            rotations,
            hips: vec![Vec3::Y, Vec3::new(0.0, 1.05, 0.02)],
            looping: false,
        };
        let encoded = encode_mclip(&clip);
        let decoded = parse_mclip(&encoded).expect("decode");
        assert_eq!(decoded.name, "jab");
        assert_eq!(decoded.fps, 60.0);
        assert_eq!(decoded.frames(), 2);
        assert!(!decoded.looping);
        for bone in [HumanBone::Head, HumanBone::RightUpperArm] {
            let a = clip.rotations[bone.index()].as_ref().unwrap();
            let b = decoded.rotations[bone.index()].as_ref().unwrap();
            for (qa, qb) in a.iter().zip(b) {
                assert!(qa.angle_between(*qb) < 2.0e-4);
            }
        }
    }
}
