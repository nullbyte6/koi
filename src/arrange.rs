//! Connects the arranging of widgets, done while Alt is held, with the stored layout.

use std::cell::{RefCell, RefMut};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use koi::layout::{BOX_COLUMNS, Layout, Piece, Placement, TEXT_ROW};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};

use crate::{AppWindow, Desk, PiecePlace, Placed, Widget};

/// Index of the middle cell, the one inside the prompt box.
const INSIDE: usize = 4;

/// Shows the stored layout, applies the changes made to it and saves it when the
/// arranging ends.
pub fn connect(window: &AppWindow, path: PathBuf) {
    let layout: Rc<RefCell<Layout>> = Rc::new(RefCell::new(Layout::load(&path)));
    show(window, &layout.borrow());

    let window_handle: Weak<AppWindow> = window.as_weak();
    let placed: Rc<RefCell<Layout>> = layout.clone();
    window.global::<Desk>().on_place(
        move |widget: Widget, column: i32, row: i32, box_column: i32, box_row: i32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            let mut layout: RefMut<'_, Layout> = placed.borrow_mut();
            let column: u8 = u8::try_from(column).unwrap_or(0);
            let row: u8 = u8::try_from(row).unwrap_or(0);
            let box_column: u8 = u8::try_from(box_column).unwrap_or(0);
            let box_row: u8 = u8::try_from(box_row).unwrap_or(TEXT_ROW);
            let moved: &mut Placement = placement(&mut layout, widget);
            moved.move_to(column, row);
            moved.move_within_box(box_column, box_row);
            show(&window, &layout);
        },
    );

    let window_handle: Weak<AppWindow> = window.as_weak();
    let toggled: Rc<RefCell<Layout>> = layout.clone();
    window.global::<Desk>().on_toggle(move |widget: Widget| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if matches!(
            widget,
            Widget::Prompt | Widget::Send | Widget::Chat | Widget::Live
        ) {
            return;
        }
        let mut layout: RefMut<'_, Layout> = toggled.borrow_mut();
        let chosen: &mut Placement = placement(&mut layout, widget);
        chosen.enabled = !chosen.enabled;
        show(&window, &layout);
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let resized: Rc<RefCell<Layout>> = layout.clone();
    window
        .global::<Desk>()
        .on_resize(move |widget: Widget, direction: i32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            if widget == Widget::Chat {
                return;
            }
            let mut layout: RefMut<'_, Layout> = resized.borrow_mut();
            placement(&mut layout, widget).resize(direction);
            show(&window, &layout);
        });

    connect_pieces(window, layout.clone());

    let window_handle: Weak<AppWindow> = window.as_weak();
    window.global::<Desk>().on_keep(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if let Err(error) = layout.borrow().save(&path) {
            window.set_error_text(format!("Could not save the layout: {error}").into());
        }
    });
}

/// Moves and resizes the pieces of the player.
fn connect_pieces(window: &AppWindow, layout: Rc<RefCell<Layout>>) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let moved: Rc<RefCell<Layout>> = layout.clone();
    window
        .global::<Desk>()
        .on_move_piece(move |index: i32, x: f32, y: f32| {
            change_piece(&window_handle, &moved, index, |piece: &mut Piece| {
                piece.move_to(x, y)
            });
        });

    let window_handle: Weak<AppWindow> = window.as_weak();
    window
        .global::<Desk>()
        .on_resize_piece(move |index: i32, direction: i32| {
            change_piece(&window_handle, &layout, index, |piece: &mut Piece| {
                piece.resize(direction)
            });
        });
}

/// Applies a change to one piece of the player and shows the layout.
fn change_piece(
    window: &Weak<AppWindow>,
    layout: &RefCell<Layout>,
    index: i32,
    change: impl FnOnce(&mut Piece),
) {
    let Some(window) = window.upgrade() else {
        return;
    };
    let mut layout: RefMut<'_, Layout> = layout.borrow_mut();
    let index: usize = usize::try_from(index).unwrap_or(0);
    if let Some(piece) = layout.player_pieces.get_mut(index) {
        change(piece);
    }
    show(&window, &layout);
}

/// The placement of a widget in the layout.
fn placement(layout: &mut Layout, widget: Widget) -> &mut Placement {
    match widget {
        Widget::Prompt => &mut layout.prompt,
        Widget::Attach => &mut layout.attach,
        Widget::Permissions => &mut layout.permissions,
        Widget::Dictate => &mut layout.dictate,
        Widget::Send => &mut layout.send,
        Widget::Folder => &mut layout.folder,
        Widget::Context => &mut layout.context,
        Widget::Player => &mut layout.player,
        Widget::Chat => &mut layout.chat,
        Widget::Live => &mut layout.live,
    }
}

/// Column inside the prompt box. A widget never moved within it takes the first one if it
/// attaches files and the last one otherwise.
fn box_column(widget: Widget, placement: Placement) -> u8 {
    let untouched: u8 = if widget == Widget::Attach {
        0
    } else {
        BOX_COLUMNS - 1
    };
    placement.box_column.unwrap_or(untouched)
}

