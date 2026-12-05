//! Packs Mixamo `.fbx` clips into compact `.mclip` files for native & PWA runtime.

use std::path::{Path, PathBuf};

use anyhow::Result;
use motor_assets::{encode_mclip, load_fbx_clip, ClipOptions};

struct ClipSpec {
    out_name: &'static str,
    src: &'static str,
    looping: bool,
    range: Option<(f32, f32)>,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let out_dir = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("assets/clips"));
    std::fs::create_dir_all(&out_dir)?;

    let fw = Path::new("/home/golfredo/Documentos/apps/falseworld/public/animaciones");
    let vr = Path::new("/home/golfredo/Documentos/apps/vrmedia/public/animaciones");
    let mu = Path::new("assets/clips_src/mixamo_upgrade");

    let specs = [
        ClipSpec {
            out_name: "idle",
            src: "mu:boxing_idle.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "walk",
            src: "fw:Walking.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "run",
            src: "fw:FastRun.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "jump",
            src: "fw:StandingJump.fbx",
            looping: false,
            range: Some((0.16, 0.72)),
        },
        ClipSpec {
            out_name: "double_jump",
            src: "vr:Aerial Backflip To Land.fbx",
            looping: false,
            range: Some((0.05, 0.85)),
        },
        ClipSpec {
            out_name: "fall",
            src: "mu:fall_idle.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "land",
            src: "mu:hard_land.fbx",
            looping: false,
            range: Some((0.0, 0.85)),
        },
        ClipSpec {
            out_name: "crouch",
            src: "fw:CrouchIdle.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "jab",
            src: "mu:jab.fbx",
            looping: false,
            range: None,
        },
        ClipSpec {
            out_name: "smash",
            src: "mu:smash.fbx",
            looping: false,
            range: Some((0.05, 0.95)),
        },
        ClipSpec {
            out_name: "nair",
            src: "vr:Spinning Flip Kick.fbx",
            looping: false,
            range: Some((0.12, 0.72)),
        },
        ClipSpec {
            out_name: "hitstun",
            src: "mu:hit_reaction.fbx",
            looping: false,
            range: Some((0.0, 0.70)),
        },
        ClipSpec {
            out_name: "tumble",
            src: "vr:Getting Hit And Flipping Backwards.fbx",
            looping: true,
            range: Some((0.10, 0.88)),
        },
        ClipSpec {
            out_name: "win",
            src: "vr:Celebrating After A Win.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "defeat",
            src: "vr:Aj Defeat Idle.fbx",
            looping: true,
            range: None,
        },
        ClipSpec {
            out_name: "up_atk",
            src: "mu:uppercut.fbx",
            looping: false,
            range: None,
        },
        ClipSpec {
            out_name: "down_atk",
            src: "vr:Capoeira Ground Spin Kick.fbx",
            looping: false,
            range: Some((0.08, 0.85)),
        },
        ClipSpec {
            out_name: "dair",
            src: "vr:Front Flip To Kick.fbx",
            looping: false,
            range: Some((0.12, 0.78)),
        },
        ClipSpec {
            out_name: "dodge",
            src: "mu:dodge.fbx",
            looping: false,
            range: None,
        },
    ];

    for spec in specs {
        let path = if let Some(rel) = spec.src.strip_prefix("fw:") {
            fw.join(rel)
        } else if let Some(rel) = spec.src.strip_prefix("vr:") {
            vr.join(rel)
        } else if let Some(rel) = spec.src.strip_prefix("mu:") {
            mu.join(rel)
        } else {
            PathBuf::from(spec.src)
        };
        let full = load_fbx_clip(
            &path,
            &ClipOptions {
                looping: spec.looping,
                in_place: true,
                hold_height: true,
                range: None,
            },
        )?;
        let clip = if spec.range.is_some() {
            load_fbx_clip(
                &path,
                &ClipOptions {
                    looping: spec.looping,
                    in_place: true,
                    hold_height: true,
                    range: spec.range,
                },
            )?
        } else {
            full.clone()
        };
        let encoded = encode_mclip(&clip);
        let out_path = out_dir.join(format!("{}.mclip", spec.out_name));
        std::fs::write(&out_path, &encoded)?;
        println!(
            "{:12} full={:.2}s ({}f) -> clipped={:.2}s ({}f) -> {:6.1} KB",
            spec.out_name,
            full.duration(),
            full.frames(),
            clip.duration(),
            clip.frames(),
            encoded.len() as f64 / 1024.0
        );
    }
    Ok(())
}
