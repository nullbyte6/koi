//! Looks up the account that the chat asked for. The master password is typed into a card
//! of Koi and what is found stays here, out of reach of the model.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use koi::chat::VaultRequest;
use koi::vault::entry::Entry;
use koi::vault::{Vault, VaultError, guard, search};
use koi::vault_lookup::Lookup;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use super::{clipboard, gate};
use crate::{AppWindow, VaultAsk, VaultHit, VaultNotice};

/// Most accounts shown for one lookup.
const MOST_HITS: usize = 3;

/// Time that the accounts found stay on screen.
const CARD_LIFETIME: Duration = Duration::from_secs(60);

/// A lookup that waits for the master password.
struct Pending {
    id: u64,
    query: String,
    answer: oneshot::Sender<Lookup>,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static HITS: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static LOOKUPS: Cell<u64> = const { Cell::new(0) };
    static EXPIRY: Timer = Timer::default();
}

/// Answers the cards of the lookup.
pub fn connect(window: &AppWindow) {
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();

    let handle: Weak<AppWindow> = window.as_weak();
    cards.on_unlock(move |password: SharedString| {
        if let Some(window) = handle.upgrade() {
            unlock(&window, Zeroizing::new(password.to_string()));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    cards.on_cancel(move || {
        if let Some(window) = handle.upgrade() {
            cancel(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    cards.on_copy_username(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            copy(&window, index, VaultNotice::UserCopied);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    cards.on_copy_password(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            copy(&window, index, VaultNotice::PasswordCopied);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    cards.on_close(move || {
        if let Some(window) = handle.upgrade() {
            dismiss(&window);
        }
    });
}

/// Asks for the master password, unless there is no vault to open.
pub fn ask(window: &AppWindow, request: VaultRequest) {
    dismiss(window);
    if !koi::vault::default_path().is_some_and(|path: PathBuf| path.exists()) {
        let _ = request.answer.send(Lookup::NoVault);
        return;
    }
    let id: u64 = LOOKUPS.get() + 1;
    LOOKUPS.set(id);
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();
    cards.set_query(request.query.as_str().into());
    cards.set_asking(true);
    PENDING.set(Some(Pending {
        id,
        query: request.query,
        answer: request.answer,
    }));
}

/// Takes the request for the master password down, telling the model that the vault stayed
/// locked if it was waiting.
pub fn cancel(window: &AppWindow) {
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();
    cards.set_asking(false);
    cards.set_busy(false);
    if let Some(pending) = PENDING.take() {
        cards.set_notice(VaultNotice::None);
        let _ = pending.answer.send(Lookup::Cancelled);
    }
}

/// Takes down both cards and forgets the accounts found.
pub fn dismiss(window: &AppWindow) {
    cancel(window);
    HITS.with_borrow_mut(Vec::clear);
    guard::set_card_open(false);
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();
    cards.set_notice(VaultNotice::None);
    cards.set_hits(ModelRc::default());
}

/// Opens the vault away from the interface, because deriving the key takes a while.
fn unlock(window: &AppWindow, password: Zeroizing<String>) {
    let Some(id) =
        PENDING.with_borrow(|pending: &Option<Pending>| pending.as_ref().map(|p: &Pending| p.id))
    else {
        return;
    };
    let Some(path) = koi::vault::default_path() else {
        return;
    };
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();
    cards.set_busy(true);
    cards.set_notice(VaultNotice::None);
    let handle: Weak<AppWindow> = window.as_weak();
    thread::spawn(move || {
        let opened: Result<Vault, VaultError> = Vault::open(path, &password);
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            finish(&window, id, opened);
        });
    });
}

/// Shows what the opened vault holds for the lookup `id`, if it is still waiting, or why
/// the vault stayed locked.
fn finish(window: &AppWindow, id: u64, opened: Result<Vault, VaultError>) {
    let waiting: bool = PENDING.with_borrow(|pending: &Option<Pending>| {
        pending.as_ref().is_some_and(|p: &Pending| p.id == id)
    });
    if !waiting {
        return;
    }
    let cards: VaultAsk<'_> = window.global::<VaultAsk>();
    cards.set_busy(false);
    let mut vault: Vault = match opened {
        Ok(vault) => vault,
        Err(error) => {
            cards.set_notice(gate::notice_of(&error));
            return;
        }
    };
    let Some(pending) = PENDING.take() else {
        return;
    };
    cards.set_asking(false);
    let hits: Vec<Entry> = std::mem::take(&mut vault.entries)
        .into_iter()
        .filter(|entry: &Entry| search::matches(entry, &pending.query))
        .take(MOST_HITS)
        .collect();
    let lookup: Lookup = if hits.is_empty() {
        Lookup::NotFound
    } else {
        show(window, hits)
    };
    let _ = pending.answer.send(lookup);
}

/// Puts the accounts on screen for a while, with their passwords left out.
fn show(window: &AppWindow, hits: Vec<Entry>) -> Lookup {
    let rows: Vec<VaultHit> = hits
        .iter()
        .map(|entry: &Entry| VaultHit {
            title: entry.title.as_str().into(),
            username: entry.username.as_str().into(),
        })
        .collect();
    let count: usize = rows.len();
    guard::set_card_open(true);
    HITS.set(hits);
    window
        .global::<VaultAsk>()
        .set_hits(ModelRc::new(VecModel::from(rows)));
    let handle: Weak<AppWindow> = window.as_weak();
    EXPIRY.with(|timer: &Timer| {
        timer.start(TimerMode::SingleShot, CARD_LIFETIME, move || {
            if let Some(window) = handle.upgrade() {
                dismiss(&window);
            }
        });
    });
    Lookup::Shown(count)
}

/// Copies the user name or the password of the account at `index`, as `copied` says.
fn copy(window: &AppWindow, index: i32, copied: VaultNotice) {
    let done: bool = HITS.with_borrow(|hits: &Vec<Entry>| {
        usize::try_from(index)
            .ok()
            .and_then(|index: usize| hits.get(index))
            .is_some_and(|entry: &Entry| {
                let text: &str = if copied == VaultNotice::PasswordCopied {
                    &entry.password
                } else {
                    &entry.username
                };
                clipboard::copy(text).is_ok()
            })
    });
    window.global::<VaultAsk>().set_notice(if done {
        copied
    } else {
        VaultNotice::CopyFailed
    });
}
