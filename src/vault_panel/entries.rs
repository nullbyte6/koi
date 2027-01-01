//! Answers the list of entries of the panel and the form of one of them.

use koi::vault::entry::Entry;
use koi::vault::generator;
use koi::vault::search;
use koi::vault::{Vault, VaultError};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use super::session::Session;
use super::{clipboard, gate};
use crate::{AppWindow, Kura, VaultForm, VaultNotice, VaultRow};

/// Fills the list with the entries that answer the search, by title.
pub fn refresh(window: &AppWindow, session: &Session) {
    let list: Kura<'_> = window.global::<Kura>();
    let query: SharedString = list.get_query();
    let guard = session.vault();
    let entries: &[Entry] = guard
        .as_ref()
        .map_or(&[], |vault: &Vault| vault.entries.as_slice());
    let mut found: Vec<(usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry): &(usize, &Entry)| search::matches(entry, &query))
        .collect();
    found.sort_by_cached_key(|(_, entry): &(usize, &Entry)| search::fold(&entry.title));
    let rows: Vec<VaultRow> = found
        .into_iter()
        .map(|(index, entry): (usize, &Entry)| VaultRow {
            index: index as i32,
            title: entry.title.as_str().into(),
            username: entry.username.as_str().into(),
        })
        .collect();
    list.set_total(entries.len() as i32);
    list.set_rows(ModelRc::new(VecModel::from(rows)));
}

/// Takes every text of the vault off the window.
pub fn clear(window: &AppWindow) {
    let list: Kura<'_> = window.global::<Kura>();
    list.set_query(SharedString::default());
    list.set_settings(false);
    list.set_confirmation(SharedString::default());
    list.set_rows(ModelRc::default());
    list.set_total(0);
    close_form(window);
}

/// Answers the buttons of the list and of the form.
pub fn connect(window: &AppWindow, session: &Session) {
    connect_list(window, session);
    connect_form(window, session);
}

