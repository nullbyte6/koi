//! Looks, when the user asks, for a newer release of Koi, or a newer build of its own version,
//! and shows how its installation goes.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use reef_core::update::{self, Release};
use slint::{ComponentHandle, Weak};

use crate::cli::UPDATED_ARGUMENT;
use crate::{APP, AppWindow, Update, UpdateStage};

/// Page from which the latest release is downloaded.
const DOWNLOAD_PAGE: &str = "https://github.com/nullbyte6/koi/releases/latest";

/// Looks for a release and installs it from the button of the settings. Koi starts again
/// in `workspace`.
pub fn connect(window: &AppWindow, workspace: PathBuf) {
    connect_check(window);
    connect_installation(window, workspace);
}

/// Looks for a release on another thread when the settings ask for it.
fn connect_check(window: &AppWindow) {
    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_check(move || {
        let Some(window) = handle.upgrade() else {
            return;
        };
        let update: Update<'_> = window.global::<Update>();
        if !matches!(
            update.get_stage(),
            UpdateStage::Checking | UpdateStage::Downloading | UpdateStage::Installing
        ) {
            update.set_stage(UpdateStage::Checking);
            check_in_background(window.as_weak());
        }
    });
}

/// Downloads and installs the release found, stops a download and opens the download page when
/// installing fails.
fn connect_installation(window: &AppWindow, workspace: PathBuf) {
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
        update.set_installing_screen(true);
        let cancel: Arc<AtomicBool> = Arc::default();
        *started.borrow_mut() = cancel.clone();
        update_in_background(window.as_weak(), workspace.clone(), cancel);
    });

    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_cancel(move || {
        cancelled.borrow().store(true, Ordering::Relaxed);
        if let Some(window) = handle.upgrade() {
            let update: Update<'_> = window.global::<Update>();
            update.set_installing_screen(false);
            update.set_stage(UpdateStage::Available);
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

/// Compares the latest release with this Koi on another thread and tells the settings what
/// it found.
fn check_in_background(window: Weak<AppWindow>) {
    std::thread::spawn(move || {
        let outcome: Result<Option<Release>, String> = newer_release();
        let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
            let update: Update<'_> = window.global::<Update>();
            match outcome {
                Ok(Some(release)) => {
                    update.set_rebuilt(release.rebuilt);
                    update.set_version(release.tag.into());
                    update.set_stage(UpdateStage::Available);
                }
                Ok(None) => update.set_stage(UpdateStage::UpToDate),
                Err(message) => {
                    update.set_error(message.into());
                    update.set_stage(UpdateStage::Failed);
                }
            }
        });
    });
}
