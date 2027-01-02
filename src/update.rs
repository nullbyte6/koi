//! Looks for a newer release of Koi, or a newer build of its own version, when it opens and
//! once a day while it stays open, and shows how its installation goes.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reef_core::update::{self, Release};
use slint::{ComponentHandle, Timer, TimerMode, Weak};

use crate::cli::UPDATED_ARGUMENT;
use crate::{APP, AppWindow, Preferences, Update, UpdateStage};

/// Page from which the latest release is downloaded.
const DOWNLOAD_PAGE: &str = "https://github.com/nullbyte6/koi/releases/latest";

/// Time between looks for a release.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Looks for a release at once and then once a day, while the returned timer lives, and
/// installs it from the card. Koi starts again in `workspace`.
pub fn connect(window: &AppWindow, workspace: PathBuf) -> Timer {
    connect_card(window, workspace);
    look(window);
    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        if let Some(window) = handle.upgrade() {
            look(&window);
        }
    });
    timer
}

/// Downloads and installs from the card, stops a download and opens the download page when
/// installing fails.
fn connect_card(window: &AppWindow, workspace: PathBuf) {
    let cancelled: Rc<RefCell<Arc<AtomicBool>>> = Rc::default();

    let handle: Weak<AppWindow> = window.as_weak();
    let started: Rc<RefCell<Arc<AtomicBool>>> = cancelled.clone();
    window.global::<Update>().on_download(move || {
        let Some(window) = handle.upgrade() else {
            return;
        };
        if window.get_busy() {
            window.set_error_text("Wait for Koi to finish before updating".into());
            return;
        }
        let update: Update<'_> = window.global::<Update>();
        update.set_fraction(0.0);
        update.set_stage(UpdateStage::Downloading);
        let cancel: Arc<AtomicBool> = Arc::default();
        *started.borrow_mut() = cancel.clone();
        update_in_background(window.as_weak(), workspace.clone(), cancel);
    });

    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_cancel(move || {
        cancelled.borrow().store(true, Ordering::Relaxed);
        if let Some(window) = handle.upgrade() {
            window.global::<Update>().set_stage(UpdateStage::Idle);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_browse(move || {
        if let Err(error) = Command::new("explorer").arg(DOWNLOAD_PAGE).spawn()
            && let Some(window) = handle.upgrade()
        {
            window.set_error_text(format!("Could not open the download page: {error}").into());
        }
    });
}

/// Replaces this Koi with the latest release and starts it, then ends this one, on another
/// thread. A failure is shown on the screen of the update, unless the user cancelled.
fn update_in_background(window: Weak<AppWindow>, workspace: PathBuf, cancel: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let outcome: Result<(), String> = download_and_start(&window, &workspace, &cancel);
        if outcome.is_err() && cancel.load(Ordering::Relaxed) {
            return;
        }
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
            let failure: Result<(), String> = outcome.and_then(|()| {
                slint::quit_event_loop().map_err(|error: slint::EventLoopError| error.to_string())
            });
            if let Err(message) = failure {
                let update: Update<'_> = window.global::<Update>();
                update.set_error(message.into());
                update.set_stage(UpdateStage::Failed);
            }
        });
    });
}

/// Puts the latest release in the place of the running executable and starts it, showing how
/// far the download has got.
fn download_and_start(
    window: &Weak<AppWindow>,
    workspace: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let release: Release = newer_release()?.ok_or("there is no newer release")?;
    let mut shown: u32 = 0;
    let executable: PathBuf = update::install_release(&APP, &release, |fraction: f32| {
        let percent: u32 = (fraction * 100.0) as u32;
        if percent > shown && !cancel.load(Ordering::Relaxed) {
            shown = percent;
            show_progress(window, percent);
        }
        !cancel.load(Ordering::Relaxed)
    })?;
    Command::new(&executable)
        .arg(UPDATED_ARGUMENT)
        .arg(workspace)
        .spawn()
        .map_err(|error: std::io::Error| format!("Koi was updated but did not start: {error}"))?;
    Ok(())
}

/// Shows the downloaded percentage, and that the installation has begun once it is whole.
fn show_progress(window: &Weak<AppWindow>, percent: u32) {
    let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
        let update: Update<'_> = window.global::<Update>();
        update.set_fraction(percent.min(100) as f32 / 100.0);
        if percent >= 100 {
            update.set_stage(UpdateStage::Installing);
        }
    });
}

/// The latest release, if it is newer than the running Koi.
fn newer_release() -> Result<Option<Release>, String> {
    update::check(&APP, env!("CARGO_PKG_VERSION"))
}

/// Shows the card if the latest release is newer than this Koi, unless the settings turn
/// the look off. A look that fails, as it does without a connection, is left for the next one.
fn look(window: &AppWindow) {
    if !window.global::<Preferences>().get_check_updates() {
        return;
    }
    let window: Weak<AppWindow> = window.as_weak();
    std::thread::spawn(move || {
        let Ok(Some(release)) = newer_release() else {
            return;
        };
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
            let update: Update<'_> = window.global::<Update>();
            update.set_rebuilt(release.rebuilt);
            update.set_version(release.tag.into());
        });
    });
}