/// Searches, opens the form and locks.
fn connect_list(window: &AppWindow, session: &Session) {
    let list: Kura<'_> = window.global::<Kura>();

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    list.on_search(move || {
        if let Some(window) = handle.upgrade() {
            refresh(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    list.on_add(move || {
        if let Some(window) = handle.upgrade() {
            close_form(&window);
            window.global::<Kura>().set_notice(VaultNotice::None);
            window.global::<VaultForm>().set_open(true);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    list.on_edit(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            open_form(&window, &shared, index);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    list.on_copy_username(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            copy(
                &window,
                &shared,
                index,
                VaultNotice::UserCopied,
                |entry: &Entry| &entry.username,
            );
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    list.on_copy_password(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            copy(
                &window,
                &shared,
                index,
                VaultNotice::PasswordCopied,
                |entry: &Entry| &entry.password,
            );
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    list.on_lock(move || {
        if let Some(window) = handle.upgrade() {
            shared.lock(&window);
        }
    });
}

/// Copies one text of the entry at `index`, without passing it through the window.
fn copy(
    window: &AppWindow,
    session: &Session,
    index: i32,
    done: VaultNotice,
    text: impl Fn(&Entry) -> &String,
) {
    let guard = session.vault();
    let Some(entry) = guard
        .as_ref()
        .and_then(|vault: &Vault| vault.entries.get(index as usize))
    else {
        return;
    };
    let notice: VaultNotice = match clipboard::copy(text(entry)) {
        Ok(()) => done,
        Err(_) => VaultNotice::CopyFailed,
    };
    window.global::<Kura>().set_notice(notice);
}

/// Saves, cancels, deletes, shows the password and generates one.
fn connect_form(window: &AppWindow, session: &Session) {
    let form: VaultForm<'_> = window.global::<VaultForm>();

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    form.on_save(move || {
        if let Some(window) = handle.upgrade() {
            save(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    form.on_cancel(move || {
        if let Some(window) = handle.upgrade() {
            window.global::<Kura>().set_notice(VaultNotice::None);
            close_form(&window);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    form.on_remove(move || {
        if let Some(window) = handle.upgrade() {
            remove(&window, &shared);
        }
    });

    let (handle, shared): (Weak<AppWindow>, Session) = (window.as_weak(), session.clone());
    form.on_reveal(move || {
        if let Some(window) = handle.upgrade() {
            reveal(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    form.on_generate(move || {
        if let Some(window) = handle.upgrade() {
            generate(&window);
        }
    });
}

/// Empties and hides the form.
fn close_form(window: &AppWindow) {
    let form: VaultForm<'_> = window.global::<VaultForm>();
    form.set_open(false);
    form.set_index(-1);
    form.set_title(SharedString::default());
    form.set_username(SharedString::default());
    form.set_password(SharedString::default());
    form.set_url(SharedString::default());
    form.set_notes(SharedString::default());
    form.set_keeps_password(false);
    form.set_revealed(false);
    form.set_confirming_removal(false);
}

/// Opens the form with the entry at `index`, without its password.
fn open_form(window: &AppWindow, session: &Session, index: i32) {
    close_form(window);
    window.global::<Kura>().set_notice(VaultNotice::None);
    let guard = session.vault();
    let Some(entry) = guard
        .as_ref()
        .and_then(|vault: &Vault| vault.entries.get(index as usize))
    else {
        return;
    };
    let form: VaultForm<'_> = window.global::<VaultForm>();
    form.set_index(index);
    form.set_title(entry.title.as_str().into());
    form.set_username(entry.username.as_str().into());
    form.set_url(entry.url.as_str().into());
    form.set_notes(entry.notes.as_str().into());
    form.set_keeps_password(true);
    form.set_open(true);
}

/// Shows or hides the password, reading the saved one the first time it is shown.
fn reveal(window: &AppWindow, session: &Session) {
    let form: VaultForm<'_> = window.global::<VaultForm>();
    let shows: bool = !form.get_revealed();
    if shows && form.get_keeps_password() && form.get_password().is_empty() {
        let guard = session.vault();
        if let Some(entry) = guard
            .as_ref()
            .and_then(|vault: &Vault| vault.entries.get(form.get_index() as usize))
        {
            form.set_password(entry.password.as_str().into());
            form.set_keeps_password(false);
        }
    }
    form.set_revealed(shows);
}

/// Writes a new password in the form.
fn generate(window: &AppWindow) {
    let form: VaultForm<'_> = window.global::<VaultForm>();
    let length: usize = form.get_length() as usize;
    match generator::generate(length, form.get_digits(), form.get_symbols()) {
        Ok(password) => {
            form.set_password(password.as_str().into());
            form.set_keeps_password(false);
            form.set_revealed(true);
        }
        Err(_) => window
            .global::<Kura>()
            .set_notice(VaultNotice::NotGenerated),
    }
}

/// Saves the entry of the form and returns to the list.
fn save(window: &AppWindow, session: &Session) {
    let form: VaultForm<'_> = window.global::<VaultForm>();
    if form.get_title().trim().is_empty() {
        window.global::<Kura>().set_notice(VaultNotice::NeedTitle);
        return;
    }
    let index: Option<usize> = usize::try_from(form.get_index()).ok();
    let mut entry: Entry = Entry::default();
    entry.title = form.get_title().trim().to_string();
    entry.username = form.get_username().to_string();
    entry.password = form.get_password().to_string();
    entry.url = form.get_url().to_string();
    entry.notes = form.get_notes().to_string();
    let keeps_password: bool = form.get_keeps_password() && entry.password.is_empty();
    let result: Result<(), VaultError> = match session.vault().as_mut() {
        Some(vault) => match index {
            Some(index) => {
                if keeps_password && let Some(saved) = vault.entries.get(index) {
                    entry.password = saved.password.clone();
                }
                vault.replace(index, entry)
            }
            None => vault.add(entry),
        },
        None => return,
    };
    finish(window, session, result);
}

/// Deletes the entry of the form, on the second press of the button.
fn remove(window: &AppWindow, session: &Session) {
    let form: VaultForm<'_> = window.global::<VaultForm>();
    if !form.get_confirming_removal() {
        form.set_confirming_removal(true);
        return;
    }
    let index: usize = form.get_index() as usize;
    let result: Result<(), VaultError> = match session.vault().as_mut() {
        Some(vault) => vault.remove(index),
        None => return,
    };
    finish(window, session, result);
}

/// Returns to the list after a change, or stays in the form and says why it failed.
fn finish(window: &AppWindow, session: &Session, result: Result<(), VaultError>) {
    match result {
        Ok(()) => {
            window.global::<Kura>().set_notice(VaultNotice::None);
            close_form(window);
            refresh(window, session);
        }
        Err(error) => window.global::<Kura>().set_notice(gate::notice_of(&error)),
    }
}
