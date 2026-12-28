//! Connects the arranging of widgets, done while Alt is held, with the stored layout.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use koi::layout::Layout;
use slint::{ComponentHandle, Weak};

use crate::{AppWindow, Desk, Widget};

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
            let mut layout: std::cell::RefMut<'_, Layout> = placed.borrow_mut();
            let column: u8 = u8::try_from(column).unwrap_or(0);
            let row: u8 = u8::try_from(row).unwrap_or(0);
            match widget {
                Widget::Prompt => layout.prompt.move_to(column, row),
            }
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

/// Places the widgets of the window as the layout says.
fn show(window: &AppWindow, layout: &Layout) {
    let desk: Desk<'_> = window.global::<Desk>();
    desk.set_column(layout.prompt.column.into());
    desk.set_row(layout.prompt.row.into());
}
