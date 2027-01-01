//! Connects the arranging of widgets, done while Alt is held, with the stored layout.

use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use koi::layout::{LAST_ZONE, Layout, PLAYER_WIDGETS, Placement};
use koi::settings::Settings;
use koi::user_command::UserCommand;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::box_rows::{self, Entry, Rows};
use crate::player_rows;
use crate::{AppWindow, BoxItem, BoxText, Desk, Placed, Widget};

/// Index of the middle cell, the one inside the prompt box.
const INSIDE: usize = 4;

/// A widget and, for a button, the position of its command.
type Key = (i32, i32);

/// A widget held over the window and where the pointer has it: whether over the prompt box,
/// in which of its rows, and at which `x` of a row `width` wide.
#[derive(Clone, Copy)]
struct Hold {
    widget: Widget,
    command: i32,
    size: f32,
    zoom: f32,
    inside: bool,
    row: u8,
    x: f32,
    width: f32,
}

/// The stored layout, the settings, which hold where the buttons of the commands are, and
/// what the rows of the prompt box and of the player are drawn from: the measured widths of
/// the widgets, the widget held over them and the lists the window shows, kept so that
/// widgets slide.
#[derive(Clone)]
struct Arrangement {
    layout: Rc<RefCell<Layout>>,
    settings: Rc<RefCell<Settings>>,
    widths: Rc<RefCell<HashMap<Key, f32>>>,
    hold: Rc<RefCell<Option<Hold>>>,
    items: Rc<VecModel<BoxItem>>,
    player_hold: Rc<RefCell<Option<player_rows::Hold>>>,
    player_items: Rc<VecModel<BoxItem>>,
    cells: [Rc<VecModel<Placed>>; 9],
    pending: Rc<Timer>,
}

impl Arrangement {
    /// Places the widgets on the window.
    fn show(&self, window: &AppWindow) {
        show(
            window,
            &self.layout.borrow(),
            &self.settings.borrow().commands,
            &self.cells,
        );
        self.arrange_box(window);
        self.arrange_player(window);
    }

    /// Places the widgets inside the card of the player.
    fn arrange_player(&self, window: &AppWindow) {
        let layout: Ref<'_, Layout> = self.layout.borrow();
        let card_zoom: f32 = zoom(layout.player);
        let desk: Desk<'_> = window.global::<Desk>();
        let plan: player_rows::Plan = player_rows::plan(
            &layout.player_widgets,
            card_zoom,
            *self.player_hold.borrow(),
            desk.get_arranging(),
        );
        for (index, &widget) in layout.player_widgets.iter().enumerate() {
            let mut item: BoxItem = self.player_items.row_data(index).unwrap_or_default();
            item.placed.zoom = player_rows::zoom(widget, card_zoom);
            item.width = player_rows::width(index, widget, card_zoom);
            let spot: Option<usize> = plan.indices.iter().position(|&other| other == index);
            if let Some(spot) = spot.map(|found: usize| plan.rows.spots[found]) {
                item.anchor = spot.anchor;
                item.offset = spot.offset;
                item.y = spot.y;
                item.height = spot.height;
                item.line = spot.line;
            }
            if self.player_items.row_data(index).as_ref() != Some(&item) {
                self.player_items.set_row_data(index, item);
            }
        }
        let rows: Rows = plan.rows;
        desk.set_player_text(BoxText {
            left: rows.text.left,
            right: rows.text.right,
            y: rows.text.y,
            height: rows.text.height,
            line: rows.text.line,
        });
        desk.set_player_text_row(plan.names_row.into());
        desk.set_player_rows_height(rows.height);
        desk.set_player_lines(rows.lines);
        desk.set_player_min_width(rows.min_width);
        desk.set_player_middle_row(rows.edges[0]);
        desk.set_player_last_row(rows.edges[1]);
    }

