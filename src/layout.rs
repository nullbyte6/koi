//! Where the user placed the widgets of the window, stored as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Last column and row of a grid of three by three cells.
const LAST_CELL: u8 = 2;

/// Cell of a grid and whether the widget placed in it is shown.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Placement {
    pub column: u8,
    pub row: u8,
    pub enabled: bool,
}

impl Placement {
    /// A shown widget in the given cell.
    fn at(column: u8, row: u8) -> Self {
        Self {
            column,
            row,
            enabled: true,
        }
    }

    /// Moves to a cell, keeping it inside the grid.
    pub fn move_to(&mut self, column: u8, row: u8) {
        self.column = column.min(LAST_CELL);
        self.row = row.min(LAST_CELL);
    }
}

/// Placement of every widget. The cell of the prompt box is one of the whole window; the
/// cell of any other widget is relative to the prompt box, the middle one being inside it.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub prompt: Placement,
    pub attach: Placement,
    pub permissions: Placement,
    pub dictate: Placement,
    pub send: Placement,
    pub folder: Placement,
    pub branch: Placement,
    pub context: Placement,
}

impl Default for Layout {
    /// The prompt box at the bottom, in the middle, with its buttons inside and the pills
    /// below it.
    fn default() -> Self {
        Self {
            prompt: Placement::at(1, 2),
            attach: Placement::at(1, 1),
            permissions: Placement::at(1, 1),
            dictate: Placement::at(1, 1),
            send: Placement::at(1, 1),
            folder: Placement::at(0, 2),
            branch: Placement::at(0, 2),
            context: Placement::at(2, 2),
        }
    }
}

impl Layout {
    /// Reads the file, using the defaults if it is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        let stored: Option<Self> = fs::read_to_string(path)
            .ok()
            .and_then(|text: String| serde_json::from_str(&text).ok());
        let mut layout: Self = stored.unwrap_or_default();
        layout.keep_valid();
        layout
    }

    /// Brings every cell inside the grid and keeps shown what cannot be switched off.
    fn keep_valid(&mut self) {
        for placement in [
            &mut self.prompt,
            &mut self.attach,
            &mut self.permissions,
            &mut self.dictate,
            &mut self.send,
            &mut self.folder,
            &mut self.branch,
            &mut self.context,
        ] {
            placement.move_to(placement.column, placement.row);
        }
        self.prompt.enabled = true;
        self.send.enabled = true;
    }

    /// Writes the file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(folder)?;
        fs::write(path, serde_json::to_string_pretty(self)?)
    }
}
