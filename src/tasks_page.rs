//! Tasks page of the sidebar: connects its list to the stored tasks.

use std::rc::Rc;
use std::sync::Arc;

use koi::store::{Store, Task};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{AppWindow, TaskItem, Tasks};

/// Shows the stored tasks.
fn list(window: &AppWindow, store: &Store) {
    match store.tasks() {
        Ok(tasks) => {
            let items: Vec<TaskItem> = tasks.iter().map(item).collect();
            window
                .global::<Tasks>()
                .set_items(ModelRc::new(VecModel::from(items)));
        }
        Err(error) => show_error(window, &error.to_string()),
    }
}

/// Adds the task written in the form, whose date may be left empty.
fn create(window: &AppWindow, store: &Store, content: &str, due: &str) {
    let added: Result<(), String> = if content.trim().is_empty() {
        Err("Write what to do".to_string())
    } else {
        parse_due(store, due).and_then(|due_at: Option<String>| {
            store
                .add_task(content.trim(), due_at.as_deref())
                .map(drop)
                .map_err(|error: rusqlite::Error| error.to_string())
        })
    };
    finish_change(window, store, added);
}

/// Reads the optional date of the form.
fn parse_due(store: &Store, due: &str) -> Result<Option<String>, String> {
    if due.trim().is_empty() {
        return Ok(None);
    }
    store
        .future_time(due)
        .map_err(|error: rusqlite::Error| error.to_string())?
        .map(Some)
        .ok_or_else(|| "Write a future date as YYYY-MM-DD HH:MM".to_string())
}

/// Reports the outcome of a change and shows the list again.
fn finish_change(window: &AppWindow, store: &Store, result: Result<(), String>) {
    show_error(window, result.err().as_deref().unwrap_or_default());
    list(window, store);
}

/// Shows why a change could not be made, or clears it with an empty message.
fn show_error(window: &AppWindow, message: &str) {
    window.global::<Tasks>().set_error(message.into());
}

/// A task as the interface understands it.
fn item(task: &Task) -> TaskItem {
    TaskItem {
        id: i32::try_from(task.id).unwrap_or_default(),
        content: task.content.as_str().into(),
        due: task.due_at.as_deref().unwrap_or_default().into(),
        done: task.done,
    }
}

/// Reacts to the controls of the tasks page.
pub fn connect(window: &AppWindow, store: Arc<Store>) {
    let store: Rc<Arc<Store>> = Rc::new(store);
    let tasks: Tasks<'_> = window.global::<Tasks>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Arc<Store>> = store.clone();
    tasks.on_refresh(move || {
        if let Some(window) = handle.upgrade() {
            list(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Arc<Store>> = store.clone();
    tasks.on_create(move |content: SharedString, due: SharedString| {
        if let Some(window) = handle.upgrade() {
            create(&window, &shared, &content, &due);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Arc<Store>> = store.clone();
    tasks.on_set_done(move |id: i32, done: bool| {
        if let Some(window) = handle.upgrade() {
            let changed: Result<(), String> = shared
                .set_task_done(i64::from(id), done)
                .map_err(|error: rusqlite::Error| error.to_string());
            finish_change(&window, &shared, changed);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    tasks.on_remove(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            let removed: Result<(), String> = store
                .delete_task(i64::from(id))
                .map_err(|error: rusqlite::Error| error.to_string());
            finish_change(&window, &store, removed);
        }
    });
}
