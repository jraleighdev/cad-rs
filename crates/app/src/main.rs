mod camera;
mod settings;
mod theme;
mod viewport;

use camera::{Camera, ray_plane_uv};
use eframe::egui;
use settings::Settings;
use std::path::PathBuf;
use theme::{StatusSeverity, severity_color};

/// Pick radii in screen pixels: entities hug the drawn line, points
/// keep a little generosity; the grab uses the point radius. Converted
/// to plane units at the cursor (see `px_per_mm_at`).
const PICK_PX_ENTITY: f64 = 6.0;
const PICK_PX_POINT: f64 = 10.0;
/// Headless-test stand-in for the viewport rect (matches the kittest
/// size) so `pick_radii_mm` works without a rendered frame.
fn pick_fallback_rect() -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(800.0, 600.0))
}

/// Point-marker radii in plane mm (visual tweak; the user tuned these
/// down from 3/4).
const POINT_MARKER: f64 = 1.5;
const POINT_MARKER_SELECTED: f64 = 2.0;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("cad-rs"),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native(
        "cad-rs",
        options,
        Box::new(|cc| {
            theme::apply_egui(&cc.egui_ctx);
            let settings = match Settings::default_path() {
                Some(path) => Settings::load_from(&path),
                None => Settings::default(),
            };
            Ok(Box::new(ViewApp::from_settings(settings)))
        }),
    )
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
    Rectangle,
    Polygon,
    Arc,
    /// One-shot point-to-point dimension: click point, click point.
    Dimension,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Selection {
    Line(u32),
    Circle(u32),
    Arc(u32),
    Point(u32),
}

struct ViewApp {
    camera: Camera,
    viewport: viewport::Viewport,
    shape: Option<kernel::Shape>,
    mode: Mode,
    tool: Tool,
    sketch: model::Sketch,
    sketch_dirty: bool,
    /// Last placed point, for chaining lines and centering circles.
    sketch_last_point: Option<u32>,
    /// View > Show planes toggle for the origin-plane squares.
    show_planes: bool,
    /// View > Show points toggle for the per-point sketch markers
    /// (origin marker always renders); persisted in the settings file.
    pub show_points: bool,
    /// Where settings save; None ⇒ the default path at save time. Tests
    /// redirect it so the suite never touches the user's real file.
    pub settings_save_path: Option<PathBuf>,
    /// One-time upload guard for the constant plane geometry.
    planes_uploaded: bool,    /// Current selection (multi: click-stacking and box-select).
    selected: Vec<Selection>,
    /// Hover preview: nearest point/entity within the pick radius.
    hover: Option<Selection>,
    /// In-progress rubber-band selection box, plane coords (start, cursor).
    box_select: Option<((f64, f64), (f64, f64))>,
    /// A tool-armed press on empty space: a drag from here draws the
    /// shape (box-select is off while a drawing tool is armed).
    tool_drag_start: Option<(f64, f64)>,
    /// Where a point grab started — the pointer-move handler fires every
    /// frame while grabbing, so drag-select/move must gate on real
    /// movement from here, not just on being called.
    drag_start_pos: Option<(f64, f64)>,
    /// The press started ON an existing point (attach-start): its
    /// no-move release must suppress the click (the start is already
    /// placed); a mid-shape no-move release must not.
    tool_drag_attached: bool,
    /// Point being dragged (drag-to-solve).
    dragging: Option<u32>,
    /// Whether the current pointer press has moved beyond click distance.
    drag_moved: bool,
    /// In-progress Dimension tool: the first clicked point (None until then).
    dimension_first: Option<u32>,
    /// Dimension placement drag: the grabbed constraint's index.
    dimension_dragging: Option<u32>,
    was_primary_down: bool,
    /// Whether the current primary drag started inside the viewport —
    /// drags that started on panels (resize handles, tree rows) must not
    /// orbit/pan the camera.
    viewport_drag: bool,
    /// The viewport surface rect as of last paint — the click surface
    /// pointer gestures are gated against.
    viewport_rect: Option<egui::Rect>,
    /// 3-point arc tool state: stage (0 start, 1 end, 2 on-arc), the start
    /// vertex, and the (points, entities) lengths at start — Esc truncates.
    arc_stage: usize,
    arc_start: Option<u32>,
    arc_base: (usize, usize),
    /// Polygon tool state: first vertex, vertices placed so far, and the
    /// (points, entities) lengths at start — Esc truncates back to it.
    polygon_start: Option<u32>,
    polygon_vertices: usize,
    polygon_base: (usize, usize),
    last_status: Option<model::SolveStatus>,
    /// Display name saved into the part file (defaults "Untitled").
    part_name: String,
    /// Where the part was last saved/loaded from; Save goes here directly.
    file_path: Option<PathBuf>,
    /// Unsaved changes exist (set by re_solve and select_plane).
    part_dirty: bool,
    /// The part's named variables (the panel table); saved into the part
    /// file and kept on load.
    variables: Vec<model::Variable>,
    /// The part's default measurement unit (entry + display scale only;
    /// storage stays mm).
    unit: model::Unit,
    /// Transient user-facing hint (a refusal message); cleared by the
    /// next solve.
    status_hint: Option<(StatusSeverity, String)>,
}

impl Default for ViewApp {
    /// `show_planes` defaults on (planes visible); everything else to its
    /// natural empty value.
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            viewport: viewport::Viewport::default(),
            shape: None,
            mode: Mode::default(),
            tool: Tool::default(),
            sketch: model::Sketch::default(),
            dimension_first: None,
            dimension_dragging: None,
            variables: Vec::new(),
            unit: model::Unit::Mm,
            status_hint: None,
            // First-frame overlay upload: the sketch_dirty gate in ui()
            // must pass at startup so the origin marker draws immediately.
            sketch_dirty: true,
            sketch_last_point: None,
            show_planes: true,
            show_points: true,
            settings_save_path: None,
            planes_uploaded: false,
            selected: Vec::new(),
            hover: None,
            box_select: None,
            tool_drag_start: None,
            tool_drag_attached: false,
            drag_start_pos: None,
            dragging: None,
            drag_moved: false,
            was_primary_down: false,
            viewport_drag: false,
            viewport_rect: None,
            arc_stage: 0,
            arc_start: None,
            arc_base: (0, 0),
            polygon_start: None,
            polygon_vertices: 0,
            polygon_base: (0, 0),
            last_status: None,
            part_name: "Untitled".to_string(),
            file_path: None,
            part_dirty: false,
        }
    }
}

impl ViewApp {
    /// The production constructor: startup settings drive the flags.
    pub fn from_settings(settings: Settings) -> Self {
        Self {
            show_points: settings.show_points,
            ..Self::default()
        }
    }

    /// Persist settings after a change; a failure is a stderr note — the
    /// toggle stands regardless. The path is injectable so tests never
    /// touch the user's real settings file.
    fn save_settings(&self) {
        let path = self
            .settings_save_path
            .clone()
            .or_else(Settings::default_path);
        self.save_settings_to(path);
    }

    fn save_settings_to(&self, path: Option<std::path::PathBuf>) {
        let Some(path) = path else { return };
        let s = Settings {
            show_points: self.show_points,
        };
        if let Err(e) = s.save_to(&path) {
            eprintln!("settings: save failed: {e}");
        }
    }

    fn enter_sketch(&mut self) {
        self.mode = Mode::Sketch;
        self.tool = Tool::None;
        self.sketch_last_point = None;
        self.sketch_dirty = true;
        self.snap_camera_to_plane();
    }

    /// Switch the sketch plane: fresh sketch on it, camera snapped onto its
    /// normal axis.
    fn select_plane(&mut self, plane: model::Plane) {
        self.sketch = model::Sketch::on_plane(plane);
        self.tool = Tool::None;
        self.sketch_last_point = None;
        self.selected.clear();
        self.hover = None;
        self.last_status = None;
        self.sketch_dirty = true;
        self.part_dirty = true;
        self.snap_camera_to_plane();
    }

    /// Put the camera on the sketch plane's normal axis, looking at the
    /// origin along it. XZ is viewed from +Y (the plane's ±Y normal is the
    /// same plane seen from either side), so the up vector must leave +Y.
    fn snap_camera_to_plane(&mut self) {
        self.camera.target = glam::Vec3::ZERO;
        self.camera.radius = 150.0;
        match self.sketch.plane {
            model::Plane::XY => {
                self.camera.yaw = 90.0_f32.to_radians();
                self.camera.pitch = 0.0;
                self.camera.up = glam::Vec3::Y;
            }
            model::Plane::YZ => {
                self.camera.yaw = 0.0;
                self.camera.pitch = 0.0;
                self.camera.up = glam::Vec3::Y;
            }
            model::Plane::XZ => {
                self.camera.yaw = 0.0;
                self.camera.pitch = 89.0_f32.to_radians();
                self.camera.up = glam::Vec3::Z;
            }
        }
    }

    /// Convert the solved sketch to world-space overlay segments (z=0 plane).
    /// `cursor`: current pointer position on the plane, for rubber-band
    /// previews while a tool is active.
    fn sketch_segments(&self, cursor: Option<(f64, f64)>) -> OverlayGeometry {
        let mut segs = Vec::new();
        let mut highlighted: Vec<[f32; 3]> = Vec::new();
        let mut dimensions: Vec<[f32; 3]> = Vec::new();
        let mut dimensions_highlighted: Vec<[f32; 3]> = Vec::new();

        // Dimension connectors: what each dimension measures, drawn on top.
        // The dimension under the cursor highlights (lighter violet).
        let hovered_dimension = cursor.and_then(|(cu, cv)| {
            self.sketch.constraints.iter().enumerate().find_map(
                |(i, c)| match *c {
                    model::SketchConstraint::Distance { a, b, offset, .. } => {
                        let (foot_a, foot_b, _) = self.dimension_feet(a, b, offset)?;
                        (dist_point_segment(
                            cu, cv, foot_a.0, foot_a.1, foot_b.0, foot_b.1,
                        ) <= 8.0)
                            .then_some(i)
                    }
                    model::SketchConstraint::Diameter { circle, value, angle, .. } => {
                        let geom = self.diameter_geometry(circle, value, angle)?;
                        let (pa, pb) = geom.pick;
                        (dist_point_segment(
                            cu, cv, pa.0, pa.1, pb.0, pb.1,
                        ) <= 8.0)
                            .then_some(i)
                    }
                    _ => None,
                },
            )
        });
        for (ci, c) in self.sketch.constraints.iter().enumerate() {
            let mut group: Vec<[f32; 3]> = Vec::new();
            match *c {
                model::SketchConstraint::Distance { a, b, offset, .. } => {
                    let (au, av) = self.sketch.point_pos(a);
                    let (bu, bv) = self.sketch.point_pos(b);
                    let wa = self.sketch.plane.to_world(au, av);
                    let wb = self.sketch.plane.to_world(bu, bv);
                    let push = |p: (f64, f64), out: &mut Vec<[f32; 3]>| {
                        let w = self.sketch.plane.to_world(p.0, p.1);
                        out.push([w[0] as f32, w[1] as f32, w[2] as f32]);
                    };
                    if offset.abs() < 1e-9 {
                        // Old files / unplaced: the plain connector, as today.
                        group.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                        group.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                    } else {
                        let Some((foot_a, foot_b, _)) = self.dimension_feet(a, b, offset) else {
                            // Degenerate: no direction, no lines — the label
                            // alone marks the point (a lone vertex would
                            // corrupt the LineList pairing).
                            continue;
                        };
                        // Witness lines: point → foot, overshooting 2 mm past.
                        let overshoot = |p: (f64, f64), foot: (f64, f64)| -> (f64, f64) {
                            let (fx, fy) = foot;
                            let (px, py) = p;
                            let l = ((fx - px).powi(2) + (fy - py).powi(2)).sqrt();
                            if l < 1e-9 {
                                foot
                            } else {
                                (fx + (fx - px) / l * 2.0, fy + (fy - py) / l * 2.0)
                            }
                        };
                        let tail_a = overshoot((au, av), foot_a);
                        let tail_b = overshoot((bu, bv), foot_b);
                        push((au, av), &mut group);
                        push(tail_a, &mut group);
                        push((bu, bv), &mut group);
                        push(tail_b, &mut group);
                        // Dimension line between the feet.
                        push(foot_a, &mut group);
                        push(foot_b, &mut group);
                        // Arrowheads: two ~4 mm strokes per end, ~30° inward.
                        for (foot, other) in [(foot_a, foot_b), (foot_b, foot_a)] {
                            let (ox, oy) = other;
                            let (fx, fy) = foot;
                            let l = ((ox - fx).powi(2) + (oy - fy).powi(2)).sqrt();
                            if l < 1e-9 {
                                continue;
                            }
                            let (ux, uy) = ((ox - fx) / l, (oy - fy) / l);
                            // Inward = toward the other foot; strokes splay 30°.
                            Self::push_arrowhead(&mut group, &self.sketch.plane, foot, (ux, uy));
                        }
                    }
                    if hovered_dimension == Some(ci) {
                        dimensions_highlighted.extend(group);
                    } else {
                        dimensions.extend(group);
                    }
                }
                model::SketchConstraint::Diameter { circle, value, angle, .. } => {
                    if let Some(geom) = self.diameter_geometry(circle, value, angle) {
                        let push_pair = |out: &mut Vec<[f32; 3]>, p: ((f64, f64), (f64, f64))| {
                            let w0 = self.sketch.plane.to_world(p.0 .0, p.0 .1);
                            let w1 = self.sketch.plane.to_world(p.1 .0, p.1 .1);
                            out.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
                            out.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
                        };
                        let mut group: Vec<[f32; 3]> = Vec::new();
                        for seg in &geom.segments {
                            push_pair(&mut group, *seg);
                        }
                        for (tip, dir) in &geom.arrows {
                            Self::push_arrowhead(&mut group, &self.sketch.plane, *tip, *dir);
                        }
                        if hovered_dimension == Some(ci) {
                            dimensions_highlighted.extend(group);
                        } else {
                            dimensions.extend(group);
                        }
                    }
                }
                _ => {}
            }
        }

        // Point markers: a circle-with-dot per sketch point, so a placed
        // but unconnected point is visible; selected points highlight.
        // View > Show points hides them (origin marker below is
        // unconditional; snapping and selection are unaffected).
        if self.show_points {
            for p in &self.sketch.points {
                let (x, y) = self.sketch.point_pos(p.id);
                let r = if self.selected.contains(&Selection::Point(p.id)) {
                    POINT_MARKER_SELECTED
                } else {
                    POINT_MARKER
                };
                let dest = if self.selected.contains(&Selection::Point(p.id)) {
                    &mut highlighted
                } else {
                    &mut segs
                };
                Self::push_point_marker(dest, &self.sketch.plane, x, y, r);
            }
        }

        // The workplane origin: a distinct square+dot reference the user
        // can ground geometry to. Draws in both modes (the overlay does).
        {
            let origin = self.sketch.origin_point();
            let selected = self.selected.contains(&Selection::Point(origin));
            let (x, y) = self.sketch.point_pos(origin);
            let dest = if selected { &mut highlighted } else { &mut segs };
            Self::push_origin_marker(dest, &self.sketch.plane, x, y, if selected { 5.0 } else { 3.5 });
        }

        for e in &self.sketch.entities {
            let is_selected = self.selected.iter().any(|sel| match sel {
                Selection::Line(id) | Selection::Circle(id) | Selection::Arc(id) => *id == e.id(),
                Selection::Point(_) => false,
            });
            let dest = if is_selected {
                &mut highlighted
            } else {
                &mut segs
            };
            let mut local: Vec<[f32; 3]> = Vec::new();
            match *e {
                model::SketchEntity::Line { p1, p2, .. } => {
                    let (au, av) = self.sketch.point_pos(p1);
                    let (bu, bv) = self.sketch.point_pos(p2);
                    let wa = self.sketch.plane.to_world(au, av);
                    let wb = self.sketch.plane.to_world(bu, bv);
                    local.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                    local.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                }
                model::SketchEntity::Circle { id, .. } => {
                    let ((cu, cv), r) = self.sketch.circle_center_radius(id);
                    Self::push_plane_circle(&mut local, &self.sketch.plane, cu, cv, r);
                }
                model::SketchEntity::Arc { id, .. } => {
                    let (c, a, b) = self.sketch.arc_points(id);
                    Self::push_plane_arc(&mut local, &self.sketch.plane, c, a, b);
                }
            }
            if is_selected {
                // Selected construction geometry still highlights solid.
                dest.append(&mut local);
            } else if self.sketch.is_construction(e.id()) {
                Self::push_dashed(dest, &local);
            } else {
                dest.append(&mut local);
            }
        }

        // Rubber-band preview while a tool is chaining from a placed point.
        if let Some((cu, cv)) = cursor
            && let Some(p) = self.sketch_last_point
        {
            let (pu, pv) = self.sketch.point_pos(p);
            match self.tool {
                Tool::Line => {
                    let wa = self.sketch.plane.to_world(pu, pv);
                    let wb = self.sketch.plane.to_world(cu, cv);
                    segs.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                    segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                }
                Tool::Circle => {
                    let r = ((cu - pu).powi(2) + (cv - pv).powi(2)).sqrt();
                    if r > 0.0 {
                        Self::push_plane_circle(&mut segs, &self.sketch.plane, pu, pv, r);
                    }
                }
                Tool::Rectangle => {
                    // Opposite corners: (pu,cu) x (pv,cv).
                    for (u1, v1, u2, v2) in [
                        (pu, pv, cu, pv),
                        (cu, pv, cu, cv),
                        (cu, cv, pu, cv),
                        (pu, cv, pu, pv),
                    ] {
                        let wa = self.sketch.plane.to_world(u1, v1);
                        let wb = self.sketch.plane.to_world(u2, v2);
                        segs.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                        segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                    }
                }
                Tool::Polygon => {
                    let wa = self.sketch.plane.to_world(pu, pv);
                    let wb = self.sketch.plane.to_world(cu, cv);
                    segs.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                    segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                    if let Some(start) = self.polygon_start
                        && self.polygon_vertices >= 3
                    {
                        let (su, sv) = self.sketch.point_pos(start);
                        let ws = self.sketch.plane.to_world(su, sv);
                        segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                        segs.push([ws[0] as f32, ws[1] as f32, ws[2] as f32]);
                    }
                }
                Tool::Arc => {
                    if self.arc_stage == 1 {
                        // start placed: preview chord to the cursor
                        let wa = self.sketch.plane.to_world(pu, pv);
                        let wb = self.sketch.plane.to_world(cu, cv);
                        segs.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                        segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                    } else if self.arc_stage == 2 {
                        // start+end placed: preview the arc through the cursor
                        let (eu, ev) = self.sketch.point_pos(p);
                        let start = self.arc_start.expect("arc start in stage 2");
                        let (su, sv) = self.sketch.point_pos(start);
                        // Circumcircle of start, end and the cursor.
                        let d = 2.0 * ((su - cu) * (ev - cv) - (eu - cu) * (sv - cv));
                        if d.abs() > 1e-9 {
                            let s2 = su * su + sv * sv;
                            let e2 = eu * eu + ev * ev;
                            let m2 = cu * cu + cv * cv;
                            let cu2 = (s2 * (ev - cv) + e2 * (cv - sv) + m2 * (sv - ev)) / d;
                            let cv2 = (s2 * (cu - eu) + e2 * (eu - su) + m2 * (su - cu)) / d;
                            let r = ((su - cu2).powi(2) + (sv - cv2).powi(2)).sqrt();
                            let ang = |x: f64, y: f64| (y - cv2).atan2(x - cu2);
                            let a0 = ang(su, sv);
                            let a1 = ang(eu, ev);
                            let am = ang(cu, cv);
                            let in_sweep = |t: f64, s0: f64, s1: f64| -> bool {
                                let mut dt = t - s0;
                                while dt < 0.0 {
                                    dt += std::f64::consts::TAU;
                                }
                                let mut sw = s1 - s0;
                                while sw <= 0.0 {
                                    sw += std::f64::consts::TAU;
                                }
                                dt <= sw
                            };
                            // Sweep whichever way passes through the cursor.
                            if in_sweep(am, a0, a1) {
                                Self::push_plane_arc_sweep(
                                    &mut segs,
                                    &self.sketch.plane,
                                    (cu2, cv2),
                                    r,
                                    a0,
                                    a1,
                                );
                            } else {
                                Self::push_plane_arc_sweep(
                                    &mut segs,
                                    &self.sketch.plane,
                                    (cu2, cv2),
                                    r,
                                    a1,
                                    a0,
                                );
                            }
                        }
                    }
                }
                Tool::Dimension => {}
                Tool::None => {}
            }
        }

        // Dimension rubber band: from the captured point to the point
        // under the cursor (the same snap that will capture the click).
        // Violet, like the finished connector it previews.
        if self.tool == Tool::Dimension
            && let (Some((cu, cv)), Some(a)) = (cursor, self.dimension_first)
        {
            let (au, av) = self.sketch.point_pos(a);
            let wa = self.sketch.plane.to_world(au, av);
            let end = self
                .nearby_point((cu, cv), &[])
                .map(|p| self.sketch.point_pos(p))
                .unwrap_or((cu, cv));
            let wb = self.sketch.plane.to_world(end.0, end.1);
            dimensions.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
            dimensions.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
        }

        OverlayGeometry {
            normal: segs,
            highlighted,
            dimensions,
            dimensions_highlighted,
        }
    }

    /// Re-emit a solid polyline (chained [f32;3] pairs) as dashes:
    /// 3 mm on, 2 mm off, in plane units; a run shorter than one dash
    /// renders solid (wgpu lines are fixed-width, so dashing is the
    /// construction differentiator).
    fn push_dashed(dest: &mut Vec<[f32; 3]>, solid: &[[f32; 3]]) {
        const ON: f32 = 3.0;
        const PERIOD: f32 = 5.0; // ON + 2 mm off
        let mut phase = 0.0f32; // position in the dash cycle, flows across chords
        for pair in solid.as_chunks::<2>().0 {
            let (a, b) = (pair[0], pair[1]);
            let seg = ((b[0] - a[0]).powi(2)
                + (b[1] - a[1]).powi(2)
                + (b[2] - a[2]).powi(2))
                .sqrt();
            if seg < 1e-9 {
                continue;
            }
            let mut s = 0.0f32;
            while s < seg {
                let on = phase < ON;
                let step = if on { ON - phase } else { PERIOD - phase };
                let end = seg.min(s + step);
                if on {
                    let t = |x: f32| x / seg;
                    dest.push([
                        a[0] + (b[0] - a[0]) * t(s),
                        a[1] + (b[1] - a[1]) * t(s),
                        a[2] + (b[2] - a[2]) * t(s),
                    ]);
                    dest.push([
                        a[0] + (b[0] - a[0]) * t(end),
                        a[1] + (b[1] - a[1]) * t(end),
                        a[2] + (b[2] - a[2]) * t(end),
                    ]);
                }
                phase = (phase + (end - s)) % PERIOD;
                s = end;
            }
        }
    }

    /// Arrowhead strokes: two ~4 mm lines splayed ~30° off `dir`, behind
    /// the tip (the tip is where the arrow points).
    fn push_arrowhead(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        tip: (f64, f64),
        dir: (f64, f64),
    ) {
        let l = dir.0.hypot(dir.1);
        if l < 1e-9 {
            return;
        }
        let (ux, uy) = (dir.0 / l, dir.1 / l);
        let (sx, sy) = (ux * 4.0, uy * 4.0);
        for sign in [-1.0, 1.0] {
            let cos = 30f64.to_radians().cos();
            let sin = 30f64.to_radians().sin() * sign;
            let (rx, ry) = (sx * cos - sy * sin, sx * sin + sy * cos);
            let w = plane.to_world(tip.0 + rx, tip.1 + ry);
            segs.push([w[0] as f32, w[1] as f32, w[2] as f32]);
            let wt = plane.to_world(tip.0, tip.1);
            segs.push([wt[0] as f32, wt[1] as f32, wt[2] as f32]);
        }
    }

