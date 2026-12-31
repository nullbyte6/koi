//! Geometry of the rows inside the prompt box: each one has a left, a center and a right
//! zone, and one of them also holds the text, which takes the room the widgets leave. The
//! heights exclude the gaps between rows, which the window adds.

use koi::layout::{LAST_BOX_ROW, LAST_ZONE, ZONES};

/// Height of an untouched widget, the least height of a row.
const WIDGET_HEIGHT: f32 = 34.0;

/// Least width of the text of an untouched prompt box.
const TEXT_WIDTH: f32 = 160.0;

/// What takes room in a row. `order` sorts the items of a zone.
#[derive(Clone, Copy)]
pub struct Entry {
    pub row: u8,
    pub zone: u8,
    pub order: u16,
    pub width: f32,
    pub zoom: f32,
}

/// Where an item goes: its left edge is `offset` after the fraction `anchor` of the width.
#[derive(Clone, Copy, Default)]
pub struct Spot {
    pub anchor: f32,
    pub offset: f32,
    pub y: f32,
    pub height: f32,
    pub line: i32,
    /// Whether it moves down as the text grows.
    pub follows: bool,
}

/// Where the text goes: between the widths taken at its left and at its right.
#[derive(Clone, Copy, Default)]
pub struct TextSpot {
    pub left: f32,
    pub right: f32,
    pub y: f32,
    pub height: f32,
    pub line: i32,
}

/// The rows of the box, with a spot for each entry in the order they were given.
pub struct Rows {
    pub spots: Vec<Spot>,
    pub text: TextSpot,
    pub height: f32,
    pub lines: i32,
    pub min_width: f32,
    /// Top of the middle and of the last row, when all of them show.
    pub edges: [f32; 2],
}

/// Lays the entries out. A row without anything to show takes no room unless `all_rows`.
pub fn arrange(entries: &[Entry], text_row: u8, text_zoom: f32, all_rows: bool) -> Rows {
    let mut rows: Rows = Rows {
        spots: vec![Spot::default(); entries.len()],
        text: TextSpot::default(),
        height: 0.0,
        lines: 0,
        min_width: 0.0,
        edges: [0.0; 2],
    };
    for row in 0..=LAST_BOX_ROW {
        if row > 0 {
            rows.edges[usize::from(row - 1)] = rows.height;
        }
        let mut members: Vec<usize> = (0..entries.len())
            .filter(|&index: &usize| entries[index].row == row)
            .collect();
        members.sort_by_key(|&index: &usize| (entries[index].zone, entries[index].order));
        let widths: [f32; ZONES as usize] = zone_widths(entries, &members);
        let total: f32 = widths.iter().sum();
        let holds_text: bool = row == text_row;
        if !all_rows && !holds_text && total == 0.0 {
            continue;
        }
        let zoom: f32 = members
            .iter()
            .map(|&index: &usize| entries[index].zoom)
            .fold(if holds_text { text_zoom } else { 1.0 }, f32::max);
        let height: f32 = WIDGET_HEIGHT * zoom;
        let spot: Spot = Spot {
            y: rows.height,
            height,
            line: rows.lines,
            follows: row >= text_row,
            ..Spot::default()
        };
        place(&mut rows.spots, entries, &members, widths, holds_text, spot);
        if holds_text {
            rows.text = TextSpot {
                left: total - widths[usize::from(LAST_ZONE)],
                right: widths[usize::from(LAST_ZONE)],
                y: rows.height,
                height,
                line: rows.lines,
            };
        }
        let text_width: f32 = if holds_text {
            TEXT_WIDTH * text_zoom
        } else {
            0.0
        };
        rows.min_width = rows.min_width.max(total + text_width);
        rows.height += height;
        rows.lines += 1;
    }
    rows
}

/// Room taken by the widgets of each zone.
fn zone_widths(entries: &[Entry], members: &[usize]) -> [f32; ZONES as usize] {
    let mut widths: [f32; ZONES as usize] = [0.0; ZONES as usize];
    for &index in members {
        widths[usize::from(entries[index].zone)] += entries[index].width;
    }
    widths
}

/// Gives the members of a row their spots. Beside the text there is no center: what is not
/// in the right zone goes to its left.
fn place(
    spots: &mut [Spot],
    entries: &[Entry],
    members: &[usize],
    widths: [f32; ZONES as usize],
    holds_text: bool,
    row: Spot,
) {
    let [left, center, right]: [f32; ZONES as usize] = widths;
    let mut next: [f32; ZONES as usize] = [0.0, -center / 2.0, -right];
    if holds_text {
        next[1] = left;
    }
    for &index in members {
        let zone: u8 = entries[index].zone;
        let anchor: f32 = match zone {
            0 => 0.0,
            1 if holds_text => 0.0,
            1 => 0.5,
            _ => 1.0,
        };
        spots[index] = Spot {
            anchor,
            offset: next[usize::from(zone)],
            ..row
        };
        next[usize::from(zone)] += entries[index].width;
    }
}

/// Zone and position within it for a widget held at `x` of a row `width` wide, among the
/// `others` already placed.
pub fn drop_spot(
    others: &[Entry],
    rows: &Rows,
    row: u8,
    text_row: u8,
    x: f32,
    width: f32,
) -> (u8, usize) {
    let zone: u8 = if row == text_row {
        let middle: f32 = (rows.text.left + width - rows.text.right) / 2.0;
        if x < middle { 0 } else { LAST_ZONE }
    } else {
        let third: f32 = width / f32::from(ZONES);
        (0..LAST_ZONE)
            .find(|&zone: &u8| x < third * f32::from(zone + 1))
            .unwrap_or(LAST_ZONE)
    };
    let index: usize = others
        .iter()
        .zip(&rows.spots)
        .filter(|(other, spot): &(&Entry, &Spot)| {
            let middle: f32 = spot.anchor * width + spot.offset + other.width / 2.0;
            other.row == row && other.zone == zone && middle < x
        })
        .count();
    (zone, index)
}
