//! Solid collision for stages built from a real 3D model.
//!
//! The fight happens on the `z = 0` plane, so the model is reduced to a column profile along
//! `x`: for every column the solid runs from `bottom` (the silhouette of the hull as the camera
//! sees it) up to `top` (the exact surface the fighters stand on, cut through the model at the
//! fight plane). Everything between the two is rock: it can be stood on from above, bumped from
//! below and walked into from the sides.

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct SolidProfile {
    x0: f32,
    dx: f32,
    top: Vec<f32>,
    bottom: Vec<f32>,
}

impl SolidProfile {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let profile: SolidProfile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if profile.top.len() < 2 || profile.top.len() != profile.bottom.len() || profile.dx <= 0.0 {
            return Err("invalid solid profile".into());
        }
        Ok(profile)
    }

    pub fn min_x(&self) -> f32 {
        self.x0
    }

    pub fn max_x(&self) -> f32 {
        self.x0 + self.dx * (self.top.len() - 1) as f32
    }

    pub fn columns(&self) -> usize {
        self.top.len()
    }

    fn sample(&self, values: &[f32], x: f32) -> Option<f32> {
        if x < self.x0 || x > self.max_x() {
            return None;
        }
        let f = (x - self.x0) / self.dx;
        let i = (f.floor() as usize).min(values.len() - 2);
        let t = f - i as f32;
        Some(values[i] + (values[i + 1] - values[i]) * t)
    }

    /// Height of the surface at `x`, or `None` past either tip of the model.
    pub fn top_at(&self, x: f32) -> Option<f32> {
        self.sample(&self.top, x)
    }

    /// Height of the underside at `x`, or `None` past either tip of the model.
    pub fn bottom_at(&self, x: f32) -> Option<f32> {
        self.sample(&self.bottom, x)
    }

    /// True when the point is strictly inside the rock.
    pub fn is_solid(&self, x: f32, y: f32) -> bool {
        const SKIN: f32 = 0.02;
        match (self.top_at(x), self.bottom_at(x)) {
            (Some(top), Some(bottom)) => y < top - SKIN && y > bottom + SKIN,
            _ => false,
        }
    }

    /// Highest surface within `[x_from, x_to]` (either order).
    pub fn top_between(&self, x_from: f32, x_to: f32) -> Option<f32> {
        let (a, b) = if x_from <= x_to {
            (x_from, x_to)
        } else {
            (x_to, x_from)
        };
        let mut best: Option<f32> = None;
        let mut x = a;
        loop {
            if let Some(t) = self.top_at(x) {
                best = Some(best.map_or(t, |v: f32| v.max(t)));
            }
            if x >= b {
                break;
            }
            x = (x + self.dx).min(b);
        }
        best
    }

    /// Local slope `d(top)/dx` at `x`, `0` outside the model.
    pub fn slope_at(&self, x: f32) -> f32 {
        match (self.top_at(x - self.dx), self.top_at(x + self.dx)) {
            (Some(a), Some(b)) => (b - a) / (2.0 * self.dx),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> SolidProfile {
        SolidProfile {
            x0: 0.0,
            dx: 1.0,
            top: vec![0.0, 0.0, 2.0, 2.0],
            bottom: vec![-1.0, -1.0, -1.0, -3.0],
        }
    }

    #[test]
    fn samples_are_interpolated_and_bounded() {
        let p = ramp();
        assert_eq!(p.top_at(-0.01), None);
        assert_eq!(p.top_at(3.01), None);
        assert!((p.top_at(1.5).unwrap() - 1.0).abs() < 1e-5);
        assert!((p.bottom_at(2.5).unwrap() + 2.0).abs() < 1e-5);
        assert!((p.top_at(3.0).unwrap() - 2.0).abs() < 1e-5);
    }

    #[test]
    fn solid_is_between_bottom_and_top() {
        let p = ramp();
        assert!(p.is_solid(0.5, -0.5));
        assert!(!p.is_solid(0.5, 0.5));
        assert!(!p.is_solid(0.5, -1.5));
        assert!(!p.is_solid(-1.0, -0.5));
    }

    #[test]
    fn top_between_finds_the_highest_point() {
        let p = ramp();
        assert!((p.top_between(0.2, 2.8).unwrap() - 2.0).abs() < 1e-5);
        assert!((p.top_between(2.8, 0.2).unwrap() - 2.0).abs() < 1e-5);
        assert_eq!(p.top_between(5.0, 6.0), None);
    }
}
