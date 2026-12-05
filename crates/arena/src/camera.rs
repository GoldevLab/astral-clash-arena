//! Dynamic side-framing camera + menu orbit + intro swoop + victory hero angle + trauma shake.

use glam::{Mat4, Vec3};
use motor_core::{perspective_webgpu, FrameView};

const FOV_Y_DEG: f32 = 34.0;
const NEAR: f32 = 0.1;
const FAR: f32 = 140.0;

#[derive(Clone, Debug)]
pub struct CameraRig {
    pub eye: Vec3,
    pub look: Vec3,
    shake_trauma: f32,
    impact_zoom: f32,
    rng_phase: f32,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraRig {
    pub fn new() -> Self {
        Self {
            eye: Vec3::new(0.0, 3.2, 13.0),
            look: Vec3::new(0.0, 1.3, 0.0),
            shake_trauma: 0.0,
            impact_zoom: 0.0,
            rng_phase: 0.0,
        }
    }

    pub fn add_trauma(&mut self, amount: f32) {
        self.shake_trauma = (self.shake_trauma + amount).clamp(0.0, 1.0);
    }

    pub fn add_impact_zoom(&mut self, amount: f32) {
        self.impact_zoom = (self.impact_zoom + amount).clamp(0.0, 1.0);
    }

    pub fn snap_fight(&mut self) {
        self.eye = Vec3::new(0.0, 2.3, 12.2);
        self.look = Vec3::new(0.0, 1.35, 0.0);
        self.shake_trauma = 0.0;
        self.impact_zoom = 0.0;
    }

    /// Orbit around the floating sanctuary for the Title & Select menus.
    pub fn update_menu(&mut self, time: f32, dt: f32) {
        let angle = (time * 0.14).sin() * 0.42;
        let target_look = Vec3::new(0.0, 1.6, -0.8);
        let target_eye = Vec3::new(
            angle.sin() * 14.5,
            3.6 + (time * 0.25).sin() * 0.5,
            angle.cos() * 14.5,
        );
        let follow = 1.0 - (-3.5 * dt).exp();
        self.look = self.look.lerp(target_look, follow);
        self.eye = self.eye.lerp(target_eye, follow);
        self.shake_trauma = (self.shake_trauma - dt * 2.5).max(0.0);
        self.impact_zoom = (self.impact_zoom - dt * 4.0).max(0.0);
    }

    /// First-boot title cinematic: crane dive from the arches into the menu orbit.
    pub fn update_boot_reveal(&mut self, progress: f32, menu_time: f32, dt: f32) {
        let t = progress.clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        let angle = (menu_time * 0.14).sin() * 0.42;
        let end_look = Vec3::new(0.0, 1.6, -0.8);
        let end_eye = Vec3::new(
            angle.sin() * 14.5,
            3.6 + (menu_time * 0.25).sin() * 0.5,
            angle.cos() * 14.5,
        );
        let start_eye = Vec3::new(-11.5, 8.4, 20.0);
        let start_look = Vec3::new(0.0, 2.4, -4.0);
        self.eye = start_eye.lerp(end_eye, s);
        self.look = start_look.lerp(end_look, s);
        self.shake_trauma = (self.shake_trauma - dt * 2.2).max(0.0);
        self.impact_zoom = (self.impact_zoom - dt * 3.5).max(0.0);
    }

    /// Cinematic crane fly-in from the colosseum arches down into combat framing.
    pub fn update_intro(&mut self, progress: f32, dt: f32) {
        let t = progress.clamp(0.0, 1.0);
        // Smoothstep ease-in-out
        let s = t * t * (3.0 - 2.0 * t);
        let start_eye = Vec3::new(-9.5, 7.2, 18.5);
        let start_look = Vec3::new(0.0, 2.8, -3.5);
        let end_eye = Vec3::new(0.0, 2.3, 12.2);
        let end_look = Vec3::new(0.0, 1.35, 0.0);
        self.eye = start_eye.lerp(end_eye, s);
        self.look = start_look.lerp(end_look, s);
        self.shake_trauma = (self.shake_trauma - dt * 2.5).max(0.0);
        self.impact_zoom = (self.impact_zoom - dt * 4.0).max(0.0);
    }

    /// Tracks both fighters cleanly, zooming out when apart and closing in during brawls.
    /// `v1`/`v2` bias the frame ahead of launches so the camera is already looking where
    /// the fight is going.
    pub fn update_fight(
        &mut self,
        pos: [Vec3; 2],
        vel: [Vec3; 2],
        alive: [bool; 2],
        dt: f32,
        top_hud: bool,
    ) {
        let lead = |p: Vec3, v: Vec3| {
            p + Vec3::new(
                (v.x * 0.14).clamp(-2.8, 2.8),
                (v.y * 0.10).clamp(-1.2, 2.4),
                0.0,
            )
        };
        let a = lead(pos[0], vel[0]);
        let b = lead(pos[1], vel[1]);
        let (p1, p2) = (pos[0], pos[1]);
        let (p1_alive, p2_alive) = (alive[0], alive[1]);
        let (min_x, max_x, min_y, max_y) = match (p1_alive, p2_alive) {
            (true, true) => (
                a.x.min(b.x).min(p1.x).min(p2.x),
                a.x.max(b.x).max(p1.x).max(p2.x),
                a.y.min(b.y).min(p1.y).min(p2.y),
                a.y.max(b.y).max(p1.y).max(p2.y),
            ),
            (true, false) => (a.x - 1.5, a.x + 1.5, a.y, a.y + 1.5),
            (false, true) => (b.x - 1.5, b.x + 1.5, b.y, b.y + 1.5),
            (false, false) => (-3.0, 3.0, 0.0, 2.0),
        };

        let mid_x = ((min_x + max_x) * 0.5).clamp(-6.5, 6.5);
        // With top damage pods, bias the look down so fighters sit under the HUD band.
        let hud_bias = if top_hud { 0.42 } else { 0.0 };
        let mid_y = (((min_y + max_y) * 0.5) + 0.95 - hud_bias).clamp(0.55, 5.2);
        let span_x = (max_x - min_x).max(3.4);
        let span_y = (max_y - min_y).max(2.2);

        self.impact_zoom *= (-5.5 * dt).exp();
        if self.impact_zoom < 0.002 {
            self.impact_zoom = 0.0;
        }
        let hud_zoom = if top_hud { 0.85 } else { 0.0 };
        let base_dist = (span_x * 1.18 + span_y * 1.35 + 4.8 + hud_zoom).clamp(8.2, 18.5);
        let dist = (base_dist * (1.0 - self.impact_zoom * 0.24)).clamp(6.8, 18.5);
        let target_look = Vec3::new(mid_x * 0.85, mid_y, 0.0);
        let target_eye = target_look + Vec3::new(0.0, 0.85 + (dist - 8.2).max(0.0) * 0.10, dist);

        let follow = 1.0 - (-6.5 * dt).exp();
        self.look = self.look.lerp(target_look, follow);
        self.eye = self.eye.lerp(target_eye, follow);

        self.shake_trauma = (self.shake_trauma - dt * 2.8).max(0.0);
        self.rng_phase += dt * 48.0;
    }

    /// Hero angle framing the victorious fighter cleanly on the right of the results panel.
    pub fn update_victory(&mut self, winner_pos: Vec3, dt: f32) {
        let target_look = winner_pos + Vec3::new(-0.35, 1.02, 0.0);
        let target_eye = winner_pos + Vec3::new(-0.14, 1.26, 3.35);
        let follow = 1.0 - (-4.5 * dt).exp();
        self.look = self.look.lerp(target_look, follow);
        self.eye = self.eye.lerp(target_eye, follow);
        self.shake_trauma = (self.shake_trauma - dt * 3.0).max(0.0);
        self.impact_zoom = (self.impact_zoom - dt * 4.0).max(0.0);
    }

    pub fn frame_view(&self, width: u32, height: u32, time: f32, dt: f32) -> FrameView {
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let shake = self.shake_trauma * self.shake_trauma;
        let offset = if shake > 0.001 {
            Vec3::new(
                (self.rng_phase * 1.7).sin() * shake * 0.42,
                (self.rng_phase * 2.3).cos() * shake * 0.36,
                0.0,
            )
        } else {
            Vec3::ZERO
        };
        let eye = self.eye + offset;
        let look = self.look + offset * 0.45;
        let fov_deg = if aspect < 1.45 {
            (FOV_Y_DEG * (1.45 / aspect.max(0.55))).min(64.0)
        } else {
            FOV_Y_DEG
        };
        FrameView {
            view: Mat4::look_at_rh(eye, look, Vec3::Y),
            proj: perspective_webgpu(fov_deg.to_radians(), aspect, NEAR, FAR),
            eye,
            time,
            dt,
        }
    }
}
