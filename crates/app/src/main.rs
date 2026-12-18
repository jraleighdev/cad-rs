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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Selection {
    Line(u32),
    Circle(u32),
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
    selected: Option<Selection>,
    last_status: Option<model::SolveStatus>,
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
        if self.tool == Tool::None {
            self.try_select(pos);
            return;
        }
        match self.tool {
            Tool::None => {} // handled by the early return above
            Tool::Line => {
                let p = self.sketch.add_point(pos.0, pos.1);
                if let Some(a) = self.sketch_last_point {
                    self.sketch.add_line(a, p);
                }
                self.sketch_last_point = Some(p);
                self.re_solve();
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
                    self.re_solve();
                }
            },
        }
    }

    fn re_solve(&mut self) {
        self.last_status = Some(self.sketch.solve());
        self.sketch_dirty = true;
    }

    /// Select the nearest line/circle within a small plane distance.
    fn try_select(&mut self, pos: (f64, f64)) {
        const THRESHOLD: f64 = 2.5; // mm
        let mut best: Option<(f64, Selection)> = None;
        for e in &self.sketch.entities {
            let d = match *e {
                model::SketchEntity::Line { p1, p2, .. } => {
                    let (ax, ay) = self.sketch.point_pos(p1);
                    let (bx, by) = self.sketch.point_pos(p2);
                    dist_point_segment(pos.0, pos.1, ax, ay, bx, by)
                }
                model::SketchEntity::Circle { id, .. } => {
                    let ((cx, cy), r) = self.sketch.circle_center_radius(id);
                    let d = ((pos.0 - cx).powi(2) + (pos.1 - cy).powi(2)).sqrt();
                    (d - r).abs()
                }
            };
            if d < THRESHOLD && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some(match *e {
                    model::SketchEntity::Line { id, .. } => (d, Selection::Line(id)),
                    model::SketchEntity::Circle { id, .. } => (d, Selection::Circle(id)),
                });
            }
        }
        self.selected = best.map(|(_, s)| s);
    }

    /// Add a dimension to the current selection at its current size.
    fn add_dimension_to_selection(&mut self) {
        let Some(sel) = self.selected else { return };
        let constraint = match sel {
            Selection::Line(id) => {
                let Some((a, b)) = self.sketch.entities.iter().find_map(|e| match *e {
                    model::SketchEntity::Line { id: i, p1, p2 } if i == id => Some((p1, p2)),
                    _ => None,
                }) else {
                    return;
                };
                let (ax, ay) = self.sketch.point_pos(a);
                let (bx, by) = self.sketch.point_pos(b);
                model::SketchConstraint::Distance {
                    a,
                    b,
                    value: ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt(),
                }
            }
            Selection::Circle(id) => {
                let Some(radius) = self.sketch.entities.iter().find_map(|e| match *e {
                    model::SketchEntity::Circle {
                        id: i, radius_param, ..
                    } if i == id => Some(self.sketch.params[&radius_param]),
                    _ => None,
                }) else {
                    return;
                };
                model::SketchConstraint::Diameter {
                    circle: id,
                    value: radius * 2.0,
                }
            }
        };
        let _ = self.sketch.add_constraint(constraint);
        self.re_solve();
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

/// Distance from a point to a segment in the plane.
fn dist_point_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    if len2 < 1e-12 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Whether a primary click routes into the sketch (drawing or selection).
/// Widget arbitration is egui's job (the viewport response loses to buttons
/// and windows drawn later); this only decides mode.
fn click_routes_to_sketch(mode: Mode) -> bool {
    mode == Mode::Sketch
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn entity_line_id(e: &model::SketchEntity) -> u32 {
        match e {
            model::SketchEntity::Line { id, .. } => *id,
            _ => unreachable!("line_id on non-line"),
        }
    }

    #[test]
    fn sketch_click_without_tool_selects() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.tool = Tool::None;
        // Click on the middle of the line.
        app.sketch_click((25.0, 0.0));
        assert_eq!(
            app.selected,
            Some(Selection::Line(entity_line_id(&app.sketch.entities[0])))
        );
    }

    #[test]
    fn click_routes_to_sketch_in_sketch_mode() {
        // Mode decides routing; widget arbitration is egui's (response).
        assert!(click_routes_to_sketch(Mode::Sketch));
        assert!(!click_routes_to_sketch(Mode::Orbit));
    }

    // Real-click reproduction through a headless eframe harness: entering
    // sketch mode and clicking with the Line tool MUST create a line.
    // Skipped unless E2E=1: needs a GPU adapter (wgpu headless).
    #[test]
    fn line_tool_clicks_create_line_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());

        harness.get_by_label("Sketch").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();

        let mut click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            harness.step();
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            harness.step();
        };
        click(&mut harness, egui::Pos2::new(300.0, 200.0));
        click(&mut harness, egui::Pos2::new(400.0, 300.0));

        let app = harness.state_mut();
        assert_eq!(app.sketch.points.len(), 2, "two clicks → two points");
        assert_eq!(app.sketch.entities.len(), 1, "two clicks → one line");
    }
}

