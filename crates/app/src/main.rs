fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_title("cad-rs"),
        ..Default::default()
    };
    eframe::run_native("cad-rs", options, Box::new(|_cc| Ok(Box::new(ViewApp::default()))))
}

#[derive(Default)]
struct ViewApp;

impl eframe::App for ViewApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        ui.painter().rect_filled(
            ui.max_rect(),
            0.0,
            eframe::egui::Color32::from_rgb(24, 24, 28),
        );
    }
}
