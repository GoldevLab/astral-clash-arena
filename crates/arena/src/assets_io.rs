//! Cross-platform asset loading (filesystem on native, async `fetch` on wasm32)
//! plus hot-loading custom VRM avatars from raw bytes.

use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use motor_assets::{parse_mclip, parse_vrm};
use motor_core::Avatar;

use crate::fighter::{Clips, FighterSpec};

pub struct LoadedAssets {
    pub specs: Vec<FighterSpec>,
    pub avatars: Vec<Avatar>,
    pub clips: Clips,
}

pub fn load_custom_vrm_from_bytes(bytes: &[u8], file_name: &str) -> Result<(FighterSpec, Avatar)> {
    let avatar =
        parse_vrm(bytes, file_name).with_context(|| format!("parsing VRM '{file_name}'"))?;
    let clean_name = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom")
        .trim();
    let display = if clean_name.is_empty() {
        "CUSTOM".to_string()
    } else {
        clean_name.to_uppercase()
    };
    let spec = FighterSpec::custom(display, file_name.to_string());
    Ok((spec, avatar))
}

fn parse_clips_from_bytes(clip_bytes: [(&str, Vec<u8>); 28]) -> Result<Clips> {
    let mut iter = clip_bytes.into_iter();
    let mut next = || -> Result<motor_core::HumanoidClip> {
        let (name, bytes) = iter.next().expect("28 clips");
        parse_mclip(&bytes).with_context(|| format!("loading clip '{name}'"))
    };
    Ok(Clips {
        idle: next()?,
        walk: next()?,
        walk_to_run: next()?,
        run: next()?,
        jump: next()?,
        double_jump: next()?,
        fall: next()?,
        land: next()?,
        crouch: next()?,
        jab: next()?,
        jab2: next()?,
        smash: next()?,
        nair: next()?,
        up_atk: next()?,
        down_atk: next()?,
        dair: next()?,
        dodge: next()?,
        shield: next()?,
        grab: next()?,
        throw: next()?,
        crouch_walk: next()?,
        special_n: next()?,
        special_u: next()?,
        dash_atk: next()?,
        hitstun: next()?,
        tumble: next()?,
        win: next()?,
        defeat: next()?,
    })
}

