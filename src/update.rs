//! Looks for a newer release of Koi, when it opens and once a day while it stays open.

use std::process::Command;
use std::time::Duration;

use reqwest::{Client, Response};
use serde_json::Value;
use slint::{ComponentHandle, Timer, TimerMode, Weak};
use tokio::runtime::Handle;

use crate::{AppWindow, Preferences, Update};

/// Address that describes the latest release.
const LATEST_RELEASE: &str = "https://api.github.com/repos/nullbyte6/koi/releases/latest";

/// Page from which the latest release is downloaded.
const DOWNLOAD_PAGE: &str = "https://github.com/nullbyte6/koi/releases/latest";

/// Time between looks for a release.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Longest time that a look may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// A version as its year and month, which sort in the order of the releases.
type Version = (u32, u32);

/// Looks for a release at once and then once a day, while the returned timer lives, and
/// opens the download page from the card.
pub fn connect(window: &AppWindow, runtime: Handle) -> Timer {
    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_download(move || {
        if let Err(error) = Command::new("explorer").arg(DOWNLOAD_PAGE).spawn()
            && let Some(window) = handle.upgrade()
        {
            window.set_error_text(format!("Could not open the download page: {error}").into());
        }
    });

    look(window, &runtime);
    let handle: Weak<AppWindow> = window.as_weak();
    let timer: Timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_INTERVAL, move || {
        if let Some(window) = handle.upgrade() {
            look(&window, &runtime);
        }
    });
    timer
}

/// Shows the card if the latest release is newer than this Koi, unless the settings turn
/// the look off. A look that fails, as it does without a connection, is left for the next one.
fn look(window: &AppWindow, runtime: &Handle) {
    if !window.global::<Preferences>().get_check_updates() {
        return;
    }
    let window: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        let Ok(release) = latest_release().await else {
            return;
        };
        let current: Option<Version> = parse(env!("CARGO_PKG_VERSION"));
        if parse(&release) > current {
            let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
                window.global::<Update>().set_version(release.into());
            });
        }
    });
}

/// The tag of the latest release, such as `v27.01`.
async fn latest_release() -> Result<String, String> {
    let describe = |error: reqwest::Error| -> String { error.to_string() };
    let client: Client = Client::builder()
        .user_agent("Koi")
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(describe)?;
    let response: Response = client
        .get(LATEST_RELEASE)
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(describe)?;
    let body: String = response.text().await.map_err(describe)?;
    let release: Value =
        serde_json::from_str(&body).map_err(|error: serde_json::Error| error.to_string())?;
    release["tag_name"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "the release has no tag".to_string())
}

/// The year and month of a tag such as `v27.01` or of a version such as `27.1.0`.
fn parse(version: &str) -> Option<Version> {
    let mut parts: std::str::Split<'_, char> = version.trim_start_matches('v').split('.');
    let year: u32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    Some((year, month))
}
