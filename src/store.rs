//! Remembers the choices for the next start.

use crate::layout::{Corner, Size};
use crate::system;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

/// What the picture of the movie shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Screens,
    App,
    Camera,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    /// The ids of the chosen screens. `None` stands for the first one.
    pub screens: Option<Vec<String>>,
    /// Whether the camera is shown on top of screens or an app.
    pub camera: bool,
    /// The id of the camera, or `None` for the first one.
    pub camera_id: Option<String>,
    pub corner: Corner,
    pub size: Size,
    /// Whether to record what the computer plays.
    pub computer: bool,
    pub microphone: bool,
    /// `None` stands for the one that Windows uses.
    pub microphone_id: Option<String>,
    pub fps: u32,
    pub folder: PathBuf,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Screens,
            screens: None,
            camera: false,
            camera_id: None,
            corner: Corner::default(),
            size: Size::default(),
            computer: true,
            microphone: false,
            microphone_id: None,
            fps: 30,
            folder: system::videos_folder().join("QuickRecord"),
        }
    }
}

/// A small JSON file.
pub struct Store {
    file: PathBuf,
}

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store {
            file: folder.join("settings.json"),
        }
    }

    pub fn default_folder() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("QuickRecord"))
    }

    pub fn load(&self) -> Settings {
        let bytes = std::fs::read(&self.file).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    /// Writes to a second file first, so a crash halfway never damages the saved one.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temp = self.file.with_extension("tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(settings)?)?;
        std::fs::rename(temp, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back() {
        let folder = std::env::temp_dir().join(format!("quickrecord-store-{}", std::process::id()));
        let store = Store::new(folder.clone());
        assert_eq!(store.load(), Settings::default());
        let settings = Settings {
            mode: Mode::App,
            screens: Some(vec!["b".to_owned()]),
            fps: 60,
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load(), settings);
        // Settings from other versions can lack something, or be broken.
        std::fs::write(folder.join("settings.json"), r#"{"fps": 60}"#).unwrap();
        assert_eq!(store.load().fps, 60);
        assert!(store.load().computer);
        std::fs::write(folder.join("settings.json"), "{").unwrap();
        assert_eq!(store.load(), Settings::default());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
