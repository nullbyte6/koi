//! Command palette: the commands it offers and how it searches and runs them.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{AppWindow, Commands};

/// Something the user can run by name.
struct Command {
    name: &'static str,
    run: fn(&AppWindow),
}

/// Every command of the palette. New commands are added here.
const COMMANDS: [Command; 0] = [];

/// Fills the palette and reacts to what the user types and picks in it.
pub fn connect(window: &AppWindow) {
    let shown: Rc<RefCell<Vec<&'static Command>>> = Rc::new(RefCell::new(Vec::new()));
    let commands: Commands<'_> = window.global::<Commands>();

    let handle: Weak<AppWindow> = window.as_weak();
    let matches: Rc<RefCell<Vec<&'static Command>>> = shown.clone();
    commands.on_search(move |query: SharedString| {
        let Some(window) = handle.upgrade() else {
            return;
        };
        matches.replace(search(&query));
        let names: Vec<SharedString> = matches
            .borrow()
            .iter()
            .map(|command: &&Command| command.name.into())
            .collect();
        window
            .global::<Commands>()
            .set_matches(ModelRc::new(VecModel::from(names)));
    });

    let handle: Weak<AppWindow> = window.as_weak();
    commands.on_run(move |index: i32| {
        let command: Option<&Command> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| shown.borrow().get(index).copied());
        if let (Some(window), Some(command)) = (handle.upgrade(), command) {
            (command.run)(&window);
        }
    });
}

/// Commands whose name contains `query`, ignoring case.
fn search(query: &str) -> Vec<&'static Command> {
    let wanted: String = query.trim().to_lowercase();
    COMMANDS
        .iter()
        .filter(|command: &&Command| command.name.to_lowercase().contains(&wanted))
        .collect()
}