    /// Places the widgets inside the prompt box, leaving the ones around it as they are.
    fn arrange_box(&self, window: &AppWindow) {
        let layout: Ref<'_, Layout> = self.layout.borrow();
        let settings: Ref<'_, Settings> = self.settings.borrow();
        let all: Vec<(Placement, Placed)> = movable(&layout, &settings.commands);
        let widths: Ref<'_, HashMap<Key, f32>> = self.widths.borrow();
        let hold: Option<Hold> = *self.hold.borrow();
        let desk: Desk<'_> = window.global::<Desk>();
        let all_rows: bool = desk.get_arranging();
        let (rows, keys, _): (Rows, Vec<Key>, Vec<Entry>) =
            plan(&layout, &all, &widths, hold, all_rows);

        let same: bool = self.items.row_count() == all.len()
            && self.items.iter().zip(&all).all(
                |(item, (_, placed)): (BoxItem, &(Placement, Placed))| {
                    key(item.placed.widget, item.placed.command)
                        == key(placed.widget, placed.command)
                },
            );
        let shown: Vec<BoxItem> = all
            .into_iter()
            .enumerate()
            .map(
                |(index, (placement, placed)): (usize, (Placement, Placed))| {
                    let mut item: BoxItem = self
                        .items
                        .row_data(index)
                        .filter(|_| same)
                        .unwrap_or_default();
                    item.inside = is_inside(placement);
                    let held: Key = key(placed.widget, placed.command);
                    item.placed = Placed {
                        enabled: placement.enabled,
                        zoom: zoom(placement) * zoom(layout.prompt),
                        ..placed
                    };
                    let spot: Option<usize> = keys.iter().position(|&other: &Key| other == held);
                    if let Some(spot) = spot.map(|found: usize| rows.spots[found]) {
                        item.anchor = spot.anchor;
                        item.offset = spot.offset;
                        item.y = spot.y;
                        item.height = spot.height;
                        item.line = spot.line;
                        item.follows = spot.follows;
                    }
                    item
                },
            )
            .collect();
        if same {
            for (index, item) in shown.into_iter().enumerate() {
                if self.items.row_data(index).as_ref() != Some(&item) {
                    self.items.set_row_data(index, item);
                }
            }
        } else {
            self.items.set_vec(shown);
        }

        desk.set_text(BoxText {
            left: rows.text.left,
            right: rows.text.right,
            y: rows.text.y,
            height: rows.text.height,
            line: rows.text.line,
        });
        desk.set_text_row(layout.text_row.into());
        desk.set_rows_height(rows.height);
        desk.set_lines(rows.lines);
        desk.set_rows_min_width(rows.min_width);
        desk.set_middle_row(rows.edges[0]);
        desk.set_last_row(rows.edges[1]);
    }

    /// Arranges the box once the window is done changing, however many widths it reports.
    fn arrange_box_soon(&self, window: &AppWindow) {
        let window_handle: Weak<AppWindow> = window.as_weak();
        let arrangement: Arrangement = self.clone();
        self.pending
            .start(TimerMode::SingleShot, Duration::ZERO, move || {
                if let Some(window) = window_handle.upgrade() {
                    arrangement.arrange_box(&window);
                }
            });
    }

    /// Leaves the held widget inside the prompt box, renumbering the zone that takes it.
    fn drop_inside(&self, window: &AppWindow, hold: Hold) {
        {
            let mut layout: RefMut<'_, Layout> = self.layout.borrow_mut();
            let mut settings: RefMut<'_, Settings> = self.settings.borrow_mut();
            let all: Vec<(Placement, Placed)> = movable(&layout, &settings.commands);
            let (_, keys, entries): (Rows, Vec<Key>, Vec<Entry>) =
                plan(&layout, &all, &self.widths.borrow(), Some(hold), true);
            let held: Key = key(hold.widget, hold.command);
            let Some(taken) = keys.iter().position(|&other: &Key| other == held) else {
                return;
            };
            let taken: Entry = entries[taken];
            let mut zone: Vec<(u16, Key)> = keys
                .iter()
                .zip(&entries)
                .filter(|(_, entry): &(&Key, &Entry)| {
                    entry.row == taken.row && entry.zone == taken.zone
                })
                .map(|(&other, entry): (&Key, &Entry)| (entry.order, other))
                .collect();
            zone.sort_by_key(|&(order, _): &(u16, Key)| order);
            for (order, (_, other)) in zone.into_iter().enumerate() {
                let found: Option<&(Placement, Placed)> =
                    all.iter().find(|(_, placed): &&(Placement, Placed)| {
                        key(placed.widget, placed.command) == other
                    });
                let Some((_, placed)) = found else {
                    continue;
                };
                let order: u8 = u8::try_from(order).unwrap_or(u8::MAX);
                if let Some(chosen) = placement(
                    &mut layout,
                    &mut settings.commands,
                    placed.widget,
                    placed.command,
                ) {
                    chosen.move_to(1, 1);
                    chosen.move_within_box(taken.row, taken.zone, order);
                }
            }
        }
        self.show(window);
    }

