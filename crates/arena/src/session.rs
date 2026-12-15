//! Window GPU session — re-exported from `motor-runtime` so Astral Clash and
//! Carmine share one surface/resize/present path.

pub use motor_runtime::GpuSession as Session;

/// Scene type passed into [`Session::open`](Session::open).
pub type SceneOrBuilt = motor_core::Scene;
