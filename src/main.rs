use eframe::egui;

#[derive(Default)]
struct SoundboardApp;

impl eframe::App for SoundboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Soundboard");
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Soundboard",
        options,
        Box::new(|_cc| Ok(Box::<SoundboardApp>::default())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_initializes() {
        let _app = SoundboardApp;
    }
}