    /// Applies a change to the placement of a widget and shows the result. `command` is
    /// the position of the command of a button.
    fn change(
        &self,
        window: &AppWindow,
        widget: Widget,
        command: i32,
        apply: impl FnOnce(&mut Placement),
    ) {
        {
            let mut layout: RefMut<'_, Layout> = self.layout.borrow_mut();
            let mut settings: RefMut<'_, Settings> = self.settings.borrow_mut();
            if let Some(chosen) = placement(&mut layout, &mut settings.commands, widget, command) {
                apply(chosen);
            }
        }
        self.show(window);
    }
}

/// Shows the stored layout, applies the changes made to it and saves it, with the settings,
/// when the arranging ends.
pub fn connect(
    window: &AppWindow,
    path: PathBuf,
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
) {
    let arrangement: Arrangement = Arrangement {
        layout: Rc::new(RefCell::new(Layout::load(&path))),
        settings,
        widths: Rc::default(),
        hold: Rc::default(),
        items: Rc::default(),
        player_hold: Rc::default(),
        player_items: Rc::new(VecModel::from(vec![BoxItem::default(); PLAYER_WIDGETS])),
        cells: Default::default(),
        pending: Rc::default(),
    };
    let cells: Vec<ModelRc<Placed>> = arrangement
        .cells
        .iter()
        .map(|cell: &Rc<VecModel<Placed>>| ModelRc::from(cell.clone()))
        .collect();
    window
        .global::<Desk>()
        .set_cells(ModelRc::new(VecModel::from(cells)));
    window
        .global::<Desk>()
        .set_items(ModelRc::from(arrangement.items.clone()));
    window
        .global::<Desk>()
        .set_player_items(ModelRc::from(arrangement.player_items.clone()));
    arrangement.show(window);
    connect_rows(window, &arrangement);
    connect_changes(window, &arrangement);
    connect_player(window, &arrangement);
    connect_commands(window, &arrangement);
    connect_reload(window, &arrangement, path.clone());

    let window_handle: Weak<AppWindow> = window.as_weak();
    window.global::<Desk>().on_keep(move || {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        let saved: std::io::Result<()> = arrangement
            .layout
            .borrow()
            .save(&path)
            .and_then(|()| arrangement.settings.borrow().save(&settings_path));
        if let Err(error) = saved {
            window.set_error_text(format!("Could not save the layout: {error}").into());
        }
    });
}

/// Reads the layout again, after loading a profile, and shows it.
fn connect_reload(window: &AppWindow, arrangement: &Arrangement, path: PathBuf) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let reloaded: Arrangement = arrangement.clone();
    window.on_reload_layout(move || {
        if let Some(window) = window_handle.upgrade() {
            reloaded.layout.replace(Layout::load(&path));
            reloaded.show(&window);
        }
    });
}