const CLIP_FILES: [&str; 28] = [
    "clips/idle.mclip",
    "clips/walk.mclip",
    "clips/walk_to_run.mclip",
    "clips/run.mclip",
    "clips/jump.mclip",
    "clips/double_jump.mclip",
    "clips/fall.mclip",
    "clips/land.mclip",
    "clips/crouch.mclip",
    "clips/jab.mclip",
    "clips/jab2.mclip",
    "clips/smash.mclip",
    "clips/nair.mclip",
    "clips/up_atk.mclip",
    "clips/down_atk.mclip",
    "clips/dair.mclip",
    "clips/dodge.mclip",
    "clips/shield.mclip",
    "clips/grab.mclip",
    "clips/throw.mclip",
    "clips/crouch_walk.mclip",
    "clips/special_n.mclip",
    "clips/special_u.mclip",
    "clips/dash_atk.mclip",
    "clips/hitstun.mclip",
    "clips/tumble.mclip",
    "clips/win.mclip",
    "clips/defeat.mclip",
];

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_assets_dir() -> Result<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("assets"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets"));
        }
    }
    candidates
        .into_iter()
        .find(|p| p.join("fighters.json").is_file() && p.join("clips/idle.mclip").is_file())
        .ok_or_else(|| anyhow!("could not find motor/assets directory (fighters.json + clips/)"))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn load_all_assets(
    custom_p1_vrm: Option<&Path>,
    custom_p2_vrm: Option<&Path>,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<LoadedAssets> {
    let base = resolve_assets_dir()?;
    on_progress(0.05, "Loading roster config...");
    let json = std::fs::read_to_string(base.join("fighters.json"))
        .context("reading assets/fighters.json")?;
    let mut specs: Vec<FighterSpec> =
        serde_json::from_str(&json).context("parsing assets/fighters.json")?;

    let clip_vec: Vec<(&str, Vec<u8>)> = CLIP_FILES
        .iter()
        .enumerate()
        .map(|(i, rel)| {
            on_progress(
                0.1 + 0.25 * (i as f32 / CLIP_FILES.len() as f32),
                "Loading animations...",
            );
            let bytes = std::fs::read(base.join(rel))
                .with_context(|| format!("reading {}", base.join(rel).display()))?;
            Ok((*rel, bytes))
        })
        .collect::<Result<Vec<_>>>()?;
    let clip_arr: [(&str, Vec<u8>); 28] = clip_vec
        .try_into()
        .map_err(|_| anyhow!("expected 28 clip entries"))?;
    let clips = parse_clips_from_bytes(clip_arr)?;

    let total = specs.len().max(1);
    let mut avatars = Vec::with_capacity(specs.len() + 2);
    for (i, spec) in specs.iter().enumerate() {
        on_progress(
            0.35 + 0.60 * (i as f32 / total as f32),
            &format!("Loading {}...", spec.name),
        );
        let path = base.join(&spec.vrm);
        let bytes =
            std::fs::read(&path).with_context(|| format!("reading avatar {}", path.display()))?;
        let avatar = parse_vrm(&bytes, &spec.name)
            .with_context(|| format!("parsing avatar {}", path.display()))?;
        avatars.push(avatar);
    }

    for extra in [custom_p1_vrm, custom_p2_vrm].into_iter().flatten() {
        let bytes = std::fs::read(extra)
            .with_context(|| format!("reading custom VRM {}", extra.display()))?;
        let fname = extra
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("custom.vrm");
        let (spec, avatar) = load_custom_vrm_from_bytes(&bytes, fname)?;
        specs.push(spec);
        avatars.push(avatar);
    }

    on_progress(1.0, "Ready!");
    Ok(LoadedAssets {
        specs,
        avatars,
        clips,
    })
}

#[cfg(target_arch = "wasm32")]
async fn fetch_bytes(url: &str) -> Result<Vec<u8>> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or_else(|| anyhow!("no browser window"))?;
    let resp_val = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|e| anyhow!("fetch '{url}' failed: {e:?}"))?;
    let resp: web_sys::Response = resp_val
        .dyn_into()
        .map_err(|_| anyhow!("invalid Response for '{url}'"))?;
    if !resp.ok() {
        return Err(anyhow!("HTTP {} fetching '{url}'", resp.status()));
    }
    let ab_promise = resp
        .array_buffer()
        .map_err(|e| anyhow!("array_buffer failed for '{url}': {e:?}"))?;
    let ab = JsFuture::from(ab_promise)
        .await
        .map_err(|e| anyhow!("reading body for '{url}': {e:?}"))?;
    Ok(js_sys::Uint8Array::new(&ab).to_vec())
}

#[cfg(target_arch = "wasm32")]
pub async fn load_all_assets(
    _custom_p1_vrm: Option<&Path>,
    _custom_p2_vrm: Option<&Path>,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<LoadedAssets> {
    on_progress(0.05, "Fetching roster...");
    let json_bytes = fetch_bytes("assets/fighters.json").await?;
    let json = String::from_utf8(json_bytes).context("fighters.json UTF-8")?;
    let specs: Vec<FighterSpec> =
        serde_json::from_str(&json).context("parsing assets/fighters.json")?;

    let mut clip_vec = Vec::with_capacity(CLIP_FILES.len());
    for (i, rel) in CLIP_FILES.iter().enumerate() {
        on_progress(
            0.1 + 0.25 * (i as f32 / CLIP_FILES.len() as f32),
            "Loading animations...",
        );
        let bytes = fetch_bytes(&format!("assets/{rel}")).await?;
        clip_vec.push((*rel, bytes));
    }
    let clip_arr: [(&str, Vec<u8>); 28] = clip_vec
        .try_into()
        .map_err(|_| anyhow!("expected 28 clip entries"))?;
    let clips = parse_clips_from_bytes(clip_arr)?;

    let total = specs.len().max(1);
    let mut avatars = Vec::with_capacity(specs.len());
    for (i, spec) in specs.iter().enumerate() {
        on_progress(
            0.35 + 0.60 * (i as f32 / total as f32),
            &format!("Loading {}...", spec.name),
        );
        let bytes = fetch_bytes(&format!("assets/{}", spec.vrm)).await?;
        let avatar = parse_vrm(&bytes, &spec.name)
            .with_context(|| format!("parsing avatar {}", spec.vrm))?;
        avatars.push(avatar);
    }

    on_progress(1.0, "Ready!");
    Ok(LoadedAssets {
        specs,
        avatars,
        clips,
    })
}
