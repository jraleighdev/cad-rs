use glam::{Mat4, Vec3, Vec4, camera::rh};

pub const MIN_ZOOM_RADIUS: f32 = 0.5;
pub const MAX_ZOOM_RADIUS: f32 = 2000.0;
const MAX_PITCH: f32 = 89.0_f32.to_radians();

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub target: Vec3,
    pub radius: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// Screen-up direction; +Y except when the view direction is ±Y.
    pub up: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            radius: 150.0,
            yaw: -45.0_f32.to_radians(),
            pitch: 35.0_f32.to_radians(),
            up: Vec3::Y,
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
        rh::view::look_at_mat4(self.orbit_position(), self.target, self.up)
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

/// Intersect a ray with a sketch plane through the origin; returns the hit
/// in the plane's own (u, v) coordinates.
pub fn ray_plane_uv(origin: Vec3, dir: Vec3, plane: model::Plane) -> Option<(f64, f64)> {
    let n = {
        let nn = plane.normal();
        Vec3::new(nn[0] as f32, nn[1] as f32, nn[2] as f32)
    };
    let denom = dir.dot(n);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = -origin.dot(n) / denom;
    if !t.is_finite() {
        return None;
    }
    let hit = origin + dir * t;
    let (bu, bv) = plane.basis();
    let bu = Vec3::new(bu[0] as f32, bu[1] as f32, bu[2] as f32);
    let bv = Vec3::new(bv[0] as f32, bv[1] as f32, bv[2] as f32);
    Some((hit.dot(bu) as f64, hit.dot(bv) as f64))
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
        let cam = Camera {
            target: Vec3::ZERO,
            yaw: 90.0_f32.to_radians(),
            pitch: 0.0,
            ..Camera::default()
        };
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        let hit = ray_plane_uv(origin, dir, model::Plane::XY).expect("ray should hit plane");
        let hit = glam::Vec2::new(hit.0 as f32, hit.1 as f32);
        assert!(hit.abs_diff_eq(glam::Vec2::ZERO, 1e-2), "got {hit:?}");
    }

    #[test]
    fn unproject_corners_consistent() {
        let cam = Camera {
            target: Vec3::ZERO,
            yaw: 90.0_f32.to_radians(),
            pitch: 0.0,
            ..Camera::default()
        };
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let (origin, dir) = cam.view_ray(glam::Vec2::new(sx, sy), 1.0);
                let hit = ray_plane_uv(origin, dir, model::Plane::XY).expect("ray should hit plane");
        let hit = glam::Vec2::new(hit.0 as f32, hit.1 as f32);
                // Corner rays must land symmetric across both axes.
                assert!(hit.x.abs() > 1.0 && hit.y.abs() > 1.0, "got {hit:?}");
                let (o2, d2) = cam.view_ray(glam::Vec2::new(-sx, -sy), 1.0);
                let mirrored = ray_plane_uv(o2, d2, model::Plane::XY).unwrap();
                let mirrored = glam::Vec2::new(mirrored.0 as f32, mirrored.1 as f32);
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
        let cam = Camera {
            pitch: 0.0,
            yaw: 0.0,
            target: Vec3::new(0.0, 100.0, 0.0),
            ..Camera::default()
        };
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        assert!(ray_plane_uv(origin, dir, model::Plane::XY).is_none());
    }

    #[test]
    fn unproject_yz_plane_center_and_corners() {
        // Sketch camera for YZ sits on +X looking at the origin; up stays Y.
        let cam = Camera {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            ..Camera::default()
        };
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        let (u, v) = ray_plane_uv(origin, dir, model::Plane::YZ).expect("ray should hit YZ");
        assert!(u.abs() < 1e-2 && v.abs() < 1e-2, "center hit {u},{v}");
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let (o, d) = cam.view_ray(glam::Vec2::new(sx, sy), 1.0);
                let hit = ray_plane_uv(o, d, model::Plane::YZ).expect("corner hit");
                assert!(hit.0.abs() > 1.0 && hit.1.abs() > 1.0, "{hit:?}");
            }
        }
    }

    #[test]
    fn unproject_xz_plane_center() {
        // XZ is viewed along its ±Y normal; the camera needs a non-Y up.
        let cam = Camera {
            target: Vec3::ZERO,
            up: Vec3::Z,
            pitch: 89.0_f32.to_radians(), // nearly straight down −Y
            ..Camera::default()
        };
        let (origin, dir) = cam.view_ray(glam::Vec2::ZERO, 1.0);
        let (u, v) = ray_plane_uv(origin, dir, model::Plane::XZ).expect("ray should hit XZ");
        assert!(u.abs() < 2.0 && v.abs() < 2.0, "center hit {u},{v}");
    }
}
