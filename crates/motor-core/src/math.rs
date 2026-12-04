use glam::{Mat4, Vec3, Vec4};

/// Right-handed perspective. Clip z is 0 at the near plane and 1 at the far plane (WebGPU).
pub fn perspective_webgpu(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let nf = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far * nf, -1.0),
        Vec4::new(0.0, 0.0, near * far * nf, 0.0),
    )
}

/// Right-handed orthographic. Eye-space z = -near maps to 0, z = -far maps to 1.
pub fn orthographic_webgpu(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    let rml = right - left;
    let tmb = top - bottom;
    let fmn = far - near;
    Mat4::from_cols(
        Vec4::new(2.0 / rml, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / tmb, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -1.0 / fmn, 0.0),
        Vec4::new(
            -(right + left) / rml,
            -(top + bottom) / tmb,
            -near / fmn,
            1.0,
        ),
    )
}

/// Directional light matrix that fits a box of half-size `extent` around `focus`.
pub fn directional_light_matrix(sun_dir: Vec3, focus: Vec3, extent: f32, depth: f32) -> Mat4 {
    let dir = sun_dir.normalize();
    let eye = focus + dir * depth * 0.5;
    let up = if dir.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
    let view = Mat4::look_at_rh(eye, focus, up);
    let proj = orthographic_webgpu(-extent, extent, -extent, extent, 0.05, depth);
    proj * view
}

/// Six inward planes of a WebGPU view-projection matrix, each stored as `(nx, ny, nz, d)`.
/// A sphere is inside when `dot(n, center) + d >= -radius` for every plane.
pub fn frustum_planes(view_proj: Mat4) -> [[f32; 4]; 6] {
    let cols = view_proj.to_cols_array_2d();
    let row = |i: usize| Vec4::new(cols[0][i], cols[1][i], cols[2][i], cols[3][i]);
    let rows = [row(0), row(1), row(2), row(3)];
    let raw = [
        rows[3] + rows[0],
        rows[3] - rows[0],
        rows[3] + rows[1],
        rows[3] - rows[1],
        rows[2],
        rows[3] - rows[2],
    ];
    let mut out = [[0.0; 4]; 6];
    for (i, plane) in raw.into_iter().enumerate() {
        let len = plane.truncate().length().max(1.0e-8);
        out[i] = (plane / len).to_array();
    }
    out
}

pub fn sphere_in_frustum(planes: &[[f32; 4]; 6], center: Vec3, radius: f32) -> bool {
    planes.iter().all(|plane| {
        let normal = Vec3::new(plane[0], plane[1], plane[2]);
        normal.dot(center) + plane[3] >= -radius
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ndc(proj: Mat4, view_z: f32) -> f32 {
        let clip = proj * Vec4::new(0.0, 0.0, view_z, 1.0);
        clip.z / clip.w
    }

    #[test]
    fn perspective_maps_near_and_far_to_zero_and_one() {
        let proj = perspective_webgpu(60f32.to_radians(), 1.0, 0.1, 100.0);
        let near_z = ndc(proj, -0.1);
        let far_z = ndc(proj, -100.0);
        assert!(near_z.abs() < 1.0e-4, "near {near_z}");
        assert!((far_z - 1.0).abs() < 1.0e-4, "far {far_z}");
        let mid = ndc(proj, -5.0);
        assert!(mid > 0.0 && mid < 1.0, "mid {mid}");
    }

    #[test]
    fn orthographic_maps_near_and_far_to_zero_and_one() {
        let proj = orthographic_webgpu(-10.0, 10.0, -10.0, 10.0, 0.05, 80.0);
        let near_z = ndc(proj, -0.05);
        let far_z = ndc(proj, -80.0);
        assert!(near_z.abs() < 1.0e-4, "near {near_z}");
        assert!((far_z - 1.0).abs() < 1.0e-3, "far {far_z}");
    }

    #[test]
    fn frustum_keeps_the_look_target_and_rejects_what_is_behind() {
        let eye = Vec3::new(0.0, 0.0, 8.0);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let proj = perspective_webgpu(60f32.to_radians(), 1.0, 0.1, 100.0);
        let planes = frustum_planes(proj * view);
        assert!(sphere_in_frustum(&planes, Vec3::ZERO, 0.5));
        assert!(!sphere_in_frustum(&planes, Vec3::new(0.0, 0.0, 20.0), 0.5));
        assert!(!sphere_in_frustum(&planes, Vec3::new(0.0, 80.0, 0.0), 0.5));
    }
}
