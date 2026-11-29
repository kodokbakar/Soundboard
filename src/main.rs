use soundboard_kb::ui::SoundboardApp;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Soundboard",
        options,
        Box::new(|_cc| Ok(Box::new(SoundboardApp::from_startup()))),
    )
}