    /// Point marker: outline circle + a small filled-looking dot at the
    /// center (nested tiny rings read as a disc at any zoom).
    /// Small outlined triangle centered on `(u, v)` — the midpoint marker
    /// (distinct from the round point markers).
    fn push_plane_triangle(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        center: (f64, f64),
        size: f64,
    ) {
        let (cu, cv) = center;
        let verts = [
            (cu, cv + size),
            (cu - size * 0.866, cv - size * 0.5),
            (cu + size * 0.866, cv - size * 0.5),
        ];
        for (i, (u0, v0)) in verts.iter().enumerate() {
            let (u1, v1) = verts[(i + 1) % 3];
            let w0 = plane.to_world(*u0, *v0);
            let w1 = plane.to_world(u1, v1);
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
    }

    fn push_point_marker(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        u: f64,
        v: f64,
        radius: f64,
    ) {
        const N: usize = 16;
        for i in 0..N {
            let t0 = (i as f64) * std::f64::consts::TAU / N as f64;
            let t1 = ((i + 1) as f64) * std::f64::consts::TAU / N as f64;
            let w0 = plane.to_world(u + radius * t0.cos(), v + radius * t0.sin());
            let w1 = plane.to_world(u + radius * t1.cos(), v + radius * t1.sin());
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
        // Dot: three tiny nested rings.
        for dr in [radius * 0.34, radius * 0.22, radius * 0.1] {
            for i in 0..N {
                let t0 = (i as f64) * std::f64::consts::TAU / N as f64;
                let t1 = ((i + 1) as f64) * std::f64::consts::TAU / N as f64;
                let w0 = plane.to_world(u + dr * t0.cos(), v + dr * t0.sin());
                let w1 = plane.to_world(u + dr * t1.cos(), v + dr * t1.sin());
                segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
                segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
            }
        }
    }

    /// Origin reference marker: square outline + center dot — reads distinct
    /// from drawn points' circle-with-dot at the same size class.
    fn push_origin_marker(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        u: f64,
        v: f64,
        radius: f64,
    ) {
        const N: usize = 16;
        // Square outline.
        let corner = |i: f64| {
            let t = i * std::f64::consts::FRAC_PI_2;
            plane.to_world(u + radius * t.cos(), v + radius * t.sin())
        };
        for i in 0..4 {
            let w0 = corner(i as f64);
            let w1 = corner((i + 1) as f64);
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
        // Center dot ring.
        let dr = radius * 0.34;
        for i in 0..N {
            let t0 = (i as f64) * std::f64::consts::TAU / N as f64;
            let t1 = ((i + 1) as f64) * std::f64::consts::TAU / N as f64;
            let w0 = plane.to_world(u + dr * t0.cos(), v + dr * t0.sin());
            let w1 = plane.to_world(u + dr * t1.cos(), v + dr * t1.sin());
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
    }

    /// Polyline for an arc from angle(a) to angle(b) CCW around `c`.
    fn push_plane_arc(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        c: (f64, f64),
        a: (f64, f64),
        b: (f64, f64),
    ) {
        let r = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
        if r <= 0.0 {
            return;
        }
        let a0 = (a.1 - c.1).atan2(a.0 - c.0);
        let a1 = (b.1 - c.1).atan2(b.0 - c.0);
        Self::push_plane_arc_sweep(segs, plane, c, r, a0, a1);
    }

    /// Subdivided arc from `a0` to `a1` (CCW sweep normalized).
    fn push_plane_arc_sweep(
        segs: &mut Vec<[f32; 3]>,
        plane: &model::Plane,
        c: (f64, f64),
        r: f64,
        a0: f64,
        a1: f64,
    ) {
        const N: usize = 32;
        let mut sweep = a1 - a0;
        while sweep <= 0.0 {
            sweep += std::f64::consts::TAU;
        }
        for i in 0..N {
            let t0 = a0 + sweep * (i as f64) / N as f64;
            let t1 = a0 + sweep * (i as f64 + 1.0) / N as f64;
            let w0 = plane.to_world(c.0 + r * t0.cos(), c.1 + r * t0.sin());
            let w1 = plane.to_world(c.0 + r * t1.cos(), c.1 + r * t1.sin());
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
    }

    fn push_plane_circle(segs: &mut Vec<[f32; 3]>, plane: &model::Plane, cu: f64, cv: f64, r: f64) {
        const N: usize = 32;
        for i in 0..N {
            let a0 = (i as f64) * std::f64::consts::TAU / N as f64;
            let a1 = ((i + 1) as f64) * std::f64::consts::TAU / N as f64;
            let w0 = plane.to_world(cu + r * a0.cos(), cv + r * a0.sin());
            let w1 = plane.to_world(cu + r * a1.cos(), cv + r * a1.sin());
            segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
            segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
        }
    }

    /// Clear the active tool and any in-progress chain (Esc / right-click).
    /// Arm a drawing tool: clears chain state from any previous tool.
    fn arm_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.sketch_last_point = None;
        self.selected.clear();
        self.polygon_start = None;
        self.polygon_vertices = 0;
        self.polygon_base = (0, 0);
        self.arc_stage = 0;
        self.arc_start = None;
        self.arc_base = (0, 0);
        self.dimension_first = None;
        self.dimension_dragging = None;
    }

    fn cancel_tool(&mut self) {
        // An unfinished polygon's placed vertices/edges belong to the
        // cancelled gesture — remove them.
        if self.tool == Tool::Polygon && self.polygon_start.is_some()
            || self.tool == Tool::Arc && self.arc_stage > 0
        {
            let base = if self.tool == Tool::Polygon {
                self.polygon_base
            } else {
                self.arc_base
            };
            // Snapshot what exists now; anything removed by the truncation
            // takes its constraints (auto-coincidents included) with it.
            let before_points: std::collections::HashSet<u32> =
                self.sketch.points.iter().map(|p| p.id).collect();
            let before_entities: std::collections::HashSet<u32> =
                self.sketch.entities.iter().map(|e| e.id()).collect();
            self.sketch.points.truncate(base.0);
            self.sketch.entities.truncate(base.1);
            let alive_points: std::collections::HashSet<u32> =
                self.sketch.points.iter().map(|p| p.id).collect();
            let alive_entities: std::collections::HashSet<u32> =
                self.sketch.entities.iter().map(|e| e.id()).collect();
            let gone_points: std::collections::HashSet<u32> =
                before_points.difference(&alive_points).copied().collect();
            let gone_entities: std::collections::HashSet<u32> = before_entities
                .difference(&alive_entities)
                .copied()
                .collect();
            self.sketch
                .drop_constraints_referencing(&gone_entities, &gone_points);
            self.re_solve();
        }
        self.tool = Tool::None;
        self.polygon_start = None;
        self.polygon_vertices = 0;
        self.polygon_base = (0, 0);
        self.arc_stage = 0;
        self.arc_start = None;
        self.arc_base = (0, 0);
        self.sketch_last_point = None;
        self.dimension_first = None;
        self.dimension_dragging = None;
        self.selected.clear();
        self.hover = None;
        self.box_select = None;
        self.tool_drag_start = None;
        self.tool_drag_attached = false;
        self.drag_start_pos = None;
    }

    /// Complete a rectangle from its first corner to `end` — shared by
    /// the click path and drag-to-draw. Shared endpoints join the edges
    /// (no coincidences needed); H/V keep it rectangular under later
    /// dimension edits. One-shot: the completed rectangle disarms.
    fn complete_rectangle(&mut self, a: u32, end: (f64, f64)) {
        let (au, av) = self.sketch.point_pos(a);
        let c = self.sketch.add_point(end.0, av);
        let d = self.sketch.add_point(au, end.1);
        // Snap the far corner, but never onto this rectangle's own
        // fresh corners.
        let b = self.add_point_snapped(end, &[a, c, d]);
        let ab = self.sketch.add_line(a, c);
        let bc = self.sketch.add_line(c, b);
        let cd = self.sketch.add_line(b, d);
        let da = self.sketch.add_line(d, a);
        let _ = self
            .sketch
            .add_constraint(model::SketchConstraint::Horizontal { line: ab });
        let _ = self
            .sketch
            .add_constraint(model::SketchConstraint::Vertical { line: bc });
        let _ = self
            .sketch
            .add_constraint(model::SketchConstraint::Horizontal { line: cd });
        let _ = self
            .sketch
            .add_constraint(model::SketchConstraint::Vertical { line: da });
        self.tool = Tool::None;
        self.re_solve();
    }

    /// Handle a primary click in sketch mode at plane coordinates.
    /// Tool drawing ignores Ctrl; selection uses it (multi-select add).
    #[cfg(test)] // tests drive the tool path without a modifiers context
    fn sketch_click(&mut self, pos: (f64, f64)) {
        self.click(pos, false);
    }

    /// Click with the Ctrl modifier state (multi-select).
    fn click(&mut self, pos: (f64, f64), ctrl: bool) {
        if self.tool == Tool::None {
            self.try_select(pos, ctrl);
            self.sketch_dirty = true;
            return;
        }
        match self.tool {
            Tool::None => {} // handled by the early return above
            Tool::Line => {
                let p = self.add_point_snapped(
                    pos,
                    self.sketch_last_point
                        .iter()
                        .copied()
                        .collect::<Vec<_>>()
                        .as_slice(),
                );
                if let Some(a) = self.sketch_last_point {
                    self.sketch.add_line(a, p);
                    // One-shot tool: a completed line disarms back to select
                    // mode, so empty-space drags become box selections again.
                    self.tool = Tool::None;
                    self.sketch_last_point = None;
                } else {
                    self.sketch_last_point = Some(p);
                }
                self.re_solve();
            }
            Tool::Rectangle => {
                if self.sketch_last_point.is_none() {
                    // First corner; preview until the opposite corner lands.
                    self.sketch_last_point = Some(self.add_point_snapped(pos, &[]));
                } else {
                    let a = self.sketch_last_point.take().unwrap();
                    self.complete_rectangle(a, pos);
                }
            }
            Tool::Polygon => {
                const CLOSE: f64 = 8.0; // mm — matches the hover radius
                // Closing click: on/near the first vertex, with a real
                // polygon (>= 3 vertices) placed.
                if let (Some(start), Some(last)) = (self.polygon_start, self.sketch_last_point)
                    && self.polygon_vertices >= 3
                    && last != start
                {
                    let (su, sv) = self.sketch.point_pos(start);
                    if ((pos.0 - su).powi(2) + (pos.1 - sv).powi(2)).sqrt() <= CLOSE {
                        self.sketch.add_line(last, start);
                        self.arm_tool(Tool::None);
                        self.re_solve();
                        return;
                    }
                }
                if self.polygon_start.is_none() {
                    self.polygon_base = (self.sketch.points.len(), self.sketch.entities.len());
                    let p = self.add_point_snapped(pos, &[]);
                    self.polygon_start = Some(p);
                    self.sketch_last_point = Some(p);
                    self.polygon_vertices = 1;
                } else {
                    let a = self.sketch_last_point.take().unwrap();
                    let b = self.add_point_snapped(pos, &[a]);
                    self.sketch.add_line(a, b);
                    self.sketch_last_point = Some(b);
                    self.polygon_vertices += 1;
                }
            }
            Tool::Arc => {
                // 3-point arc: start, end, then a point on the arc.
                match self.arc_stage {
                    0 => {
                        self.arc_base = (self.sketch.points.len(), self.sketch.entities.len());
                        let p = self.add_point_snapped(pos, &[]);
                        self.arc_start = Some(p);
                        self.sketch_last_point = Some(p);
                        self.arc_stage = 1;
                    }
                    1 => {
                        let start = self.arc_start.unwrap_or(0);
                        let p = self.add_point_snapped(pos, &[start]);
                        self.sketch_last_point = Some(p);
                        self.arc_stage = 2;
                    }
                    _ => {
                        let start = self.arc_start.take().unwrap();
                        let end = self.sketch_last_point.take().unwrap();
                        let (su, sv) = self.sketch.point_pos(start);
                        let (eu, ev) = self.sketch.point_pos(end);
                        // Circumcircle of start, end and the on-arc click.
                        let d = 2.0 * ((su - pos.0) * (ev - pos.1) - (eu - pos.0) * (sv - pos.1));
                        if d.abs() < 1e-9 {
                            self.arc_start = Some(start);
                            self.sketch_last_point = Some(end);
                            return;
                        }
                        let s2 = su * su + sv * sv;
                        let e2 = eu * eu + ev * ev;
                        let m2 = pos.0 * pos.0 + pos.1 * pos.1;
                        let cu = (s2 * (ev - pos.1) + e2 * (pos.1 - sv) + m2 * (sv - ev)) / d;
                        let cv = (s2 * (pos.0 - eu) + e2 * (eu - su) + m2 * (su - pos.0)) / d;
                        // Stored arcs sweep CCW from start to end in plane
                        // UV — swap the endpoints when the on-arc point is
                        // not on that side.
                        let ang = |x: f64, y: f64| (y - cv).atan2(x - cu);
                        let (a0, a1, am) = (ang(su, sv), ang(eu, ev), ang(pos.0, pos.1));
                        let in_sweep = |t: f64, s0: f64, s1: f64| -> bool {
                            let mut dt = t - s0;
                            while dt < 0.0 {
                                dt += std::f64::consts::TAU;
                            }
                            let mut sw = s1 - s0;
                            while sw <= 0.0 {
                                sw += std::f64::consts::TAU;
                            }
                            dt <= sw
                        };
                        if in_sweep(am, a0, a1) {
                            self.sketch.set_point_pos(start, su, sv);
                            self.sketch.set_point_pos(end, eu, ev);
                        } else {
                            self.sketch.set_point_pos(start, eu, ev);
                            self.sketch.set_point_pos(end, su, sv);
                        }
                        let center = self.sketch.add_point(cu, cv);
                        let _ = self.sketch.add_arc(center, start, end);
                        self.arm_tool(Tool::None);
                        self.re_solve();
                    }
                }
            }
            Tool::Circle => match self.sketch_last_point {
                None => {
                    let p = self.add_point_snapped(pos, &[]);
                    self.sketch_last_point = Some(p);
                }
                Some(c) => {
                    let (cx, cy) = self.sketch.point_pos(c);
                    let r = ((pos.0 - cx).powi(2) + (pos.1 - cy).powi(2))
                        .sqrt()
                        .max(0.5);
                    self.sketch.add_circle(c, r);
                    self.sketch_last_point = None;
                    // One-shot: completed circle disarms.
                    self.tool = Tool::None;
                    self.re_solve();
                }
            },
            Tool::Dimension => {
                // No point creation: the tool dimensions existing points
                // only, exactly the ones the hover highlight shows.
                match (self.dimension_first, self.nearby_point(pos, &[])) {
                    (None, Some(a)) => self.dimension_first = Some(a),
                    (Some(_), Some(b)) if Some(b) == self.dimension_first => {
                        self.status_hint = Some((StatusSeverity::Warning, "same point twice — pick a second point".to_string()));
                    }
                    (Some(a), Some(b)) => {
                        self.add_distance_dimension(a, b);
                        // One-shot: a completed dimension disarms.
                        self.arm_tool(Tool::None);
                    }
                    (None, None) => {
                        self.status_hint = Some((StatusSeverity::Warning, "click on a point to start the dimension".to_string()));
                    }
                    (Some(_), None) => {
                        self.status_hint = Some((StatusSeverity::Warning, "click on a second point to finish the dimension".to_string()));
                    }
                }
            }
        }
    }

    /// The status line's message and severity: a transient hint wins, then
    /// an armed tool's instruction, then the solve status.
    fn status_display(&self) -> (StatusSeverity, String) {
        if let Some((sev, text)) = &self.status_hint {
            return (*sev, text.clone());
        }
        if let Some(text) = tool_armed_hint(self.tool) {
            return (StatusSeverity::Info, text.to_string());
        }
        match self.last_status {
            Some(model::SolveStatus::SolvedOk { .. })
            | Some(model::SolveStatus::RedundantOk) => {
                (StatusSeverity::Success, status_text(self.last_status))
            }
            _ => (StatusSeverity::Error, status_text(self.last_status)),
        }
    }

    fn re_solve(&mut self) {
        let status = self.sketch.solve();
        self.last_status = Some(status);
        // A failed solve is explained, not just "! inconsistent": the
        // user needs to know their edit broke the sketch and which
        // constraint (⚠-marked in the panel) is at fault.
        self.status_hint = match self.last_status {
            Some(model::SolveStatus::SolvedOk { .. })
            | Some(model::SolveStatus::RedundantOk) => None,
            _ => Some((
                StatusSeverity::Error,
                "that value breaks the sketch — the ⚠-marked constraint \
                 can't be satisfied; the sketch kept its shape"
                    .to_string(),
            )),
        };
        self.sketch_dirty = true;
        self.part_dirty = true;
    }

    /// The first free `var{n}` name, n >= 1 (reuse after delete is fine).
    fn next_variable_name(&self) -> String {
        for n in 1.. {
            let name = format!("var{n}");
            if !self.variables.iter().any(|v| v.name == name) {
                return name;
            }
        }
        unreachable!()
    }

    /// Set a variable row's unit (the row dropdown): `unit` + the
    /// count flag together; only a real change marks the part dirty.
    fn set_variable_unit(
        &mut self,
        name: &str,
        unit: Option<model::Unit>,
        unitless: bool,
    ) {
        if let Some(v) = self.variables.iter_mut().find(|v| v.name == name)
            && (v.unit != unit || v.unitless != unitless)
        {
            v.unit = unit;
            v.unitless = unitless;
            self.part_dirty = true;
        }
    }

    /// Set the part's default unit. Display and entry scale only — the
    /// stored mm values are never rewritten.
    fn set_unit(&mut self, unit: model::Unit) {
        self.unit = unit;
        self.part_dirty = true;
    }

    /// Create a standalone user variable (the panel's "+" button):
    /// first free `var{n}` at 1.0 — dimensions clamp at 0.01, so 0 would
    /// be out of range the moment the variable is bound.
    fn add_variable(&mut self) -> String {
        let name = self.next_variable_name();
        self.variables.push(model::Variable { name: name.clone(), value: 1.0, unitless: false, unit: None });
        self.part_dirty = true;
        name
    }

    /// Set variable `name` to `value` (creating it if new) and push the
    /// number into every dimension in the live sketch bound to it, then
    /// re-solve once. Returns how many dimensions were touched — the
    /// multi-sketch future iterates this helper per live sketch.
    fn apply_variable(&mut self, name: &str, value: f64) -> usize {
        if let Some(v) = self.variables.iter_mut().find(|v| v.name == name) {
            v.value = value;
        } else {
            self.variables.push(model::Variable {
                name: name.to_string(),
                value,
                unitless: false,
                unit: None,
            });
        }
        let mut touched = 0;
        for idx in 0..self.sketch.constraints.len() {
            if self.sketch.dimension_var(idx as u32) == Some(name)
                && self.sketch.set_dimension(idx as u32, value).is_ok()
            {
                touched += 1;
            }
        }
        self.re_solve();
        touched
    }

    /// Rename a variable and rewrite every binding in the live sketch.
    /// Refuses whole on a blank or already-taken name — the table and the
    /// tags must never disagree.
    fn rename_variable(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            let msg = "variable name cannot be empty".to_string();
            self.status_hint = Some((StatusSeverity::Warning, msg.clone()));
            return Err(msg);
        }
        if self.variables.iter().any(|v| v.name == new) {
            let msg = format!("variable '{new}' already exists");
            self.status_hint = Some((StatusSeverity::Warning, msg.clone()));
            return Err(msg);
        }
        let Some(row) = self.variables.iter_mut().find(|v| v.name == old) else {
            let msg = format!("variable '{old}' does not exist");
            self.status_hint = Some((StatusSeverity::Warning, msg.clone()));
            return Err(msg);
        };
        row.name = new.to_string();
        for idx in 0..self.sketch.constraints.len() {
            if self.sketch.dimension_var(idx as u32) == Some(old) {
                let _ = self.sketch.bind_dimension(idx as u32, Some(new.to_string()));
            }
        }
        self.part_dirty = true;
        Ok(())
    }

    /// Delete a variable: its dimensions unbind and keep their last value
    /// as plain fixed dimensions.
    fn delete_variable(&mut self, name: &str) -> usize {
        self.variables.retain(|v| v.name != name);
        let mut unbound = 0;
        for idx in 0..self.sketch.constraints.len() {
            if self.sketch.dimension_var(idx as u32) == Some(name)
                && self.sketch.bind_dimension(idx as u32, None).is_ok()
            {
                unbound += 1;
            }
        }
        self.part_dirty = true;
        unbound
    }

    /// Type into a dimension's name box: a name binds (creating the
    /// variable at the dimension's value on first use; an existing name
    /// adopts its value), a number instantly unbinds and sets a plain
    /// value, blank is refused with a status hint.
    fn bind_by_name(&mut self, idx: u32, typed: &str) -> Result<(), String> {
        let typed = typed.trim();
        if typed.is_empty() {
            // Clearing a bound dimension's name unbinds it (value stays);
            // clearing an unbound one is nothing to do.
            if self.sketch.dimension_var(idx).is_some() {
                let _ = self.sketch.bind_dimension(idx, None);
                self.re_solve();
                return Ok(());
            }
            self.status_hint = Some((StatusSeverity::Warning, "name cannot be empty".to_string()));
            return Err("variable name cannot be empty".to_string());
        }
        // Committing the name that is already there is nothing to do —
        // clicking through the box must not mark the part dirty.
        if self.sketch.dimension_var(idx) == Some(typed) {
            return Ok(());
        }
        // A plain number in the part's unit (or an explicit suffix):
        // unbind and set a fixed value. "ul" is a count — a dimension
        // length can't be unitless. Junk falls through to the name path.
        match model::parse_measure(typed, self.unit) {
            Ok(model::Measure::Length(number)) if number.is_finite() => {
                let _ = self.sketch.bind_dimension(idx, None);
                let _ = self.sketch.set_dimension(idx, number.max(0.01));
                self.re_solve();
                return Ok(());
            }
            Ok(model::Measure::Unitless(_)) => {
                let msg = "a dimension can't be unitless (counts live on variables)"
                    .to_string();
                self.status_hint = Some((StatusSeverity::Warning, msg.clone()));
                return Err(msg);
            }
            _ => {}
        }
        // A name: create at the dimension's value, or adopt the existing
        // variable's value.
        let current = match self.sketch.constraints.get(idx as usize) {
            Some(model::SketchConstraint::Distance { value, .. })
            | Some(model::SketchConstraint::Diameter { value, .. }) => *value,
            _ => return Err("not a dimension".to_string()),
        };
        if let Some(v) = self.variables.iter().find(|v| v.name == typed) {
            let _ = self.sketch.set_dimension(idx, v.value);
        } else {
            self.variables.push(model::Variable {
                name: typed.to_string(),
                value: current,
                unitless: false,
                unit: None,
            });
        }
        let _ = self.sketch.bind_dimension(idx, Some(typed.to_string()));
        self.re_solve();
        Ok(())
    }

    /// Add a point-to-point Distance dimension at the current measured
    /// size and re-solve. Shared by the Dimension tool and the panel's
    /// two-point selection paths.
    fn add_distance_dimension(&mut self, a: u32, b: u32) {
        let (ax, ay) = self.sketch.point_pos(a);
        let (bx, by) = self.sketch.point_pos(b);
        let value = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
        let _ = self.sketch.add_constraint(model::SketchConstraint::Distance {
            a,
            b,
            value,
            var: None,
            offset: 12.0,
        });
        self.re_solve();
        // Set after re_solve: the solve clears the hint.
        self.status_hint = Some((StatusSeverity::Success, format!("Distance added: {value:.1}")));
    }

    /// Blank part: fresh sketch, no file path, back to "Untitled".
    fn new_part(&mut self) {
        self.sketch = model::Sketch::new();
        self.tool = Tool::None;
        self.sketch_last_point = None;
        self.dimension_first = None;
        self.dimension_dragging = None;
        self.selected.clear();
        self.hover = None;
        self.box_select = None;
        self.tool_drag_start = None;
        self.tool_drag_attached = false;
        self.drag_start_pos = None;
        self.dragging = None;
        self.last_status = None;
        self.file_path = None;
        self.part_name = "Untitled".to_string();
        self.variables.clear();
        self.unit = model::Unit::Mm;
        self.re_solve();
        // A just-created empty part is not an unsaved change.
        self.part_dirty = false;
    }

    /// Save the current sketch as a part document at `path`.
    fn save_to_path(&mut self, path: PathBuf) {
        let mut part = model::Part::from_sketch(&self.part_name, &self.sketch);
        part.variables = self.variables.clone();
        part.unit = self.unit;
        match part.save(&path) {
            Ok(()) => {
                self.file_path = Some(path);
                self.part_dirty = false;
            }
            Err(e) => eprintln!("Save failed: {e}"),
        }
    }

    /// Load a part document from `path` and replace the current sketch.
    fn open_from_path(&mut self, path: PathBuf) {
        match model::Part::load(&path) {
            Ok(part) => {
                self.part_name = part.name.clone();
                self.variables = part.variables.clone();
                self.unit = part.unit;
                self.sketch = part.into_first_sketch().unwrap_or_default();
                self.tool = Tool::None;
                self.sketch_last_point = None;
                self.dimension_first = None;
                self.dimension_dragging = None;
                self.selected.clear();
                self.hover = None;
                self.last_status = None;
                self.file_path = Some(path);
                self.re_solve();
                // A just-loaded file holds no unsaved changes.
                self.part_dirty = false;
            }
            Err(e) => {
                self.status_hint =
                    Some((StatusSeverity::Error, format!("open failed: {e}")));
            }
        }
    }

    /// Save As dialog: cadrs filter, part name as the default file name.
    fn save_as_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{}.cadrs", self.part_name))
            .add_filter("cad-rs part", &["cadrs"])
            .save_file()
        else {
            return;
        };
        self.save_to_path(path);
    }

    /// Open dialog: cadrs filter only.
    fn open_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("cad-rs part", &["cadrs"])
            .pick_file()
        else {
            return;
        };
        self.open_from_path(path);
    }

    /// File > Save: to the known path, or via the Save As dialog.
    fn save_action(&mut self) {
        match self.file_path.clone() {
            Some(path) => self.save_to_path(path),
            None => self.save_as_dialog(),
        }
    }

    /// Delete the selected entity and everything only it supported.
    fn delete_selected(&mut self) {
        // A delete shifts constraint indices — a grab would write the
        // offset into the wrong constraint.
        self.dimension_dragging = None;
        for sel in self.selected.drain(..) {
            match sel {
                Selection::Line(id)
                | Selection::Circle(id)
                | Selection::Arc(id)
                | Selection::Point(id) => self.sketch.remove_entity(id),
            }
        }
        self.re_solve();
    }

    /// Q with entities selected: toggle each between profile and
    /// construction (the Onshape convention, same select-then-act
    /// pattern as Delete). Points and the origin are ignored.
    fn toggle_construction_selected(&mut self) {
        let ids: Vec<u32> = self
            .selected
            .iter()
            .filter_map(|sel| match *sel {
                Selection::Line(id) | Selection::Circle(id) | Selection::Arc(id) => Some(id),
                Selection::Point(_) => None,
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        for id in &ids {
            self.sketch.toggle_construction(*id);
        }
        // Status text reflects the after-state: how many of the toggled
        // ids are flagged now.
        let flagged = ids
            .iter()
            .filter(|id| self.sketch.is_construction(**id))
            .count();
        self.status_hint = Some(if flagged == 0 {
            (StatusSeverity::Info, format!("{n} → profile"))
        } else {
            (
                StatusSeverity::Info,
                format!("{flagged} → construction"),
            )
        });
        self.sketch_dirty = true;
        self.part_dirty = true;
    }

    /// Press in sketch mode with no tool: grab a point (8 mm) to drag, or
    /// start a rubber-band selection box on empty space.
    /// Whether pointer movement drives a gesture this frame (point drag,
    /// box select, or dimension placement).
    fn pointer_move_gate_active(&self) -> bool {
        self.dragging.is_some()
            || self.box_select.is_some()
            || self.dimension_dragging.is_some()
            || self.tool_drag_start.is_some()
    }

    /// Press (test entry): no screen context, so the label pick is off.
    #[cfg(test)]
    fn pointer_press(&mut self, pos: (f64, f64)) {
        self.pointer_press_at(pos, None, egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 1000.0)));
    }

    /// Press: point drag first; a dimension grab (line or, with a real
    /// screen position, its label) is the fallback; box-select only when
    /// nothing grabbed.
    fn pointer_press_at(
        &mut self,
        pos: (f64, f64),
        screen: Option<egui::Pos2>,
        rect: egui::Rect,
    ) {
        // Grab radius = the point pick radius (hover what you grab).
        let (_, grab_mm) = self.pick_radii_mm(pos);
        // Tool-armed press: "draw from here" — it wins over the
        // point-grab below. On an existing point it attaches (the shape
        // starts there — no duplicate), unless a shape is already
        // mid-draw (its far corner/end is being placed); anywhere else
        // (empty space or near an edge) a drag from here draws the
        // shape. Box-select is off while a drawing tool is armed. A
        // no-move press-release falls through to the normal click.
        let hover = self.hover_target(pos);
        if matches!(self.tool, Tool::Rectangle | Tool::Line) {
            if self.sketch_last_point.is_none()
                && let Some(Selection::Point(id)) = hover
            {
                // Attach-start: the shape begins at the existing point.
                self.sketch_last_point = Some(id);
                self.tool_drag_start = Some(pos);
                self.tool_drag_attached = true;
                self.drag_moved = true;
                return;
            }
            self.tool_drag_start = Some(pos);
            self.tool_drag_attached = false;
            self.drag_start_pos = None;
            self.drag_moved = false;
            return;
        }
        self.dragging = self
            .sketch
            .points
            .iter()
            .filter(|p| {
                let (x, y) = self.sketch.point_pos(p.id);
                ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt() <= grab_mm
            })
            .map(|p| p.id)
            .min_by_key(|id| {
                let (x, y) = self.sketch.point_pos(*id);
                ((x - pos.0).powi(2) + (y - pos.1).powi(2)) as i64
            });
        if self.dragging.is_some() {
            self.drag_start_pos = Some(pos);
        }
        // Dimension grab is the fallback: only when no point drag starts.
        if self.dragging.is_none() {
            self.begin_dimension_drag(
                screen.unwrap_or(egui::Pos2::new(f32::NAN, f32::NAN)),
                pos,
                rect,
            );
        }
        // The press near a point does NOT arm the drag flag — actual
        // pointer movement arms it (the point-drag handler below), so a
        // press-release without movement falls through to the click and
        // selects. A real drag suppresses the click exactly as before.
        self.drag_moved = self.box_select.is_some() || self.dimension_dragging.is_some();
        // A tool-armed press never reaches here as a grab — the draw
        // routing above owns it. Point-drag, dimension-drag fallback and
        // box-select are the no-tool behavior.
        if self.dragging.is_none()
            && self.dimension_dragging.is_none()
            && self.hover_target(pos).is_none()
        {
            self.box_select = Some((pos, pos));
        }
        // The selection is NOT cleared on press: a press near a point is
        // also a plain/Ctrl click candidate. It is adjusted on first
        // movement instead (see pointer_move).
    }

    /// Pointer motion: point-drag re-solves live; box drag extends the box;
    /// a dimension drag re-places the dimension (display-only).
    fn pointer_move(&mut self, pos: (f64, f64)) {
        // Drag-draw: the first movement places the tool's starting
        // point; the existing rubber-band preview takes over from it.
        if let Some(start) = self.tool_drag_start
            && self.sketch_last_point.is_none()
            && ((start.0 - pos.0).powi(2) + (start.1 - pos.1).powi(2)).sqrt() > 0.5
        {
            let a = self.add_point_snapped(start, &[]);
            self.sketch_last_point = Some(a);
        }
        if self.tool_drag_start.is_some() && self.sketch_last_point.is_some() {
            self.drag_moved = true;
        }
        if let Some(idx) = self.dimension_dragging {
            self.drag_moved = true;
            match self.sketch.constraints.get(idx as usize) {
                Some(model::SketchConstraint::Distance { a, b, .. }) => {
                    let (a, b) = (*a, *b);
                    let (au, av) = self.sketch.point_pos(a);
                    let (bu, bv) = self.sketch.point_pos(b);
                    let len = ((bu - au).powi(2) + (bv - av).powi(2)).sqrt();
                    if len >= 1e-6 {
                        let (nx, ny) = (-(bv - av) / len, (bu - au) / len);
                        // Perpendicular projection of the cursor onto the
                        // normal: the signed offset.
                        let off = (pos.0 - au) * nx + (pos.1 - av) * ny;
                        let _ = self.sketch.set_dimension_offset(idx, off);
                        // Display-only: re-render and mark the document, but
                        // never re-solve — the geometry must not move.
                        self.sketch_dirty = true;
                        self.part_dirty = true;
                    }
                }
                Some(model::SketchConstraint::Diameter { circle, .. }) => {
                    let circle = *circle;
                    if let Some(((cu, cv), _)) = self.diameter_target(circle) {
                        // The cursor's angle from the center, normalized.
                        let angle =
                            (pos.1 - cv).atan2(pos.0 - cu).to_degrees().rem_euclid(360.0);
                        let _ = self.sketch.set_dimension_angle(idx, angle);
                        self.sketch_dirty = true;
                        self.part_dirty = true;
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(id) = self.dragging {
            // The move handler fires every frame while grabbing — act
            // only on real movement from the grab position, so a
            // press-release without movement stays a click candidate.
            let moved = self
                .drag_start_pos
                .is_some_and(|(sx, sy)| ((sx - pos.0).powi(2) + (sy - pos.1).powi(2)).sqrt() > 0.5);
            if !moved {
                return;
            }
            if !self.drag_moved && !self.selected.contains(&Selection::Point(id)) {
                // A drag that starts moving selects the dragged point,
                // replacing any prior selection (the press itself never
                // clears — that would break Ctrl multi-select).
                self.selected.clear();
                self.selected.push(Selection::Point(id));
            }
            self.drag_moved = true;
            self.sketch.set_point_pos(id, pos.0, pos.1);
            let up = self
                .sketch
                .points
                .iter()
                .find(|p| p.id == id)
                .map(|p| (p.u_param, p.v_param))
                .unwrap_or((0, 0));
            self.last_status = Some(self.sketch.solve_dragged(&[up.0, up.1]));
            self.sketch_dirty = true;
            self.part_dirty = true;
        } else if self.box_select.is_some() {
            self.drag_moved = true;
            if let Some((start, _)) = self.box_select {
                self.box_select = Some((start, pos));
            }
            self.sketch_dirty = true;
        }
    }

    /// Pointer release: finishes a point drag or a box selection.
    /// Release: point drag and dimension drag end; a box selects (its end
    /// corner is the projected release position) or, unmoved, deselects.
    /// A grab owns the gesture — the drop never routes a click.
    fn pointer_release(&mut self, end: Option<(f64, f64)>) {
        let grabbed = self.dimension_dragging.take().is_some();
        self.dragging = None;
        self.drag_start_pos = None;
        // Drag-draw completes on release; the same-frame click is
        // suppressed (drag_moved stays up until the next press recomputes it).
        if let Some(press) = self.tool_drag_start.take() {
            let moved = end.is_some_and(|e| {
                ((e.0 - press.0).powi(2) + (e.1 - press.1).powi(2)).sqrt() > 0.5
            });
            self.tool_drag_attached = false;
        self.drag_start_pos = None;
            if moved
                && matches!(self.tool, Tool::Rectangle | Tool::Line)
                && let (Some(a), Some(end)) = (self.sketch_last_point.take(), end)
            {
                match self.tool {
                    Tool::Rectangle => self.complete_rectangle(a, end),
                    Tool::Line => {
                        let p2 = self.add_point_snapped(end, &[a]);
                        let _ = self.sketch.add_line(a, p2);
                        // One-shot, like the click path: the
                        // completed segment disarms.
                        self.tool = Tool::None;
                        self.sketch_last_point = None;
                        self.re_solve();
                    }
                    _ => {}
                }
                self.drag_moved = true;
                self.sketch_dirty = true;
                return;
            }
            if self.tool_drag_attached {
                // Attach-start without movement: the shape's start is
                // placed (on the existing point); suppress the click.
                self.tool_drag_attached = true;
                self.drag_moved = true;
            } else {
                // Mid-shape or plain press-release: the click follows.
                self.drag_moved = false;
            }
        }
        if let Some((start, stored_end)) = self.box_select.take() {
            // A box that never moved is just an empty click — deselect.
            if self.drag_moved {
                self.box_select(start, end.unwrap_or(stored_end));
            } else {
                self.selected.clear();
            }
            self.drag_moved = false;
            self.sketch_dirty = true;
        } else if grabbed {
            self.drag_moved = false;
        }
    }

    /// Click-select: same 8 mm radius as the hover preview.
    /// Nearest existing sketch point within the hover radius (8 mm).
    fn nearby_point(&self, pos: (f64, f64), skip: &[u32]) -> Option<u32> {
        self.nearby_point_dist(pos, skip).map(|(_, id)| id)
    }

    /// `nearby_point` with the winning distance, for callers that must
    /// compare candidates across kinds (points vs. line midpoints).
    fn nearby_point_dist(&self, pos: (f64, f64), skip: &[u32]) -> Option<(f64, u32)> {
        const SNAP: f64 = 8.0; // mm
        let mut best: Option<(f64, u32)> = None;
        for p in &self.sketch.points {
            if skip.contains(&p.id) {
                continue;
            }
            let (x, y) = self.sketch.point_pos(p.id);
            let d = ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt();
            if d <= SNAP && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, p.id));
            }
        }
        // The origin joins the snap candidates like any drawn point.
        let origin = self.sketch.origin_point();
        if !skip.contains(&origin) {
            let (x, y) = self.sketch.point_pos(origin);
            let d = ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt();
            if d <= SNAP && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, origin));
            }
        }
        best
    }

    /// The line whose midpoint would WIN the snap at `pos` (within the
    /// 8 mm radius and no nearer real point), or None. Drawing-time only;
    /// the dimension tool and point grabs never see this.
    fn midpoint_snap_at(&self, pos: (f64, f64)) -> Option<u32> {
        const SNAP: f64 = 8.0; // mm
        let mut best: Option<(f64, u32)> = None;
        for e in &self.sketch.entities {
            if let model::SketchEntity::Line { id, p1, p2 } = *e {
                let (ax, ay) = self.sketch.point_pos(p1);
                let (bx, by) = self.sketch.point_pos(p2);
                let (mu, mv) = ((ax + bx) / 2.0, (ay + by) / 2.0);
                let d = ((mu - pos.0).powi(2) + (mv - pos.1).powi(2)).sqrt();
                if d <= SNAP && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, id));
                }
            }
        }
        // A real point at equal-or-nearer distance wins the tie.
        if let Some((pd, _)) = self.nearby_point_dist(pos, &[])
            && best.is_none_or(|(bd, _)| pd <= bd)
        {
            return None;
        }
        best.map(|(_, id)| id)
    }

    /// The midpoint to mark under `cursor` while a point-placing tool is
    /// armed — the same condition that makes it the snap target.
    fn midpoint_marker(&self, cursor: Option<(f64, f64)>) -> Option<(f64, f64)> {
        let placing = matches!(
            self.tool,
            Tool::Line | Tool::Circle | Tool::Rectangle | Tool::Polygon | Tool::Arc
        );
        if !placing {
            return None;
        }
        let pos = cursor?;
        let line = self.midpoint_snap_at(pos)?;
        let model::SketchEntity::Line { p1, p2, .. } = self
            .sketch
            .entities
            .iter()
            .find(|e| e.id() == line)
            .copied()
            .unwrap()
        else {
            unreachable!("midpoint_snap_at returns a committed line")
        };
        let (ax, ay) = self.sketch.point_pos(p1);
        let (bx, by) = self.sketch.point_pos(p2);
        Some(((ax + bx) / 2.0, (ay + by) / 2.0))
    }

    /// Add a point at `pos`; when it lands within hover distance of an
    /// existing point, place it there and auto-coincident the two.
    fn add_point_snapped(&mut self, pos: (f64, f64), skip: &[u32]) -> u32 {
        if let Some(line) = self.midpoint_snap_at(pos) {
            // Midpoints exist only for committed lines, so a shape being
            // drawn can never midpoint-snap to itself; the skip list
            // (fresh corners, polygon's last vertex) applies to points.
            let model::SketchEntity::Line { p1, p2, .. } = self
                .sketch
                .entities
                .iter()
                .find(|e| e.id() == line)
                .copied()
                .unwrap()
            else {
                unreachable!("midpoint_snap_at returns a committed line")
            };
            let (ax, ay) = self.sketch.point_pos(p1);
            let (bx, by) = self.sketch.point_pos(p2);
            let p = self.sketch.add_point((ax + bx) / 2.0, (ay + by) / 2.0);
            let _ = self
                .sketch
                .add_constraint(model::SketchConstraint::Midpoint { point: p, line });
            return p;
        }
        let anchor = self.nearby_point(pos, skip);
        let p = self.sketch.add_point(pos.0, pos.1);
        if let Some(anchor) = anchor {
            let (x, y) = self.sketch.point_pos(anchor);
            self.sketch.set_point_pos(p, x, y);
            let _ = self
                .sketch
                .add_constraint(model::SketchConstraint::Coincident { a: p, b: anchor });
        }
        p
    }

    /// Screen pixels per plane millimeter at `pos`, measured through the
    /// same projection the label pick uses — the pick band matches what
    /// you see at any zoom, on the tilted plane. Min of both axes: with
    /// plane-distance picking, min keeps hover reachable along the
    /// foreshortened axis (the other axis may then exceed the budget).
    fn px_per_mm_at(&self, pos: (f64, f64)) -> f64 {
        let rect = self.viewport_rect.unwrap_or_else(pick_fallback_rect);
        let origin = self.sketch.plane.to_world(pos.0, pos.1);
        let step_u = self.sketch.plane.to_world(pos.0 + 1.0, pos.1);
        let step_v = self.sketch.plane.to_world(pos.0, pos.1 + 1.0);
        let measure = |w1: [f64; 3], w2: [f64; 3]| {
            match (
                self.project_to_screen(rect, w1),
                self.project_to_screen(rect, w2),
            ) {
                (Some(a), Some(b)) => {
                    let dx = (a.x - b.x) as f64;
                    let dy = (a.y - b.y) as f64;
                    (dx.powi(2) + dy.powi(2)).sqrt()
                }
                _ => 0.0,
            }
        };
        let m = measure(origin, step_u).min(measure(origin, step_v));
        if m > 0.0 { m } else { 1.0 }
    }

    /// The pick radii in plane mm: entities 6 px, points 10 px (small
    /// targets keep generosity; the grab uses the point radius so hover
    /// and grab agree).
    fn pick_radii_mm(&self, pos: (f64, f64)) -> (f64, f64) {
        let px = self.px_per_mm_at(pos);
        (PICK_PX_ENTITY / px, PICK_PX_POINT / px)
    }

    /// Select at `pos`. Plain click replaces the selection (standard CAD
    /// behavior); Ctrl+click adds to it, or removes if already selected.
    fn try_select(&mut self, pos: (f64, f64), ctrl: bool) {
        if let Some(s) = self.hover_target(pos) {
            if let Some(i) = self.selected.iter().position(|x| *x == s) {
                // Ctrl-click toggles off; a plain click on an
                // already-selected item keeps it selected.
                if ctrl {
                    self.selected.remove(i);
                }
            } else if ctrl {
                self.selected.push(s);
            } else {
                self.selected.clear();
                self.selected.push(s);
            }
        } else if !ctrl {
            self.selected.clear();
        }
        self.sketch_dirty = true;
    }

    /// Nearest point or entity within its pixel-band radius, points
    /// first on ties.
    fn hover_target(&self, pos: (f64, f64)) -> Option<Selection> {
        let (entity_mm, point_mm) = self.pick_radii_mm(pos);
        let mut best: Option<(f64, Selection)> = None;
        let mut consider = |d: f64, radius: f64, s: Selection| {
            if d <= radius && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, s));
            }
        };
        for p in &self.sketch.points {
            let (x, y) = self.sketch.point_pos(p.id);
            consider(
                ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt(),
                point_mm,
                Selection::Point(p.id),
            );
        }
        // The origin is a hover candidate like any point.
        {
            let (x, y) = self.sketch.point_pos(self.sketch.origin_point());
            consider(
                ((x - pos.0).powi(2) + (y - pos.1).powi(2)).sqrt(),
                point_mm,
                Selection::Point(self.sketch.origin_point()),
            );
        }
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
                model::SketchEntity::Arc { id, .. } => dist_to_arc(&self.sketch, id, pos),
            };
            consider(
                d,
                entity_mm,
                match *e {
                    model::SketchEntity::Line { id, .. } => Selection::Line(id),
                    model::SketchEntity::Circle { id, .. } => Selection::Circle(id),
                    model::SketchEntity::Arc { id, .. } => Selection::Arc(id),
                },
            );
        }
        best.map(|(_, s)| s)
    }

    /// Select every entity with a reference point inside the box.
    fn box_select(&mut self, p1: (f64, f64), p2: (f64, f64)) {
        let (u_min, u_max) = (p1.0.min(p2.0), p1.0.max(p2.0));
        let (v_min, v_max) = (p1.1.min(p2.1), p1.1.max(p2.1));
        let inside = |pid: u32| -> bool {
            let (x, y) = self.sketch.point_pos(pid);
            x >= u_min && x <= u_max && y >= v_min && y <= v_max
        };
        for p in &self.sketch.points {
            if inside(p.id) && !self.selected.contains(&Selection::Point(p.id)) {
                self.selected.push(Selection::Point(p.id));
            }
        }
        // The origin is selectable by box too.
        let origin = self.sketch.origin_point();
        if inside(origin) && !self.selected.contains(&Selection::Point(origin)) {
            self.selected.push(Selection::Point(origin));
        }
        for e in &self.sketch.entities {
            let hit = match *e {
                model::SketchEntity::Line { p1, p2, .. } => inside(p1) || inside(p2),
                model::SketchEntity::Circle { center, .. } => inside(center),
                model::SketchEntity::Arc {
                    center, start, end, ..
                } => inside(center) || inside(start) || inside(end),
            };
            if !hit {
                continue;
            }
            let s = match *e {
                model::SketchEntity::Line { id, .. } => Selection::Line(id),
                model::SketchEntity::Circle { id, .. } => Selection::Circle(id),
                model::SketchEntity::Arc { id, .. } => Selection::Arc(id),
            };
            if !self.selected.contains(&s) {
                self.selected.push(s);
            }
        }
        self.sketch_dirty = true;
    }

    /// The geometric constraints the current selection can produce:
    /// one line → Horizontal/Vertical; two lines → pair constraints.
    fn constraints_for_selection(&self) -> Vec<model::SketchConstraint> {
        let first_line = self.selected.iter().find_map(|s| match s {
            Selection::Line(id) => Some(*id),
            _ => None,
        });
        let second_line = self
            .selected
            .iter()
            .filter_map(|s| match s {
                Selection::Line(id) => Some(*id),
                _ => None,
            })
            .nth(1);
        // Two selected points: offer Coincident (merges them on solve) and
        // Distance at the current measured size.
        if let [Selection::Point(a), Selection::Point(b)] = self.selected[..] {
            let (au, av) = self.sketch.point_pos(a);
            let (bu, bv) = self.sketch.point_pos(b);
            return vec![
                model::SketchConstraint::Coincident { a, b },
                model::SketchConstraint::Distance {
                    a,
                    b,
                    value: ((bu - au).powi(2) + (bv - av).powi(2)).sqrt(),
                    var: None,
                    offset: 12.0,
                },
            ];
        }
        // A selected arc: offer Diameter at its current size.
        if let [Selection::Arc(id)] = self.selected[..] {
            let (c, a, _) = self.sketch.arc_points(id);
            let r = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
            return vec![model::SketchConstraint::Diameter {
                circle: id,
                value: 2.0 * r,
                var: None,
                angle: 0.0,
            }];
        }
        // Mixed two-selection combos (order of click must not matter).
        if self.selected.len() == 2 {
            let point_sel = self.selected.iter().find_map(|s| match s {
                Selection::Point(id) => Some(*id),
                _ => None,
            });
            if let (Some(p), Some(l)) = (point_sel, first_line) {
                return vec![model::SketchConstraint::Midpoint { point: p, line: l }];
            }
            let round = self.selected.iter().find_map(|s| match s {
                Selection::Circle(id) | Selection::Arc(id) => Some(*id),
                _ => None,
            });
            if let (Some(p), Some(r)) = (point_sel, round) {
                let center = self
                    .sketch
                    .entities
                    .iter()
                    .find_map(|e| match *e {
                        model::SketchEntity::Circle { id, center, .. }
                        | model::SketchEntity::Arc { id, center, .. } if id == r => Some(center),
                        _ => None,
                    })
                    .expect("round selection resolves to its entity");
                return vec![model::SketchConstraint::Coincident { a: p, b: center }];
            }
        }
        match (first_line, second_line) {
            (Some(l), None) => vec![
                model::SketchConstraint::Horizontal { line: l },
                model::SketchConstraint::Vertical { line: l },
            ],
            (Some(a), Some(b)) => {
                let (au, av) = self.sketch.point_pos(self.line_points(a).0);
                let (bu, bv) = self.sketch.point_pos(self.line_points(a).1);
                let (cu, cv) = self.sketch.point_pos(self.line_points(b).0);
                let (du, dv) = self.sketch.point_pos(self.line_points(b).1);
                let d1 = (bu - au, bv - av);
                let d2 = (du - cu, dv - cv);
                let dot = d1.0 * d2.0 + d1.1 * d2.1;
                let m = (d1.0 * d1.0 + d1.1 * d1.1).sqrt() * (d2.0 * d2.0 + d2.1 * d2.1).sqrt();
                let degrees = (dot / m).clamp(-1.0, 1.0).acos() * 180.0 / std::f64::consts::PI;
                vec![
                    model::SketchConstraint::Parallel { a, b },
                    model::SketchConstraint::Perpendicular { a, b },
                    model::SketchConstraint::EqualLength { a, b },
                    model::SketchConstraint::Angle { a, b, degrees },
                ]
            }
            _ => Vec::new(),
        }
    }

    fn line_points(&self, line: u32) -> (u32, u32) {
        self.sketch
            .entities
            .iter()
            .find_map(|e| match e {
                model::SketchEntity::Line { id: i, p1, p2 } if *i == line => Some((*p1, *p2)),
                _ => None,
            })
            .unwrap_or((0, 0))
    }

    /// Apply a constraint from the panel; a refused one surfaces as a
    /// Warning on the status line instead of vanishing. Returns success —
    /// the caller re-solves only then (a failed solve's own hint must not
    /// clobber the refusal message).
    fn apply_constraint(&mut self, c: model::SketchConstraint) -> bool {
        match self.sketch.add_constraint(c) {
            Ok(_) => true,
            Err(e) => {
                self.status_hint =
                    Some((StatusSeverity::Warning, format!("can't apply: {e}")));
                false
            }
        }
    }

    /// Add a dimension to the current selection at its current size.
    fn add_dimension_to_selection(&mut self) {
        // Two selected points: point-to-point Distance via the shared helper.
        if let [Selection::Point(a), Selection::Point(b)] = self.selected[..] {
            self.add_distance_dimension(a, b);
            return;
        }
        let Some(sel) = self.selected.first().copied() else {
            return;
        };
        let constraint = match sel {
            Selection::Arc(id) => {
                let (c, a, _) = self.sketch.arc_points(id);
                let r = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
                model::SketchConstraint::Diameter {
                    circle: id,
                    value: 2.0 * r,
                    var: None,
                    angle: 0.0,
                }
            }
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
                    var: None,
                    offset: 12.0,
                }
            }
            Selection::Circle(id) => {
                let Some(radius) = self.sketch.entities.iter().find_map(|e| match *e {
                    model::SketchEntity::Circle {
                        id: i,
                        radius_param,
                        ..
                    } if i == id => Some(self.sketch.params[&radius_param]),
                    _ => None,
                }) else {
                    return;
                };
                model::SketchConstraint::Diameter {
                    circle: id,
                    value: radius * 2.0,
                    var: None,
                    angle: 0.0,
                }
            }
            Selection::Point(_) => return,
        };
        let _ = self.sketch.add_constraint(constraint);
        self.re_solve();
    }

    /// Everything the Diameter rendering and picking need, derived from
    /// the current geometry and the stored angle. `None` for unknown or
    /// degenerate (r < 1e-6) targets.
    fn diameter_geometry(
        &self,
        circle: u32,
        value: f64,
        angle_deg: f64,
    ) -> Option<DiameterGeom> {
        let ((cu, cv), r) = self.diameter_target(circle)?;
        if r < 1e-6 {
            return None;
        }
        let theta = angle_deg.to_radians();
        let is_arc = self.sketch.entities.iter().any(
            |e| matches!(*e, model::SketchEntity::Arc { id, .. } if id == circle),
        );
        if is_arc {
            // Radius leader: the attach angle clamps into the arc's CCW
            // sweep (exact ties go to the sweep's end angle); the clamped
            // angle θ′ drives everything.
            let (c, start, end) = self.sketch.arc_points(circle);
            let s0 = (start.1 - c.1).atan2(start.0 - c.0);
            let s1 = (end.1 - c.1).atan2(end.0 - c.0);
            let sweep = {
                let mut sw = s1 - s0;
                while sw <= 0.0 {
                    sw += std::f64::consts::TAU;
                }
                sw
            };
            let in_sweep = |t: f64| -> bool {
                let mut dt = t - s0;
                while dt < 0.0 {
                    dt += std::f64::consts::TAU;
                }
                dt <= sweep
            };
            let theta = if in_sweep(theta) {
                theta
            } else {
                // Distance to each end going CCW from it: pick the nearer.
                let d0 = (s0 - theta).rem_euclid(std::f64::consts::TAU);
                let d1 = (theta - s1).rem_euclid(std::f64::consts::TAU);
                if d0 < d1 {
                    s0
                } else {
                    s1
                }
            };
            let (dir_x, dir_y) = (theta.cos(), theta.sin());
            let attach = (c.0 + r * dir_x, c.1 + r * dir_y);
            let outer = (c.0 + (r + 10.0) * dir_x, c.1 + (r + 10.0) * dir_y);
            return Some(DiameterGeom {
                pick: (outer, attach),
                segments: vec![(outer, attach)],
                // The head touches the arc pointing inward; the barbs trail
                // back OUTSIDE the arc (push_arrowhead's dir is the barb
                // direction).
                arrows: vec![(attach, (dir_x, dir_y))],
                label_anchor: (outer.0 + 2.0 * dir_x, outer.1 + 2.0 * dir_y),
                label: format!("R{} {}", model::format_value(value / 2.0, self.unit), self.unit.suffix()),
            });
        }
        // Circle: the through-center diameter line.
        let attach_a = (cu + r * theta.cos(), cv + r * theta.sin());
        let attach_b = (cu - r * theta.cos(), cv - r * theta.sin());
        Some(DiameterGeom {
            pick: (attach_a, attach_b),
            segments: vec![(attach_a, attach_b)],
            arrows: vec![
                // Heads on the circle pointing outward; barbs trail inside
                // toward the center (push_arrowhead's dir is the barb
                // direction).
                (attach_a, (-theta.cos(), -theta.sin())),
                (attach_b, (theta.cos(), theta.sin())),
            ],
            label_anchor: (
                attach_a.0 + 4.0 * theta.cos(),
                attach_a.1 + 4.0 * theta.sin(),
            ),
            label: format!("⌀{} {}", model::format_value(value, self.unit), self.unit.suffix()),
        })
    }

    /// Center + radius of the circle *or arc* a Diameter constraint
    /// targets — the panel offers Diameter on selected arcs, so the
    /// render path must resolve both.
    fn diameter_target(&self, id: u32) -> Option<((f64, f64), f64)> {
        for e in &self.sketch.entities {
            match *e {
                model::SketchEntity::Circle { id: i, .. } if i == id => {
                    return Some(self.sketch.circle_center_radius(id));
                }
                model::SketchEntity::Arc { id: i, .. } if i == id => {
                    // arc_points yields plane positions: (center, start, end).
                    let (c, a, _) = self.sketch.arc_points(id);
                    return Some((
                        c,
                        ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt(),
                    ));
                }
                _ => {}
            }
        }
        None
    }

    /// Feet of a Distance dimension's witness lines: None when the offset
    /// is 0 (on-line rendering) or the measured line is degenerate.
    /// Returns (foot_a, foot_b, (nx, ny)) — the plane-space feet and the
    /// unit normal (rotate the measured direction 90° left).
    fn dimension_feet(&self, a: u32, b: u32, offset: f64) -> Option<Feet> {
        if offset.abs() < 1e-9 {
            return None;
        }
        let (au, av) = self.sketch.point_pos(a);
        let (bu, bv) = self.sketch.point_pos(b);
        let len = ((bu - au).powi(2) + (bv - av).powi(2)).sqrt();
        if len < 1e-6 {
            return None;
        }
        let (dx, dy) = ((bu - au) / len, (bv - av) / len);
        let (nx, ny) = (-dy, dx);
        Some(((au + nx * offset, av + ny * offset), (bu + nx * offset, bv + ny * offset), (nx, ny)))
    }

    /// The constraint index whose dimension line or label sits at the
    /// press — the fallback grab after entity/point picks. The line pick
    /// is plane-mm point-to-segment; the label pick is screen pixels off
    /// the projected anchor. Offset-0 dimensions never grab (they sit on
    /// their geometry; old files stay selectable).
    fn begin_dimension_drag(
        &mut self,
        screen: egui::Pos2,
        plane: (f64, f64),
        rect: egui::Rect,
    ) -> Option<u32> {
        for (idx, c) in self.sketch.constraints.iter().enumerate() {
            match *c {
                model::SketchConstraint::Distance { a, b, offset, .. } => {
                    let Some((foot_a, foot_b, (nx, ny))) = self.dimension_feet(a, b, offset)
                    else {
                        continue;
                    };
                    if dist_point_segment(
                        plane.0, plane.1, foot_a.0, foot_a.1, foot_b.0, foot_b.1,
                    ) <= 8.0
                    {
                        self.dimension_dragging = Some(idx as u32);
                        return Some(idx as u32);
                    }
                    // Label pick: the projected anchor, in pixels.
                    let mid = ((foot_a.0 + foot_b.0) / 2.0, (foot_a.1 + foot_b.1) / 2.0);
                    let anchor = self.sketch.plane.to_world(mid.0 + nx * 4.0, mid.1 + ny * 4.0);
                    if let Some(sp) = self.project_to_screen(rect, anchor)
                        && ((sp.x - screen.x).powi(2) + (sp.y - screen.y).powi(2)).sqrt() <= 12.0
                    {
                        self.dimension_dragging = Some(idx as u32);
                        return Some(idx as u32);
                    }
                }
                model::SketchConstraint::Diameter { circle, value, angle, .. } => {
                    let Some(geom) = self.diameter_geometry(circle, value, angle) else {
                        continue;
                    };
                    let (pa, pb) = geom.pick;
                    if dist_point_segment(plane.0, plane.1, pa.0, pa.1, pb.0, pb.1) <= 8.0 {
                        self.dimension_dragging = Some(idx as u32);
                        return Some(idx as u32);
                    }
                    // Label pick: the projected anchor, in pixels.
                    let anchor = self.sketch.plane.to_world(
                        geom.label_anchor.0,
                        geom.label_anchor.1,
                    );
                    if let Some(sp) = self.project_to_screen(rect, anchor)
                        && ((sp.x - screen.x).powi(2) + (sp.y - screen.y).powi(2)).sqrt() <= 12.0
                    {
                        self.dimension_dragging = Some(idx as u32);
                        return Some(idx as u32);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Label text and world anchor per dimension, for the in-canvas
    /// labels drawn over the viewport.
    fn dimension_labels(&self) -> Vec<(String, [f64; 3])> {
        let mut labels = Vec::new();
        for c in &self.sketch.constraints {
            match *c {
                model::SketchConstraint::Distance { a, b, value, offset, .. } => {
                    let (au, av) = self.sketch.point_pos(a);
                    let (bu, bv) = self.sketch.point_pos(b);
                    let wa = self.sketch.plane.to_world(au, av);
                    let wb = self.sketch.plane.to_world(bu, bv);
                    let len = ((bu - au).powi(2) + (bv - av).powi(2)).sqrt();
                    let anchor = if offset.abs() < 1e-9 || len < 1e-6 {
                        // On the line (old files) or degenerate: as today.
                        [(wa[0] + wb[0]) / 2.0, (wa[1] + wb[1]) / 2.0, (wa[2] + wb[2]) / 2.0]
                    } else {
                        let (dx, dy) = ((bu - au) / len, (bv - av) / len);
                        let (nx, ny) = (-dy, dx);
                        let foot_a = (au + nx * offset, av + ny * offset);
                        let foot_b = (bu + nx * offset, bv + ny * offset);
                        let mid = (
                            (foot_a.0 + foot_b.0) / 2.0,
                            (foot_a.1 + foot_b.1) / 2.0,
                        );
                        // Push the label 4 mm further off the line.
                        let w = self.sketch.plane.to_world(mid.0 + nx * 4.0, mid.1 + ny * 4.0);
                        [w[0], w[1], w[2]]
                    };
                    labels.push((
                        format!("{} {}", model::format_value(value, self.unit), self.unit.suffix()),
                        anchor,
                    ));
                }
                model::SketchConstraint::Diameter { circle, value, angle, .. } => {
                    match self.diameter_geometry(circle, value, angle) {
                        Some(geom) => {
                            let w = self.sketch.plane.to_world(
                                geom.label_anchor.0,
                                geom.label_anchor.1,
                            );
                            labels.push((geom.label, [w[0], w[1], w[2]]));
                        }
                        // Degenerate: label at the circle's center.
                        None => {
                            if let Some(((cu, cv), _)) = self.diameter_target(circle) {
                                let w = self.sketch.plane.to_world(cu, cv);
                                labels.push((
                                    format!("⌀{} {}", model::format_value(value, self.unit), self.unit.suffix()),
                                    [w[0], w[1], w[2]],
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        labels
    }

    /// World → viewport pixel. `None` when the point is behind the camera.
    fn project_to_screen(&self, rect: egui::Rect, world: [f64; 3]) -> Option<egui::Pos2> {
        let view_proj = self.camera.projection(rect.aspect_ratio()) * self.camera.view();
        let clip = view_proj * glam::Vec4::new(
            world[0] as f32,
            world[1] as f32,
            world[2] as f32,
            1.0,
        );
        if clip.w <= 0.0 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(egui::Pos2::new(
            rect.left() + (ndc.x + 1.0) / 2.0 * rect.width(),
            rect.top() + (1.0 - ndc.y) / 2.0 * rect.height(),
        ))
    }

    /// Whether the sketch/highlight overlay needs re-uploading this frame.
    fn overlay_upload_needed(&self) -> bool {
        self.sketch_dirty
            || (self.tool != Tool::None
                && (self.sketch_last_point.is_some() || self.dimension_first.is_some()))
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
    /// Sketch menu actions — identical to the toolbar buttons.
    fn sketch_menu_action(&mut self, item: &str) {
        match item {
            "Line" | "Circle" | "Rectangle" | "Polygon" | "Arc" | "Dimension" => {
                self.arm_tool(match item {
                    "Line" => Tool::Line,
                    "Circle" => Tool::Circle,
                    "Rectangle" => Tool::Rectangle,
                    "Polygon" => Tool::Polygon,
                    "Dimension" => Tool::Dimension,
                    _ => Tool::Arc,
                });
            }
            "Clear sketch" => {
                self.sketch = model::Sketch::new();
                self.tool = Tool::None;
                self.sketch_last_point = None;
                self.selected.clear();
                self.hover = None;
                self.last_status = None;
                self.sketch_dirty = true;
            }
            _ => {}
        }
    }

    /// Left feature-tree panel (placeholder: Part > Feature 1 > Sketch 1).
    /// Shown in both modes — it's the part's index, not a sketch tool.
    /// Clicking "Sketch 1" enters sketch mode on the current sketch.
    fn feature_tree_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("Feature Tree")
            .resizable(true)
            .default_size(160.0)
            .show(ui, |ui| {
                // auto_shrink(false) keeps the panel at its set size so the
                // viewport doesn't jump as the content changes.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Feature Tree");
                        for (i, row) in feature_tree_rows().into_iter().enumerate() {
                            ui.indent(i.to_string(), |ui| {
                                if ui
                                    .add(egui::Button::selectable(
                                        row == "Sketch 1" && self.mode == Mode::Sketch,
                                        row,
                                    ))
                                    .clicked()
                                    && row == "Sketch 1"
                                    && self.mode != Mode::Sketch
                                {
                                    self.enter_sketch();
                                }
                            });
                        }
                    });
            });
    }

    /// Menus: File (export/quit), Edit, Sketch. The two *_menu_items
    /// helpers keep the items and the tests in lockstep.
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.new_part();
                }
                if ui.button("Open…").clicked() {
                    self.open_dialog();
                }
                if ui.button("Save").clicked() {
                    self.save_action();
                }
                if ui.button("Save As…").clicked() {
                    self.save_as_dialog();
                }
                ui.separator();
                if ui.button("Export STL…").clicked() {
                    self.export_stl_dialog();
                }
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                for item in edit_menu_items() {
                    let resp = ui.add_enabled(!self.selected.is_empty(), egui::Button::new(item));
                    if resp.clicked() {
                        self.delete_selected();
                    }
                }
            });
            ui.menu_button("Sketch", |ui| {
                for item in sketch_menu_items() {
                    if ui.button(item).clicked() {
                        self.sketch_menu_action(item);
                    }
                }
            });
            ui.menu_button("View", |ui| {
                if ui.checkbox(&mut self.show_points, "Show points").changed() {
                    self.save_settings();
                }
                ui.checkbox(&mut self.show_planes, "Show planes");
            });
        });
    }

    /// Top bar: menu + toolbar in ONE horizontal row on a top panel, so
    /// nothing wraps to a second line and the viewport starts below it.
    fn top_bars(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("Menu").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.menu_bar(ui);
                self.toolbar(ui);
            });
        });
    }

    /// Mode + tool toolbar.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // The button shows the mode you'd switch TO, not the current one.
            let mode_label = match self.mode {
                // Destination mode; suffixed "mode" to stay distinct from
                // the Sketch menu for both users and kittest queries.
                Mode::Orbit => "Sketch mode",
                Mode::Sketch => "3D mode",
            };
            if ui
                .add(egui::Button::new(mode_label).selected(self.mode == Mode::Sketch))
                .clicked()
            {
                match self.mode {
                    Mode::Orbit => self.enter_sketch(),
                    Mode::Sketch => self.mode = Mode::Orbit,
                }
            }
            if self.mode == Mode::Sketch {
                ui.separator();
                let line_btn = egui::Button::new("Line").selected(self.tool == Tool::Line);
                if ui.add(line_btn).clicked() {
                    self.arm_tool(Tool::Line);
                }
                let circle_btn = egui::Button::new("Circle").selected(self.tool == Tool::Circle);
                if ui.add(circle_btn).clicked() {
                    self.arm_tool(Tool::Circle);
                }
                let rect_btn = egui::Button::new("Rect").selected(self.tool == Tool::Rectangle);
                if ui.add(rect_btn).clicked() {
                    self.arm_tool(Tool::Rectangle);
                }
                let poly_btn = egui::Button::new("Poly").selected(self.tool == Tool::Polygon);
                if ui.add(poly_btn).clicked() {
                    self.arm_tool(Tool::Polygon);
                }
                let arc_btn = egui::Button::new("Arc").selected(self.tool == Tool::Arc);
                if ui.add(arc_btn).clicked() {
                    self.arm_tool(Tool::Arc);
                }
                let dim_btn =
                    egui::Button::new("Dimension").selected(self.tool == Tool::Dimension);
                if ui.add(dim_btn).clicked() {
                    self.arm_tool(Tool::Dimension);
                }
                ui.separator();
                ui.label("plane");
                for (label, plane) in [
                    ("XY", model::Plane::XY),
                    ("YZ", model::Plane::YZ),
                    ("XZ", model::Plane::XZ),
                ] {
                    let selected = self.sketch.plane == plane;
                    if ui
                        .add(egui::Button::new(label).selected(selected))
                        .clicked()
                    {
                        self.select_plane(plane);
                    }
                }
                if ui.button("Clear").clicked() {
                    self.sketch = model::Sketch::new();
                    self.arm_tool(Tool::None);
                    self.hover = None;
                    self.last_status = None;
                    self.sketch_dirty = true;
                }
            }
            // Solve status: always visible, regardless of mode.
            let (sev, text) = self.status_display();
            if !text.is_empty() {
                ui.separator();
                ui.label(
                    egui::RichText::new(text).color(severity_color(sev)),
                );
            }
        });
    }
    /// Right properties panel: constraint list and selection actions, body
    /// moved verbatim from the old Dimensions window. Shown in both modes;
    /// sketch editing only makes sense in sketch mode, but the constraint
    /// list and solve status are useful in 3D too.
    fn properties_panel(&mut self, ui: &mut egui::Ui) {
        let mut re_solve_needed = false;
        let constraints = self.sketch.constraints.clone();
        // Snapshot for the table rows; edits apply after the row loop.
        let variables = self.variables.clone();
        egui::Panel::right("Properties")
            .resizable(true)
            .default_size(220.0)
            .show(ui, |ui| {
                ui.heading(properties_panel_title());
                // auto_shrink(false) keeps the panel at its set size so the
                // viewport doesn't jump as content (selection hints, constraints)
                // changes.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Variables table (both modes, like the panel today):
                        // name (renameable), value, bound-dimension count, delete.
                        let mut applies: Vec<(String, f64)> = Vec::new();
                        let mut deletes: Vec<String> = Vec::new();
                        let mut adds: usize = 0;
                        // The DragValue parser is an Fn — it records the
                        // row's unitless-ness through interior mutability,
                        // read after the rows loop like applies/deletes.
                        let ups = std::cell::RefCell::new(Vec::<(String, Option<model::Unit>, bool)>::new());
                        let ups = &ups;
                        let mut unit_choices: Vec<(String, Option<model::Unit>, bool)> = Vec::new();
                        let unit = self.unit;
                        ui.horizontal(|ui| {
                            ui.heading("Variables");
                            ui.label("unit");
                            for (label, unit) in
                                [("mm", model::Unit::Mm), ("in", model::Unit::In)]
                            {
                                let selected = self.unit == unit;
                                if ui
                                    .add(egui::Button::new(label).selected(selected))
                                    .clicked()
                                {
                                    self.set_unit(unit);
                                }
                            }
                        });
                        for (row_idx, row) in variables.iter().enumerate() {
                            let bound = constraints
                                .iter()
                                .filter(|c| match c {
                                    model::SketchConstraint::Distance { var: Some(v), .. }
                                    | model::SketchConstraint::Diameter { var: Some(v), .. } => {
                                        v == &row.name
                                    }
                                    _ => false,
                                })
                                .count();
                            ui.horizontal(|ui| {
                                if let Some(typed) = retained_text_box(
                                    ui,
                                    egui::Id::unique(("variable_name", row_idx)),
                                    &row.name,
                                    70.0,
                                    "",
                                ) {
                                    // rename_variable sets a status hint on refusal.
                                    let _ = self.rename_variable(&row.name, &typed);
                                }
                                let mut val = row.value;
                                let row_name = row.name.clone();
                                let row_unit = row.resolved_unit();
                                let row_unit_field = row.unit;
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut val)
                                            .speed(0.5)
                                            .custom_formatter(move |num, _| {
                                                cell_text(num, row_unit, unit)
                                            })
                                            .custom_parser(move |text| {
                                                let (v, flag) =
                                                    parse_cell(text, row_unit, true, unit)?;
                                                ups
                                                    .borrow_mut()
                                                    .push((row_name.clone(), row_unit_field, flag));
                                                Some(v)
                                            }),
                                    )
                                    .changed()
                                {
                                    applies.push((row.name.clone(), val));
                                }
                                ui.label(format!("{bound} dim"));
                                // Per-row unit combo: def follows the
                                // part, mm/in pin a length unit, ul is a
                                // count. (Radio buttons took too much
                                // row space.)
                                let current = match row.resolved_unit() {
                                    model::VarUnit::Default => "def",
                                    model::VarUnit::Length(model::Unit::Mm) => "mm",
                                    model::VarUnit::Length(model::Unit::In) => "in",
                                    model::VarUnit::Count => "ul",
                                };
                                egui::ComboBox::from_id_salt(("var_unit", row_idx))
                                    .selected_text(current)
                                    .width(44.0)
                                    .show_ui(ui, |ui| {
                                        for (label, choice_unit, choice_ul) in [
                                            ("def", None, false),
                                            ("mm", Some(model::Unit::Mm), false),
                                            ("in", Some(model::Unit::In), false),
                                            ("ul", None, true),
                                        ] {
                                            if ui
                                                .selectable_label(current == label, label)
                                                .clicked()
                                            {
                                                unit_choices.push((
                                                    row.name.clone(),
                                                    choice_unit,
                                                    choice_ul,
                                                ));
                                            }
                                        }
                                    });
                                if ui.button("X").clicked() {
                                    deletes.push(row.name.clone());
                                }
                            });
                        }
                        if ui.button("+").clicked() {
                            adds += 1;
                        }
                        for (name, val) in applies {
                            self.apply_variable(&name, val);
                        }
                        for name in deletes {
                            self.delete_variable(&name);
                        }
                        // Deferred like the rows: two "+" clicks in one
                        // frame both land, with distinct generated names.
                        for _ in 0..adds {
                            self.add_variable();
                        }
                        for (name, row_unit, flag) in ups.borrow().iter().cloned() {
                            self.set_variable_unit(&name, row_unit, flag);
                        }
                        for (name, choice_unit, choice_ul) in unit_choices {
                            self.set_variable_unit(&name, choice_unit, choice_ul);
                        }
                        ui.separator();
                        for (idx, c) in constraints.iter().enumerate() {
                            let failed = self.sketch.failed_constraints.contains(&idx);
                            ui.horizontal(|ui| {
                                let idx = idx as u32;
                                let mark = if failed { "⚠ " } else { "" };
                                match *c {
                                    model::SketchConstraint::Distance { value, .. } => {
                                        ui.label(format!("{mark}dist"));
                                        // Name box: the bound variable's name, or
                                        // the "name" hint when unbound. Commits on
                                        // focus loss with changed text only.
                                        let current_name =
                                            self.sketch.dimension_var(idx).unwrap_or_default().to_string();
                                        if let Some(typed) = retained_text_box(
                                            ui,
                                            egui::Id::unique(("dimension_name", idx)),
                                            &current_name,
                                            55.0,
                                            "name",
                                        ) && self.bind_by_name(idx, &typed).is_ok()
                                        {
                                            re_solve_needed = true;
                                        }
                                        let mut v = value.max(0.01);
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut v)
                                                    .speed(0.5)
                                                    .range(0.01..=f64::MAX)
                                                    .custom_formatter(move |num, _| {
                                                        cell_text(num, model::VarUnit::Length(unit), unit)
                                                    })
                                                    .custom_parser(move |text| {
                                                        parse_cell(text, model::VarUnit::Length(unit), false, unit)
                                                            .map(|(v, _)| v)
                                                    }),
                                            )
                                            .changed()
                                        {
                                            // A bound dimension's number drives
                                            // the variable (and its siblings).
                                            let bound = self
                                                .sketch
                                                .dimension_var(idx)
                                                .map(str::to_string);
                                            if let Some(name) = bound {
                                                self.apply_variable(&name, v);
                                            } else {
                                                let _ = self.sketch.set_dimension(idx, v);
                                            }
                                            re_solve_needed = true;
                                        }
                                    }
                                    model::SketchConstraint::Diameter { value, .. } => {
                                        ui.label(format!("{mark}⌀"));
                                        let current_name =
                                            self.sketch.dimension_var(idx).unwrap_or_default().to_string();
                                        if let Some(typed) = retained_text_box(
                                            ui,
                                            egui::Id::unique(("dimension_name", idx)),
                                            &current_name,
                                            55.0,
                                            "name",
                                        ) && self.bind_by_name(idx, &typed).is_ok()
                                        {
                                            re_solve_needed = true;
                                        }
                                        let mut v = value.max(0.01);
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut v)
                                                    .speed(0.5)
                                                    .range(0.01..=f64::MAX)
                                                    .custom_formatter(move |num, _| {
                                                        cell_text(num, model::VarUnit::Length(unit), unit)
                                                    })
                                                    .custom_parser(move |text| {
                                                        parse_cell(text, model::VarUnit::Length(unit), false, unit)
                                                            .map(|(v, _)| v)
                                                    }),
                                            )
                                            .changed()
                                        {
                                            let bound = self
                                                .sketch
                                                .dimension_var(idx)
                                                .map(str::to_string);
                                            if let Some(name) = bound {
                                                self.apply_variable(&name, v);
                                            } else {
                                                let _ = self.sketch.set_dimension(idx, v);
                                            }
                                            re_solve_needed = true;
                                        }
                                    }
                                    model::SketchConstraint::Coincident { .. } => {
                                        ui.label(format!("{mark}coincident"));
                                    }
                                    model::SketchConstraint::Horizontal { .. } => {
                                        ui.label(format!("{mark}horizontal"));
                                    }
                                    model::SketchConstraint::Vertical { .. } => {
                                        ui.label(format!("{mark}vertical"));
                                    }
                                    model::SketchConstraint::Parallel { .. } => {
                                        ui.label(format!("{mark}parallel"));
                                    }
                                    model::SketchConstraint::Perpendicular { .. } => {
                                        ui.label(format!("{mark}perpendicular"));
                                    }
                                    model::SketchConstraint::EqualLength { .. } => {
                                        ui.label(format!("{mark}equal length"));
                                    }
                                    model::SketchConstraint::Angle { degrees, .. } => {
                                        ui.label(format!("{mark}{:.0}°", degrees));
                                    }
                                    model::SketchConstraint::Tangent { .. } => {
                                        ui.label(format!("{mark}tangent"));
                                    }
                                    model::SketchConstraint::Midpoint { .. } => {
                                        ui.label(format!("{mark}midpoint"));
                                    }
                                }
                                if ui.button("X").clicked() {
                                    self.sketch.remove_constraint(idx);
                                    re_solve_needed = true;
                                }
                            });
                        }
                        ui.separator();
                        let sel_label = match self.selected.len() {
                            0 => "click an entity to select (or drag a box)",
                            1 => match self.selected[0] {
                                Selection::Line(_) => "line selected — H/V or Add Distance",
                                Selection::Circle(_) => "circle selected — Add Diameter",
                                Selection::Arc(_) => "arc selected — drag endpoints to reshape",
                                Selection::Point(_) => {
                                    "point selected — drag to move; add a second point for coincid"
                                }
                            },
                            2 => match (self.selected[0], self.selected[1]) {
                                (Selection::Point(_), Selection::Point(_)) => {
                                    "two points — Coincident or Distance"
                                }
                                (Selection::Point(_), Selection::Line(_))
                                | (Selection::Line(_), Selection::Point(_)) => {
                                    "point + line — Midpoint"
                                }
                                (Selection::Point(_), Selection::Circle(_))
                                | (Selection::Circle(_), Selection::Point(_))
                                | (Selection::Point(_), Selection::Arc(_))
                                | (Selection::Arc(_), Selection::Point(_)) => {
                                    "point + circle — center coincid"
                                }
                                _ => "multiple selected — box or click to change",
                            },
                            n if n >= 2 => "multiple selected — box or click to change",
                            _ => "click an entity to select",
                        };
                        ui.label(sel_label);
                        if !self.constraints_for_selection().is_empty() {
                            ui.horizontal(|ui| {
                                for c in self.constraints_for_selection() {
                                    let label = match c {
                                        model::SketchConstraint::Horizontal { .. } => {
                                            "H".to_string()
                                        }
                                        model::SketchConstraint::Vertical { .. } => "V".to_string(),
                                        model::SketchConstraint::Parallel { .. } => "∥".to_string(),
                                        model::SketchConstraint::Perpendicular { .. } => {
                                            "⊥".to_string()
                                        }
                                        model::SketchConstraint::EqualLength { .. } => {
                                            "=".to_string()
                                        }
                                        model::SketchConstraint::Angle { degrees, .. } => {
                                            format!("{:.0}°", degrees)
                                        }
                                        model::SketchConstraint::Midpoint { .. } => {
                                            "midpoint".to_string()
                                        }
                                        model::SketchConstraint::Coincident { .. } => {
                                            "coincid".to_string()
                                        }
                                        model::SketchConstraint::Distance { .. } => "dist".to_string(),
                                        model::SketchConstraint::Diameter { .. } => "⌀".to_string(),
                                        _ => continue,
                                    };
                                    if ui.button(label).clicked() {
                                        re_solve_needed = self.apply_constraint(c);
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            if !self.selected.is_empty() && ui.button("Add Dimension").clicked() {
                                self.add_dimension_to_selection();
                                re_solve_needed = true;
                            }
                            if !self.selected.is_empty() && ui.button("Delete").clicked() {
                                self.delete_selected();
                                re_solve_needed = true;
                            }
                        });
                        ui.separator();
                        ui.label(match self.last_status {
                            Some(model::SolveStatus::SolvedOk { dof }) => {
                                format!("OK — {dof} degrees of freedom left")
                            }
                            Some(model::SolveStatus::RedundantOk) => {
                                "OK (redundant constraints)".to_string()
                            }
                            Some(model::SolveStatus::Inconsistent) => {
                                "⚠ inconsistent constraints".to_string()
                            }
                            Some(model::SolveStatus::DidntConverge) => {
                                "⚠ did not converge".to_string()
                            }
                            Some(model::SolveStatus::TooManyUnknowns) => {
                                "⚠ too many unknowns".to_string()
                            }
                            None => "no sketch edits yet".to_string(),
                        });
                    });
            });
        if re_solve_needed {
            self.re_solve();
        }
    }
}

