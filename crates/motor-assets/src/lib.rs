//! Loaders that turn files into the plain data in `motor-core`.

pub mod fbx;
mod fbx_anim;
mod gltf;
mod mclip;
mod vrm;
mod vrma;

pub use fbx_anim::{load_fbx_clip, parse_fbx_clip, ClipOptions};
pub use gltf::Glb;
pub use mclip::{encode_mclip, load_mclip, parse_mclip};
pub use vrm::{load_vrm, parse_vrm};
pub use vrma::{load_vrma_clip, parse_vrma_clip};