/// The widest run of columns inside the prompt box that holds no widget, where the text
/// goes. The first one wins a tie.
fn text_columns(taken: &[u8]) -> Range<u8> {
    let mut widest: Range<u8> = 0..0;
    let mut start: u8 = 0;
    for column in 0..=BOX_COLUMNS {
        if column == BOX_COLUMNS || taken.contains(&column) {
            if column - start > widest.end - widest.start {
                widest = start..column;
            }
            start = column + 1;
        }
    }
    widest
}

/// A widget inside the prompt box with its column and row in it.
struct Boxed {
    column: u8,
    row: u8,
    placed: Placed,
}

/// Widgets of the row of the text, split into the ones before it and the ones after it.
fn beside_text(widgets: &[Boxed]) -> (Vec<Placed>, Vec<Placed>) {
    let row: Vec<&Boxed> = widgets
        .iter()
        .filter(|boxed: &&Boxed| boxed.row == TEXT_ROW)
        .collect();
    let taken: Vec<u8> = row.iter().map(|boxed: &&Boxed| boxed.column).collect();
    let text_start: u8 = text_columns(&taken).start;
    let mut before: Vec<Placed> = Vec::new();
    let mut after: Vec<Placed> = Vec::new();
    for boxed in row {
        if boxed.column < text_start {
            before.push(boxed.placed.clone());
        } else {
            after.push(boxed.placed.clone());
        }
    }
    (before, after)
}

/// Widgets of a row above or below the text: the group of the left half of the columns and
/// the group of the right half.
fn box_sides(widgets: &[Boxed], row: u8) -> ModelRc<ModelRc<Placed>> {
    let mut sides: [Vec<Placed>; 2] = Default::default();
    for boxed in widgets.iter().filter(|boxed: &&Boxed| boxed.row == row) {
        let side: usize = usize::from(boxed.column >= BOX_COLUMNS / 2);
        sides[side].push(boxed.placed.clone());
    }
    let sides: Vec<ModelRc<Placed>> = sides.into_iter().map(model).collect();
    ModelRc::new(VecModel::from(sides))
}

/// Places the widgets of the window as the layout says. Inside the prompt box they follow
/// the order of their columns, above, beside or below the text, and they all scale with
/// the box.
fn show(window: &AppWindow, layout: &Layout) {
    let widgets: [(Widget, Placement); 6] = [
        (Widget::Attach, layout.attach),
        (Widget::Permissions, layout.permissions),
        (Widget::Dictate, layout.dictate),
        (Widget::Send, layout.send),
        (Widget::Folder, layout.folder),
        (Widget::Context, layout.context),
    ];
    let mut inside: Vec<Boxed> = Vec::new();
    let mut cells: [Vec<Placed>; 9] = Default::default();
    for (widget, placement) in widgets {
        let cell: usize = usize::from(placement.row) * 3 + usize::from(placement.column);
        let box_zoom: f32 = if cell == INSIDE {
            zoom(layout.prompt)
        } else {
            1.0
        };
        let placed: Placed = Placed {
            widget,
            enabled: placement.enabled,
            zoom: zoom(placement) * box_zoom,
        };
        if cell == INSIDE {
            inside.push(Boxed {
                column: box_column(widget, placement),
                row: placement.box_row,
                placed,
            });
        } else {
            cells[cell].push(placed);
        }
    }

    inside.sort_by_key(|boxed: &Boxed| boxed.column);
    let (before_text, after_text): (Vec<Placed>, Vec<Placed>) = beside_text(&inside);
    cells[INSIDE] = after_text;

    let desk: Desk<'_> = window.global::<Desk>();
    desk.set_column(layout.prompt.column.into());
    desk.set_row(layout.prompt.row.into());
    desk.set_chat_column(layout.chat.column.into());
    desk.set_prompt_zoom(zoom(layout.prompt));
    desk.set_start_widgets(model(before_text));
    desk.set_above_widgets(box_sides(&inside, TEXT_ROW - 1));
    desk.set_below_widgets(box_sides(&inside, TEXT_ROW + 1));
    desk.set_player(Placed {
        widget: Widget::Player,
        enabled: layout.player.enabled,
        zoom: zoom(layout.player),
    });
    desk.set_live(Placed {
        widget: Widget::Live,
        enabled: true,
        zoom: zoom(layout.live),
    });
    desk.set_live_column(layout.live.column.into());
    desk.set_live_row(layout.live.row.into());
    let pieces: Vec<PiecePlace> = layout
        .player_pieces
        .iter()
        .map(|piece: &Piece| PiecePlace {
            x: piece.x,
            y: piece.y,
            zoom: piece.size as f32 / 100.0,
        })
        .collect();
    desk.set_player_pieces(ModelRc::new(VecModel::from(pieces)));
    let cells: Vec<ModelRc<Placed>> = cells.into_iter().map(model).collect();
    desk.set_cells(ModelRc::new(VecModel::from(cells)));
}

/// Factor by which the size of a placement scales its widget.
fn zoom(placement: Placement) -> f32 {
    placement.size as f32 / 100.0
}

/// A list the window can show.
fn model(widgets: Vec<Placed>) -> ModelRc<Placed> {
    ModelRc::new(VecModel::from(widgets))
}
