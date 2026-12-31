//! Where the user placed the widgets of the window, stored as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Last column and row of a grid of three by three cells.
const LAST_CELL: u8 = 2;

/// Columns of each row in the layouts stored before the rows had three zones.
const OLD_BOX_COLUMNS: u32 = 8;

/// Zones of a row inside the prompt box: left, center and right.
pub const ZONES: u8 = 3;

/// Last zone of a row inside the prompt box.
pub const LAST_ZONE: u8 = ZONES - 1;

/// Last edge of the window the sidebar can sit on: left, right, top and bottom.
const LAST_EDGE: u8 = 3;

/// Row inside the prompt box that holds the text of an untouched layout.
pub const TEXT_ROW: u8 = 1;

/// Last row inside the prompt box, the one below the text.
pub const LAST_BOX_ROW: u8 = 2;

/// Smallest size of a widget, in percent.
const MIN_SIZE: u32 = 70;

/// Largest size of a widget, in percent.
const MAX_SIZE: u32 = 160;

/// Size of an untouched widget, in percent.
const DEFAULT_SIZE: u32 = 100;

/// Change applied by one resizing step, in percent.
const SIZE_STEP: u32 = 10;

/// Cell of a grid, size in percent, row, zone and order inside the prompt box and whether the
/// widget placed in it is shown. `box_column` is only read, from older layouts.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Placement {
    pub column: u8,
    pub row: u8,
    pub enabled: bool,
    #[serde(default = "default_size")]
    pub size: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_column: Option<u8>,
    #[serde(default)]
    pub box_zone: Option<u8>,
    #[serde(default)]
    pub box_order: u8,
    #[serde(default = "default_box_row")]
    pub box_row: u8,
}

/// Size given to a widget stored without one.
fn default_size() -> u32 {
    DEFAULT_SIZE
}

/// Row inside the prompt box given to a widget stored without one.
fn default_box_row() -> u8 {
    TEXT_ROW
}

impl Default for Placement {
    /// Inside the prompt box, at the left of the row below the text.
    fn default() -> Self {
        Self {
            box_zone: Some(0),
            box_row: LAST_BOX_ROW,
            ..Self::at(1, 1)
        }
    }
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
            box_zone: None,
            box_order: 0,
            box_row: TEXT_ROW,
        }
    }

    /// Moves to a cell, keeping it inside the grid.
    pub fn move_to(&mut self, column: u8, row: u8) {
        self.column = column.min(LAST_CELL);
        self.row = row.min(LAST_CELL);
    }

    /// Zone inside the prompt box, `untouched` being the one of a widget never moved in it.
    pub fn zone(&self, untouched: u8) -> u8 {
        let old: Option<u8> = self.box_column.map(|column: u8| {
            u8::try_from(u32::from(column) * u32::from(ZONES) / OLD_BOX_COLUMNS)
                .unwrap_or(LAST_ZONE)
        });
        self.box_zone.or(old).unwrap_or(untouched).min(LAST_ZONE)
    }

    /// Position among the widgets of its zone.
    pub fn order(&self) -> u8 {
        match self.box_zone {
            Some(_) => self.box_order,
            None => self.box_column.unwrap_or(0),
        }
    }

    /// Moves inside the prompt box, keeping it inside its rows and zones.
    pub fn move_within_box(&mut self, row: u8, zone: u8, order: u8) {
        self.box_row = row.min(LAST_BOX_ROW);
        self.box_zone = Some(zone.min(LAST_ZONE));
        self.box_order = order;
        self.box_column = None;
    }

    /// Enlarges the widget if `direction` is positive and shrinks it if negative.
    pub fn resize(&mut self, direction: i32) {
        self.size = resized(self.size, direction);
    }
}

/// Lowest center that a piece of the player can take, above the prompt box.
const PIECE_LOWEST: f32 = 68.0;

/// Height of the center of a piece of the player that was never moved.
const PIECE_MIDDLE: f32 = 34.0;

