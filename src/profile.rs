//! Profiles of the customization: each keeps the layout of the window and the preferences
//! that change its look, in its own folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::layout::Layout;
use crate::settings::Settings;

/// Number of profiles that can be kept.
pub const SLOTS: usize = 3;

/// File of a profile with its preferences.
const PREFERENCES_FILE: &str = "profile.json";

/// File with the layout, both of the window and of a profile.
const LAYOUT_FILE: &str = "layout.json";

/// Fields of the settings that belong to a profile. The rest, such as the language, the
/// models, the permissions or the memory, are shared by all of them.
const PROFILE_FIELDS: [&str; 21] = [
    "appearance",
    "last_dark",
    "color_theme",
    "accent",
    "custom_accent",
    "font",
    "code_font",
    "fact_font",
    "text_size",
    "code_size",
    "fact_size",
    "header",
    "fun_facts",
    "roundness",
    "density",
    "box_width",
    "chat_width",
    "placeholder",
    "ripples",
    "koi",
    "commands",
];

/// The profiles stored next to the layout in use.
pub struct Profiles {
    json: PathBuf,
}

impl Profiles {
    /// Profiles of the folder with the JSON files of the application.
    pub fn new(json: PathBuf) -> Self {
        Self { json }
    }

    /// File with the layout in use.
    fn current_layout(&self) -> PathBuf {
        self.json.join(LAYOUT_FILE)
    }

    /// Folder of the profile at `slot`, the first one being 0.
    fn folder(&self, slot: usize) -> PathBuf {
        self.json.join("profiles").join((slot + 1).to_string())
    }

    /// Whether something is saved at `slot`.
    pub fn is_saved(&self, slot: usize) -> bool {
        self.folder(slot).join(PREFERENCES_FILE).is_file()
    }

    /// Keeps the layout in use and the look of `settings` at `slot`, replacing what it had.
    pub fn save(&self, slot: usize, settings: &Settings) -> io::Result<()> {
        let folder: PathBuf = self.folder(slot);
        Layout::load(&self.current_layout()).save(&folder.join(LAYOUT_FILE))?;
        let mut fields: Map<String, Value> = fields_of(settings)?;
        fields.retain(|name: &String, _: &mut Value| PROFILE_FIELDS.contains(&name.as_str()));
        let text: String = serde_json::to_string_pretty(&fields)?;
        fs::write(folder.join(PREFERENCES_FILE), text)
    }

    /// Makes the layout of the profile at `slot` the one in use and gives `settings` with
    /// its look. Nothing changes if the profile cannot be read.
    pub fn load(&self, slot: usize, settings: &Settings) -> io::Result<Settings> {
        let folder: PathBuf = self.folder(slot);
        let layout: Layout = serde_json::from_str(&read(&folder.join(LAYOUT_FILE))?)?;
        let stored: Map<String, Value> =
            serde_json::from_str(&read(&folder.join(PREFERENCES_FILE))?)?;
        let mut fields: Map<String, Value> = fields_of(settings)?;
        fields.extend(
            stored
                .into_iter()
                .filter(|(name, _): &(String, Value)| PROFILE_FIELDS.contains(&name.as_str())),
        );
        let loaded: Settings = serde_json::from_value(Value::Object(fields))?;
        layout.save(&self.current_layout())?;
        Ok(loaded.kept_valid())
    }

    /// Removes the profile at `slot`, if there is one.
    pub fn delete(&self, slot: usize) -> io::Result<()> {
        match fs::remove_dir_all(self.folder(slot)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// The settings as the fields of a JSON object.
fn fields_of(settings: &Settings) -> io::Result<Map<String, Value>> {
    Ok(serde_json::from_value(serde_json::to_value(settings)?)?)
}

/// Reads a file of a profile, naming it if that fails.
fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map_err(|error: io::Error| {
        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    })
}