/// Moves, switches and resizes the widgets.
fn connect_changes(window: &AppWindow, arrangement: &Arrangement) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let placed: Arrangement = arrangement.clone();
    window.global::<Desk>().on_place(
        move |column: i32, row: i32, box_row: i32, x: f32, width: f32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            placed.hold.take();
            let desk: Desk<'_> = window.global::<Desk>();
            let widget: Widget = desk.get_dragged();
            let command: i32 = desk.get_held().command;
            let column: u8 = u8::try_from(column).unwrap_or(0);
            let row: u8 = u8::try_from(row).unwrap_or(0);
            let inside: bool = usize::from(row) * 3 + usize::from(column) == INSIDE;
            if widget == Widget::Rail {
                placed.layout.borrow_mut().rail = column;
                placed.show(&window);
            } else if matches!(widget, Widget::Theme | Widget::History) {
                placed.change(&window, widget, command, |moved: &mut Placement| {
                    moved.move_to(column, row)
                });
            } else if widget == Widget::Text {
                placed.arrange_box(&window);
            } else if inside && !matches!(widget, Widget::Prompt | Widget::Chat | Widget::Live) {
                let hold: Hold = Hold {
                    widget,
                    command,
                    size: desk.get_held_width(),
                    zoom: desk.get_held().zoom,
                    inside,
                    row: u8::try_from(box_row).unwrap_or(0),
                    x,
                    width,
                };
                placed.drop_inside(&window, hold);
            } else {
                placed.change(&window, widget, command, |moved: &mut Placement| {
                    moved.move_to(column, row)
                });
            }
        },
    );

    let window_handle: Weak<AppWindow> = window.as_weak();
    let toggled: Arrangement = arrangement.clone();
    window.global::<Desk>().on_toggle(move |widget: Widget| {
        let Some(window) = window_handle.upgrade() else {
            return;
        };
        if matches!(
            widget,
            Widget::Prompt
                | Widget::Text
                | Widget::Send
                | Widget::Chat
                | Widget::Live
                | Widget::Rail
                | Widget::Theme
                | Widget::History
        ) {
            return;
        }
        let command: i32 = window.global::<Desk>().get_held().command;
        toggled.change(&window, widget, command, |chosen: &mut Placement| {
            chosen.enabled = !chosen.enabled
        });
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let resized: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_resize(move |widget: Widget, direction: i32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            if matches!(
                widget,
                Widget::Chat | Widget::Rail | Widget::Theme | Widget::History
            ) {
                return;
            }
            let widget: Widget = if widget == Widget::Text {
                Widget::Prompt
            } else {
                widget
            };
            let command: i32 = window.global::<Desk>().get_held().command;
            resized.change(&window, widget, command, |chosen: &mut Placement| {
                chosen.resize(direction)
            });
        });
}

/// Keeps the rows of the prompt box up to date with the widths of the widgets and with the
/// one held over them, whose text row follows it at once.
fn connect_rows(window: &AppWindow, arrangement: &Arrangement) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let measured: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_measured(move |widget: Widget, command: i32, width: f32| {
            let held: Key = key(widget, command);
            let before: Option<f32> = measured.widths.borrow_mut().insert(held, width);
            if before != Some(width)
                && let Some(window) = window_handle.upgrade()
            {
                measured.arrange_box_soon(&window);
            }
        });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let refreshed: Arrangement = arrangement.clone();
    window.global::<Desk>().on_refresh(move || {
        refreshed.hold.take();
        refreshed.player_hold.take();
        if let Some(window) = window_handle.upgrade() {
            refreshed.arrange_box_soon(&window);
            refreshed.arrange_player(&window);
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let hovered: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_hover(move |inside: bool, box_row: i32, x: f32, width: f32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            let desk: Desk<'_> = window.global::<Desk>();
            let widget: Widget = desk.get_dragged();
            let row: u8 = u8::try_from(box_row).unwrap_or(0);
            if widget == Widget::Text {
                if inside {
                    hovered.layout.borrow_mut().text_row = row;
                }
            } else {
                hovered.hold.replace(Some(Hold {
                    widget,
                    command: desk.get_held().command,
                    size: desk.get_held_width(),
                    zoom: desk.get_held().zoom,
                    inside,
                    row,
                    x,
                    width,
                }));
            }
            hovered.arrange_box(&window);
        });
}

/// Runs the commands of the pressed buttons and shows them again when they change.
fn connect_commands(window: &AppWindow, arrangement: &Arrangement) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    window.global::<Desk>().on_run_command(move |command: i32| {
        if let Some(window) = window_handle.upgrade() {
            window.invoke_run_command(command);
        }
    });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let shown: Arrangement = arrangement.clone();
    window.on_show_widgets(move || {
        if let Some(window) = window_handle.upgrade() {
            shown.show(&window);
        }
    });
}