/// Overlay geometry split by render color: normal sketch lines and the
/// highlighted (selected) subset.
/// Plane-space feet + normal of a Distance dimension's witness lines.
type Feet = ((f64, f64), (f64, f64), (f64, f64));

/// A Diameter dimension's derived geometry: pick segment, rendered
/// segments, arrow tips (each with the BARB direction — the strokes
/// trail back along it, so the head points the other way), label.
struct DiameterGeom {
    pick: ((f64, f64), (f64, f64)),
    segments: Vec<((f64, f64), (f64, f64))>,
    arrows: Vec<((f64, f64), (f64, f64))>,
    label_anchor: (f64, f64),
    label: String,
}

struct OverlayGeometry {
    normal: Vec<[f32; 3]>,
    highlighted: Vec<[f32; 3]>,
    /// Dimension connectors (Distance/Diameter), drawn on top in their
    /// own color.
    dimensions: Vec<[f32; 3]>,
    /// The hovered dimension's connectors (lighter violet).
    dimensions_highlighted: Vec<[f32; 3]>,
}

/// The three origin planes as render geometry: (fill triangles, edge
/// segments). Each plane is a 100 mm square (half-size 50) centered at the
/// origin, corners CCW in plane UV.
fn plane_geometry() -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    const H: f64 = 50.0;
    let corners = [(-H, -H), (H, -H), (H, H), (-H, H)];
    let mut fills = Vec::new();
    let mut edges = Vec::new();
    for plane in [model::Plane::XY, model::Plane::YZ, model::Plane::XZ] {
        let w: Vec<[f32; 3]> = corners
            .iter()
            .map(|&(u, v)| {
                let p = plane.to_world(u, v);
                [p[0] as f32, p[1] as f32, p[2] as f32]
            })
            .collect();
        for (a, b, c) in [(0, 1, 2), (0, 2, 3)] {
            fills.push(w[a]);
            fills.push(w[b]);
            fills.push(w[c]);
        }
        for i in 0..4 {
            edges.push(w[i]);
            edges.push(w[(i + 1) % 4]);
        }
    }
    (fills, edges)
}

