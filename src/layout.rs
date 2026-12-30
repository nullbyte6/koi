//! Where the user placed the widgets of the window, stored as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Last column and row of a grid of three by three cells.
const LAST_CELL: u8 = 2;

/// Columns of the single row inside the prompt box.
pub const BOX_COLUMNS: u8 = 8;

/// Parts into which each side of a cell is split to place the player.
const SPOTS: u8 = 3;

/// Smallest size of a widget, in percent.
const MIN_SIZE: u32 = 70;

/// Largest size of a widget, in percent.
const MAX_SIZE: u32 = 160;

/// Size of an untouched widget, in percent.
const DEFAULT_SIZE: u32 = 100;

/// Change applied by one resizing step, in percent.
const SIZE_STEP: u32 = 10;

/// Cell of a grid, size in percent, column inside the prompt box and whether the widget
/// placed in it is shown.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Placement {
    pub column: u8,
    pub row: u8,
    pub enabled: bool,
    #[serde(default = "default_size")]
    pub size: u32,
    #[serde(default)]
    pub box_column: Option<u8>,
}

/// Size given to a widget stored without one.
fn default_size() -> u32 {
    DEFAULT_SIZE
}

impl Placement {
    /// A shown widget in the given cell.
    fn at(column: u8, row: u8) -> Self {
        Self {
            column,
            row,
            enabled: true,
            size: DEFAULT_SIZE,
            box_column: None,
        }
    }

    /// Moves to a cell, keeping it inside the grid.
    pub fn move_to(&mut self, column: u8, row: u8) {
        self.column = column.min(LAST_CELL);
        self.row = row.min(LAST_CELL);
    }

    /// Moves to a column inside the prompt box, keeping it inside the row.
    pub fn move_within_box(&mut self, column: u8) {
        self.box_column = Some(column.min(BOX_COLUMNS - 1));
    }

    /// Enlarges the widget if `direction` is positive and shrinks it if negative.
    pub fn resize(&mut self, direction: i32) {
        self.size = match direction.signum() {
            1 => (self.size + SIZE_STEP).min(MAX_SIZE),
            -1 => self.size.saturating_sub(SIZE_STEP).max(MIN_SIZE),
            _ => self.size,
        };
    }
}

/// Part of a cell, one of three by three, where the player sits.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Spot {
    pub column: u8,
    pub row: u8,
}

/// Placement of every widget. The cells of the prompt box, the player, the messages and the
/// button of the live mode are ones of the whole window, of which the messages only use the
/// column; the cell of any other widget is relative to the prompt box, the middle one being
/// inside it.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub prompt: Placement,
    pub attach: Placement,
    pub permissions: Placement,
    pub dictate: Placement,
    pub send: Placement,
    pub folder: Placement,
    pub context: Placement,
    pub player: Placement,
    pub chat: Placement,
    pub player_spot: Spot,
    pub live: Placement,
}

impl Default for Layout {
    /// The prompt box at the bottom, in the middle, with its buttons inside and the pills
    /// below it, the messages in the middle column and the player at the right.
    fn default() -> Self {
        Self {
            prompt: Placement::at(1, 2),
            attach: Placement::at(1, 1),
            permissions: Placement::at(1, 1),
            dictate: Placement::at(1, 1),
            send: Placement::at(1, 1),
            folder: Placement::at(0, 2),
            context: Placement::at(2, 2),
            player: Placement::at(2, 1),
            chat: Placement::at(1, 1),
            player_spot: Spot { column: 2, row: 1 },
            live: Placement::at(1, 2),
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

    /// Brings every cell and size within bounds and keeps shown what cannot be switched off.
    fn keep_valid(&mut self) {
        for placement in [
            &mut self.prompt,
            &mut self.attach,
            &mut self.permissions,
            &mut self.dictate,
            &mut self.send,
            &mut self.folder,
            &mut self.context,
            &mut self.player,
            &mut self.chat,
            &mut self.live,
        ] {
            placement.move_to(placement.column, placement.row);
            placement.size = placement.size.clamp(MIN_SIZE, MAX_SIZE);
            placement.box_column = placement
                .box_column
                .map(|column: u8| column.min(BOX_COLUMNS - 1));
        }
        self.player_spot.column = self.player_spot.column.min(SPOTS - 1);
        self.player_spot.row = self.player_spot.row.min(SPOTS - 1);
        self.prompt.enabled = true;
        self.send.enabled = true;
        self.live.enabled = true;
    }

    /// Column and row of the player among the nine by nine places of the window.
    pub fn player_position(&self) -> (u8, u8) {
        (
            self.player.column * SPOTS + self.player_spot.column,
            self.player.row * SPOTS + self.player_spot.row,
        )
    }

    /// Moves the player to one of those places, keeping it inside the window.
    pub fn move_player(&mut self, column: u8, row: u8) {
        let last: u8 = (LAST_CELL + 1) * SPOTS - 1;
        let (column, row): (u8, u8) = (column.min(last), row.min(last));
        self.player.move_to(column / SPOTS, row / SPOTS);
        self.player_spot = Spot {
            column: column % SPOTS,
            row: row % SPOTS,
        };
    }

    /// Writes the file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(folder)?;
        fs::write(path, serde_json::to_string_pretty(self)?)
    }
}
