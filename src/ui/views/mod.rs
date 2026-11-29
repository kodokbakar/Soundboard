mod grid;
mod modals;
mod routing;
mod top_bar;

use std::path::PathBuf;

use crate::ui::SoundboardApp;

const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus"];

impl SoundboardApp {
    pub(super) fn pick_audio_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Audio", AUDIO_EXTENSIONS)
            .set_title("Select Audio File")
            .pick_file()
    }

    pub(super) fn pick_json_export_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("JSON Config", &["json"])
            .set_file_name("soundboard-config.json")
            .set_title("Export Configuration")
            .save_file()
    }

    pub(super) fn pick_json_import_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("JSON Config", &["json"])
            .set_title("Import Configuration")
            .pick_file()
    }

    pub(super) fn pick_folder() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Select Audio Folder")
            .pick_folder()
    }
}