/// Compact solver status for the toolbar: empty until the first edit.
/// ASCII markers only — the kittest font set has no ✓/⚠ glyphs.
/// What an armed tool wants the user to do next, shown in the status
/// line until the tool disarms (or a transient status_hint takes over).
fn tool_armed_hint(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::Dimension => Some("click two points to dimension"),
        _ => None,
    }
}

fn status_text(status: Option<model::SolveStatus>) -> String {
    match status {
        None => String::new(),
        Some(model::SolveStatus::SolvedOk { dof }) => format!("OK {dof} dof"),
        Some(model::SolveStatus::RedundantOk) => "OK redundant".to_string(),
        Some(model::SolveStatus::Inconsistent) => "! inconsistent".to_string(),
        Some(model::SolveStatus::DidntConverge) => "! no convergence".to_string(),
        Some(model::SolveStatus::TooManyUnknowns) => "! too many unknowns".to_string(),
    }
}

/// Point-to-arc distance: min over a sampled polyline (fine for 8 mm picking).
fn dist_to_arc(sketch: &model::Sketch, id: u32, pos: (f64, f64)) -> f64 {
    let (c, a, b) = sketch.arc_points(id);
    let r = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
    if r <= 0.0 {
        return f64::INFINITY;
    }
    let a0 = (a.1 - c.1).atan2(a.0 - c.0);
    let a1 = (b.1 - c.1).atan2(b.0 - c.0);
    let mut sweep = a1 - a0;
    while sweep <= 0.0 {
        sweep += std::f64::consts::TAU;
    }
    let n = 64;
    (0..=n)
        .map(|i| {
            let t = a0 + sweep * (i as f64) / n as f64;
            let (x, y) = (c.0 + r * t.cos(), c.1 + r * t.sin());
            ((pos.0 - x).powi(2) + (pos.1 - y).powi(2)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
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

/// Title of the right properties panel (formerly the Dimensions window).
/// A single-line text box whose in-progress text lives in egui's widget
/// state: a buffer rebuilt from `current` every frame would eat every
/// keystroke (egui stores the text in the caller's `&mut String`).
/// A panel value cell's parser: text in the row's resolved unit (or an
/// explicit suffix) → the stored mm value and whether it is a unitless
/// count. `allow_ul` is false on dimension cells — a length can't be a
/// count. On a count row a *bare* number stays a count (the cell shows
/// bare numbers); an explicit length suffix overrides.
fn parse_cell(
    text: &str,
    var_unit: model::VarUnit,
    allow_ul: bool,
    part_unit: model::Unit,
) -> Option<(f64, bool)> {
    let default = match var_unit {
        model::VarUnit::Default | model::VarUnit::Count => part_unit,
        model::VarUnit::Length(u) => u,
    };
    match model::parse_measure(text, default) {
        Ok(model::Measure::Length(mm)) => {
            let bare = !text
                .trim()
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphabetic());
            if allow_ul && var_unit == model::VarUnit::Count && bare {
                // A count row edits bare counts: unscaled, whatever the
                // units. An explicit length suffix overrides.
                let raw: f64 = text.trim().parse().ok()?;
                return Some((raw, true));
            }
            Some((mm, false))
        }
        Ok(model::Measure::Unitless(count)) if allow_ul => Some((count, true)),
        _ => None,
    }
}

/// A panel value cell's formatter: mm stored, the row's resolved unit
/// shown — `Default` follows the part's unit, `Length(u)` pins one, a
/// count displays as a bare integer (you can tell it's a UL).
fn cell_text(value: f64, var_unit: model::VarUnit, part_unit: model::Unit) -> String {
    match var_unit {
        model::VarUnit::Default => model::format_value(value, part_unit),
        model::VarUnit::Length(u) => model::format_value(value, u),
        model::VarUnit::Count => format!("{value:.0}"),
    }
}

/// Returns the final text when the box commits — focus loss with a
/// changed value. Title of the right properties panel (formerly the
/// Dimensions window): a single-line text box whose in-progress text
/// lives in egui's widget state — a buffer rebuilt from `current` every
/// frame would eat every keystroke (egui stores the text in the
/// caller's `&mut String`).
fn retained_text_box(
    ui: &mut egui::Ui,
    key: egui::Id,
    current: &str,
    width: f32,
    hint: &str,
) -> Option<String> {
    let mut buf: String = ui
        .data_mut(|d| d.get_temp(key).unwrap_or_else(|| current.to_owned()));
    let resp = ui.add(
        egui::TextEdit::singleline(&mut buf)
            .desired_width(width)
            .hint_text(hint)
            .id_salt(key),
    );
    if resp.changed() {
        ui.data_mut(|d| d.insert_temp(key, buf.clone()));
    }
    let committed = resp.lost_focus() && buf != current;
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    committed.then_some(buf)
}

fn properties_panel_title() -> &'static str {
    "Dimensions"
}

/// Feature-tree rows (placeholder until the document model lands):
/// one part, one feature, the part's sketch.
fn feature_tree_rows() -> Vec<&'static str> {
    vec!["Part", "Feature 1", "Sketch 1"]
}

/// Menu item lists, shared by `menu_bar` and the tests.
fn edit_menu_items() -> Vec<&'static str> {
    vec!["Delete selected"]
}

fn sketch_menu_items() -> Vec<&'static str> {
    vec![
        "Line",
        "Circle",
        "Rectangle",
        "Polygon",
        "Arc",
        "Dimension",
        "Clear sketch",
    ]
}

/// Sketch-mode tools the toolbar offers; empty in orbit (3D) mode —
/// the toolbar's context-awareness lives here and in its render guard.
#[cfg(test)] // the toolbar's `if self.mode == Sketch` guard is the runtime side
fn toolbar_tools(mode: Mode) -> Vec<&'static str> {
    match mode {
        Mode::Sketch => vec!["Line", "Circle", "Rect", "Poly", "Arc", "Dimension", "Clear"],
        Mode::Orbit => vec![],
    }
}

