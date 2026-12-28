//! Memories page of the sidebar: connects its list to the stored facts.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::MutexGuard;

use koi::store::Memory;
use slint::{ComponentHandle, ModelRc, VecModel, Weak};

use crate::{AppWindow, Conversing, Memories, MemoryItem, Session, lock};

/// What the page needs to change the facts.
struct Page {
    conversing: Conversing,
    workspace: PathBuf,
}

impl Page {
    /// Runs one change of the facts, then updates the conversation and the list.
    fn change(&self, window: &AppWindow, change: impl FnOnce() -> rusqlite::Result<()>) {
        let result: rusqlite::Result<()> = change().and_then(|()| self.remind_conversation());
        if let Err(error) = result {
            window.set_error_text(format!("Could not save the memory: {error}").into());
        }
        self.list(window);
    }

    /// Gives the current conversation the facts it must know from now on.
    fn remind_conversation(&self) -> rusqlite::Result<()> {
        let pinned: Vec<Memory> = self.conversing.store.pinned_memories()?;
        let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        session
            .conversation
            .replace_memories(&self.workspace, &pinned);
        Ok(())
    }

    /// Shows the stored facts, newest first.
    fn list(&self, window: &AppWindow) {
        match self.conversing.store.all_memories() {
            Ok(memories) => {
                let items: Vec<MemoryItem> = memories.iter().map(item).collect();
                window
                    .global::<Memories>()
                    .set_items(ModelRc::new(VecModel::from(items)));
            }
            Err(error) => {
                window.set_error_text(format!("Could not read the memories: {error}").into());
            }
        }
    }
}

/// Reacts to the controls of the memories page.
pub fn connect(window: &AppWindow, conversing: Conversing, workspace: PathBuf) {
    let page: Rc<Page> = Rc::new(Page {
        conversing,
        workspace,
    });
    let memories: Memories<'_> = window.global::<Memories>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Page> = page.clone();
    memories.on_refresh(move || {
        if let Some(window) = handle.upgrade() {
            shared.list(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Page> = page.clone();
    memories.on_create(move |content: slint::SharedString, pinned: bool| {
        if let Some(window) = handle.upgrade()
            && !content.trim().is_empty()
        {
            shared.change(&window, || {
                shared
                    .conversing
                    .store
                    .add_memory(content.trim(), pinned)
                    .map(drop)
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Page> = page.clone();
    memories.on_save(move |id: i32, content: slint::SharedString, pinned: bool| {
        if let Some(window) = handle.upgrade()
            && !content.trim().is_empty()
        {
            shared.change(&window, || {
                shared.conversing.store.update_memory(&Memory {
                    id: i64::from(id),
                    content: content.trim().to_string(),
                    pinned,
                })
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    memories.on_remove(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            page.change(&window, || {
                page.conversing.store.delete_memory(i64::from(id))
            });
        }
    });
}

/// A fact as the interface understands it.
fn item(memory: &Memory) -> MemoryItem {
    MemoryItem {
        id: i32::try_from(memory.id).unwrap_or_default(),
        content: memory.content.as_str().into(),
        pinned: memory.pinned,
    }
}
