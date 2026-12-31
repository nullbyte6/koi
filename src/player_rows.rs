//! Rows of the card of the player, laid out like the ones of the prompt box: the names are
//! its text, which takes the room that the cover and the buttons leave.

use koi::layout::{PLAYER_NAMES, PLAYER_WIDGETS, Placement};

use crate::arrange;
use crate::box_rows::{self, Entry, Rows};

/// Width and height of each widget of an untouched card, in the order of the layout. The
/// names have no width of their own.
const SIZES: [(f32, f32); PLAYER_WIDGETS] = [
    (60.0, 52.0),
    (0.0, 48.0),
    (36.0, 30.0),
    (44.0, 38.0),
    (36.0, 30.0),
];

/// Height that the zoom of an entry of a row is relative to.
const ROW_HEIGHT: f32 = 34.0;

/// A widget held over the card: in which row the pointer has it and at which `x` of a row
/// `width` wide.
#[derive(Clone, Copy)]
pub struct Hold {
    pub index: usize,
    pub row: u8,
    pub x: f32,
    pub width: f32,
}

/// Rows of the card with the held widget where the pointer has it, along with the widget and
/// the entry of each spot, and the row of the names.
pub struct Plan {
    pub rows: Rows,
    pub indices: Vec<usize>,
    pub entries: Vec<Entry>,
    pub names_row: u8,
}

/// Factor by which a widget of the card is scaled.
pub fn zoom(widget: Placement, card_zoom: f32) -> f32 {
    widget.size as f32 / 100.0 * card_zoom
}

/// Width that a widget of the card takes in its row.
pub fn width(index: usize, widget: Placement, card_zoom: f32) -> f32 {
    SIZES[index].0 * zoom(widget, card_zoom)
}

/// Lays the widgets out, leaving room for the held one where it would be dropped.
pub fn plan(
    widgets: &[Placement; PLAYER_WIDGETS],
    card_zoom: f32,
    hold: Option<Hold>,
    all_rows: bool,
) -> Plan {
    let names_row: u8 = hold
        .filter(|hold: &Hold| hold.index == PLAYER_NAMES)
        .map_or(widgets[PLAYER_NAMES].box_row, |hold: Hold| hold.row);
    let names_zoom: f32 =
        SIZES[PLAYER_NAMES].1 * zoom(widgets[PLAYER_NAMES], card_zoom) / ROW_HEIGHT;
    let entry = |index: usize, row: u8, zone: u8, order: u16| Entry {
        row,
        zone,
        order,
        width: width(index, widgets[index], card_zoom),
        zoom: SIZES[index].1 * zoom(widgets[index], card_zoom) / ROW_HEIGHT,
    };
    let mut indices: Vec<usize> = (0..PLAYER_WIDGETS)
        .filter(|&index: &usize| {
            index != PLAYER_NAMES && hold.is_none_or(|hold: Hold| hold.index != index)
        })
        .collect();
    let mut entries: Vec<Entry> = indices
        .iter()
        .map(|&index: &usize| {
            let widget: Placement = widgets[index];
            entry(index, widget.box_row, widget.zone(0), widget.order().into())
        })
        .collect();
    arrange::rank(&mut entries);
    if let Some(hold) = hold.filter(|hold: &Hold| hold.index != PLAYER_NAMES) {
        let others: Rows = box_rows::arrange(&entries, names_row, names_zoom, all_rows);
        let (zone, position): (u8, usize) =
            box_rows::drop_spot(&entries, &others, hold.row, names_row, hold.x, hold.width);
        let order: u16 = u16::try_from(position * 2).unwrap_or(u16::MAX);
        entries.push(entry(hold.index, hold.row, zone, order));
        indices.push(hold.index);
    }
    let rows: Rows = box_rows::arrange(&entries, names_row, names_zoom, all_rows);
    Plan {
        rows,
        indices,
        entries,
        names_row,
    }
}

/// Leaves the held widget where the pointer has it, renumbering the zone that takes it.
pub fn drop_widget(widgets: &mut [Placement; PLAYER_WIDGETS], card_zoom: f32, hold: Hold) {
    if hold.index == PLAYER_NAMES {
        let names: &mut Placement = &mut widgets[PLAYER_NAMES];
        names.move_within_box(hold.row, names.zone(0), names.order());
        return;
    }
    let plan: Plan = plan(widgets, card_zoom, Some(hold), true);
    let Some(taken) = plan.indices.iter().position(|&index| index == hold.index) else {
        return;
    };
    let taken: Entry = plan.entries[taken];
    let mut zone: Vec<(u16, usize)> = plan
        .indices
        .iter()
        .zip(&plan.entries)
        .filter(|(_, entry): &(&usize, &Entry)| entry.row == taken.row && entry.zone == taken.zone)
        .map(|(&index, entry): (&usize, &Entry)| (entry.order, index))
        .collect();
    zone.sort_by_key(|&(order, _): &(u16, usize)| order);
    for (order, (_, index)) in zone.into_iter().enumerate() {
        let order: u8 = u8::try_from(order).unwrap_or(u8::MAX);
        widgets[index].move_within_box(taken.row, taken.zone, order);
    }
}
