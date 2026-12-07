use eframe::egui;

pub struct ArtMapperApp {}

impl ArtMapperApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {}
    }
}

impl eframe::App for ArtMapperApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("controls")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.heading("ArtMapper");
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("Map goes here");
        });
    }
}
