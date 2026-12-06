//! Packs Mixamo `.fbx` clips into compact `.mclip` files for native & PWA runtime.

use std::path::{Path, PathBuf};

use anyhow::Result;
use motor_assets::{encode_mclip, load_fbx_clip, ClipOptions};

struct ClipSpec {
    out_name: &'static str,
    src: &'static str,
    looping: bool,
    /// Keep hips height locked at standing. Off for crouch so the squat reads.
    hold_height: bool,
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
            // Natural hip height so the boxing stance plants the feet.
            src: "mu:boxing_idle.fbx",
            looping: true,
            hold_height: false,
            range: None,
        },
        ClipSpec {
            out_name: "walk",
            // Mixamo Walking — in-place loop for WASD stroll.
            src: "mu:walk.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            out_name: "run",
            // Mixamo Running Forward Quickly — Shift+WASD sprint loop.
            src: "mu:run.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            out_name: "walk_to_run",
            // First strides of the run clip: walk → sprint acceleration.
            src: "mu:run.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.0, 0.48)),
        },
        ClipSpec {
            out_name: "jump",
            src: "fw:StandingJump.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.16, 0.72)),
        },
        ClipSpec {
            out_name: "double_jump",
            src: "vr:Aerial Backflip To Land.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.05, 0.85)),
        },
        ClipSpec {
            out_name: "fall",
            src: "mu:fall_idle.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            out_name: "land",
            src: "mu:hard_land.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.0, 0.85)),
        },
        ClipSpec {
            out_name: "crouch",
            // Planted slice of Crouch Walk Forward — same stance as crouch locomotion
            // (dedicated Mixamo crouch idles fold the torso flat and look broken).
            src: "mu:crouch_walk.fbx",
            looping: true,
            hold_height: false,
            range: Some((0.0, 0.10)),
        },
        ClipSpec {
            // Full Cross Punch: windup → peak → short retract (trim idle tails only).
            out_name: "jab",
            src: "mu:cross_punch.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.50, 1.40)),
        },
        ClipSpec {
            // Hook Punch for jab 2/3 — full swing without long settle.
            out_name: "jab2",
            src: "mu:hook.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.50, 1.30)),
        },
        ClipSpec {
            // MMA Roundhouse: foot peak ~0.83s. Window centers the kick on the active frames.
            out_name: "smash",
            src: "mu:smash.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.45, 1.15)),
        },
        ClipSpec {
            out_name: "nair",
            src: "vr:Spinning Flip Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.12, 0.72)),
        },
        ClipSpec {
            // Capoeira high kick — forward aerial.
            out_name: "fair",
            src: "vr:Capoeira High Kick With Forward Step.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.15, 0.95)),
        },
        ClipSpec {
            // Flipping Backwards To Kick — back aerial (keep facing; hit behind).
            out_name: "bair",
            src: "vr:Flipping Backwards To Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.10, 0.85)),
        },
        ClipSpec {
            // Capoeira thrust kick — forward tilt.
            out_name: "ftilt",
            src: "vr:Capoeira Thrust Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.10, 0.90)),
        },
        ClipSpec {
            out_name: "hitstun",
            src: "mu:hit_reaction.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.0, 0.70)),
        },
        ClipSpec {
            out_name: "tumble",
            src: "vr:Getting Hit And Flipping Backwards.fbx",
            looping: true,
            hold_height: true,
            range: Some((0.10, 0.88)),
        },
        ClipSpec {
            out_name: "win",
            src: "vr:Celebrating After A Win.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            out_name: "defeat",
            src: "vr:Aj Defeat Idle.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            // Uppercut peak ~0.64s.
            out_name: "up_atk",
            src: "mu:uppercut.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.18, 0.95)),
        },
        ClipSpec {
            out_name: "down_atk",
            src: "vr:Capoeira Ground Spin Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.08, 0.85)),
        },
        ClipSpec {
            out_name: "dair",
            src: "vr:Front Flip To Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.12, 0.78)),
        },
        ClipSpec {
            // Boxing dodge retreat — keep the lean, drop the long settle.
            out_name: "dodge",
            src: "mu:dodge.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.12, 0.72)),
        },
        ClipSpec {
            // Mixamo Bouncing Fight Idle With Guard Up — arms up, braced, looping.
            // Shield bubble VFX stays; this is only the avatar pose while E is held.
            out_name: "shield",
            src: "mu:guard_idle.fbx",
            looping: true,
            hold_height: true,
            range: None,
        },
        ClipSpec {
            // Grab reach / clinch from Mixamo grab-and-twist.
            out_name: "grab",
            src: "vr:Grab Attacker Then Twist Arm And Kick Head.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.35, 1.55)),
        },
        ClipSpec {
            // Grab-and-slam for directional throws after a clinch.
            out_name: "throw",
            src: "mu:throw_slam.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.85, 2.35)),
        },
        ClipSpec {
            out_name: "crouch_walk",
            // Mixamo Crouch Walk Forward — matches crouch idle height.
            src: "mu:crouch_walk.fbx",
            looping: true,
            hold_height: false,
            range: None,
        },
        ClipSpec {
            // Magic cast for neutral special projectile.
            out_name: "special_n",
            src: "mu:cast.fbx",
            looping: false,
            hold_height: true,
            range: Some((2.30, 3.55)),
        },
        ClipSpec {
            // Jumping up from idle — up-B recovery launch.
            out_name: "special_u",
            src: "mu:special_u.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.05, 0.75)),
        },
        ClipSpec {
            // Capoeira forward kick for dash attack / side special.
            out_name: "dash_atk",
            src: "vr:Capoeira Forward Kick.fbx",
            looping: false,
            hold_height: true,
            range: Some((1.20, 2.40)),
        },
        ClipSpec {
            // Mixamo Soccer Slide Tackle — leaner feet-first derape (Ctrl while sprinting).
            // Window keeps the low surfing pose; cuts the long get-up.
            out_name: "slide",
            src: "mu:soccer_slide.fbx",
            looping: false,
            hold_height: false,
            range: Some((0.38, 1.18)),
        },
        ClipSpec {
            // Mixamo Jumping To Hanging — Ledge Hit To Hanging Braced (catch).
            out_name: "ledge_grab",
            src: "mu:ledge_grab.fbx",
            looping: false,
            hold_height: false,
            range: Some((0.05, 0.85)),
        },
        ClipSpec {
            // Mixamo Hanging Idle — hand gripping the stage lip.
            out_name: "ledge_hang",
            src: "mu:ledge_hang.fbx",
            looping: true,
            hold_height: false,
            range: None,
        },
        ClipSpec {
            // Mixamo Braced Hang To Crouch — hang → pull onto the deck (reads better than
            // Freehang Climb when compressed into the getup window).
            out_name: "ledge_climb",
            src: "mu:ledge_climb_braced.fbx",
            looping: false,
            hold_height: false,
            range: Some((0.05, 1.55)),
        },
        ClipSpec {
            // Mixamo Falling To Roll — aerial dive (S+Ctrl).
            out_name: "dive",
            src: "mu:dive.fbx",
            looping: false,
            hold_height: true,
            range: Some((0.0, 1.10)),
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
                hold_height: spec.hold_height,
                range: None,
            },
        )?;
        let clip = if spec.range.is_some() {
            load_fbx_clip(
                &path,
                &ClipOptions {
                    looping: spec.looping,
                    in_place: true,
                    hold_height: spec.hold_height,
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