/// Moves and resizes the widgets of the player.
fn connect_player(window: &AppWindow, arrangement: &Arrangement) {
    let window_handle: Weak<AppWindow> = window.as_weak();
    let hovered: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_hover_piece(move |index: i32, row: i32, x: f32, width: f32| {
            if let Some(window) = window_handle.upgrade() {
                hovered
                    .player_hold
                    .replace(player_hold(index, row, x, width));
                hovered.arrange_player(&window);
            }
        });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let dropped: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_place_piece(move |index: i32, row: i32, x: f32, width: f32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            dropped.player_hold.take();
            if let Some(hold) = player_hold(index, row, x, width) {
                let mut layout: RefMut<'_, Layout> = dropped.layout.borrow_mut();
                let card_zoom: f32 = zoom(layout.player);
                player_rows::drop_widget(&mut layout.player_widgets, card_zoom, hold);
            }
            dropped.show(&window);
        });

    let window_handle: Weak<AppWindow> = window.as_weak();
    let resized: Arrangement = arrangement.clone();
    window
        .global::<Desk>()
        .on_resize_piece(move |index: i32, direction: i32| {
            let Some(window) = window_handle.upgrade() else {
                return;
            };
            let index: usize = usize::try_from(index).unwrap_or(0);
            if let Some(widget) = resized.layout.borrow_mut().player_widgets.get_mut(index) {
                widget.resize(direction);
            }
            resized.show(&window);
        });
}

/// The held widget of the player, if `index` is one of them.
fn player_hold(index: i32, row: i32, x: f32, width: f32) -> Option<player_rows::Hold> {
    let index: usize = usize::try_from(index)
        .ok()
        .filter(|&index: &usize| index < PLAYER_WIDGETS)?;
    Some(player_rows::Hold {
        index,
        row: u8::try_from(row).unwrap_or(0),
        x,
        width,
    })
}

/// The placement of a widget, in the layout or, for a button, in its command.
fn placement<'a>(
    layout: &'a mut Layout,
    commands: &'a mut [UserCommand],
    widget: Widget,
    command: i32,
) -> Option<&'a mut Placement> {
    let chosen: &mut Placement = match widget {
        Widget::Prompt => &mut layout.prompt,
        Widget::Text | Widget::Rail => return None,
        Widget::Theme => &mut layout.theme,
        Widget::History => &mut layout.history,
        Widget::Vault => &mut layout.vault,
        Widget::Attach => &mut layout.attach,
        Widget::Permissions => &mut layout.permissions,
        Widget::Incognito => &mut layout.incognito,
        Widget::Dictate => &mut layout.dictate,
        Widget::Send => &mut layout.send,
        Widget::Folder => &mut layout.folder,
        Widget::Context => &mut layout.context,
        Widget::Player => &mut layout.player,
        Widget::Chat => &mut layout.chat,
        Widget::Live => &mut layout.live,
        Widget::Command => &mut commands.get_mut(usize::try_from(command).ok()?)?.placement,
    };
    Some(chosen)
}

/// The widgets that can be in or around the prompt box: those of Koi and the buttons of
/// the commands of the user, each with what it is shown with.
fn movable(layout: &Layout, commands: &[UserCommand]) -> Vec<(Placement, Placed)> {
    let own: [(Widget, Placement); 8] = [
        (Widget::Attach, layout.attach),
        (Widget::Permissions, layout.permissions),
        (Widget::Incognito, layout.incognito),
        (Widget::Vault, layout.vault),
        (Widget::Dictate, layout.dictate),
        (Widget::Send, layout.send),
        (Widget::Folder, layout.folder),
        (Widget::Context, layout.context),
    ];
    let buttons = commands
        .iter()
        .enumerate()
        .filter(|(_, command): &(usize, &UserCommand)| command.button && command.is_ready())
        .map(|(index, command): (usize, &UserCommand)| {
            let placed: Placed = Placed {
                widget: Widget::Command,
                command: i32::try_from(index).unwrap_or(0),
                label: SharedString::from(command.name.trim()),
                ..Default::default()
            };
            (command.placement, placed)
        });
    own.into_iter()
        .map(|(widget, placement): (Widget, Placement)| {
            let placed: Placed = Placed {
                widget,
                ..Default::default()
            };
            (placement, placed)
        })
        .chain(buttons)
        .collect()
}

/// Identifies a widget among all of them.
fn key(widget: Widget, command: i32) -> Key {
    (widget as i32, command)
}

/// Whether a placement is inside the prompt box.
fn is_inside(placement: Placement) -> bool {
    usize::from(placement.row) * 3 + usize::from(placement.column) == INSIDE
}

