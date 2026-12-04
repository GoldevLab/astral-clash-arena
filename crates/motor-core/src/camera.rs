use glam::{Mat4, Vec3};

/// Free-fly camera. Yaw 0 looks down -Z. Pitch is radians, positive looks up.
#[derive(Clone, Debug)]
pub struct FlyCamera {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl FlyCamera {
    pub fn looking_at(eye: Vec3, target: Vec3) -> Self {
        let dir = (target - eye).normalize();
        Self {
            position: eye,
            pitch: dir.y.clamp(-1.0, 1.0).asin(),
            yaw: dir.x.atan2(-dir.z),
        }
    }

    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    pub fn view(&self) -> Mat4 {
        let dir = self.forward();
        Mat4::look_at_rh(self.position, self.position + dir, Vec3::Y)
    }

    /// `wish` is local: x right, y up, z forward. `dt` is seconds.
    pub fn fly(&mut self, wish: Vec3, speed: f32, dt: f32) {
        if wish.length_squared() == 0.0 {
            return;
        }
        let wish = wish.normalize();
        let flat = Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        self.position += (right * wish.x + Vec3::Y * wish.y + flat * wish.z) * speed * dt;
    }

    /// `dx` and `dy` are radians. Positive `dy` looks up.
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw += dx;
        self.pitch = (self.pitch + dy).clamp(-1.45, 1.45);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_at_faces_the_target() {
        let eye = Vec3::new(42.0, 24.0, 36.0);
        let target = Vec3::new(0.0, 4.0, 0.0);
        let cam = FlyCamera::looking_at(eye, target);
        let forward = cam.forward();
        let want = (target - eye).normalize();
        assert!(
            forward.dot(want) > 0.999,
            "forward {forward:?} want {want:?}"
        );
    }

    /// In view space +x is screen right, +y is screen up, and -z is into the screen.
    #[test]
    fn fly_and_look_move_the_way_the_screen_shows() {
        let start = FlyCamera::looking_at(Vec3::new(3.0, 2.0, 9.0), Vec3::new(-4.0, 2.0, 1.0));
        let moved_in_view = |wish: Vec3| {
            let mut cam = start.clone();
            cam.fly(wish, 1.0, 1.0);
            start
                .view()
                .transform_vector3(cam.position - start.position)
        };
        assert!(moved_in_view(Vec3::X).x > 0.99, "right");
        assert!(moved_in_view(Vec3::Y).y > 0.99, "up");
        assert!(moved_in_view(Vec3::Z).z < -0.99, "forward");

        let mut cam = start.clone();
        cam.look(0.1, 0.05);
        let turned = start.view().transform_vector3(cam.forward());
        assert!(turned.x > 0.0, "positive dx turns right");
        assert!(turned.y > 0.0, "positive dy looks up");
    }
}
