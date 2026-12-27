//! User preferences, stored as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Smallest interface zoom, in percent.
const MIN_ZOOM: u32 = 70;

/// Largest interface zoom, in percent.
const MAX_ZOOM: u32 = 200;

/// Zoom of an untouched interface, in percent.
const DEFAULT_ZOOM: u32 = 100;

/// Change applied by one zoom step, in percent.
const ZOOM_STEP: u32 = 10;

/// Preferences that persist between sessions.
#[derive(Serialize, Deserialize)]
pub struct Settings {
    pub zoom: u32,
}

impl Settings {
    /// Reads the file, using the defaults if it is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        let stored: Option<Self> = fs::read_to_string(path)
            .ok()
            .and_then(|text: String| serde_json::from_str(&text).ok());
        let zoom: u32 = stored.map_or(DEFAULT_ZOOM, |settings: Self| settings.zoom);
        Self {
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
        }
    }

    /// Writes the file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(folder)?;
        fs::write(path, serde_json::to_string_pretty(self)?)
    }

    /// Enlarges the interface if `direction` is positive, shrinks it if negative and
    /// restores the default if zero.
    pub fn step_zoom(&mut self, direction: i32) {
        self.zoom = match direction.signum() {
            1 => (self.zoom + ZOOM_STEP).min(MAX_ZOOM),
            -1 => self.zoom.saturating_sub(ZOOM_STEP).max(MIN_ZOOM),
            _ => DEFAULT_ZOOM,
        };
    }
}