impl eframe::App for ViewApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, theme::MANTLE);
        // All egui chrome comes first: the UI must work (and be testable)
        // even when the wgpu render state is unavailable.
        self.top_bars(ui);
        self.properties_panel(ui);
        self.feature_tree_panel(ui);

        // Viewport click surface: takes the space BELOW the toolbar only, so
        // it never overlaps the toolbar, menu or windows — no arbitration
        // games, buttons always work, viewport always clickable.
        let rect = ui.available_rect_before_wrap();
        let viewport = ui.allocate_rect(rect, egui::Sense::click());
        self.viewport_rect = Some(rect);

        // Camera input: orbit/pan/zoom in 3D mode; pan/zoom in sketch mode.
        let mut orbit = (0.0, 0.0);
        let mut pan = (0.0, 0.0);
        let mut zoom = 1.0f32;
        let mut cancelled = false;
        let mut delete_requested = false;
        let mut construction_requested = false;
        let mut cursor_plane: Option<(f64, f64)> = None;
        let mut press_started = false;
        let mut released = false;
        let mut down = false;
        let mut release_screen: Option<egui::Pos2> = None;
        let mut hover_screen: Option<egui::Pos2> = None;
        let mut ctrl_down = false;
        ui.ctx().input(|i| {
            let p = &i.pointer;
            ctrl_down = i.modifiers.ctrl;
            down = p.primary_down();
            press_started = down && !self.was_primary_down;
            released = !down && self.was_primary_down;
            hover_screen = p.hover_pos();
            if released {
                release_screen = p.hover_pos();
            }
            // Orbit only when the drag started inside the viewport: a drag
            // that began on a panel (resize handle, tree row) is that
            // panel's gesture, not a camera rotation.
            if self.mode == Mode::Orbit && p.primary_down() && self.viewport_drag {
                let d = p.delta();
                orbit = (d.x * 0.01, d.y * 0.01);
            }
            // Pan with middle/right-drag works in both modes.
            if (p.middle_down() || p.secondary_down()) && self.viewport_drag {
                let d = p.delta();
                pan = (d.x, d.y);
            } else {
                // Esc or right-click cancels the active tool / chain;
                // Delete removes the selected entity. Right-click only
                // cancels when it happens inside the viewport — a click on
                // a panel is that panel's business.
                if i.key_pressed(egui::Key::Escape)
                    || (p.secondary_clicked()
                        && hover_screen
                            .is_some_and(|h| self.viewport_rect.is_some_and(|r| r.contains(h))))
                {
                    cancelled = true;
                }
                if !self.selected.is_empty() && i.key_pressed(egui::Key::Delete) {
                    delete_requested = true;
                }
                construction_requested = i.key_pressed(egui::Key::Q);
            }
            zoom = (1.0f32 - i.smooth_scroll_delta().y * 0.0015).max(1e-3);
        });
        self.camera.orbit(orbit.0, orbit.1);
        self.camera.pan(pan.0 * 0.002, pan.1 * 0.002);
        self.camera.zoom(zoom);
        self.was_primary_down = down;
        if press_started {
            self.viewport_drag = hover_screen.is_some_and(|h| rect.contains(h));
        }
        if released {
            self.viewport_drag = false;
        }

        if cancelled {
            self.cancel_tool();
            self.sketch_dirty = true;
        }
        if delete_requested {
            self.delete_selected();
        }
        if construction_requested {
            self.toggle_construction_selected();
        }

        // Current cursor position on the sketch plane, for rubber-band
        // previews and point dragging (needs the camera AFTER pan/zoom above).
        if self.mode == Mode::Sketch
            && let Some(hover) = ui.ctx().input(|i| i.pointer.hover_pos())
            && rect.contains(hover)
        {
            let ndc = glam::Vec2::new(
                2.0 * (hover.x - rect.left()) / rect.width() - 1.0,
                1.0 - 2.0 * (hover.y - rect.top()) / rect.height(),
            );
            let (origin, dir) = self.camera.view_ray(ndc, rect.aspect_ratio());
            cursor_plane = ray_plane_uv(origin, dir, self.sketch.plane);
        }

        // Hover preview + rubber-band box outline, uploaded per frame while
        // they are live (cheap buffers).
        if self.mode == Mode::Sketch {
            self.hover = cursor_plane.and_then(|p| self.hover_target(p));
            let mut hover_segs = Vec::new();
            if let Some((start, end)) = self.box_select {
                let w0 = self.sketch.plane.to_world(start.0, start.1);
                let w1 = self.sketch.plane.to_world(start.0, end.1);
                let w2 = self.sketch.plane.to_world(end.0, end.1);
                let w3 = self.sketch.plane.to_world(end.0, start.1);
                for (a, b) in [(w0, w1), (w1, w2), (w2, w3), (w3, w0)] {
                    hover_segs.push([a[0] as f32, a[1] as f32, a[2] as f32]);
                    hover_segs.push([b[0] as f32, b[1] as f32, b[2] as f32]);
                }
            }
            if let Some(h) = self.hover {
                match h {
                    Selection::Line(id) => {
                        if let Some((p1, p2)) = self.sketch.entities.iter().find_map(|e| match *e {
                            model::SketchEntity::Line { id: i, p1, p2 } if i == id => {
                                Some((p1, p2))
                            }
                            _ => None,
                        }) {
                            let (au, av) = self.sketch.point_pos(p1);
                            let (bu, bv) = self.sketch.point_pos(p2);
                            let wa = self.sketch.plane.to_world(au, av);
                            let wb = self.sketch.plane.to_world(bu, bv);
                            hover_segs.push([wa[0] as f32, wa[1] as f32, wa[2] as f32]);
                            hover_segs.push([wb[0] as f32, wb[1] as f32, wb[2] as f32]);
                        }
                    }
                    Selection::Arc(id) => {
                        if let Some(e) = self
                            .sketch
                            .entities
                            .iter()
                            .find(
                                |e| matches!(e, model::SketchEntity::Arc { id: i, .. } if *i == id),
                            )
                            .copied()
                        {
                            let model::SketchEntity::Arc { id, .. } = e else {
                                unreachable!()
                            };
                            let (c, a, b) = self.sketch.arc_points(id);
                            Self::push_plane_arc(&mut hover_segs, &self.sketch.plane, c, a, b);
                        }
                    }
                    Selection::Circle(id) => {
                        if let Some(((cu, cv), r)) =
                            self.sketch.entities.iter().find_map(|e| match *e {
                                model::SketchEntity::Circle {
                                    id: i,
                                    center,
                                    radius_param,
                                    ..
                                } if i == id => Some((
                                    self.sketch.point_pos(center),
                                    self.sketch.params[&radius_param],
                                )),
                                _ => None,
                            })
                        {
                            let n = 32;
                            for i in 0..n {
                                let a0 = (i as f64) * std::f64::consts::TAU / n as f64;
                                let a1 = ((i + 1) as f64) * std::f64::consts::TAU / n as f64;
                                let w0 = self
                                    .sketch
                                    .plane
                                    .to_world(cu + r * a0.cos(), cv + r * a0.sin());
                                let w1 = self
                                    .sketch
                                    .plane
                                    .to_world(cu + r * a1.cos(), cv + r * a1.sin());
                                hover_segs.push([w0[0] as f32, w0[1] as f32, w0[2] as f32]);
                                hover_segs.push([w1[0] as f32, w1[1] as f32, w1[2] as f32]);
                            }
                        }
                    }
                    Selection::Point(id) => {
                        let (x, y) = self.sketch.point_pos(id);
                        // Hover ring: a touch larger than the marker so it
                        // reads as "this one", but not a blob.
                        Self::push_point_marker(
                            &mut hover_segs,
                            &self.sketch.plane,
                            x,
                            y,
                            POINT_MARKER_SELECTED + 1.0,
                        );
                    }
                }
            }
            if let Some((mu, mv)) = self.midpoint_marker(cursor_plane) {
                // Midpoint snap preview: triangle only while drawing, and
                // only when the midpoint would win the snap.
                Self::push_plane_triangle(&mut hover_segs, &self.sketch.plane, (mu, mv), 4.0);
            }
            self.viewport.set_hover(hover_segs);
        }

        // Drag-to-solve: press near a point grabs it; motion re-solves with
        // that param marked dragged; release ends the drag. Box release is
        // separate — a box never sets `dragging`. A drawing tool (Rectangle
        // /Line) gets the same pipeline for drag-to-draw.
        if self.mode == Mode::Sketch
            && (self.tool == Tool::None || matches!(self.tool, Tool::Rectangle | Tool::Line))
        {
            if press_started
                && let Some(plane_pos) = cursor_plane
            {
                self.pointer_press_at(plane_pos, viewport.hover_pos(), rect);
            }
            if self.pointer_move_gate_active()
                && let Some(plane_pos) = cursor_plane
            {
                self.pointer_move(plane_pos);
            }
            if released {
                // The release position is the box's final corner (a
                // zero-area box is a plain click and selects nothing).
                let end = release_screen.and_then(|sp| {
                    let ndc = glam::Vec2::new(
                        2.0 * (sp.x - rect.left()) / rect.width() - 1.0,
                        1.0 - 2.0 * (sp.y - rect.top()) / rect.height(),
                    );
                    let (origin, dir) = self.camera.view_ray(ndc, rect.aspect_ratio());
                    ray_plane_uv(origin, dir, self.sketch.plane)
                });
                self.pointer_release(end);
            }
        }

        if viewport.clicked()
            && click_routes_to_sketch(self.mode)
            && !self.drag_moved
            && let Some(screen_pos) = viewport.hover_pos()
        {
            let ndc = glam::Vec2::new(
                2.0 * (screen_pos.x - rect.left()) / rect.width() - 1.0,
                1.0 - 2.0 * (screen_pos.y - rect.top()) / rect.height(),
            );
            let (origin, dir) = self.camera.view_ray(ndc, rect.aspect_ratio());
            if let Some(plane_pos) = ray_plane_uv(origin, dir, self.sketch.plane) {
                self.click(plane_pos, ctrl_down);
            }
        }

        // The overlay re-renders whenever the sketch changes OR the cursor
        // moves in a tool chain (rubber band) — cheap, so rebuild per frame
        // while a tool is active.
        if self.overlay_upload_needed() {
            let geo = self.sketch_segments(cursor_plane);
            self.viewport.set_sketch(geo.normal, geo.highlighted);
            self.viewport
                .set_dimension_overlay(geo.dimensions, geo.dimensions_highlighted);
            self.sketch_dirty = false;
        }

        // One-time upload of the constant origin-plane geometry; the View
        // menu's Show planes toggle only gates drawing.
        if !self.planes_uploaded {
            let (fills, edges) = plane_geometry();
            self.viewport.set_planes(fills, edges);
            self.planes_uploaded = true;
        }

        // The 3D viewport is the only part that needs the GPU.
        let Some(render_state) = frame.wgpu_render_state() else {
            return; // no GPU: grid/solid unavailable, but the UI above still worked
        };
        self.viewport.init(render_state);
        // No startup demo solid: a new part starts empty — sketch first,
        // extrude later (the extrude pipeline will populate the scene).

        // Planes draw in both modes; the solid only in orbit mode.
        self.viewport.paint(
            ui,
            render_state,
            rect,
            &self.camera,
            self.mode == Mode::Orbit,
            self.show_planes,
        );

        // Dimension value labels, drawn over the viewport after the 3D
        // callback so they sit on top. Violet matches fs_dimension.
        const DIMENSION_COLOR: egui::Color32 = theme::MAUVE;
        for (text, world) in self.dimension_labels() {
            if let Some(pos) = self.project_to_screen(rect, world) {
                ui.painter().text(
                    pos,
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(12.0),
                    DIMENSION_COLOR,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn save_then_open_roundtrips_through_app_state() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        app.re_solve();
        app.part_name = "bracket".to_string();
        let path = std::env::temp_dir().join(format!("cadrs-app-{}.cadrs", std::process::id()));
        app.save_to_path(path.clone());
        assert_eq!(app.file_path, Some(path.clone()));
        assert!(!app.part_dirty);

        app.new_part();
        assert_eq!(app.sketch.points.len(), 0);
        assert_eq!(app.file_path, None);

        app.open_from_path(path.clone());
        assert_eq!(app.sketch.points.len(), 2, "loaded part restores the sketch");
        assert_eq!(app.part_name, "bracket");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn typing_into_dimension_name_box_binds_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                let a = app.sketch.add_point(0.0, 0.0);
                let b = app.sketch.add_point(50.0, 0.0);
                let _ = app.sketch.add_line(a, b);
                app.sketch
                    .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
                    .unwrap();
                app.re_solve();
                app
            });
        harness.run();
        // The name box is the panel's only TextInput (no variables yet).
        use egui_kittest::kittest::NodeT;
        let box_center = {
            let node = harness.root().get_by_role(accesskit::Role::TextInput);
            let rect = node
                .accesskit_node()
                .bounding_box()
                .expect("name box bounds");
            egui::Pos2::new(
                ((rect.x0 + rect.x1) / 2.0) as f32,
                ((rect.y0 + rect.y1) / 2.0) as f32,
            )
        };
        // Click into the box, type a name, press Enter.
        harness.hover_at(box_center);
        harness.drag_at(box_center);
        harness.step();
        harness.drop_at(box_center);
        harness.step();
        harness.run();
        for ch in "width".chars() {
            harness.event(egui::Event::Text(ch.to_string()));
            harness.run();
        }
        harness.key_press(egui::Key::Enter);
        harness.run();

        let app = harness.state_mut();
        assert!(
            app.variables.iter().any(|v| v.name == "width"),
            "typed name created the variable (got {:?})",
            app.variables
        );
        assert_eq!(app.sketch.dimension_var(0), Some("width"));
    }

    #[test]
    fn variables_table_renders() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            // Render-presence test: the row widgets are unnamed (a TextEdit
            // and a DragValue), which trips the a11y-name check.
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                app.variables.push(model::Variable {
                    name: "width".to_string(),
                    value: 50.0,
                    unitless: false,
                    unit: None,
                });
                app
            });
        harness.run();
        harness.get_by_label("Variables");
        harness.get_by_label("0 dim");
    }

    #[test]
    fn variable_row_unit_dropdown_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                app.add_variable();
                app
            });
        harness.run();
        // The row's combo is a Role::ComboBox node whose value is the
        // current choice ("def") — unique regardless of the part-level
        // buttons.
        use egui_kittest::kittest::By;
        harness.get(By::new().value("def")).click();
        harness.run();
        // The popup items render in a later layer than the part-level
        // "in" button — the row's item is the last match.
        harness.get_all_by_label("in").last().unwrap().click();
        harness.run();
        {
            let app = harness.state();
            assert_eq!(app.variables[0].unit, Some(model::Unit::In), "row pinned to in");
            assert!(app.part_dirty, "row unit change marks the part dirty");
        }
        // Reopen the combo — its value filter keeps it distinct from the
        // part's plain "in" button.
        harness.get(By::new().value("in")).click();
        harness.run();
        harness.get_by_label("ul").click();
        harness.run();
        let app = harness.state();
        assert!(app.variables[0].unitless, "row switched to a count");
    }

    #[test]
    fn unit_dropdown_sets_the_part_unit_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                app
            });
        harness.run();
        harness.get_by_label("in").click();
        harness.run();
        let app = harness.state();
        assert_eq!(app.unit, model::Unit::In, "dropdown set the part unit");
        assert!(app.part_dirty, "unit change marks the part dirty");
    }

    #[test]
    fn add_variable_button_renders_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                app
            });
        harness.run();
        harness.get_by_label("+").click();
        harness.run();
        let app = harness.state();
        assert_eq!(
            app.variables
                .iter()
                .filter(|v| v.name == "var1" && v.value == 1.0)
                .count(),
            1,
            "the + button created the standalone variable"
        );
    }

    #[test]
    fn edits_mark_part_dirty() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        assert!(!app.part_dirty);
        app.re_solve();
        assert!(app.part_dirty);
    }

    #[test]
    fn apply_variable_propagates_to_all_bound_dimensions() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        // Applying a variable that doesn't exist yet creates it at the value.
        assert_eq!(app.apply_variable("width", 40.0), 1);
        assert_eq!(app.sketch.dimension_var(idx), Some("width"));
        let model::SketchConstraint::Distance { value, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        assert_eq!(*value, 40.0);
        assert_eq!(app.variables.len(), 1);
        assert_eq!(app.variables[0].name, "width");
        assert_eq!(app.variables[0].value, 40.0);
        // Second bound dimension: one call touches every bound dimension.
        let c = app.sketch.add_point(80.0, 0.0);
        let d = app.sketch.add_point(120.0, 0.0);
        let _ = app.sketch.add_line(c, d);
        let idx2 = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a: c, b: d, value: 40.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx2, Some("width".to_string())).unwrap();
        assert_eq!(app.apply_variable("width", 25.0), 2);
        let model::SketchConstraint::Distance { value: v1, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        let model::SketchConstraint::Distance { value: v2, .. } = &app.sketch.constraints[1] else {
            unreachable!()
        };
        assert_eq!((*v1, *v2), (25.0, 25.0), "both bound dimensions follow");
        assert!(matches!(app.sketch.solve(), model::SolveStatus::SolvedOk { .. }));
    }
    #[test]
    fn rename_variable_rewrites_bindings() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 50.0,
            unitless: false,
            unit: None,
        });
        app.variables.push(model::Variable {
            name: "height".to_string(),
            value: 10.0,
            unitless: false,
            unit: None,
        });

        assert!(app.rename_variable("width", "plate_w").is_ok());
        assert_eq!(app.sketch.dimension_var(idx), Some("plate_w"), "no stale tag");
        assert_eq!(app.variables[0].name, "plate_w");
        assert_eq!(app.variables[0].value, 50.0, "rename keeps the value");

        // Taken and blank names are refused whole.
        assert!(app.rename_variable("height", "plate_w").is_err(), "name taken");
        assert!(app.rename_variable("height", "   ").is_err(), "blank name");
        assert_eq!(app.variables[1].name, "height", "refused rename changes nothing");
        assert_eq!(app.sketch.dimension_var(idx), Some("plate_w"));
    }

    #[test]
    fn deleting_variable_unbinds_keeping_values() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 50.0,
            unitless: false,
            unit: None,
        });

        assert_eq!(app.delete_variable("width"), 1);
        assert!(app.variables.is_empty(), "row gone from the table");
        assert_eq!(app.sketch.dimension_var(idx), None, "unbinds the dimension");
        let model::SketchConstraint::Distance { value, .. } = app.sketch.constraints[0] else {
            unreachable!()
        };
        assert_eq!(value, 50.0, "last value stays as a plain fixed dimension");
    }

    #[test]
    fn variables_roundtrip_through_part_file() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 40.0,
            unitless: false,
            unit: None,
        });
        app.part_name = "bracket".to_string();
        let path = std::env::temp_dir().join(format!("cadrs-vars-{}.cadrs", std::process::id()));
        app.save_to_path(path.clone());

        let mut fresh = ViewApp::default();
        fresh.open_from_path(path.clone());
        assert_eq!(
            fresh.variables,
            vec![model::Variable {
                name: "width".to_string(),
                value: 40.0,
                unitless: false,
                unit: None,
            }],
            "variable table survives the file"
        );
        assert_eq!(
            fresh.sketch.dimension_var(idx),
            Some("width"),
            "binding tag survives the file"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn blank_part_wipes_variables_clear_keeps_them() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 50.0,
            unitless: false,
            unit: None,
        });
        // Sketch-level Clear keeps the part's variable table.
        app.sketch = model::Sketch::new();
        assert!(!app.variables.is_empty(), "Clear keeps variables");
        // Blank part wipes it.
        app.new_part();
        assert!(app.variables.is_empty(), "Blank part wipes variables");
    }

    #[test]
    fn suffix_numbers_convert_to_mm() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .expect("add distance");
        assert!(app.bind_by_name(idx, "2cm").is_ok());
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 20.0, .. })), "2cm -> 20 mm");
        assert!(app.bind_by_name(idx, "1in").is_ok());
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 25.4, .. })), "1in -> 25.4 mm");
        assert!(app.bind_by_name(idx, "50mm").is_ok());
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 50.0, .. })), "50mm -> 50 mm");
    }

    #[test]
    fn bare_number_means_the_part_unit() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .expect("add distance");
        app.set_unit(model::Unit::In);
        assert!(app.bind_by_name(idx, "2").is_ok());
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 50.8, .. })), "2 in -> 50.8 mm");
    }

    #[test]
    fn unitless_on_a_dimension_is_refused() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .expect("add distance");
        assert!(app.bind_by_name(idx, "4ul").is_err());
        assert!(
            matches!(app.status_hint, Some((StatusSeverity::Warning, ref m)) if m.contains("unitless")),
            "refusal names the reason"
        );
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 30.0, .. })), "value unchanged");
        assert!(app.variables.is_empty(), "no variable created");
    }

    #[test]
    fn suffix_number_does_not_create_variable() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .expect("add distance");
        assert!(app.bind_by_name(idx, "2cm").is_ok());
        assert!(app.variables.is_empty(), "a suffix number is a value, not a name");
    }

    #[test]
    fn unitless_variable_pushes_count_into_dimension() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .expect("add distance");
        app.variables.push(model::Variable {
            name: "count".to_string(),
            value: 4.0,
            unitless: true,
            unit: None,
        });
        let _ = app.sketch.bind_dimension(idx, Some("count".to_string()));
        app.apply_variable("count", 6.0);
        assert!(matches!(app.sketch.constraints.get(idx as usize),
            Some(model::SketchConstraint::Distance { value: 6.0, .. })), "count pushed as mm");
    }

    #[test]
    fn dimension_cell_edits_in_the_part_unit() {
        use model::VarUnit;
        assert_eq!(cell_text(50.0, VarUnit::Length(model::Unit::Mm), model::Unit::Mm), "50.0");
        assert_eq!(cell_text(50.8, VarUnit::Length(model::Unit::In), model::Unit::Mm), "2.0");
        // Parser: mm stored, doc unit entered.
        assert_eq!(
            parse_cell("2", VarUnit::Length(model::Unit::Mm), false, model::Unit::Mm),
            Some((2.0, false))
        );
        assert_eq!(
            parse_cell("2", VarUnit::Length(model::Unit::In), false, model::Unit::Mm),
            Some((50.8, false))
        );
        assert_eq!(
            parse_cell("1in", VarUnit::Length(model::Unit::Mm), false, model::Unit::Mm),
            Some((25.4, false))
        );
        // A dimension cell never takes a count.
        assert_eq!(
            parse_cell("4ul", VarUnit::Length(model::Unit::Mm), false, model::Unit::Mm),
            None
        );
        assert_eq!(
            parse_cell("junk", VarUnit::Length(model::Unit::Mm), false, model::Unit::Mm),
            None
        );
    }

    #[test]
    fn variable_cell_accepts_ul() {
        use model::VarUnit;
        assert_eq!(
            parse_cell("4 ul", VarUnit::Default, true, model::Unit::Mm),
            Some((4.0, true))
        );
        assert_eq!(
            parse_cell("4ul", VarUnit::Default, true, model::Unit::In),
            Some((4.0, true))
        );
        assert_eq!(
            parse_cell("1in", VarUnit::Default, true, model::Unit::Mm),
            Some((25.4, false))
        );
        // A count row displays its bare count as an integer (you can
        // tell it's a UL, not a length).
        assert_eq!(cell_text(4.0, VarUnit::Count, model::Unit::In), "4");
        assert_eq!(cell_text(50.8, VarUnit::Default, model::Unit::In), "2.0");
    }

    #[test]
    fn bare_number_on_a_unitless_row_stays_unitless() {
        use model::VarUnit;
        // The cell shows a bare count; retyping "5" must not silently
        // turn the count into a 5 mm length.
        assert_eq!(parse_cell("5", VarUnit::Count, true, model::Unit::Mm), Some((5.0, true)));
        assert_eq!(parse_cell(" 6 ", VarUnit::Count, true, model::Unit::In), Some((6.0, true)));
        // An explicit length suffix overrides on purpose.
        assert_eq!(parse_cell("1in", VarUnit::Count, true, model::Unit::Mm), Some((25.4, false)));
        // A length row is unaffected.
        assert_eq!(
            parse_cell("5", VarUnit::Default, true, model::Unit::Mm),
            Some((5.0, false))
        );
    }

    #[test]
    fn pinned_variable_display_ignores_part_unit() {
        use model::VarUnit;
        // A row pinned to inches shows inches on an mm part, and the
        // part's unit does not touch it.
        assert_eq!(cell_text(50.8, VarUnit::Length(model::Unit::In), model::Unit::Mm), "2.0");
        assert_eq!(cell_text(50.8, VarUnit::Length(model::Unit::In), model::Unit::In), "2.0");
    }

    #[test]
    fn pinned_variable_entry_uses_row_unit() {
        use model::VarUnit;
        // "2" on an in-pinned row stores 50.8 mm even on an mm part.
        assert_eq!(
            parse_cell("2", VarUnit::Length(model::Unit::In), true, model::Unit::Mm),
            Some((50.8, false))
        );
        // Bare on an mm-pinned row scales by the row's unit, not the part's.
        assert_eq!(
            parse_cell("2", VarUnit::Length(model::Unit::Mm), true, model::Unit::In),
            Some((2.0, false))
        );
    }

    #[test]
    fn set_variable_unit_does_not_touch_values() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.variables.push(model::Variable {
            name: "w".to_string(),
            value: 50.0,
            unitless: false,
            unit: None,
        });
        app.set_variable_unit("w", Some(model::Unit::Mm), false);
        app.set_variable_unit("w", None, true);
        assert_eq!(app.variables[0].value, 50.0, "stored value untouched");
        assert!(app.variables[0].unitless, "ul state set");
        assert!(app.part_dirty);
        // No-op commit: not dirty.
        app.part_dirty = false;
        app.set_variable_unit("w", None, true);
        assert!(!app.part_dirty, "same choice commits nothing");
    }

    #[test]
    fn add_variable_creates_standalone_row() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let name = app.add_variable();
        assert_eq!(name, "var1", "first free name");
        assert_eq!(app.variables.len(), 1, "row created");
        assert_eq!(app.variables[0].value, 1.0, "default 1.0 (dims clamp at 0.01)");
        assert!(app.part_dirty, "creation marks the part dirty");
    }

    #[test]
    fn set_unit_does_not_touch_stored_values() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .expect("add distance");
        app.set_unit(model::Unit::In);
        assert_eq!(app.unit, model::Unit::In);
        assert!(app.part_dirty);
        assert!(
            matches!(app.sketch.constraints.get(idx as usize),
                Some(model::SketchConstraint::Distance { value: 50.0, .. })),
            "the stored mm value is untouched"
        );
    }

    #[test]
    fn labels_show_the_part_unit() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(50.0, 50.0);
        let circle = app.sketch.add_circle(c, 5.0);
        let d = app.sketch.add_point(0.0, 50.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter { circle, value: 10.0, var: None, angle: 0.0 });
        let labels = |app: &ViewApp| -> Vec<String> {
            app.dimension_labels().into_iter().map(|(t, _)| t).collect()
        };
        assert!(labels(&app).iter().any(|t| t == "⌀10.0 mm"), "{:?}", labels(&app));
        app.set_unit(model::Unit::In);
        assert!(labels(&app).iter().any(|t| t == "⌀0.4 in"), "{:?}", labels(&app));
    }

    #[test]
    fn unit_plumbs_through_part_files() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.set_unit(model::Unit::In);
        let path = std::env::temp_dir().join(format!("cadrs-unit-plumb-{}.cadrs", std::process::id()));
        app.save_to_path(path.clone());
        let fresh = ViewApp::default();
        let mut fresh = fresh;
        fresh.open_from_path(path.clone());
        assert_eq!(fresh.unit, model::Unit::In, "unit rides in the part file");
        fresh.set_unit(model::Unit::In);
        fresh.new_part();
        assert_eq!(fresh.unit, model::Unit::Mm, "new part resets to mm");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn add_variable_skips_taken_names() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.variables.push(model::Variable { name: "var1".to_string(), value: 10.0, unitless: false, unit: None });
        assert_eq!(app.add_variable(), "var2", "var1 taken -> var2");
        // Two adds in one frame both land with distinct names.
        let n2 = app.add_variable();
        assert_eq!(n2, "var3");
        // Delete frees the name again — no var2/var3 gap left behind.
        assert_eq!(app.delete_variable("var3"), 0);
        assert_eq!(app.delete_variable("var2"), 0);
        assert_eq!(app.add_variable(), "var2", "first free n, reused after delete");
    }

    #[test]
    fn typing_name_creates_and_binds() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        // Typing a new name creates the variable at the dimension's current value.
        assert!(app.bind_by_name(idx, "width").is_ok());
        assert_eq!(app.sketch.dimension_var(idx), Some("width"));
        assert_eq!(app.variables.len(), 1);
        assert_eq!(app.variables[0].name, "width");
        assert_eq!(app.variables[0].value, 30.0, "created at the dim's value");
    }

    #[test]
    fn typing_existing_name_binds_and_applies_its_value() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 10.0, var: None, offset: 0.0 })
            .unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 40.0,
            unitless: false,
            unit: None,
        });
        // Binding to an existing variable adopts its value.
        assert!(app.bind_by_name(idx, "width").is_ok());
        assert_eq!(app.sketch.dimension_var(idx), Some("width"));
        let model::SketchConstraint::Distance { value, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        assert_eq!(*value, 40.0, "dimension follows the variable's value");
        assert_eq!(app.variables.len(), 1, "no duplicate row");
    }

    #[test]
    fn clearing_bound_name_unbinds() {
        // The spec's Goals: clearing a bound dimension's name field unbinds.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 30.0,
            unitless: false,
            unit: None,
        });
        assert!(app.bind_by_name(idx, "").is_ok(), "clearing unbinds");
        assert_eq!(app.sketch.dimension_var(idx), None);
        let model::SketchConstraint::Distance { value, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        assert_eq!(*value, 30.0, "value keeps its last number");
        assert_eq!(app.variables.len(), 1, "unused variables are kept, not GC'd");
    }

    #[test]
    fn rebinding_same_name_is_a_no_op() {
        // Clicking through a bound name box must not mark the part dirty.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 30.0,
            unitless: false,
            unit: None,
        });
        app.part_dirty = false;
        assert!(app.bind_by_name(idx, "width").is_ok());
        assert!(!app.part_dirty, "same name commits nothing");
        assert!(app.status_hint.is_none());
    }

    #[test]
    fn typing_infinite_number_never_reaches_the_solver() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        // "inf" parses as a number but is not finite — it must not become
        // a dimension value; it takes the name path instead.
        assert!(app.bind_by_name(idx, "inf").is_ok());
        let model::SketchConstraint::Distance { value, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        assert!(value.is_finite(), "no infinite value reaches the solver");
        assert_eq!(app.sketch.dimension_var(idx), Some("inf"));
    }

    #[test]
    fn refused_rename_sets_a_status_hint() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 50.0,
            unitless: false,
            unit: None,
        });
        app.variables.push(model::Variable {
            name: "height".to_string(),
            value: 10.0,
            unitless: false,
            unit: None,
        });
        assert!(app.rename_variable("height", "width").is_err());
        assert!(
            app.status_hint.is_some(),
            "a refused rename tells the user why"
        );
    }

    #[test]
    fn typing_number_unbinds_and_sets() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(idx, Some("width".to_string())).unwrap();
        assert!(app.bind_by_name(idx, "55").is_ok());
        assert_eq!(app.sketch.dimension_var(idx), None, "a number unbinds");
        let model::SketchConstraint::Distance { value, .. } = &app.sketch.constraints[0] else {
            unreachable!()
        };
        assert_eq!(*value, 55.0);
    }

    #[test]
    fn typing_blank_refused() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        assert!(app.bind_by_name(idx, "   ").is_err());
        assert_eq!(app.sketch.dimension_var(idx), None, "tag unchanged");
        assert!(app.variables.is_empty(), "table unchanged");
        assert!(
            app.status_hint.is_some(),
            "status hint explains the refusal"
        );
    }

    #[test]
    fn editing_bound_dimension_updates_variable_and_siblings() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let c = app.sketch.add_point(80.0, 0.0);
        let d = app.sketch.add_point(130.0, 0.0);
        let _ = app.sketch.add_line(c, d);
        let i1 = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 40.0, var: None, offset: 0.0 })
            .unwrap();
        let i2 = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a: c, b: d, value: 40.0, var: None, offset: 0.0 })
            .unwrap();
        app.sketch.bind_dimension(i1, Some("width".to_string())).unwrap();
        app.sketch.bind_dimension(i2, Some("width".to_string())).unwrap();
        app.variables.push(model::Variable {
            name: "width".to_string(),
            value: 40.0,
            unitless: false,
            unit: None,
        });

        // One user action: edit one bound dimension's number.
        app.apply_variable("width", 25.0);
        assert_eq!(app.variables[0].value, 25.0, "variable follows");
        let model::SketchConstraint::Distance { value: v2, .. } = &app.sketch.constraints[1] else {
            unreachable!()
        };
        assert_eq!(*v2, 25.0, "sibling bound dimension follows");
        assert!(matches!(app.sketch.solve(), model::SolveStatus::SolvedOk { .. }));
    }

    #[test]
    fn dragging_a_point_marks_part_dirty() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        app.re_solve();
        app.part_dirty = false;
        // Mirror a real press: the grab position is what pointer_move
        // measures movement against.
        app.dragging = Some(a);
        app.drag_start_pos = Some((10.0, 10.0));
        app.pointer_move((15.0, 10.0));
        assert!(app.part_dirty, "a drag that moves solved geometry is an unsaved change");
    }

    // Real File menu through the headless harness: the four part actions
    // exist in the popup (no dialogs opened — nothing is clicked but the
    // menu). E2E=1 (GPU).
    #[test]
    fn file_menu_offers_part_actions_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("File").click();
        harness.run();
        for label in ["New", "Open…", "Save", "Save As…"] {
            let _ = harness.get_by_label(label);
        }
    }

    #[test]
    fn origin_marker_present_on_empty_sketch() {
        let app = ViewApp::default();
        let g = app.sketch_segments(None);
        // Diamond vertices sit at the marker radius (3.5) from the world
        // origin — inside the 6.0 match radius; no drawn point exists to
        // confuse the match.
        let near_origin = |p: &[f32; 3]| {
            (p[0].powi(2) + p[1].powi(2) + p[2].powi(2)).sqrt() < 6.0
        };
        assert!(g.normal.iter().any(near_origin), "origin marker renders at world center with no points");
    }

    #[test]
    fn selected_origin_highlights() {
        let mut app = ViewApp::default();
        let origin = app.sketch.origin_point();
        app.selected.push(Selection::Point(origin));
        let g = app.sketch_segments(None);
        let near_origin = |p: &[f32; 3]| {
            (p[0].powi(2) + p[1].powi(2) + p[2].powi(2)).sqrt() < 6.0
        };
        assert!(g.highlighted.iter().any(near_origin), "selected origin marker in highlighted channel");
        assert!(!g.normal.iter().any(near_origin), "not also in the normal channel");
    }

    #[test]
    fn sketch_dirty_on_startup_uploads_origin_overlay() {
        // The overlay upload is gated on sketch_dirty; if it starts false a
        // fresh launch draws nothing until the first user action — the
        // origin marker must be there from the first frame.
        assert!(ViewApp::default().sketch_dirty, "first-frame overlay upload");
    }

    #[test]
    fn hover_hits_origin() {
        let app = ViewApp::default();
        let origin = app.sketch.origin_point();
        assert_eq!(app.hover_target((0.5, 0.5)), Some(Selection::Point(origin)));
    }

    #[test]
    fn press_near_origin_never_starts_dragging_it() {
        let mut app = ViewApp::default();
        app.pointer_press((0.5, 0.5));
        assert!(app.dragging.is_none(), "the origin is fixed; dragging it must not move the world origin");
    }

    #[test]
    fn snap_draw_to_origin() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let p = app.add_point_snapped((1.0, 1.0), &[]);
        assert!(
            app.sketch.constraints.iter().any(|c| matches!(
                c, model::SketchConstraint::Coincident { a, b }
                if (*a == p && *b == app.sketch.origin_point()) || (*b == p && *a == app.sketch.origin_point())
            )),
            "drawing within snap distance of the origin pins to it"
        );
    }

    #[test]
    fn box_select_includes_origin() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.sketch.add_point(50.0, 50.0);
        app.box_select((-5.0, -5.0), (5.0, 5.0));
        assert!(app.selected.contains(&Selection::Point(app.sketch.origin_point())));
    }

    #[test]
    fn deleting_selected_origin_leaves_sketch_solvable() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        let _ = app.sketch.add_line(app.sketch.origin_point(), a);
        app.selected = vec![Selection::Point(a)];
        app.delete_selected();
        app.re_solve();
        assert!(!matches!(app.last_status, Some(model::SolveStatus::Inconsistent)), "sketch still solves");
        assert_eq!(app.sketch.points.len(), 0, "the drawn point went with its line");
    }

    fn entity_line_id(e: &model::SketchEntity) -> u32 {
        match e {
            model::SketchEntity::Line { id, .. } => *id,
            _ => unreachable!("line_id on non-line"),
        }
    }

    #[test]
    fn show_planes_defaults_on() {
        let app = ViewApp::default();
        assert!(app.show_planes);
    }

    // Real menu interaction through the headless eframe harness: the View
    // menu's Show planes checkbox flips the flag both ways, and sketch
    // drawing keeps working after toggling. Menu items exist in the
    // accesskit tree only while the menu is open. E2E=1 (GPU).
    #[test]
    fn view_menu_toggles_show_planes_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        assert!(harness.state().show_planes, "starts on");

        harness.get_by_label("View").click();
        harness.run();
        harness.get_by_label("Show planes").click();
        harness.run();
        assert!(!harness.state().show_planes, "toggled off");

        harness.get_by_label("View").click();
        harness.run();
        harness.get_by_label("Show planes").click();
        harness.run();
        assert!(harness.state().show_planes, "toggled back on");

        // Toggling must not disturb sketch editing: a line still gets drawn.
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        harness.run();
        assert_eq!(
            harness.state().sketch.entities.len(),
            1,
            "line still drawable after toggling planes"
        );
    }

    #[test]
    fn menu_bar_has_edit_and_sketch_menus() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        assert_eq!(edit_menu_items(), vec!["Delete selected"]);
        assert_eq!(
            sketch_menu_items(),
            vec![
                "Line",
                "Circle",
                "Rectangle",
                "Polygon",
                "Arc",
                "Dimension",
                "Clear sketch"
            ]
        );
    }

    #[test]
    fn properties_panel_heading_is_dimensions() {
        // The panel's title text, rendered as a fixed right panel (not a window).
        assert_eq!(properties_panel_title(), "Dimensions");
    }

    #[test]
    fn feature_tree_shows_part_feature_sketch() {
        assert_eq!(feature_tree_rows(), vec!["Part", "Feature 1", "Sketch 1"]);
    }

    #[test]
    fn properties_panel_visible_in_orbit_mode_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.run();
        // The right properties panel exists in 3D (orbit) mode too.
        harness.get_by_label("Dimensions");
    }

    #[test]
    fn panel_resize_drag_does_not_rotate_model_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.run();
        let yaw0 = harness.state().camera.yaw;
        // Drag on the Feature Tree panel's right edge (resize handle),
        // well outside the viewport.
        // Drag the panel's resize handle at its right edge (~119px), not
        // the viewport: press INSIDE the panel and drag out over it.
        harness.drag_at(egui::Pos2::new(60.0, 400.0));
        harness.run_steps(2);
        harness.hover_at(egui::Pos2::new(90.0, 400.0));
        harness.run_steps(2);
        harness.drop_at(egui::Pos2::new(90.0, 400.0));
        harness.run();
        let yaw1 = harness.state().camera.yaw;
        assert!(
            (yaw0 - yaw1).abs() < 1e-4,
            "panel resize rotated the model: {yaw0} -> {yaw1}"
        );
    }

    #[test]
    fn drag_draws_rectangle_e2e() {
        // The real event pipeline: arm Rect via the toolbar, then drag
        // (press → move → release). Pins the dispatch gate — the unit
        // tests call pointer_press directly and can bypass it.
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Rect").click();
        harness.run();
        let press = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2, down: bool| {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Default::default(),
            });
            harness.step();
        };
        press(&mut harness, egui::Pos2::new(200.0, 150.0), true);
        // Pointer motion between press and release.
        harness.event(egui::Event::PointerMoved(egui::Pos2::new(350.0, 260.0)));
        harness.step();
        press(&mut harness, egui::Pos2::new(400.0, 300.0), false);
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.points.len(), 4, "the drag drew the rectangle");
        assert_eq!(app.sketch.entities.len(), 4);
        assert_eq!(app.tool, Tool::None, "one-shot disarm");
    }

    #[test]
    fn rectangle_two_clicks_e2e() {
        // Click-click through the real pipeline must keep working once
        // tool-armed presses are dispatched (the second click must not
        // be swallowed by the release suppression).
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Rect").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.points.len(), 4, "click-click still completes");
        assert_eq!(app.sketch.entities.len(), 4);
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn rectangle_tool_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Rect").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        click(&mut harness, egui::Pos2::new(500.0, 400.0));
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.entities.len(), 4, "two corner clicks → 4 edges");
        assert_eq!(app.tool, Tool::None, "tool disarmed after rectangle");
    }

    #[test]
    fn polygon_tool_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Poly").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        click(&mut harness, egui::Pos2::new(500.0, 200.0));
        click(&mut harness, egui::Pos2::new(400.0, 380.0));
        // Closing click back on the first vertex.
        click(&mut harness, egui::Pos2::new(300.0, 200.0));
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.entities.len(), 3, "triangle: 3 edges");
        assert_eq!(app.sketch.points.len(), 3);
        assert_eq!(app.tool, Tool::None, "disarmed on close");
    }

    #[test]
    fn arc_tool_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Arc").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        click(&mut harness, egui::Pos2::new(480.0, 300.0)); // start
        click(&mut harness, egui::Pos2::new(320.0, 300.0)); // end
        click(&mut harness, egui::Pos2::new(400.0, 220.0)); // on arc
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.entities.len(), 1, "one arc placed");
        assert!(matches!(
            app.sketch.entities[0],
            model::SketchEntity::Arc { .. }
        ));
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn status_label_visible_in_orbit_mode_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        harness.run();
        // Back to orbit mode: the solve status stays visible ("always").
        harness.get_by_label("3D mode").click();
        harness.run();
        assert!(matches!(harness.state().mode, Mode::Orbit));
        let status = harness.get_by_label_contains("dof");
        use egui_kittest::kittest::NodeT as _;
        assert!(
            status.accesskit_node().bounding_box().is_some(),
            "solve status not visible in orbit mode"
        );
    }

    #[test]
    fn top_bar_is_one_row_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.run();
        // Menus and the mode toggle share a single top row.
        let y_of = |label: &str| {
            use egui_kittest::kittest::NodeT as _;
            let r = harness
                .get_by_label(label)
                .accesskit_node()
                .bounding_box()
                .unwrap_or_else(|| panic!("no bounding box for {label}"));
            r.y0 + r.height() / 2.0
        };
        let (fy, sy, my) = (y_of("File"), y_of("Sketch"), y_of("Sketch mode"));
        assert!(
            (fy - my).abs() < 2.0,
            "mode toggle not on the menu row: {fy} vs {my}"
        );
        assert!(
            (fy - sy).abs() < 2.0,
            "Sketch menu not on one row: {fy} vs {sy}"
        );
    }

    #[test]
    fn menu_bar_is_horizontal_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.run();
        // File, Edit and Sketch must share one row (a horizontal menu bar).
        let y_of = |label: &str| {
            use egui_kittest::kittest::NodeT as _;
            let r = harness
                .get_by_label(label)
                .accesskit_node()
                .bounding_box()
                .unwrap_or_else(|| panic!("no bounding box for {label}"));
            r.y0 + r.height() / 2.0
        };
        let (fy, ey, sy) = (y_of("File"), y_of("Edit"), y_of("Sketch"));
        assert!(
            (fy - ey).abs() < 2.0,
            "File/Edit not on one row: {fy} vs {ey}"
        );
        assert!(
            (fy - sy).abs() < 2.0,
            "File/Sketch not on one row: {fy} vs {sy}"
        );
    }
    #[test]
    fn shell_panels_render_and_tree_click_enters_sketch_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.run();
        // Tree rows are reachable.
        harness.get_by_label("Sketch 1").click();
        harness.run();
        assert!(matches!(harness.state().mode, Mode::Sketch));
        // Toolbar is context-aware: Line tool exists now.
        harness.get_by_label("Line").click();
        harness.run();
        assert_eq!(harness.state().tool, Tool::Line);
    }

    #[test]
    fn toolbar_is_context_aware() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        // Sketch mode: tool buttons offered.
        assert_eq!(
            toolbar_tools(app.mode),
            vec!["Line", "Circle", "Rect", "Poly", "Arc", "Dimension", "Clear"]
        );
        // Orbit (3D) mode: no sketch tools.
        app.mode = Mode::Orbit;
        assert!(toolbar_tools(app.mode).is_empty());
    }

    #[test]
    fn drag_draws_rectangle() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        app.pointer_press((10.0, 10.0));
        app.pointer_move((30.0, 20.0));
        app.pointer_move((60.0, 30.0));
        app.pointer_release(Some((60.0, 30.0)));
        assert_eq!(app.sketch.points.len(), 4, "drag drew the rectangle");
        assert_eq!(app.sketch.entities.len(), 4, "4 edges");
        let h = app.sketch.constraints.iter().filter(|c| matches!(c, model::SketchConstraint::Horizontal { .. })).count();
        let v = app.sketch.constraints.iter().filter(|c| matches!(c, model::SketchConstraint::Vertical { .. })).count();
        assert_eq!(h, 2);
        assert_eq!(v, 2);
        assert_eq!(app.tool, Tool::None, "one-shot disarm after drag");
    }

    #[test]
    fn no_move_press_still_clicks() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        // Real event sequence for a plain click: press, release, click.
        app.pointer_press((10.0, 10.0));
        app.pointer_release(Some((10.0, 10.0)));
        app.click((10.0, 10.0), false);
        // The first corner is placed, the tool stays armed for the
        // second corner, no lines.
        assert_eq!(app.sketch.points.len(), 1);
        assert_eq!(app.sketch.entities.len(), 0);
        assert_eq!(app.tool, Tool::Rectangle);
        // And the second click completes it as today.
        app.click((60.0, 30.0), false);
        assert_eq!(app.sketch.points.len(), 4);
        assert_eq!(app.sketch.entities.len(), 4);
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn drag_rectangle_snaps_far_corner() {
        // Seed an existing point at (60,30) via a line drawn elsewhere.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let seed = app.sketch.add_point(60.0, 30.0);
        app.tool = Tool::Rectangle;
        app.pointer_press((10.0, 10.0));
        app.pointer_move((60.0, 30.0));
        app.pointer_release(Some((60.0, 30.0)));
        // Attachment is modeled as a new far corner coincident to the
        // seed (same as the click path): seed + 4 corners.
        assert_eq!(app.sketch.points.len(), 5);
        let far = app
            .sketch
            .constraints
            .iter()
            .find_map(|c| match c {
                model::SketchConstraint::Coincident { a, b }
                    if *a == seed || *b == seed =>
                {
                    Some(if *a == seed { *b } else { *a })
                }
                _ => None,
            })
            .expect("far corner coincident to the seed");
        let lines: Vec<(u32, u32)> = app
            .sketch
            .entities
            .iter()
            .filter_map(|e| match e {
                model::SketchEntity::Line { p1, p2, .. } => Some((*p1, *p2)),
                _ => None,
            })
            .collect();
        assert!(
            lines.iter().any(|(p1, p2)| (*p1 == far || *p2 == far)),
            "an edge meets the snapped far corner"
        );
    }

    #[test]
    fn line_click_at_existing_corner_attaches() {
        // Rectangle with a corner at (10,10); Line armed; press on the
        // corner (attach-start), release without moving, then click at
        // (60,10): the line runs FROM the corner (attach modeled as the
        // chain starting on the existing point — no new point there).
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        app.sketch_click((10.0, 10.0));
        app.sketch_click((60.0, 30.0));
        let corner = app.sketch.points.iter().find(|p| {
            let (x, y) = app.sketch.point_pos(p.id);
            (x - 10.0).abs() < 1e-9 && (y - 10.0).abs() < 1e-9
        }).map(|p| p.id).unwrap();
        app.tool = Tool::Line;
        app.pointer_press((10.0, 10.0));
        app.pointer_release(Some((10.0, 10.0)));
        app.click((60.0, 10.0), false);
        let lines: Vec<(u32, u32)> = app
            .sketch
            .entities
            .iter()
            .filter_map(|e| match e {
                model::SketchEntity::Line { p1, p2, .. } => Some((*p1, *p2)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 5, "rectangle's 4 + the new segment");
        assert!(
            lines.iter().any(|(p1, p2)| (*p1 == corner) != (*p2 == corner)),
            "the new segment runs from the rectangle's corner"
        );
        assert_eq!(app.sketch.points.len(), 5, "no duplicate at the corner");
    }

    #[test]
    fn line_drag_draws_segment() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Line;
        app.pointer_press((10.0, 10.0));
        app.pointer_move((60.0, 10.0));
        app.pointer_release(Some((60.0, 10.0)));
        assert_eq!(app.sketch.entities.len(), 1, "one segment drawn");
        assert_eq!(app.sketch.points.len(), 2);
        assert_eq!(app.tool, Tool::None, "Line is one-shot, like the click path");
    }

    #[test]
    fn drag_line_onto_existing_point_shares_it() {
        // Rectangle corner at (10,10); Line armed; drag from (80,80)
        // releasing exactly on the corner: the end attaches to it.
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        app.sketch_click((10.0, 10.0));
        app.sketch_click((60.0, 30.0));
        let corner = app.sketch.points.iter().find(|p| {
            let (x, y) = app.sketch.point_pos(p.id);
            (x - 10.0).abs() < 1e-9 && (y - 10.0).abs() < 1e-9
        }).map(|p| p.id).unwrap();
        app.tool = Tool::Line;
        app.pointer_press((80.0, 80.0));
        app.pointer_move((10.0, 10.0));
        app.pointer_release(Some((10.0, 10.0)));
        assert!(
            app.sketch.constraints.iter().any(|c| matches!(c,
                model::SketchConstraint::Coincident { a, b } if *a == corner || *b == corner)),
            "the dragged endpoint is coincident to the rectangle's corner"
        );
        assert_eq!(app.sketch.entities.len(), 5, "rectangle's 4 + the segment");
    }

    #[test]
    fn rectangle_started_on_existing_corner_shares_it() {
        // Rectangle exists; press ON its corner with Rectangle armed
        // (attach-start), drag to (90,50), release: the new rectangle's
        // first edge runs from the EXISTING corner point.
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        app.sketch_click((10.0, 10.0));
        app.sketch_click((60.0, 30.0));
        let corner = app.sketch.points.iter().find(|p| {
            let (x, y) = app.sketch.point_pos(p.id);
            (x - 10.0).abs() < 1e-9 && (y - 10.0).abs() < 1e-9
        }).map(|p| p.id).unwrap();
        app.tool = Tool::Rectangle;
        app.pointer_press((10.0, 10.0));
        app.pointer_move((90.0, 50.0));
        app.pointer_release(Some((90.0, 50.0)));
        let lines: Vec<(u32, u32)> = app
            .sketch
            .entities
            .iter()
            .filter_map(|e| match e {
                model::SketchEntity::Line { p1, p2, .. } => Some((*p1, *p2)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 8, "two rectangles' edges");
        assert_eq!(
            lines.iter().filter(|(p1, _)| *p1 == corner).count(),
            2,
            "the corner starts an edge in each rectangle"
        );
        assert_eq!(app.tool, Tool::None, "drag-completion disarms");
    }

    #[test]
    fn pick_radius_tracks_zoom() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        // 3 mm off the line's middle: a few pixels when zoomed out,
        // a wide gap when zoomed in. The band must follow the pixels.
        let probe = (25.0, 3.0);
        app.camera.radius = 1000.0;
        assert!(app.hover_target(probe).is_some(), "far zoom: 3 mm is a few pixels");
        app.camera.radius = 20.0;
        assert!(app.hover_target(probe).is_none(), "close zoom: 3 mm looks far away");
    }

    #[test]
    fn hover_grab_radii_agree() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let p = app.sketch.add_point(10.0, 10.0);
        let (_, point_mm) = app.pick_radii_mm((10.0, 10.0));
        let probe = (10.0, 10.0 + point_mm * 0.9);
        assert!(
            matches!(app.hover_target(probe), Some(Selection::Point(id)) if id == p),
            "the point is hovered at the band's edge"
        );
        app.pointer_press(probe);
        assert_eq!(app.dragging, Some(p), "hovered point is grabbed (same radius)");
    }

    #[test]
    fn dense_edges_pick_nearest_and_off_picks_nothing() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a1 = app.sketch.add_point(0.0, 10.0);
        let b1 = app.sketch.add_point(50.0, 10.0);
        let line1 = app.sketch.add_line(a1, b1);
        let a2 = app.sketch.add_point(0.0, 12.0);
        let b2 = app.sketch.add_point(50.0, 12.0);
        let line2 = app.sketch.add_line(a2, b2);
        app.tool = Tool::None;
        // The bands are tighter than the old 8 mm at the default camera.
        let (entity_mm, _) = app.pick_radii_mm((25.0, 11.0));
        assert!(entity_mm < 8.0, "entity band tightened (was 8 mm), got {entity_mm}");
        // Between the two edges: nearest wins at genuinely unequal
        // distances (the mirror probe pins the other direction — an
        // exact tie would only prove iteration order).
        assert_eq!(app.hover_target((25.0, 10.4)), Some(Selection::Line(line1)));
        assert_eq!(app.hover_target((25.0, 11.6)), Some(Selection::Line(line2)));
        // Clear of both by half again the band: nothing picks (inside
        // the old 8 mm radius — the headline case from the screenshot).
        assert_eq!(app.hover_target((25.0, 12.0 + entity_mm * 1.5)), None);
    }

    #[test]
    fn point_beats_edge_outside_its_pixel_band() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        // A point 1.5 entity-bands off the line — inside the OLD 8 mm
        // radius, outside the new entity band (but inside its own,
        // larger point band).
        let (entity_mm, point_mm) = app.pick_radii_mm((25.0, 0.0));
        let lone = app.sketch.add_point(25.0, entity_mm * 1.5);
        assert!(entity_mm * 1.5 < 8.0, "the point sits inside the old radius");
        app.tool = Tool::None;
        // Hovering the edge's midpoint selects the EDGE, not the point.
        assert_eq!(app.hover_target((25.0, 0.0)), Some(Selection::Line(line)));
        // The point itself is still selectable within its own band:
        // a quarter point-band below it (closer to the point than to
        // the line, and the line is outside the entity band there).
        assert!(
            matches!(app.hover_target((25.0, entity_mm * 1.5 - point_mm * 0.25)), Some(Selection::Point(id)) if id == lone)
        );
    }

    #[test]
    fn click_point_real_pipeline_selects() {
        // The REAL event pipeline: press, release, click on a point —
        // no tool armed. Regression: the press used to arm the drag
        // flag, the release never cleared it for point grabs, and the
        // flag blocked the click — points were unselectable in the
        // real app (unit-level app.click tests bypass the dispatch).
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());
        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();
        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        // Draw a segment so there is an endpoint point — clicks inside
        // the viewport (clear of the side panels) and far enough from
        // the origin that the 8 mm drawing snap can't pull the endpoint
        // onto it.
        click(&mut harness, egui::Pos2::new(200.0, 100.0));
        click(&mut harness, egui::Pos2::new(550.0, 500.0));
        harness.run();
        let app = harness.state();
        assert_eq!(app.sketch.points.len(), 2);
        // Select the endpoint with a plain click — real pipeline.
        click(&mut harness, egui::Pos2::new(550.0, 500.0));
        harness.run();
        let app = harness.state();
        assert!(
            app.selected
                .iter()
                .any(|s| matches!(s, Selection::Point(_))),
            "a plain click on a point must select it"
        );
        // Ctrl-click a second point accumulates it (the two-points-and-
        // constrain flow).
        let click_ctrl =
            |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
                harness.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::CTRL,
                });
                harness.step();
                harness.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::CTRL,
                });
                harness.step();
            };
        // Ctrl-click adds the second point to the selection. The app
        // reads the global modifiers state, which only a Modifiers
        // event updates.
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers {
            ctrl: true,
            ..Default::default()
        }));
        harness.step();
        click_ctrl(&mut harness, egui::Pos2::new(200.0, 100.0));
        harness.run();
        let app = harness.state();
        let app = harness.state();
        assert_eq!(
            app.selected.len(),
            2,
            "ctrl-click adds the second point to the selection"
        );
    }

    #[test]
    fn rectangle_tool_two_corners_makes_constrained_rect() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Rectangle;
        // First corner, then the opposite corner.
        app.sketch_click((10.0, 10.0));
        assert_eq!(app.sketch.points.len(), 1, "first click places one corner");
        app.sketch_click((60.0, 30.0));
        // 4 corners, 4 edges, shape held rectangular.
        assert_eq!(app.sketch.points.len(), 4);
        assert_eq!(app.sketch.entities.len(), 4, "rectangle has 4 lines");
        let h = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Horizontal { .. }))
            .count();
        let v = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Vertical { .. }))
            .count();
        assert_eq!(h, 2, "two horizontal edges");
        assert_eq!(v, 2, "two vertical edges");
        // One-shot: tool disarms after completion.
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn polygon_tool_closes_on_first_point_click() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Polygon;
        app.sketch_click((10.0, 10.0)); // vertex 1
        app.sketch_click((60.0, 10.0)); // vertex 2
        app.sketch_click((35.0, 40.0)); // vertex 3
        assert_eq!(app.sketch.entities.len(), 2, "open chain: n-1 edges");
        assert_eq!(app.tool, Tool::Polygon, "stays armed until closed");
        // Click back on the start point (within the 8 mm snap radius).
        app.sketch_click((12.0, 11.0));
        assert_eq!(app.sketch.entities.len(), 3, "closing edge added");
        assert_eq!(app.sketch.points.len(), 3, "closing reuses the start point");
        assert_eq!(app.tool, Tool::None, "disarms on close");
    }

    #[test]
    fn polygon_tool_esc_cancels_and_undoes() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Polygon;
        app.sketch_click((10.0, 10.0));
        app.sketch_click((60.0, 10.0));
        app.cancel_tool();
        assert_eq!(app.sketch.points.len(), 0, "placed vertices removed");
        assert_eq!(app.sketch.entities.len(), 0, "placed edges removed");
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn arc_tool_three_clicks_makes_ccw_arc() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Arc;
        app.sketch_click((40.0, 0.0)); // start (right of center)
        assert_eq!(app.sketch.points.len(), 1);
        app.sketch_click((-40.0, 0.0)); // end (left)
        assert_eq!(app.sketch.points.len(), 2);
        app.sketch_click((0.0, 40.0)); // on-arc: top — CCW from start to end passes here
        assert_eq!(app.sketch.points.len(), 3, "two endpoints + center");
        assert_eq!(app.sketch.entities.len(), 1);
        assert!(matches!(
            app.sketch.entities[0],
            model::SketchEntity::Arc { .. }
        ));
        assert_eq!(app.tool, Tool::None, "disarms on completion");
        assert!(matches!(
            app.sketch.solve(),
            model::SolveStatus::SolvedOk { .. }
        ));
        // Center is the circumcenter: (0,0)-ish for these three points.
        let model::SketchEntity::Arc { id, .. } = app.sketch.entities[0] else {
            unreachable!()
        };
        let (c, a, b) = app.sketch.arc_points(id);
        assert!((c.0).abs() < 1e-6 && (c.1).abs() < 1e-6, "center {c:?}");
        let _ = (a, b);
    }

    #[test]
    fn arc_tool_esc_cancels_and_undoes() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Arc;
        app.sketch_click((10.0, 10.0));
        app.sketch_click((50.0, 10.0));
        app.cancel_tool();
        assert_eq!(app.sketch.points.len(), 0, "placed arc points removed");
        assert_eq!(app.sketch.entities.len(), 0);
        assert_eq!(app.tool, Tool::None);
    }

    #[test]
    fn arc_tool_selects_and_deletes_e2e() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Arc;
        app.sketch_click((40.0, 0.0));
        app.sketch_click((-40.0, 0.0));
        app.sketch_click((0.0, 40.0));
        // Click the top of the arc (10 mm above center on the sweep).
        app.tool = Tool::None;
        app.sketch_click((0.0, 40.0));
        assert_eq!(
            app.selected.len(),
            1,
            "clicked the arc, selected={:?}",
            app.selected
        );
        app.delete_selected();
        assert_eq!(app.sketch.entities.len(), 0, "arc deleted");
        assert_eq!(app.sketch.points.len(), 0, "arc points swept");
    }

    #[test]
    fn coincident_button_for_two_points() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        let b = app.sketch.add_point(30.0, 30.0);
        app.selected = vec![Selection::Point(a), Selection::Point(b)];
        let cs = app.constraints_for_selection();
        assert!(
            cs.iter().any(
                |c| matches!(c, model::SketchConstraint::Coincident { a: x, b: y } if (*x, *y) == (a, b))
            ),
            "two selected points should offer Coincident, got {cs:?}"
        );
        // Applying it merges the positions on solve.
        let _ = app.sketch.add_constraint(cs[0].clone());
        app.re_solve();
        assert_eq!(app.sketch.point_pos(a), app.sketch.point_pos(b));
    }

    #[test]
    fn arc_selection_adds_diameter() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(0.0, 0.0);
        let a = app.sketch.add_point(20.0, 0.0);
        let b = app.sketch.add_point(0.0, 20.0);
        let arc = app.sketch.add_arc(c, a, b);
        app.selected = vec![Selection::Arc(arc)];
        // "Add Dimension" on an arc → Diameter at current size.
        app.add_dimension_to_selection();
        let dia = app
            .sketch
            .constraints
            .iter()
            .find(|c| matches!(c, model::SketchConstraint::Diameter { .. }))
            .expect("diameter added for arc selection");
        let model::SketchConstraint::Diameter { circle, value, .. } = dia.clone() else {
            unreachable!()
        };
        assert_eq!(circle, arc);
        assert!((value - 40.0).abs() < 1e-6, "current diameter, got {value}");
        assert!(matches!(
            app.sketch.solve(),
            model::SolveStatus::SolvedOk { .. }
        ));
    }

    #[test]
    fn selected_point_marker_highlights() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        app.selected = vec![Selection::Point(a)];
        let g = app.sketch_segments(None);
        // The selected point's cross must be in the highlighted channel.
        let near = |p: &[f32; 3]| (p[0] - 10.0).abs() < 4.0 && (p[1] - 10.0).abs() < 4.0;
        assert!(
            g.highlighted.iter().any(near),
            "selected point cross highlighted"
        );
        assert!(
            !g.normal.iter().any(near),
            "selected point cross not in normal channel"
        );
    }

    #[test]
    fn box_select_includes_bare_points() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(20.0, 20.0);
        app.box_select((0.0, 0.0), (40.0, 40.0));
        assert!(
            app.selected.contains(&Selection::Point(a)),
            "bare point should be box-selectable, selected={:?}",
            app.selected
        );
    }

    #[test]
    fn q_toggle_flags_selected_entity() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.selected = vec![Selection::Line(line)];
        app.toggle_construction_selected();
        assert!(app.sketch.is_construction(line));
        assert!(app.part_dirty);
        assert!(app.status_hint.is_some());
    }

    #[test]
    fn q_toggle_twice_returns_to_profile() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.selected = vec![Selection::Line(line)];
        app.toggle_construction_selected();
        app.toggle_construction_selected();
        assert!(!app.sketch.is_construction(line));
    }

    #[test]
    fn q_toggle_ignores_point_selection() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.selected = vec![Selection::Point(a)];
        app.toggle_construction_selected();
        assert!(!app.sketch.is_construction(line));
    }

    #[test]
    fn construction_line_renders_dashed() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        let base = app.sketch_segments(None).normal.len(); // solid: one pair
        app.sketch.toggle_construction(line);
        app.sketch_dirty = true;
        let dashed = app.sketch_segments(None).normal.len();
        assert!(dashed > base, "a dashed 50 mm line emits more than its one pair");
    }

    #[test]
    fn short_construction_line_stays_visible() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(2.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.sketch.toggle_construction(line);
        app.sketch_dirty = true;
        let n = app.sketch_segments(None).normal.len();
        // 2 mm line: shorter than one dash — must render.
        let mut probe = Vec::new();
        let solid = [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0]];
        ViewApp::push_dashed(&mut probe, &solid);
        assert_eq!(probe.len(), 2, "sub-dash run renders solid");
        assert!(n >= 2, "line pair still present");
    }

    #[test]
    fn selected_construction_highlights_solid() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.sketch.toggle_construction(line);
        app.selected = vec![Selection::Line(line)];
        app.sketch_dirty = true;
        let geo = app.sketch_segments(None);
        // Selected construction geometry highlights solid (the orange
        // selection channel carries the one pair, not dashes).
        assert_eq!(geo.highlighted.len(), 2, "solid pair, not dashes");
    }

    #[test]
    fn drawing_snaps_to_line_midpoint() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        let p = app.add_point_snapped((25.0, 1.0), &[]);
        let (x, y) = app.sketch.point_pos(p);
        assert!((x - 25.0).abs() < 1e-9 && y.abs() < 1e-9, "placed at the midpoint");
        assert!(app.sketch.constraints.iter().any(
            |c| matches!(c, model::SketchConstraint::Midpoint { point, line: l } if *point == p && *l == line)
        ));
    }

    #[test]
    fn real_point_beats_midpoint() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        let r = app.sketch.add_point(25.0, 0.0); // a real point ON the midpoint
        let p = app.add_point_snapped((25.0, 0.5), &[]);
        assert!(app.sketch.constraints.iter().any(
            |c| matches!(c, model::SketchConstraint::Coincident { a: x, b: y }
                if (*x == p && *y == r) || (*x == r && *y == p))
        ));
        assert!(
            !app.sketch
                .constraints
                .iter()
                .any(|c| matches!(c, model::SketchConstraint::Midpoint { .. }))
        );
    }

    #[test]
    fn midpoint_snap_visibility() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        assert_eq!(
            app.midpoint_snap_at((25.0, 1.0)),
            Some(line),
            "within 8 mm of the midpoint"
        );
        assert_eq!(app.midpoint_snap_at((25.0, 20.0)), None, "too far");
        // A real point nearer than the midpoint hides the candidate.
        let r = app.sketch.add_point(25.5, 0.0);
        assert_eq!(app.midpoint_snap_at((25.5, 0.5)), None, "real point wins");
        let _ = r;
    }

    #[test]
    fn midpoint_marker_visibility() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        // Marker only while a point-placing tool is armed.
        app.arm_tool(Tool::Line);
        assert!(app.midpoint_marker(Some((25.0, 1.0))).is_some(), "marker while drawing");
        app.arm_tool(Tool::None);
        assert!(
            app.midpoint_marker(Some((25.0, 1.0))).is_none(),
            "no marker in select mode"
        );
    }

    #[test]
    fn dimension_snap_stays_point_only() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        // A dimension click near the midpoint resolves to a real point or
        // nothing — never a phantom midpoint.
        assert_eq!(app.nearby_point((25.0, 1.0), &[]), None);
    }

    #[test]
    fn open_failure_leaves_sketch_and_shows_status() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(1.0, 2.0);
        let before_points = app.sketch.points.len();
        let path = std::env::temp_dir().join(format!("cadrs-openfail-{}.cadrs", std::process::id()));
        std::fs::write(&path, "{\"cadrs_version\": 2}").unwrap();
        app.open_from_path(path.clone());
        let _ = std::fs::remove_file(&path);
        assert_eq!(app.sketch.points.len(), before_points, "sketch untouched");
        assert!(
            app.sketch.points.iter().any(|p| p.id == a),
            "the drawn point survives"
        );
        assert!(
            matches!(
                app.status_hint,
                Some((StatusSeverity::Error, ref msg)) if msg.contains("version")
            ),
            "failure surfaced on the status line"
        );
        assert_eq!(app.file_path, None, "not adopted as the open file");
    }

    #[test]
    fn point_markers_respect_flag() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        app.sketch_dirty = true;
        let with_markers = app.sketch_segments(None).normal.len();
        app.show_points = false;
        app.sketch_dirty = true;
        let without = app.sketch_segments(None).normal.len();
        assert!(without < with_markers, "markers suppressed");
        // The origin marker always stays.
        assert!(without > 0, "origin marker still rendered");
        let _ = a;
    }

    #[test]
    fn hidden_points_still_snap() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        app.show_points = false;
        assert_eq!(
            app.nearby_point((10.0, 10.0), &[]),
            Some(a),
            "snapping ignores rendering"
        );
    }

    #[test]
    fn from_settings_applies_flag() {
        let app = ViewApp::from_settings(Settings { show_points: false });
        assert!(!app.show_points);
        let app = ViewApp::from_settings(Settings::default());
        assert!(app.show_points);
    }

    #[test]
    fn failed_save_keeps_toggle() {
        // Saving to an unwritable path must not revert the flag or panic.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let before = app.show_points;
        app.show_points = !before;
        let unwritable = std::path::PathBuf::from("/proc/nonexistent/settings.json");
        app.save_settings_to(Some(unwritable));
        assert_eq!(app.show_points, !before, "flag stands regardless of save result");
    }

    // Real menu interaction through the headless eframe harness (GPU),
    // mirroring the Show planes test. The save path is redirected to a
    // temp file: the suite must never touch the user's real settings.
    #[test]
    fn view_menu_toggles_show_points_e2e() {
        let save_path =
            std::env::temp_dir().join(format!("cadrs-e2e-set-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&save_path);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(move |_cc| {
                let mut app = ViewApp::default();
                app.settings_save_path = Some(save_path.clone());
                app
            });
        assert!(harness.state().show_points, "starts on");

        harness.get_by_label("View").click();
        harness.run();
        harness.get_by_label("Show points").click();
        harness.run();
        assert!(!harness.state().show_points, "toggled off");
        assert!(
            harness.state().settings_save_path.as_ref().is_some_and(|p| p.exists()),
            "the toggle wrote the redirected settings file"
        );

        harness.get_by_label("View").click();
        harness.run();
        harness.get_by_label("Show points").click();
        harness.run();
        assert!(harness.state().show_points, "toggled back on");
    }

    fn app_with_point_and_line_setup() -> (ViewApp, u32, u32, u32) {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _line = app.sketch.add_line(a, b); // tests re-derive it from entities[0]
        let p = app.sketch.add_point(10.0, 10.0);
        (app, a, b, p)
    }

    #[test]
    fn midpoint_offer_order_normalized() {
        let (mut app, _a, _b, p) = app_with_point_and_line_setup();
        let line = app.sketch.entities[0].id();
        app.selected = vec![Selection::Point(p), Selection::Line(line)];
        let offers = app.constraints_for_selection();
        assert!(
            offers.iter().any(
                |c| matches!(c, model::SketchConstraint::Midpoint { point, line: l } if *point == p && *l == line)
            ),
            "point-then-line offers Midpoint"
        );
        app.selected = vec![Selection::Line(line), Selection::Point(p)];
        let offers = app.constraints_for_selection();
        assert!(
            offers.iter().any(
                |c| matches!(c, model::SketchConstraint::Midpoint { point, line: l } if *point == p && *l == line)
            ),
            "line-then-point offers Midpoint too"
        );
    }

    #[test]
    fn center_offer_uses_entity_center() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(10.0, 10.0);
        let circle = app.sketch.add_circle(c, 5.0);
        let q = app.sketch.add_point(60.0, 60.0);
        // Arc: same arm, center from the arc entity itself.
        let s = app.sketch.add_point(15.0, 10.0);
        let e = app.sketch.add_point(10.0, 15.0);
        let arc = app.sketch.add_arc(c, s, e);
        for order in [
            vec![Selection::Point(q), Selection::Circle(circle)],
            vec![Selection::Circle(circle), Selection::Point(q)],
            vec![Selection::Point(q), Selection::Arc(arc)],
        ] {
            app.selected = order;
            let offers = app.constraints_for_selection();
            assert!(
                offers.iter().any(
                    |cst| matches!(cst, model::SketchConstraint::Coincident { a, b } if *a == q && *b == c)
                ),
                "point + round shape offers Coincident to its center"
            );
        }
    }

    #[test]
    fn existing_offers_unchanged() {
        let (mut app, a, b, _p) = app_with_point_and_line_setup();
        app.selected = vec![Selection::Point(a), Selection::Point(b)];
        let offers = app.constraints_for_selection();
        assert!(
            offers
                .iter()
                .any(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
        );
        assert!(
            offers
                .iter()
                .any(|c| matches!(c, model::SketchConstraint::Distance { .. }))
        );
    }

    #[test]
    fn applying_offered_midpoint_solves_and_tracks() {
        let (mut app, a, b, p) = app_with_point_and_line_setup();
        let line = app.sketch.entities[0].id();
        // Anchor the line (the midpoint-slice lesson: tracking must be
        // tested on a determinate sketch, or the solver's least-norm
        // step drifts free geometry). Length pinned too — a free
        // endpoint absorbs half the correction.
        let origin = app.sketch.origin_point();
        app.apply_constraint(model::SketchConstraint::Coincident { a, b: origin });
        app.apply_constraint(model::SketchConstraint::Horizontal { line });
        app.apply_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 });
        let cst = model::SketchConstraint::Midpoint { point: p, line };
        assert!(app.apply_constraint(cst));
        assert!(matches!(app.sketch.solve(), model::SolveStatus::SolvedOk { .. }));
        let (x, y) = app.sketch.point_pos(p);
        assert!((x - 25.0).abs() < 1e-6 && y.abs() < 1e-6, "point tracked to the midpoint");
        let _ = b;
    }

    #[test]
    fn refusal_surfaces_as_warning() {
        let (mut app, a, b, _p) = app_with_point_and_line_setup();
        let line = app.sketch.entities[0].id();
        let origin = app.sketch.origin_point();
        let before = app.sketch.constraints.len();
        // Midpoint with the origin as the point is refused by the model.
        assert!(!app.apply_constraint(model::SketchConstraint::Midpoint { point: origin, line }));
        assert_eq!(app.sketch.constraints.len(), before, "nothing added");
        assert!(
            matches!(app.status_hint, Some((StatusSeverity::Warning, ref m)) if m.contains("unknown point")),
            "refusal surfaced on the status line"
        );
        let _ = (a, b);
    }

    // Panel end-to-end: two points selected, the panel's "coincid" button
    // applies and solves (GPU harness, mirrors the variables-table pattern).
    #[test]
    fn panel_coincid_button_applies_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                let a = app.sketch.add_point(0.0, 0.0);
                let b = app.sketch.add_point(50.0, 0.0);
                app.selected = vec![Selection::Point(a), Selection::Point(b)];
                app
            });
        harness.run();
        harness.get_by_label("coincid").click();
        harness.run();
        let app = harness.state();
        assert!(
            app.sketch
                .constraints
                .iter()
                .any(|c| matches!(c, model::SketchConstraint::Coincident { .. })),
            "panel button applied the constraint"
        );
    }

    // Panel end-to-end for the Midpoint button: point + line selected,
    // the panel's "midpoint" button renders (the label-arm fix) and applies.
    #[test]
    fn panel_midpoint_button_applies_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1024.0, 768.0))
            .wgpu()
            .with_accessibility_check(false)
            .build_eframe(|_cc| {
                let mut app = ViewApp::default();
                app.enter_sketch();
                let a = app.sketch.add_point(0.0, 0.0);
                let b = app.sketch.add_point(50.0, 0.0);
                let line = app.sketch.add_line(a, b);
                let p = app.sketch.add_point(10.0, 10.0);
                app.selected = vec![Selection::Point(p), Selection::Line(line)];
                app
            });
        harness.run();
        harness.get_by_label("midpoint").click();
        harness.run();
        let app = harness.state();
        assert!(
            app.sketch
                .constraints
                .iter()
                .any(|c| matches!(c, model::SketchConstraint::Midpoint { .. })),
            "panel button applied the midpoint constraint"
        );
    }

    #[test]
    fn delete_selected_point_cascades() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.selected = vec![Selection::Point(a)];
        app.delete_selected();
        assert_eq!(app.sketch.entities.len(), 0, "dependent line removed");
        assert_eq!(
            app.sketch.points.len(),
            1,
            "point a removed, b survives bare"
        );
    }

    #[test]
    fn plain_click_replaces_selection() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.tool = Tool::None;
        app.click((10.0, 0.0), false); // near a
        let sel_a = app.selected.clone();
        assert!(!sel_a.is_empty(), "first click selects");
        app.click((40.0, 0.0), false); // near b
        assert_eq!(app.selected.len(), 1, "plain click replaces the selection");
    }

    #[test]
    fn ctrl_click_adds_and_toggles() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.tool = Tool::None;
        app.click((0.0, 0.0), true); // add a (on the point)
        assert_eq!(app.selected.len(), 1);
        app.click((50.0, 0.0), true); // add b too (on the point)
        assert_eq!(app.selected.len(), 2, "ctrl-click accumulates");
        app.click((50.0, 0.0), true); // ctrl-click again removes
        assert_eq!(app.selected.len(), 1);
    }

    #[test]
    fn ctrl_click_empty_space_keeps_selection() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.tool = Tool::None;
        app.click((10.0, 0.0), true);
        app.click((90.0, 90.0), true); // empty space, ctrl held
        assert_eq!(app.selected.len(), 1, "ctrl on empty space keeps selection");
        app.click((90.0, 90.0), false); // empty space, no ctrl
        assert!(app.selected.is_empty(), "plain empty click clears");
    }

    #[test]
    fn ctrl_click_second_point_survives_press_path() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.tool = Tool::None;
        // Ctrl-click the first point (plain click path).
        app.click((0.0, 0.0), true);
        assert_eq!(app.selected.len(), 1);
        // Ctrl-click the second point through the REAL input path:
        // press near it (starts a drag grab), release without moving,
        // then the click fires.
        app.pointer_press((50.0, 0.0));
        app.pointer_release(None);
        app.click((50.0, 0.0), true);
        assert_eq!(
            app.selected.len(),
            2,
            "press near the second point must not wipe the selection, selected={:?}",
            app.selected
        );
        let _ = (a, b);
    }

    #[test]
    fn point_marker_is_circle_with_dot_not_cross() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(10.0, 10.0);
        app.selected = vec![Selection::Point(a)];
        let g = app.sketch_segments(None);
        let near = |p: &[f32; 3]| (p[0] - 10.0).abs() < 6.0 && (p[1] - 10.0).abs() < 6.0;
        let dist = |p: &[f32; 3]| ((p[0] - 10.0_f32).powi(2) + (p[1] - 10.0_f32).powi(2)).sqrt();
        let segs: Vec<_> = g.highlighted.iter().filter(|p| near(p)).collect();
        assert!(!segs.is_empty(), "marker drawn");
        // No marker endpoint at the exact center (an X cross would have
        // those). The innermost dot ring sits at 0.1 × marker radius, so
        // the threshold is ratio-based and tracks any future size.
        let threshold = crate::POINT_MARKER_SELECTED * 0.05;
        assert!(
            segs.iter().all(|p| dist(p) > threshold as f32),
            "no segment endpoint at the exact center"
        );
        // Outline ring present: some endpoints near the marker radius.
        let outline = POINT_MARKER_SELECTED * 0.9;
        assert!(
            segs.iter().any(|p| dist(p) > outline as f32),
            "outline circle present"
        );
        // Dot present: some endpoints well inside the outline.
        let dot = POINT_MARKER_SELECTED * 0.5;
        assert!(segs.iter().any(|p| dist(p) < dot as f32), "center dot present");
    }

    #[test]
    fn auto_coincident_when_drawing_near_existing_point() {
        // Every shape tool: an endpoint clicked within hover distance of an
        // existing point gets a Coincident constraint to it.
        let mk = |app: &mut ViewApp| {
            let anchor = app.sketch.add_point(50.0, 0.0);
            (anchor,)
        };

        // Line.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let (_,) = mk(&mut app);
        app.tool = Tool::Line;
        app.click((20.0, 0.0), false); // off the origin: origin snap is snap_draw_to_origin's test
        app.click((52.0, 1.0), false); // within 8 mm of the anchor
        app.tool = Tool::None;
        let coinc = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
            .count();
        assert_eq!(coinc, 1, "line end auto-coincident");
        assert!(matches!(
            app.sketch.solve(),
            model::SolveStatus::SolvedOk { .. }
        ));
        let model::SketchEntity::Line { p2, .. } = app.sketch.entities[0] else {
            unreachable!()
        };
        let (x, y) = app.sketch.point_pos(p2);
        assert!(
            (x - 50.0).abs() < 1e-6 && y.abs() < 1e-6,
            "merged onto anchor: ({x},{y})"
        );

        // Polygon vertex.
        let mut app = ViewApp::default();
        app.enter_sketch();
        mk(&mut app);
        app.tool = Tool::Polygon;
        app.click((20.0, 0.0), false); // off the origin
        app.click((52.0, 1.0), false); // near anchor
        app.click((30.0, 30.0), false);
        app.click((20.0, 0.0), false); // close the polygon
        let coinc = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
            .count();
        assert_eq!(coinc, 1, "polygon vertex auto-coincident");

        // Arc endpoints.
        let mut app = ViewApp::default();
        app.enter_sketch();
        mk(&mut app);
        app.tool = Tool::Arc;
        app.click((52.0, 1.0), false); // start near anchor
        app.click((-40.0, 0.0), false); // end
        app.click((0.0, 40.0), false); // on-arc
        let coinc = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
            .count();
        assert_eq!(coinc, 1, "arc endpoint auto-coincident");
        assert!(matches!(
            app.sketch.solve(),
            model::SolveStatus::SolvedOk { .. }
        ));

        // Rectangle corner.
        let mut app = ViewApp::default();
        app.enter_sketch();
        mk(&mut app);
        app.tool = Tool::Rectangle;
        app.click((10.0, 10.0), false);
        app.click((52.0, 3.0), false); // far corner near anchor
        let coinc = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
            .count();
        assert_eq!(coinc, 1, "rectangle corner auto-coincident");

        // Circle center.
        let mut app = ViewApp::default();
        app.enter_sketch();
        mk(&mut app);
        app.tool = Tool::Circle;
        app.click((52.0, 1.0), false); // center near anchor
        app.click((72.0, 1.0), false); // radius
        let coinc = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Coincident { .. }))
            .count();
        assert_eq!(coinc, 1, "circle center auto-coincident");
        assert!(matches!(
            app.sketch.solve(),
            model::SolveStatus::SolvedOk { .. }
        ));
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
        assert!(
            app.selected
                .contains(&Selection::Line(entity_line_id(&app.sketch.entities[0])))
        );
    }

    #[test]
    fn click_routes_to_sketch_in_sketch_mode() {
        // Mode decides routing; widget arbitration is egui's (response).
        assert!(click_routes_to_sketch(Mode::Sketch));
        assert!(!click_routes_to_sketch(Mode::Orbit));
    }

    #[test]
    fn sketch_overlay_shows_point_markers() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.sketch.add_point(10.0, 10.0);
        let segs = app.sketch_segments(None);
        // A point marker is a circle with a center dot.
        assert!(!segs.normal.is_empty(), "point marker segments missing");
        assert!(
            segs.normal.len() >= 32,
            "expected >= 32 positions for the circle+dot marker, got {}",
            segs.normal.len()
        );
        // All of the point's own marker geometry is near the point (within
        // 4mm); the origin marker also lives in this channel by design.
        assert!(segs.normal.iter().any(|p| {
            let dx = p[0] as f64 - 10.0;
            let dy = p[1] as f64 - 10.0;
            dx * dx + dy * dy < 16.0
        }));
        assert!(segs.normal.iter().filter(|p| {
            let dx = p[0] as f64 - 10.0;
            let dy = p[1] as f64 - 10.0;
            dx * dx + dy * dy < 16.0
        }).count() >= 32);
    }

    #[test]
    fn rubber_band_line_follows_cursor() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Line;
        let p = app.sketch.add_point(0.0, 0.0);
        app.sketch_last_point = Some(p);
        // Cursor at (30, 0): one extra segment from (0,0) to (30,0).
        let segs = app.sketch_segments(Some((30.0, 0.0)));
        assert!(
            segs.normal
                .windows(2)
                .any(|w| w[0] == [0.0, 0.0, 0.0] && w[1] == [30.0, 0.0, 0.0]),
            "rubber-band segment missing in {:?}",
            segs.normal
        );
        // No cursor → no rubber band.
        let base = app.sketch_segments(None);
        assert!(
            !base
                .normal
                .windows(2)
                .any(|w| w[0] == [0.0, 0.0, 0.0] && w[1] == [30.0, 0.0, 0.0])
        );
    }

    #[test]
    fn selected_entity_goes_to_highlight_channel() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.tool = Tool::None;
        // Select the line: its segment moves to the highlight channel.
        app.sketch_click((25.0, 0.0));
        assert!(app.selected.contains(&Selection::Line(line)));
        let geo = app.sketch_segments(None);
        assert!(
            !geo.normal
                .windows(2)
                .any(|w| w[0] == [0.0, 0.0, 0.0] && w[1] == [50.0, 0.0, 0.0]),
            "selected line must NOT be in the normal channel"
        );
        // Highlight channel has the same segment (selected overlay).
        assert!(
            geo.highlighted
                .windows(2)
                .any(|w| w[0] == [0.0, 0.0, 0.0] && w[1] == [50.0, 0.0, 0.0]),
            "selected line missing from highlight channel"
        );
    }

    #[test]
    fn rubber_band_circle_follows_cursor() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Circle;
        let c = app.sketch.add_point(0.0, 0.0);
        app.sketch_last_point = Some(c);
        // Cursor at (10, 0): preview circle of radius 10 → 32-gon, positions
        // on the 10mm circle.
        let segs = app.sketch_segments(Some((10.0, 0.0)));
        let on_circle = segs
            .normal
            .iter()
            .any(|p| ((p[0] as f64 - 10.0f64).powi(2) + (p[1] as f64).powi(2)).sqrt() < 1.0);
        assert!(on_circle, "no preview circle position at radius 10");
    }

    #[test]
    fn click_empty_space_clears_selection() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.selected
            .push(Selection::Line(app.sketch.entities[0].id()));
        // Click far from the line (line is on y=0).
        app.sketch_click((25.0, 30.0));
        assert!(app.selected.is_empty());
    }

    #[test]
    fn hover_finds_entities_within_generous_radius() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        let lone = app.sketch.add_point(10.0, 10.0);
        app.tool = Tool::None;
        // The entity band is pixel-derived; offsets are computed through
        // the shared helper so the test tracks the radii, not constants.
        let (entity_mm, point_mm) = app.pick_radii_mm((25.0, 0.0));
        // Half a band off the line: hovered.
        assert_eq!(app.hover_target((25.0, entity_mm * 0.5)), Some(Selection::Line(line)));
        // Two bands off: nothing hovered (7 mm at the default camera was
        // inside the old fixed radius — the tightening is the point).
        assert_eq!(app.hover_target((25.0, entity_mm * 2.0)), None);
        // Nearest wins: half a band from the lone point (well off the
        // line) gives the point.
        assert_eq!(
            app.hover_target((10.0, 10.0 - point_mm * 0.5)),
            Some(Selection::Point(lone))
        );
    }

    #[test]
    fn click_at_hover_distance_selects() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let line = app.sketch.add_line(a, b);
        app.tool = Tool::None;
        // Click half a band off the line — at hover distance.
        let (entity_mm, _) = app.pick_radii_mm((25.0, 0.0));
        app.sketch_click((25.0, entity_mm * 0.5));
        assert!(app.selected.contains(&Selection::Line(line)));
    }

    #[test]
    fn box_select_captures_entities_inside() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let l1 = app.sketch.add_line(a, b);
        let c = app.sketch.add_point(0.0, 40.0);
        let d = app.sketch.add_point(50.0, 40.0);
        let l2 = app.sketch.add_line(c, d);
        app.tool = Tool::None;
        // Box covering only the first line (corners clear of the hover radius).
        app.pointer_press((-10.0, -10.0));
        app.pointer_move((55.0, 5.0));
        app.pointer_release(None);
        assert!(app.selected.contains(&Selection::Line(l1)));
        assert!(!app.selected.contains(&Selection::Line(l2)));

        // Box covering both lines: both selected.
        app.pointer_press((-10.0, -10.0));
        app.pointer_move((55.0, 45.0));
        app.pointer_release(None);
        assert!(app.selected.contains(&Selection::Line(l1)));
        assert!(app.selected.contains(&Selection::Line(l2)));
    }

    #[test]
    fn drag_point_moves_it_live() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        app.tool = Tool::None;
        // Press near the point begins a drag.
        app.pointer_press((1.0, 0.5));
        assert_eq!(app.dragging, Some(a));
        // Motion updates the point and re-solves.
        app.pointer_move((30.0, 0.0));
        assert_eq!(app.sketch.point_pos(a).0, 30.0);
        // Release ends the drag.
        app.pointer_release(None);
        assert_eq!(app.dragging, None);
    }
    #[test]
    fn drag_selects_the_dragged_point() {
        // A drag is not a click on the line under it — the first real
        // movement selects the dragged point (intended drag-select
        // semantics; the old press-arming defeated this branch).
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        app.sketch.add_line(a, b);
        app.tool = Tool::None;
        app.pointer_press((0.0, 0.0));
        app.pointer_move((20.0, 0.0));
        app.pointer_release(None);
        assert_eq!(app.selected, vec![Selection::Point(a)]);
    }

    #[test]
    fn drag_starts_only_near_points() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.sketch.add_point(0.0, 0.0);
        app.tool = Tool::None;
        app.pointer_press((50.0, 50.0));
        assert_eq!(app.dragging, None);
    }

    #[test]
    fn status_text_is_compact_and_warns() {
        use model::SolveStatus;
        assert_eq!(status_text(None), "");
        assert_eq!(
            status_text(Some(SolveStatus::SolvedOk { dof: 3 })),
            "OK 3 dof"
        );
        assert_eq!(status_text(Some(SolveStatus::RedundantOk)), "OK redundant");
        assert_eq!(
            status_text(Some(SolveStatus::Inconsistent)),
            "! inconsistent"
        );
        assert_eq!(
            status_text(Some(SolveStatus::DidntConverge)),
            "! no convergence"
        );
        assert_eq!(
            status_text(Some(SolveStatus::TooManyUnknowns)),
            "! too many unknowns"
        );
    }

    #[test]
    fn escape_clears_tool_and_chain() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.tool = Tool::Line;
        let p = app.sketch.add_point(0.0, 0.0);
        app.sketch_last_point = Some(p);
        app.cancel_tool();
        assert_eq!(app.tool, Tool::None);
        assert_eq!(app.sketch_last_point, None);
    }

    #[test]
    fn dimension_tool_adds_cross_entity_distance() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l1 = app.sketch.add_line(a, b);
        let (au, av) = app.sketch.point_pos(a);
        let _ = (au, av);
        let c = app.sketch.add_point(110.0, 40.0);
        let _circ = app.sketch.add_circle(c, 12.0);

        app.arm_tool(Tool::Dimension);
        app.sketch_click((31.0, 31.0)); // near a
        app.sketch_click((109.0, 40.0)); // near the circle's center
        let dists: Vec<&model::SketchConstraint> = app
            .sketch
            .constraints
            .iter()
            .filter(|c| matches!(c, model::SketchConstraint::Distance { .. }))
            .collect();
        assert_eq!(dists.len(), 1, "exactly one Distance was added");
        let model::SketchConstraint::Distance { a: pa, b: pb, value, var, .. } = dists[0] else {
            unreachable!()
        };
        assert_eq!(
            (*pa, *pb),
            (a, c),
            "the dimension connects the clicked points, cross-entity"
        );
        let expected: f64 = ((110.0f64 - 30.0).powi(2) + (40.0f64 - 30.0).powi(2)).sqrt();
        assert!((value - expected).abs() < 1e-9, "measured at creation");
        assert_eq!(var, &None, "new dimension starts unbound");
        assert_eq!(app.tool, Tool::None, "one-shot: disarms after completing");
    }

    #[test]
    fn dimension_tool_reaches_the_origin() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let origin = app.sketch.origin_point();

        app.arm_tool(Tool::Dimension);
        app.sketch_click((0.5, 0.5)); // the origin
        app.sketch_click((31.0, 31.0)); // near a
        assert!(
            app.sketch.constraints.iter().any(|c| matches!(
                c,
                model::SketchConstraint::Distance { a: pa, b: pb, .. }
                    if (*pa == origin && *pb == a) || (*pa == a && *pb == origin)
            )),
            "the origin is a dimensionable point like any other"
        );
    }

    #[test]
    fn two_point_selection_offers_and_adds_distance() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.selected = vec![Selection::Point(a), Selection::Point(b)];

        let offers = app.constraints_for_selection();
        assert!(
            offers.iter().any(|c| matches!(c, model::SketchConstraint::Coincident { a: x, b: y } if *x == a && *y == b)),
            "Coincident offer survives"
        );
        assert!(
            offers.iter().any(|c| matches!(c, model::SketchConstraint::Distance { .. })),
            "Distance is offered for two points"
        );

        app.add_dimension_to_selection();
        assert!(
            app.sketch.constraints.iter().any(
                |c| matches!(c, model::SketchConstraint::Distance { a: pa, b: pb, value, .. }
                    if (*pa == a && *pb == b) && (value - 50.0).abs() < 1e-9)
            ),
            "Add Dimension on a two-point selection adds the measured Distance"
        );
        assert!(matches!(app.sketch.solve(), model::SolveStatus::SolvedOk { .. }));
    }

    #[test]
    fn dimension_tool_same_point_twice_ignored() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);

        app.arm_tool(Tool::Dimension);
        app.sketch_click((31.0, 31.0));
        app.sketch_click((32.0, 30.0)); // same point again
        assert!(
            !app.sketch.constraints.iter().any(|c| matches!(c, model::SketchConstraint::Distance { .. })),
            "no dimension from one point to itself"
        );
        assert_eq!(app.tool, Tool::Dimension, "still armed");
        assert!(app.status_hint.is_some(), "the user is told why");
    }

    #[test]
    fn dimension_tool_empty_space_and_escape() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);

        app.arm_tool(Tool::Dimension);
        app.sketch_click((200.0, 200.0)); // far from every point
        assert!(
            !app.sketch.constraints.iter().any(|c| matches!(c, model::SketchConstraint::Distance { .. })),
            "empty space adds nothing"
        );
        assert_eq!(app.tool, Tool::Dimension, "stays armed");
        assert!(app.status_hint.is_some(), "hint: click on a point");

        app.sketch_click((31.0, 31.0)); // a valid first click
        app.cancel_tool(); // Escape
        assert_eq!(app.tool, Tool::None, "Escape disarms");
        assert_eq!(app.dimension_first, None, "the capture is cleared");
    }

    #[test]
    fn dimension_toolbar_and_menu_entries() {
        assert!(toolbar_tools(Mode::Sketch).contains(&"Dimension"));
        assert!(sketch_menu_items().contains(&"Dimension"));
    }

    #[test]
    fn distance_dimension_renders_a_connector() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        assert_eq!(dims.len(), 2, "one segment per connector (2 vertices)");
        // Solved positions: the solver enforces the constraint value, so
        // the connector spans where the points actually are now.
        let (ax, ay) = app.sketch.point_pos(a);
        let (bx, by) = app.sketch.point_pos(b);
        let wa = app.sketch.plane.to_world(ax, ay);
        let wb = app.sketch.plane.to_world(bx, by);
        let got: Vec<[f32; 3]> = dims.iter().map(|p| *p).collect();
        assert!(
            got.contains(&[wa[0] as f32, wa[1] as f32, wa[2] as f32])
                && got.contains(&[wb[0] as f32, wb[1] as f32, wb[2] as f32]),
            "the connector spans the dimension's solved points: {got:?}"
        );
    }

    #[test]
    fn dimension_connector_follows_solved_geometry() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        app.re_solve();
        // Edit the dimension: the solver moves the points, the connector
        // must follow the SOLVED positions.
        app.sketch.set_dimension(idx, 60.0).unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let (ax, ay) = app.sketch.point_pos(a);
        let (bx, by) = app.sketch.point_pos(b);
        let wa = app.sketch.plane.to_world(ax, ay);
        let wb = app.sketch.plane.to_world(bx, by);
        assert!(
            dims.contains(&[wa[0] as f32, wa[1] as f32, wa[2] as f32])
                && dims.contains(&[wb[0] as f32, wb[1] as f32, wb[2] as f32]),
            "connector ends sit at the solved positions: {dims:?} vs ({wa:?},{wb:?})"
        );
        let span = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
        assert!((span - 60.0).abs() < 1e-6, "solved to the new value");
    }

    #[test]
    fn diameter_render_handles_degenerate_circle() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let _circ = app.sketch.add_circle(c, 0.0); // degenerate
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter { circle: _circ, value: 0.0, var: None, angle: 0.0 })
            .unwrap();
        app.re_solve();
        assert!(
            app.sketch_segments(None).dimensions.is_empty(),
            "a zero-radius circle renders no line (label only)"
        );
    }

    #[test]
    fn dimension_labels_list_text_and_anchors() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
            .unwrap();
        let c = app.sketch.add_point(40.0, 40.0);
        let _circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter { circle: _circ, value: 50.0, var: None, angle: 0.0 })
            .unwrap();
        app.re_solve();
        let labels = app.dimension_labels();
        assert!(
            labels.iter().any(|(t, _)| t == "30.0 mm"),
            "Distance label text: {labels:?}"
        );
        assert!(
            labels.iter().any(|(t, _)| t == "⌀50.0 mm"),
            "Diameter label text: {labels:?}"
        );
        // The Distance label anchors at the connector midpoint.
        let wa = app.sketch.plane.to_world(30.0, 30.0);
        let wb = app.sketch.plane.to_world(80.0, 30.0);
        let mid = [
            (wa[0] + wb[0]) / 2.0,
            (wa[1] + wb[1]) / 2.0,
            (wa[2] + wb[2]) / 2.0,
        ];
        assert!(
            labels.iter().any(|(t, w)| t == "30.0 mm" && w.iter().zip(&mid).all(|(x, y)| (x - y).abs() < 1e-9)),
            "Distance label sits at the connector midpoint: {labels:?}"
        );
    }

    #[test]
    fn project_to_screen_maps_plane_center_near_rect_center() {
        let app = ViewApp::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        let center = app
            .project_to_screen(rect, [0.0, 0.0, 0.0])
            .expect("the origin is in front of the default camera");
        assert!(rect.contains(center), "origin projects inside: {center:?}");
    }

    #[test]
    fn diameter_render_handles_arc() {
        // The panel offers Diameter on selected arcs; the render path must
        // resolve an arc's center/radius, not panic on it.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let s = app.sketch.add_point(65.0, 40.0);
        let e = app.sketch.add_point(40.0, 15.0);
        let arc = app.sketch.add_arc(c, s, e);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter { circle: arc, value: 50.0, var: None, angle: 0.0 })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        // The R leader: from outside down to the attach point on the arc.
        assert!(dims.len() >= 4, "leader + arrowhead strokes: {dims:?}");
        assert!(
            dims.iter().all(|p| p.iter().all(|v| v.is_finite())),
            "an arc's diameter connector renders finite geometry"
        );
        assert!(
            app.dimension_labels().iter().any(|(t, _)| t == "R25.0 mm"),
            "an arc's diameter gets its radius label"
        );
    }

    #[test]
    fn dimension_preview_gate_opens_after_first_click() {
        // The rubber-band preview must upload while the tool holds its
        // first point — the gate is what makes the ruled preview real.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.re_solve();
        app.part_dirty = false;
        app.sketch_dirty = false;
        app.arm_tool(Tool::Dimension);
        assert!(!app.overlay_upload_needed(), "armed, nothing captured yet");
        app.sketch_click((31.0, 31.0));
        assert!(
            app.overlay_upload_needed(),
            "holding the first point re-uploads the overlay per frame"
        );
    }

    #[test]
    fn dimension_offset_renders_witness_lines() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        // Dimension line parallel to the measurement, at n·12 (n = +y).
        assert!(dims.contains(&v(30.0, 42.0)) && dims.contains(&v(80.0, 42.0)));
        // Witness lines: from each point, past its foot by 2 mm.
        assert!(dims.contains(&v(30.0, 30.0)) && dims.contains(&v(30.0, 44.0)));
        assert!(dims.contains(&v(80.0, 30.0)) && dims.contains(&v(80.0, 44.0)));
        // Arrowhead strokes exist near the feet (geometry left to the builder).
        assert!(
            dims.len() >= 10,
            "arrowheads add strokes beyond line+witness: {}",
            dims.len()
        );
    }

    #[test]
    fn offset0_renders_as_today() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 0.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        assert_eq!(
            dims.len(),
            2,
            "offset 0 is exactly the plain connector (old-file promise)"
        );
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        assert!(dims.contains(&v(30.0, 30.0)) && dims.contains(&v(80.0, 30.0)));
    }

    #[test]
    fn offset_follows_rotated_direction() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        // Rotate the measured direction to +y: the offset stays
        // perpendicular to the CURRENT direction.
        app.sketch.set_point_pos(a, 30.0, 30.0);
        app.sketch.set_point_pos(b, 30.0, 80.0);
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        // n = (−1, 0) for a→b along +y: dimension line at x = 30 − 12.
        assert!(dims.contains(&v(18.0, 30.0)) && dims.contains(&v(18.0, 80.0)));
    }

    #[test]
    fn dimension_label_anchor_clears_the_line() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let labels = app.dimension_labels();
        // Midpoint of the dimension line (55, 42) pushed 4 mm along n.
        assert!(
            labels.iter().any(|(t, w)| t == "50.0 mm"
                && ((w[0] - 55.0).abs() < 1e-9 && (w[1] - 46.0).abs() < 1e-9)),
            "label rides the dimension line, clear of it: {labels:?}"
        );
    }

    #[test]
    fn degenerate_offset_renders_finite() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(60.0, 40.0);
        let b = app.sketch.add_point(60.0, 40.0); // same position
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        assert!(
            dims.iter().all(|p| p.iter().all(|v| v.is_finite())),
            "degenerate geometry stays finite: {dims:?}"
        );
        assert!(
            app.dimension_labels().iter().any(|(t, _)| t == "50.0 mm"),
            "label still renders at the point"
        );
    }

    #[test]
    fn point_drag_still_wins_over_dimension_grab() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 4.0, // near the line, near the point
            })
            .unwrap();
        app.re_solve();
        app.pointer_press((31.0, 31.0)); // near point a
        assert_eq!(app.dragging, Some(a), "point drag still wins");
        assert_eq!(app.dimension_dragging, None);
        let _ = idx;
    }

    #[test]
    fn dimension_grab_as_fallback() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        // Press on the dimension line (55, 42), far from any point/entity.
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        let grabbed = app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 42.0), rect);
        assert_eq!(grabbed, Some(idx), "the dimension line grabs");
        assert_eq!(app.dimension_dragging, Some(idx));
        assert!(app.box_select.is_none(), "no rubber band on a grab");
    }

    #[test]
    fn dimension_drag_moves_only_the_dimension() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let (ax, ay) = app.sketch.point_pos(a);
        let (bx, by) = app.sketch.point_pos(b);
        let status_before = app.last_status.clone();
        app.part_dirty = false;

        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 42.0), egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0)));
        app.pointer_move((55.0, 70.0)); // 28 mm off the line

        let model::SketchConstraint::Distance { offset, .. } = app.sketch.constraints[idx as usize] else {
            unreachable!()
        };
        assert!((offset - 40.0).abs() < 1e-9, "offset = cursor y − A.y = 40");
        assert_eq!(app.sketch.point_pos(a), (ax, ay), "geometry unmoved");
        assert_eq!(app.sketch.point_pos(b), (bx, by), "geometry unmoved");
        assert_eq!(app.last_status, status_before, "no re-solve");
        assert!(app.part_dirty, "placement is a document change");
    }

    #[test]
    fn dimension_grab_suppresses_drop_click() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 42.0), egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0)));
        // Release without moving: no selection, no click routed.
        app.pointer_release(None);
        assert!(app.selected.is_empty(), "the drop never selects");
        assert_eq!(app.dimension_dragging, None, "the drag ends");
    }

    #[test]
    fn offset0_grab_yields_to_entities() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 0.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        // The dimension line sits on the geometry: never grabs.
        assert_eq!(
            app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 30.0), rect),
            None,
            "old files stay selectable"
        );
    }

    #[test]
    fn label_grab_by_screen_pixel() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        // The label anchor's own projection, with the line far away.
        let anchor = app.dimension_labels()[0].1;
        let screen = app.project_to_screen(rect, anchor).unwrap();
        // A plane press that is NOT near the dimension line.
        let far_plane = (200.0, 200.0);
        assert_eq!(
            app.begin_dimension_drag(screen, far_plane, rect),
            Some(idx),
            "grabbing the label moves the dimension"
        );
    }

    #[test]
    fn hovered_dimension_highlights() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        // Cursor on the dimension line → its segments highlight.
        let geo = app.sketch_segments(Some((55.0, 42.0)));
        assert!(
            !geo.dimensions_highlighted.is_empty(),
            "hovered dimension highlights"
        );
        assert!(
            geo.dimensions.is_empty(),
            "a hovered dimension renders entirely in the highlight channel"
        );
        // Cursor far away → nothing highlighted.
        let geo = app.sketch_segments(Some((200.0, 200.0)));
        assert!(geo.dimensions_highlighted.is_empty());
    }

    #[test]
    fn pointer_move_gate_includes_dimension_drag() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        assert!(!app.pointer_move_gate_active(), "idle");
        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 42.0), rect);
        assert!(
            app.pointer_move_gate_active(),
            "a dimension drag must reach pointer_move in the real app"
        );
    }

    #[test]
    fn release_clears_dimension_drag_state() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        app.sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (55.0, 42.0), rect);
        app.pointer_release(None);
        assert_eq!(app.dimension_dragging, None, "release ends the drag");
        assert!(!app.drag_moved, "stale drag_moved must not eat later clicks");
    }

    #[test]
    fn label_grab_through_pointer_press() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let a = app.sketch.add_point(30.0, 30.0);
        let b = app.sketch.add_point(80.0, 30.0);
        let _l = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance {
                a,
                b,
                value: 50.0,
                var: None,
                offset: 12.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        let anchor = app.dimension_labels()[0].1;
        let screen = app.project_to_screen(rect, anchor).unwrap();
        // The production press path carries the real screen position.
        app.pointer_press_at((200.0, 200.0), Some(screen), rect);
        assert_eq!(app.dimension_dragging, Some(idx));
    }

    #[test]
    fn circle_dim_renders_angled_line() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        // The through-center line spans the circle at angle 0.
        assert!(dims.contains(&v(65.0, 40.0)) && dims.contains(&v(15.0, 40.0)));
        // Label outside the circle, past the primary attach point.
        assert!(
            app.dimension_labels().iter().any(|(t, w)| t == "⌀50.0 mm"
                && ((w[0] - 69.0).abs() < 1e-9 && (w[1] - 40.0).abs() < 1e-9)),
            "label outside the circle: {:?}",
            app.dimension_labels()
        );
    }

    #[test]
    fn circle_dim_angle_rotates_rendering() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 90.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        assert!(dims.contains(&v(40.0, 65.0)) && dims.contains(&v(40.0, 15.0)));
        assert!(
            app.dimension_labels().iter().any(|(t, w)| t == "⌀50.0 mm"
                && ((w[0] - 40.0).abs() < 1e-9 && (w[1] - 69.0).abs() < 1e-9)),
            "label follows the rotation"
        );
    }

    #[test]
    fn arc_dim_renders_radius_leader() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let s = app.sketch.add_point(65.0, 40.0);
        let e = app.sketch.add_point(40.0, 65.0);
        let arc = app.sketch.add_arc(c, s, e); // sweep 0°→90°, r 25
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: arc,
                value: 50.0,
                var: None,
                angle: 90.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        // Leader: from outside (r+10) down to the attach point on the arc.
        assert!(dims.contains(&v(40.0, 75.0)) && dims.contains(&v(40.0, 65.0)));
        // Label outside, past the leader's outer end.
        assert!(
            app.dimension_labels().iter().any(|(t, w)| t == "R25.0 mm"
                && ((w[0] - 40.0).abs() < 1e-9 && (w[1] - 77.0).abs() < 1e-9)),
            "R label outside the arc: {:?}",
            app.dimension_labels()
        );
    }

    #[test]
    fn arc_angle_clamps_to_sweep() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let s = app.sketch.add_point(65.0, 40.0);
        let e = app.sketch.add_point(40.0, 65.0);
        let arc = app.sketch.add_arc(c, s, e); // sweep 0°→90°
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: arc,
                value: 50.0,
                var: None,
                angle: 180.0, // outside the sweep
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        let v = |x: f64, y: f64| [x as f32, y as f32, 0.0];
        // Clamped to the nearer sweep end (90°): same geometry as 90.
        assert!(dims.contains(&v(40.0, 75.0)) && dims.contains(&v(40.0, 65.0)));
        // The unclamped angle-180 rendering would have been at (15,40)/(5,40).
        assert!(!dims.contains(&v(15.0, 40.0)) && !dims.contains(&v(5.0, 40.0)));
        // Exact tie: 225° is equidistant from both sweep ends — the plan
        // pins ties to the END angle (90°), same geometry as above.
        app.sketch.set_dimension_angle(0, 225.0).unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        assert!(
            dims.contains(&v(40.0, 75.0)) && dims.contains(&v(40.0, 65.0)),
            "exact ties clamp to the sweep's end angle"
        );
    }

    #[test]
    fn degenerate_diameter_renders_label_only() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 0.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 0.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        assert!(
            app.sketch_segments(None).dimensions.is_empty(),
            "a zero-radius circle renders no line"
        );
        assert!(
            app.dimension_labels().iter().any(|(t, w)| t == "⌀0.0 mm"
                && ((w[0] - 40.0).abs() < 1e-9 && (w[1] - 40.0).abs() < 1e-9)),
            "label still renders at the center"
        );
    }

    #[test]
    fn circle_dim_drag_rotates_only_the_angle() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let (cx, cy) = app.sketch.point_pos(c);
        let status_before = app.last_status.clone();
        app.part_dirty = false;

        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (65.0, 40.0), rect);
        app.pointer_move((40.0, 65.0)); // 90° from the center

        let model::SketchConstraint::Diameter { angle, .. } = app.sketch.constraints[idx as usize]
        else {
            unreachable!()
        };
        assert!((angle - 90.0).abs() < 1e-9, "rotated to the cursor's angle");
        assert_eq!(app.sketch.point_pos(c), (cx, cy), "geometry unmoved");
        assert_eq!(app.last_status, status_before, "no re-solve");
        assert!(app.part_dirty, "placement is a document change");
    }

    #[test]
    fn angle_drag_normalizes_to_positive_degrees() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        app.begin_dimension_drag(egui::Pos2::new(500.0, 500.0), (65.0, 40.0), rect);
        app.pointer_move((40.0, 15.0)); // −90° from the center

        let model::SketchConstraint::Diameter { angle, .. } = app.sketch.constraints[idx as usize]
        else {
            unreachable!()
        };
        assert!((angle - 270.0).abs() < 1e-9, "normalized into [0, 360)");
    }

    #[test]
    fn circle_center_point_wins_over_dim_grab() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        // Press within 8 mm of the center point: point drag wins.
        app.pointer_press_at((41.0, 41.0), None, egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0)));
        assert_eq!(app.dragging, Some(c));
        assert_eq!(app.dimension_dragging, None);
    }

    #[test]
    fn arc_arrow_grabs_leader() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let s = app.sketch.add_point(65.0, 40.0);
        let e = app.sketch.add_point(40.0, 65.0);
        let arc = app.sketch.add_arc(c, s, e);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: arc,
                value: 50.0,
                var: None,
                angle: 90.0,
            })
            .unwrap();
        app.re_solve();
        // Press on the leader's outer half — the inner half sits within
        // the arc's end point's pick radius (point picks win by design).
        app.pointer_press_at((40.0, 74.0), None, egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0)));
        assert_eq!(app.dimension_dragging, Some(idx));
    }

    #[test]
    fn circle_dim_label_grab() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1000.0, 800.0));
        let anchor = app.dimension_labels()[0].1;
        let screen = app.project_to_screen(rect, anchor).unwrap();
        assert_eq!(
            app.begin_dimension_drag(screen, (200.0, 200.0), rect),
            Some(idx),
            "the label grabs"
        );
    }

    #[test]
    fn hovered_circle_dim_highlights() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let geo = app.sketch_segments(Some((65.0, 40.0))); // on the ⌀ line
        assert!(
            !geo.dimensions_highlighted.is_empty(),
            "hovered circle dimension highlights"
        );
        let geo = app.sketch_segments(Some((200.0, 200.0)));
        assert!(geo.dimensions_highlighted.is_empty());
    }

    #[test]
    fn arc_arrow_points_at_the_arc() {
        // Radius-leader convention: the head touches the arc pointing
        // inward; the barbs trail OUTSIDE the arc.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let s = app.sketch.add_point(65.0, 40.0);
        let e = app.sketch.add_point(40.0, 65.0);
        let arc = app.sketch.add_arc(c, s, e);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: arc,
                value: 50.0,
                var: None,
                angle: 90.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        // Attach (40,65); barbs at (40 ± 2, 65 + 3.46) — outside the arc.
        assert!(
            dims.iter().any(|p| {
                ((p[0] - 38.0).abs() < 0.6 && (p[1] - 68.5).abs() < 0.6)
                    || ((p[0] - 42.0).abs() < 0.6 && (p[1] - 68.5).abs() < 0.6)
            }),
            "the arc's arrow barbs trail outside the arc: {dims:?}"
        );
    }

    #[test]
    fn circle_arrows_point_outward_barbs_inside() {
        // Diameter-line convention: heads on the circle pointing outward,
        // barbs trailing inside toward the center.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let c = app.sketch.add_point(40.0, 40.0);
        let circ = app.sketch.add_circle(c, 25.0);
        app.sketch
            .add_constraint(model::SketchConstraint::Diameter {
                circle: circ,
                value: 50.0,
                var: None,
                angle: 0.0,
            })
            .unwrap();
        app.re_solve();
        let dims = app.sketch_segments(None).dimensions;
        // Attach (65,40); barbs at (65 − 3.46, 40 ± 2) — inside the circle.
        assert!(
            dims.iter().any(|p| {
                ((p[0] - 61.5).abs() < 0.6 && (p[1] - 42.0).abs() < 0.6)
                    || ((p[0] - 61.5).abs() < 0.6 && (p[1] - 38.0).abs() < 0.6)
            }),
            "the circle's arrow barbs trail inside: {dims:?}"
        );
    }

    #[test]
    fn failed_solve_keeps_the_sketch_and_explains() {
        // Reported: adding a diameter to an arc deformed the whole sketch,
        // and a no-convergence lost constraints. Whatever the solver does
        // on failure, the sketch must keep every constraint, point, and
        // its pre-failure shape — and say what went wrong.
        let mut app = ViewApp::default();
        app.enter_sketch();
        let p1 = app.sketch.add_point(0.0, 0.0);
        let p2 = app.sketch.add_point(20.0, 0.0);
        let p3 = app.sketch.add_point(20.0, 20.0);
        let p4 = app.sketch.add_point(0.0, 20.0);
        let origin = app.sketch.origin_point();
        let bottom = app.sketch.add_line(p1, p2);
        let right = app.sketch.add_line(p2, p3);
        let top = app.sketch.add_line(p3, p4);
        let left = app.sketch.add_line(p4, p1);
        app.sketch
            .add_constraint(model::SketchConstraint::Coincident { a: p1, b: origin })
            .unwrap();
        app.sketch
            .add_constraint(model::SketchConstraint::Horizontal { line: bottom })
            .unwrap();
        app.sketch
            .add_constraint(model::SketchConstraint::Vertical { line: right })
            .unwrap();
        app.sketch
            .add_constraint(model::SketchConstraint::Horizontal { line: top })
            .unwrap();
        app.sketch
            .add_constraint(model::SketchConstraint::Vertical { line: left })
            .unwrap();
        app.sketch
            .add_constraint(model::SketchConstraint::Distance { a: p1, b: p2, value: 20.0, var: None, offset: 0.0 })
            .unwrap();
        let center_p = app.sketch.add_point(10.0, 20.0);
        let arc = app.sketch.add_arc(center_p, p4, p3);
        app.re_solve();

        // Add the arc's diameter at the measured size (the reported flow).
        app.selected = vec![Selection::Arc(arc)];
        app.add_dimension_to_selection();
        app.re_solve();
        let dia_idx = (app.sketch.constraints.len() - 1) as u32;
        assert!(
            matches!(app.sketch.constraints[dia_idx as usize], model::SketchConstraint::Diameter { .. }),
            "the dimension under test is the arc's diameter"
        );

        // A value the rest of the sketch cannot satisfy.
        let _ = app.sketch.set_dimension(dia_idx, 10.0);
        app.re_solve();

        // Nothing lost, nothing moved.
                assert_eq!(app.sketch.constraints.len(), 7, "no constraint is lost");
        assert_eq!(app.sketch.point_pos(p1), (0.0, 0.0), "geometry intact");
        assert_eq!(app.sketch.point_pos(p2), (20.0, 0.0), "geometry intact");
        assert_eq!(app.sketch.point_pos(p3), (20.0, 20.0), "geometry intact");
        assert_eq!(
            app.sketch.failed_constraints,
            vec![6],
            "the conflicting constraint is marked for the panel"
        );
        // The failure is explained, not just "! inconsistent".
        assert!(
            app.status_hint.is_some(),
            "the status explains what broke: {:?}",
            app.status_hint
        );
    }

    #[test]
    fn status_display_maps_severities() {
        // The message color system: Info/Success green, Warning yellow,
        // Error/Failure red — severity is decided by the source.
        let mut app = ViewApp::default();
        app.enter_sketch();
        // A clean solve is Success.
        app.re_solve();
        let (sev, _) = app.status_display();
        assert!(matches!(sev, StatusSeverity::Success));
        // An armed tool's instruction is Info.
        app.arm_tool(Tool::Dimension);
        let (sev, text) = app.status_display();
        assert!(matches!(sev, StatusSeverity::Info));
        assert!(text.contains("click two points"));
        app.arm_tool(Tool::None);
        // A refusal (typing a blank name) is Warning.
        let a = app.sketch.add_point(0.0, 0.0);
        let b = app.sketch.add_point(50.0, 0.0);
        let _ = app.sketch.add_line(a, b);
        let idx = app
            .sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .unwrap();
        let _ = app.bind_by_name(idx, "   ");
        let (sev, _) = app.status_display();
        assert!(matches!(sev, StatusSeverity::Warning));
        // A value that breaks the sketch is Error: pin the pair with a
        // second Distance demanding 50, then demand 10 — inconsistent.
        app.sketch
            .add_constraint(model::SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
            .unwrap();
        let _ = app.sketch.set_dimension(idx, 10.0);
        app.re_solve();
        let (sev, text) = app.status_display();
        assert!(matches!(sev, StatusSeverity::Error), "got {sev:?}");
        assert!(text.contains("breaks the sketch"));
        // "Distance added" is Success.
        app.re_solve(); // clears the failure hint
        app.add_distance_dimension(a, b);
        let (sev, text) = app.status_display();
        assert!(matches!(sev, StatusSeverity::Success), "got {sev:?}");
        assert!(text.contains("Distance added"));
    }

    #[test]
    fn select_plane_resets_sketch_and_snaps_camera() {
        let mut app = ViewApp::default();
        app.enter_sketch();
        app.sketch.add_point(0.0, 0.0);
        app.select_plane(model::Plane::YZ);
        assert_eq!(app.sketch.plane, model::Plane::YZ);
        assert_eq!(
            app.sketch.points.len(),
            0,
            "switching plane starts a fresh sketch"
        );
        // Camera on +X: eye ≈ (radius, 0, 0).
        let eye = app.camera.orbit_position();
        assert!(
            eye.x > 100.0 && eye.y.abs() < 1.0 && eye.z.abs() < 1.0,
            "eye {eye:?}"
        );
    }

    #[test]
    fn plane_geometry_produces_three_origin_squares() {
        let (fills, edges) = plane_geometry();
        // 3 planes x 2 triangles x 3 vertices fills; 3 planes x 4 segments edges.
        assert_eq!(fills.len(), 18, "fill vertices");
        assert_eq!(edges.len(), 24, "edge vertices");
        let on_exactly_one_axis = |p: &[f32; 3]| {
            ((p[0].abs() < 1e-4) as u8)
                + ((p[1].abs() < 1e-4) as u8)
                + ((p[2].abs() < 1e-4) as u8)
        };
        for p in fills.iter().chain(edges.iter()) {
            assert_eq!(
                on_exactly_one_axis(p),
                1,
                "vertex on exactly one origin plane: {p:?}"
            );
            assert!(
                p[0].abs() <= 50.0 && p[1].abs() <= 50.0 && p[2].abs() <= 50.0,
                "vertex outside the 100 mm square: {p:?}"
            );
        }
        // Each plane's edges span the full square on its two in-plane axes.
        assert!(
            edges
                .iter()
                .any(|p| (p[0] - 50.0).abs() < 1e-4 && (p[1] - 50.0).abs() < 1e-4),
            "XY corner hit"
        );
        assert!(
            edges
                .iter()
                .any(|p| (p[1] - 50.0).abs() < 1e-4 && (p[2] - 50.0).abs() < 1e-4),
            "YZ corner hit"
        );
        assert!(
            edges
                .iter()
                .any(|p| (p[0] - 50.0).abs() < 1e-4 && (p[2] - 50.0).abs() < 1e-4),
            "XZ corner hit"
        );
    }

    // Real-click reproduction through a headless eframe harness: entering
    // sketch mode and clicking with the Line tool MUST create a line.
    // Skipped unless E2E=1: needs a GPU adapter (wgpu headless).
    #[test]
    fn box_drag_selects_entities_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());

        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();

        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
        harness.run();

        // Box-drag around the line: press empty space, drag, release.
        harness.hover_at(egui::Pos2::new(200.0, 150.0));
        harness.run_steps(2);
        harness.drag_at(egui::Pos2::new(200.0, 150.0));
        harness.run_steps(2);
        harness.hover_at(egui::Pos2::new(500.0, 400.0));
        harness.run_steps(2);
        harness.drop_at(egui::Pos2::new(500.0, 400.0));
        harness.run();

        let app = harness.state_mut();
        assert!(
            app.selected
                .contains(&Selection::Line(app.sketch.entities[0].id())),
            "box drag should select the enclosed line, selected={:?}",
            app.selected
        );
    }

    #[test]
    fn line_tool_clicks_create_line_e2e() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(800.0, 600.0))
            .wgpu()
            .build_eframe(|_cc| ViewApp::default());

        harness.get_by_label("Sketch mode").click();
        harness.run();
        harness.get_by_label("Line").click();
        harness.run();

        let click = |harness: &mut egui_kittest::Harness<'_, ViewApp>, pos: egui::Pos2| {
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
