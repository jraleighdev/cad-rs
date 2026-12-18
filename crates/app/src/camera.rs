use glam::{Mat4, Vec2, Vec3, Vec4, camera::rh};

pub const MIN_ZOOM_RADIUS: f32 = 0.5;
pub const MAX_ZOOM_RADIUS: f32 = 2000.0;
const MAX_PITCH: f32 = 89.0_f32.to_radians();

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub target: Vec3,
    pub radius: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            radius: 150.0,
            yaw: -45.0_f32.to_radians(),
            pitch: 35.0_f32.to_radians(),
        }
    }
}

impl Camera {
    /// World-space position of the camera on its orbit.
    pub fn orbit_position(&self) -> Vec3 {
        Vec3::new(
            self.radius * self.pitch.cos() * self.yaw.cos(),
            self.radius * self.pitch.sin(),
            self.radius * self.pitch.cos() * self.yaw.sin(),
        ) + self.target
    }

    pub fn view(&self) -> Mat4 {
        rh::view::look_at_mat4(self.orbit_position(), self.target, Vec3::Y)
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        rh::proj::directx::perspective(45.0_f32.to_radians(), aspect, 0.01, 10_000.0)
    }

    pub fn orbit(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw += d_yaw;
        self.pitch = (self.pitch + d_pitch).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Pan the target in the camera's right/up plane, scaled by orbit radius.
    pub fn pan(&mut self, d_x: f32, d_y: f32) {
        let pos = self.orbit_position();
        let forward = (self.target - pos).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        self.target += right * (d_x * self.radius) + up * (d_y * self.radius);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.radius = (self.radius * factor).clamp(MIN_ZOOM_RADIUS, MAX_ZOOM_RADIUS);
    }

    /// A view ray through the given NDC point at the given aspect ratio:
    /// (origin, normalized direction).
    pub fn view_ray(&self, ndc: glam::Vec2, aspect: f32) -> (Vec3, Vec3) {
        let vp = self.projection(aspect) * self.view();
        let inv = vp.inverse();
        let unproj = |ndc: Vec3| {
            let clip = Vec4::new(ndc.x, ndc.y, ndc.z, 1.0);
            let p = inv * clip;
            Vec3::new(p.x / p.w, p.y / p.w, p.z / p.w)
        };
        let near = unproj(Vec3::new(ndc.x, ndc.y, 0.0));
        let far = unproj(Vec3::new(ndc.x, ndc.y, 1.0));
        (near, (far - near).normalize())
    }
}

/// Intersect a ray with the z = 0 plane (the XY workplane); returns (x, y) mm.
pub fn ray_plane_z0(origin: Vec3, dir: Vec3) -> Option<Vec2> {
    if dir.z.abs() < 1e-9 {
        return None;
    }
    let t = -origin.z / dir.z;
    if !t.is_finite() {
        return None;
    }
    let hit = origin + dir * t;
    Some(Vec2::new(hit.x, hit.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_clamps() {
        let mut cam = Camera::default();
        cam.zoom(100.0);
        assert_eq!(cam.radius, MAX_ZOOM_RADIUS);
        let mut cam = Camera::default();
        cam.zoom(0.0001);
        assert_eq!(cam.radius, MIN_ZOOM_RADIUS);
    }

    #[test]
    fn pitch_clamps() {
        let mut cam = Camera::default();
        cam.orbit(0.0, 1e6);
        assert!(cam.pitch < 90.0_f32.to_radians());
        cam.orbit(0.0, -1e6);
        assert!(cam.pitch > -90.0_f32.to_radians());
    }

    #[test]
    fn view_looks_at_target() {
        let cam = Camera::default();
        let view = cam.view();
        // The camera position maps to the origin.
        let eye = view.transform_point3(cam.orbit_position());
        assert!(eye.abs_diff_eq(Vec3::ZERO, 1e-4), "got {eye:?}");
        // And the target sits on the -Z axis at orbit distance.
        let t = view.transform_point3(cam.target);
        assert!(t.x.abs() < 1e-4 && t.y.abs() < 1e-4, "got {t:?}");
        assert!((t.z + cam.radius).abs() < 1e-2, "got {t:?}");
    }

    #[test]
    fn unproject_center_hits_origin() {
        // Sketch camera: on the +Z axis looking along the plane normal.
        let mut cam = Camera::default();
        cam.target = Vec3::ZERO;
        cam.yaw = 90.0_f32.to_radians();
        cam.pitch = 0.0;
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        let hit = ray_plane_z0(origin, dir).expect("ray should hit plane");
        assert!(hit.abs_diff_eq(glam::Vec2::ZERO, 1e-2), "got {hit:?}");
    }

    #[test]
    fn unproject_corners_consistent() {
        let mut cam = Camera::default();
        cam.target = Vec3::ZERO;
        cam.yaw = 90.0_f32.to_radians();
        cam.pitch = 0.0;
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let (origin, dir) = cam.view_ray(glam::Vec2::new(sx, sy), 1.0);
                let hit = ray_plane_z0(origin, dir).expect("ray should hit plane");
                // Corner rays must land symmetric across both axes.
                assert!(hit.x.abs() > 1.0 && hit.y.abs() > 1.0, "got {hit:?}");
                let (o2, d2) = cam.view_ray(glam::Vec2::new(-sx, -sy), 1.0);
                let mirrored = ray_plane_z0(o2, d2).unwrap();
                let neg = -mirrored;
                assert!(
                    (hit.x + mirrored.x).abs() < 1e-2 && (hit.y + mirrored.y).abs() < 1e-2,
                    "{hit:?} vs {neg:?}"
                );
            }
        }
    }

    #[test]
    fn ray_parallel_to_plane_returns_none() {
        // Camera in the z=0 plane looking along it: ray parallel → no hit.
        let mut cam = Camera::default();
        cam.pitch = 0.0;
        cam.yaw = 0.0;
        cam.target = Vec3::new(0.0, 100.0, 0.0);
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        assert!(ray_plane_z0(origin, dir).is_none());
    }
}