impl eframe::App for ViewApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        ui.painter().rect_filled(
            ui.max_rect(),
            0.0,
            egui::Color32::from_rgb(24, 24, 28),
        );
        // All egui chrome comes first: the UI must work (and be testable)
        // even when the wgpu render state is unavailable.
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
            // The button shows the mode you'd switch TO, not the current one.
            let mode_label = match self.mode {
                Mode::Orbit => "Sketch",
                Mode::Sketch => "3D",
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
                    self.selected = None;
                }
                if ui.button("Circle").clicked() {
                    self.tool = Tool::Circle;
                    self.sketch_last_point = None;
                    self.selected = None;
                }
                if ui.button("Clear").clicked() {
                    self.sketch = model::Sketch::new();
                    self.tool = Tool::None;
                    self.sketch_last_point = None;
                    self.selected = None;
                    self.last_status = None;
                    self.sketch_dirty = true;
                }
            }
        });

        // Dimension panel (sketch mode only): floating window, right side.
        if self.mode == Mode::Sketch {
            let mut re_solve_needed = false;
            let constraints = self.sketch.constraints.clone();
            egui::Window::new("Dimensions")
                .anchor(egui::Align2::RIGHT_TOP, [-8.0, 8.0])
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    for (idx, c) in constraints.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let idx = idx as u32;
                            match *c {
                                model::SketchConstraint::Distance { value, .. } => {
                                    ui.label("dist");
                                    let mut v = value;
                                    if ui.add(egui::DragValue::new(&mut v).speed(0.5)).changed() {
                                        let _ = self.sketch.set_dimension(idx, v);
                                        re_solve_needed = true;
                                    }
                                }
                                model::SketchConstraint::Diameter { value, .. } => {
                                    ui.label("⌀");
                                    let mut v = value;
                                    if ui.add(egui::DragValue::new(&mut v).speed(0.5)).changed() {
                                        let _ = self.sketch.set_dimension(idx, v);
                                        re_solve_needed = true;
                                    }
                                }
                                model::SketchConstraint::Coincident { .. } => {
                                    ui.label("coincident");
                                }
                            }
                            if ui.button("✕").clicked() {
                                self.sketch.remove_constraint(idx);
                                re_solve_needed = true;
                            }
                        });
                    }
                    ui.separator();
                    let sel_label = match self.selected {
                        Some(Selection::Line(_)) => "line selected — Add Distance",
                        Some(Selection::Circle(_)) => "circle selected — Add Diameter",
                        None => "click an entity to select",
                    };
                    ui.label(sel_label);
                    if self.selected.is_some() && ui.button("Add Dimension").clicked() {
                        self.add_dimension_to_selection();
                        re_solve_needed = true;
                    }
                    ui.separator();
                    ui.label(match self.last_status {
                        Some(model::SolveStatus::SolvedOk { dof }) => {
                            format!("OK — {dof} degrees of freedom left")
                        }
                        Some(model::SolveStatus::RedundantOk) => "OK (redundant constraints)".to_string(),
                        Some(model::SolveStatus::Inconsistent) => "⚠ inconsistent constraints".to_string(),
                        Some(model::SolveStatus::DidntConverge) => "⚠ did not converge".to_string(),
                        Some(model::SolveStatus::TooManyUnknowns) => "⚠ too many unknowns".to_string(),
                        None => "no sketch edits yet".to_string(),
                    });
                });
            if re_solve_needed {
                self.re_solve();
            }
        }

        // Viewport click surface: takes the space BELOW the toolbar only, so
        // it never overlaps the toolbar, menu or windows — no arbitration
        // games, buttons always work, viewport always clickable.
        let rect = ui.available_rect_before_wrap();
        let viewport = ui.allocate_rect(rect, egui::Sense::click());

        // Camera input: orbit/pan/zoom in 3D mode; zoom/pan only in sketch mode.
        let mut orbit = (0.0, 0.0);
        let mut pan = (0.0, 0.0);
        let mut zoom = 1.0f32;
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
        });
        self.camera.orbit(orbit.0, orbit.1);
        self.camera.pan(pan.0 * 0.002, pan.1 * 0.002);
        self.camera.zoom(zoom);

        if viewport.clicked()
            && click_routes_to_sketch(self.mode)
            && let Some(screen_pos) = viewport.hover_pos()
        {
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

        // The 3D viewport is the only part that needs the GPU.
        let Some(render_state) = frame.wgpu_render_state() else {
            return; // no GPU: grid/solid unavailable, but the UI above still worked
        };
        self.viewport.init(render_state);
        if !self.scene_loaded {
            self.load_scene();
        }

        // In sketch mode hide the solid; show only grid + sketch overlay.
        self.viewport.paint(ui, render_state, &self.camera, self.mode == Mode::Orbit);
    }
}
