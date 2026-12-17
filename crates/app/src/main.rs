mod camera;
mod viewport;

use camera::Camera;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("cad-rs"),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native("cad-rs", options, Box::new(|_cc| Ok(Box::new(ViewApp::default()))))
}

#[derive(Default)]
struct ViewApp {
    camera: Camera,
    viewport: viewport::Viewport,
    scene_loaded: bool,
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
        self.scene_loaded = true;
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

        // Camera input: left-drag orbit, middle/right-drag pan, wheel zoom.
        let mut orbit = (0.0, 0.0);
        let mut pan = (0.0, 0.0);
        let mut zoom = 1.0f32;
        ui.ctx().input(|i| {
            let p = &i.pointer;
            if p.primary_down() {
                let d = p.delta();
                orbit = (d.x * 0.01, d.y * 0.01);
            } else if p.middle_down() || p.secondary_down() {
                let d = p.delta();
                pan = (d.x, d.y);
            }
            zoom = (1.0f32 - i.smooth_scroll_delta().y * 0.0015).max(1e-3);
        });
        self.camera.orbit(orbit.0, orbit.1);
        self.camera.pan(pan.0 * 0.002, pan.1 * 0.002);
        self.camera.zoom(zoom);

        self.viewport.paint(ui, render_state, &self.camera);
    }
}
