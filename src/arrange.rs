//! Connects the arranging of widgets, done while Alt is held, with the stored layout.

use std::cell::{RefCell, RefMut};
use std::path::PathBuf;
use std::rc::Rc;

use koi::layout::{Layout, Placement};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};

use crate::{AppWindow, Desk, Placed, Widget};

/// Index of the middle cell, the one inside the prompt box.
const INSIDE: usize = 4;

/// Shows the stored layout, applies the changes made to it and saves it when the
/// arranging ends.
pub fn connect(window: &AppWindow, path: PathBuf) {
    let layout: Rc<RefCell<Layout>> = Rc::new(RefCell::new(Layout::load(&path)));
    show(window, &layout.borrow());

    let window_handle: Weak<AppWindow> = window.as_weak();
    let placed: Rc<RefCell<Layout>> = layout.clone();
    window
        .global::<Desk>()
        .on_place(move |widget: Widget, column: i32, row: i32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            let mut layout: RefMut<'_, Layout> = placed.borrow_mut();
            let column: u8 = u8::try_from(column).unwrap_or(0);
            let row: u8 = u8::try_from(row).unwrap_or(0);
            if widget == Widget::Player {
                layout.move_player(column, row);
            } else {
                placement(&mut layout, widget).move_to(column, row);
            }
            show(&window, &layout);
        });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let toggled: Rc<RefCell<Layout>> = layout.clone();
    window.global::<Desk>().on_toggle(move |widget: Widget| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if matches!(widget, Widget::Prompt | Widget::Send) {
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
            let mut layout: RefMut<'_, Layout> = resized.borrow_mut();
            placement(&mut layout, widget).resize(direction);
            show(&window, &layout);
        });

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

/// The placement of a widget in the layout.
fn placement(layout: &mut Layout, widget: Widget) -> &mut Placement {
    match widget {
        Widget::Prompt => &mut layout.prompt,
        Widget::Attach => &mut layout.attach,
        Widget::Permissions => &mut layout.permissions,
        Widget::Dictate => &mut layout.dictate,
        Widget::Send => &mut layout.send,
        Widget::Folder => &mut layout.folder,
        Widget::Branch => &mut layout.branch,
        Widget::Context => &mut layout.context,
        Widget::Player => &mut layout.player,
    }
}

/// Places the widgets of the window as the layout says. Inside the prompt box, attaching
/// goes before the text, everything else after it, and they all scale with the box.
fn show(window: &AppWindow, layout: &Layout) {
    let widgets: [(Widget, Placement); 7] = [
        (Widget::Attach, layout.attach),
        (Widget::Permissions, layout.permissions),
        (Widget::Dictate, layout.dictate),
        (Widget::Send, layout.send),
        (Widget::Folder, layout.folder),
        (Widget::Branch, layout.branch),
        (Widget::Context, layout.context),
    ];
    let mut before_text: Vec<Placed> = Vec::new();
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
        if cell == INSIDE && widget == Widget::Attach {
            before_text.push(placed);
        } else {
            cells[cell].push(placed);
        }
    }

    let desk: Desk<'_> = window.global::<Desk>();
    desk.set_column(layout.prompt.column.into());
    desk.set_row(layout.prompt.row.into());
    desk.set_prompt_zoom(zoom(layout.prompt));
    desk.set_start_widgets(model(before_text));
    desk.set_player(Placed {
        widget: Widget::Player,
        enabled: layout.player.enabled,
        zoom: zoom(layout.player),
    });
    let (player_column, player_row): (u8, u8) = layout.player_position();
    desk.set_player_column(player_column.into());
    desk.set_player_row(player_row.into());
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