/// Rows of the prompt box with the held widget where the pointer has it, along with the
/// widget and the entry of each spot. While held away from the box it leaves no room in it.
fn plan(
    layout: &Layout,
    all: &[(Placement, Placed)],
    widths: &HashMap<Key, f32>,
    hold: Option<Hold>,
    all_rows: bool,
) -> (Rows, Vec<Key>, Vec<Entry>) {
    let box_zoom: f32 = zoom(layout.prompt);
    let held: Option<Key> = hold.map(|hold: Hold| key(hold.widget, hold.command));
    let mut entries: Vec<Entry> = Vec::new();
    let mut keys: Vec<Key> = Vec::new();
    for (placement, placed) in all {
        let other: Key = key(placed.widget, placed.command);
        if !is_inside(*placement) || held == Some(other) {
            continue;
        }
        let untouched: u8 = if placed.widget == Widget::Attach {
            0
        } else {
            LAST_ZONE
        };
        entries.push(Entry {
            row: placement.box_row,
            zone: placement.zone(untouched),
            order: placement.order().into(),
            width: widths.get(&other).copied().unwrap_or(0.0),
            zoom: zoom(*placement) * box_zoom,
        });
        keys.push(other);
    }
    rank(&mut entries);
    if let Some(hold) = hold.filter(|hold: &Hold| hold.inside) {
        let others: Rows = box_rows::arrange(&entries, layout.text_row, box_zoom, all_rows);
        let (zone, index): (u8, usize) = box_rows::drop_spot(
            &entries,
            &others,
            hold.row,
            layout.text_row,
            hold.x,
            hold.width,
        );
        entries.push(Entry {
            row: hold.row,
            zone,
            order: u16::try_from(index * 2).unwrap_or(u16::MAX),
            width: hold.size,
            zoom: hold.zoom,
        });
        keys.push(key(hold.widget, hold.command));
    }
    let rows: Rows = box_rows::arrange(&entries, layout.text_row, box_zoom, all_rows);
    (rows, keys, entries)
}

/// Renumbers the entries of each zone with the odd numbers, which leaves the even ones free
/// for a widget dropped between two of them.
pub fn rank(entries: &mut [Entry]) {
    let mut sorted: Vec<usize> = (0..entries.len()).collect();
    sorted.sort_by_key(|&index: &usize| {
        let entry: Entry = entries[index];
        (entry.row, entry.zone, entry.order)
    });
    let mut zone: (u8, u8) = (0, 0);
    let mut next: u16 = 1;
    for index in sorted {
        let entry: &mut Entry = &mut entries[index];
        if (entry.row, entry.zone) != zone {
            zone = (entry.row, entry.zone);
            next = 1;
        }
        entry.order = next;
        next += 2;
    }
}

/// Places the widgets around the prompt box, and the other movable things of the window, as
/// the layout says.
fn show(
    window: &AppWindow,
    layout: &Layout,
    commands: &[UserCommand],
    shown: &[Rc<VecModel<Placed>>; 9],
) {
    let mut cells: [Vec<Placed>; 9] = Default::default();
    for (placement, widget) in movable(layout, commands) {
        if is_inside(placement) {
            continue;
        }
        let cell: usize = usize::from(placement.row) * 3 + usize::from(placement.column);
        cells[cell].push(Placed {
            enabled: placement.enabled,
            zoom: zoom(placement),
            ..widget
        });
    }

    let desk: Desk<'_> = window.global::<Desk>();
    desk.set_column(layout.prompt.column.into());
    desk.set_row(layout.prompt.row.into());
    desk.set_chat_column(layout.chat.column.into());
    desk.set_prompt_zoom(zoom(layout.prompt));
    desk.set_rail_side(layout.rail.into());
    desk.set_theme_column(layout.theme.column.into());
    desk.set_theme_row(layout.theme.row.into());
    desk.set_history_column(layout.history.column.into());
    desk.set_history_row(layout.history.row.into());
    desk.set_player(Placed {
        widget: Widget::Player,
        enabled: layout.player.enabled,
        zoom: zoom(layout.player),
        ..Default::default()
    });
    desk.set_live(Placed {
        widget: Widget::Live,
        enabled: true,
        zoom: zoom(layout.live),
        ..Default::default()
    });
    desk.set_live_column(layout.live.column.into());
    desk.set_live_row(layout.live.row.into());
    for (model, placed) in shown.iter().zip(cells) {
        if !model.iter().eq(placed.iter().cloned()) {
            model.set_vec(placed);
        }
    }
}

/// Factor by which the size of a placement scales its widget.
fn zoom(placement: Placement) -> f32 {
    placement.size as f32 / 100.0
}
