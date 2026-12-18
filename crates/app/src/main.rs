mod camera;
mod viewport;

use camera::{ray_plane_z0, Camera};
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("cad-rs"),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native("cad-rs", options, Box::new(|_cc| Ok(Box::new(ViewApp::default()))))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Orbit,
    Sketch,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Tool {
    #[default]
    None,
    Line,
    Circle,
}

#[derive(Default)]
struct ViewApp {
    camera: Camera,
    viewport: viewport::Viewport,
    shape: Option<kernel::Shape>,
    scene_loaded: bool,
    mode: Mode,
    tool: Tool,
    sketch: model::Sketch,
    sketch_dirty: bool,
    /// Last placed point, for chaining lines and centering circles.
    sketch_last_point: Option<u32>,
}

impl ViewApp {
    fn load_scene(&mut self) {
        let Ok(shape) = kernel::make_box(50.0, 50.0, 25.0) else {
            return;
        };
        let Ok(tess) = kernel::tessellate(&shape, 0.1) else {
            return;
        };
        self.viewport.set_scene(Some(tess.mesh), Some(tess.edges));
        self.shape = Some(shape);
        self.scene_loaded = true;
    }

    fn enter_sketch(&mut self) {
        self.mode = Mode::Sketch;
        self.tool = Tool::None;
        self.sketch_last_point = None;
        self.sketch_dirty = true;
        // Sketch camera: on the +Z axis, looking along the plane normal.
        self.camera.target = glam::Vec3::ZERO;
        self.camera.yaw = 90.0_f32.to_radians();
        self.camera.pitch = 0.0;
        self.camera.radius = 150.0;
    }

    /// Convert the solved sketch to world-space overlay segments (z=0 plane).
    fn sketch_segments(&self) -> Vec<[f32; 3]> {
        let mut segs = Vec::new();
        for e in &self.sketch.entities {
            match *e {
                model::SketchEntity::Line { p1, p2, .. } => {
                    let (ax, ay) = self.sketch.point_pos(p1);
                    let (bx, by) = self.sketch.point_pos(p2);
                    segs.push([ax as f32, ay as f32, 0.0]);
                    segs.push([bx as f32, by as f32, 0.0]);
                }
                model::SketchEntity::Circle { id, .. } => {
                    let ((cx, cy), r) = self.sketch.circle_center_radius(id);
                    const N: usize = 32;
                    for i in 0..N {
                        let a0 = (i as f64) * std::f64::consts::TAU / N as f64;
                        let a1 = ((i + 1) as f64) * std::f64::consts::TAU / N as f64;
                        segs.push([
                            (cx + r * a0.cos()) as f32,
                            (cy + r * a0.sin()) as f32,
                            0.0,
                        ]);
                        segs.push([
                            (cx + r * a1.cos()) as f32,
                            (cy + r * a1.sin()) as f32,
                            0.0,
                        ]);
                    }
                }
            }
        }
        segs
    }

    /// Handle a primary click in sketch mode at plane coordinates.
    fn sketch_click(&mut self, pos: (f64, f64)) {
        match self.tool {
            Tool::None => {}
            Tool::Line => {
                let p = self.sketch.add_point(pos.0, pos.1);
                if let Some(a) = self.sketch_last_point {
                    self.sketch.add_line(a, p);
                }
                self.sketch_last_point = Some(p);
                self.sketch.solve();
                self.sketch_dirty = true;
            }
            Tool::Circle => match self.sketch_last_point {
                None => {
                    let p = self.sketch.add_point(pos.0, pos.1);
                    self.sketch_last_point = Some(p);
                }
                Some(c) => {
                    let (cx, cy) = self.sketch.point_pos(c);
                    let r = ((pos.0 - cx).powi(2) + (pos.1 - cy).powi(2)).sqrt().max(0.5);
                    self.sketch.add_circle(c, r);
                    self.sketch_last_point = None;
                    self.sketch.solve();
                    self.sketch_dirty = true;
                }
            },
        }
    }