/// Where a piece of the player sits in its card and its size in percent. `x` is a fraction
/// of the width of the card and `y` a height in pixels of an unscaled card.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Piece {
    pub x: f32,
    pub y: f32,
    pub size: u32,
}

impl Piece {
    /// A piece in the middle of the height of the card.
    fn at(x: f32, size: u32) -> Self {
        Self {
            x,
            y: PIECE_MIDDLE,
            size,
        }
    }

    /// Moves to a place, keeping its center inside the card.
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.x = x.clamp(0.0, 1.0);
        self.y = y.clamp(0.0, PIECE_LOWEST);
    }

    /// Enlarges the piece if `direction` is positive and shrinks it if negative.
    pub fn resize(&mut self, direction: i32) {
        self.size = resized(self.size, direction);
    }
}

/// A size one step larger if `direction` is positive and smaller if negative.
fn resized(size: u32, direction: i32) -> u32 {
    match direction.signum() {
        1 => (size + SIZE_STEP).min(MAX_SIZE),
        -1 => size.saturating_sub(SIZE_STEP).max(MIN_SIZE),
        _ => size,
    }
}

/// Placement of every widget. The cells of the prompt box, the messages and the
/// button of the live mode are ones of the whole window, of which the messages only use the
/// column; the cell of any other widget is relative to the prompt box, the middle one being
/// inside it. The buttons of the theme and the history take a cell of the window too, the
/// middle one being inside the sidebar, whose edge is `rail`.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub prompt: Placement,
    pub attach: Placement,
    pub permissions: Placement,
    pub incognito: Placement,
    pub dictate: Placement,
    pub send: Placement,
    pub folder: Placement,
    pub context: Placement,
    pub player: Placement,
    pub chat: Placement,
    pub player_pieces: [Piece; 5],
    pub live: Placement,
    pub text_row: u8,
    pub rail: u8,
    pub theme: Placement,
    pub history: Placement,
}

impl Default for Layout {
    /// The prompt box at the bottom, in the middle, with its buttons inside and the pills
    /// below it, the messages in the middle column and, in the card of the player, the cover,
    /// the names and the buttons from left to right.
    fn default() -> Self {
        Self {
            prompt: Placement::at(1, 2),
            attach: Placement::at(1, 1),
            permissions: Placement::at(1, 1),
            incognito: Placement::at(1, 1),
            dictate: Placement::at(1, 1),
            send: Placement::at(1, 1),
            folder: Placement::at(0, 2),
            context: Placement::at(2, 2),
            player: Placement::at(2, 1),
            chat: Placement::at(1, 1),
            player_pieces: [
                Piece::at(0.096, DEFAULT_SIZE),
                Piece::at(0.192, DEFAULT_SIZE),
                Piece::at(0.671, 85),
                Piece::at(0.796, DEFAULT_SIZE),
                Piece::at(0.921, 85),
            ],
            live: Placement::at(1, 2),
            text_row: TEXT_ROW,
            rail: 0,
            theme: Placement::at(2, 0),
            history: Placement::at(1, 1),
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
            &mut self.incognito,
            &mut self.dictate,
            &mut self.send,
            &mut self.folder,
            &mut self.context,
            &mut self.player,
            &mut self.chat,
            &mut self.live,
            &mut self.theme,
            &mut self.history,
        ] {
            placement.move_to(placement.column, placement.row);
            placement.size = placement.size.clamp(MIN_SIZE, MAX_SIZE);
            placement.box_row = placement.box_row.min(LAST_BOX_ROW);
        }
        for piece in &mut self.player_pieces {
            piece.move_to(piece.x, piece.y);
            piece.size = piece.size.clamp(MIN_SIZE, MAX_SIZE);
        }
        self.text_row = self.text_row.min(LAST_BOX_ROW);
        self.rail = self.rail.min(LAST_EDGE);
        self.prompt.enabled = true;
        self.send.enabled = true;
        self.live.enabled = true;
    }

    /// Writes the file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(folder)?;
        fs::write(path, serde_json::to_string_pretty(self)?)
    }
}
