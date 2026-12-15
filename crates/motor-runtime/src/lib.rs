//! Shared GPU window session used by the Motor viewer, Astral Clash, and Carmine.
//!
//! Games own gameplay and characters; this crate only opens a surface, clamps to
//! device limits, and presents each [`FrameView`](motor_core::FrameView).

mod session;

pub use session::GpuSession;