    fn export_stl_dialog(&self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("part.stl")
            .add_filter("STL mesh", &["stl"])
            .save_file()
        else {
            return;
        };
        if let Some(shape) = &self.shape
            && let Err(e) = kernel::export_stl(shape, &path)
        {
            eprintln!("STL export failed: {e:?}");
        }
    }
}

impl eframe::App for ViewApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        ui.painter().rect_filled(
            ui.max_rect(),
            0.0,
            egui::Color32::from_rgb(24, 24, 28),
        );
        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        self.viewport.init(render_state);
        if !self.scene_loaded {
            self.load_scene();
        }

        ui.menu_button("File", |ui| {
            if ui.button("Export STL…").clicked() {
                self.export_stl_dialog();
            }
            if ui.button("Quit").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });

        // Mode + tool toolbar.
        ui.horizontal(|ui| {
            let mode_label = match self.mode {
                Mode::Orbit => "3D",
                Mode::Sketch => "Sketch",
            };
            if ui.button(mode_label).clicked() {
                match self.mode {
                    Mode::Orbit => self.enter_sketch(),
                    Mode::Sketch => self.mode = Mode::Orbit,
                }
            }
            if self.mode == Mode::Sketch {
                ui.separator();
                if ui.button("Line").clicked() {
                    self.tool = Tool::Line;
                    self.sketch_last_point = None;
                }
                if ui.button("Circle").clicked() {
                    self.tool = Tool::Circle;
                    self.sketch_last_point = None;
                }
                if ui.button("Clear").clicked() {
                    self.sketch = model::Sketch::new();
                    self.tool = Tool::None;
                    self.sketch_last_point = None;
                    self.sketch_dirty = true;
                }
            }
        });

        let rect = ui.max_rect();

        // Camera input: orbit/pan/zoom in 3D mode; zoom/pan only in sketch mode.
        let mut orbit = (0.0, 0.0);
        let mut pan = (0.0, 0.0);
        let mut zoom = 1.0f32;
        let mut clicked: Option<egui::Pos2> = None;
        ui.ctx().input(|i| {
            let p = &i.pointer;
            if self.mode == Mode::Orbit {
                if p.primary_down() {
                    let d = p.delta();
                    orbit = (d.x * 0.01, d.y * 0.01);
                } else if p.middle_down() || p.secondary_down() {
                    let d = p.delta();
                    pan = (d.x, d.y);
                }
            }
            zoom = (1.0f32 - i.smooth_scroll_delta().y * 0.0015).max(1e-3);
            if self.mode == Mode::Sketch
                && self.tool != Tool::None
                && p.primary_clicked()
                && p.interact_pos().map(|pos| rect.contains(pos)).unwrap_or(false)
            {
                clicked = Some(p.interact_pos().unwrap());
            }
        });
        self.camera.orbit(orbit.0, orbit.1);
        self.camera.pan(pan.0 * 0.002, pan.1 * 0.002);
        self.camera.zoom(zoom);

        if let Some(screen_pos) = clicked {
            let ndc = egui::Pos2::ZERO;
            let _ = ndc;
            let ndc = glam::Vec2::new(
                2.0 * (screen_pos.x - rect.left()) / rect.width() - 1.0,
                1.0 - 2.0 * (screen_pos.y - rect.top()) / rect.height(),
            );
            let (origin, dir) = self.camera.view_ray(ndc, rect.aspect_ratio());
            if let Some(plane_pos) = ray_plane_z0(origin, dir) {
                self.sketch_click((plane_pos.x as f64, plane_pos.y as f64));
            }
        }

        if self.sketch_dirty {
            self.viewport.set_sketch(self.sketch_segments());
            self.sketch_dirty = false;
        }

        // In sketch mode hide the solid; show only grid + sketch overlay.
        self.viewport.paint(ui, render_state, &self.camera, self.mode == Mode::Orbit);
    }
}
