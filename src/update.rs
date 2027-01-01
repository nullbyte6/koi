//! Looks for a newer release of Koi, or a newer build of its own version, when it opens and
//! once a day while it stays open.

use std::fs;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, Response};
use rusqlite::{Connection, Row};
use serde_json::Value;
use slint::{ComponentHandle, Timer, TimerMode, Weak};
use tokio::runtime::Handle;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

use crate::{AppWindow, Preferences, Update};

/// Address that describes the latest release.
const LATEST_RELEASE: &str = "https://api.github.com/repos/nullbyte6/koi/releases/latest";

/// Page from which the latest release is downloaded.
const DOWNLOAD_PAGE: &str = "https://github.com/nullbyte6/koi/releases/latest";

/// Time between looks for a release.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Longest time that a look may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// File of a release that holds Koi.
const EXECUTABLE_NAME: &str = "koi.exe";

/// The latest release: its tag, such as `v27.01`, and the digest and upload time of its
/// executable, if it has one.
struct Release {
    tag: String,
    digest: Option<String>,
    uploaded_at: Option<String>,
}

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
        let released: Option<Version> = parse(&release.tag);
        let rebuilt: bool = released == current && is_newer_build(&release);
        if released > current || rebuilt {
            let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
                let update: Update<'_> = window.global::<Update>();
                update.set_rebuilt(rebuilt);
                update.set_version(release.tag.into());
            });
        }
    });
}

/// Whether the released executable differs from the running one and was uploaded after the
/// running one was written, so that a local build is not taken for an old one.
fn is_newer_build(release: &Release) -> bool {
    let (Some(digest), Some(uploaded_at)) = (&release.digest, &release.uploaded_at) else {
        return false;
    };
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let written: Option<u64> = fs::metadata(&executable)
        .and_then(|metadata: fs::Metadata| metadata.modified())
        .ok()
        .and_then(|time: SystemTime| time.duration_since(UNIX_EPOCH).ok())
        .map(|since: Duration| since.as_secs());
    let (Some(written), Some(uploaded)) = (written, unix_seconds(uploaded_at)) else {
        return false;
    };
    uploaded > written
        && fs::read(&executable)
            .ok()
            .and_then(|bytes: Vec<u8>| sha256(&bytes))
            .is_some_and(|own: String| own != *digest)
}

/// A time such as `2027-01-01T11:18:30Z` as seconds since 1970.
fn unix_seconds(time: &str) -> Option<u64> {
    let database: Connection = Connection::open_in_memory().ok()?;
    let seconds: i64 = database
        .query_row("SELECT unixepoch(?1)", [time], |row: &Row<'_>| row.get(0))
        .ok()?;
    u64::try_from(seconds).ok()
}

/// The SHA-256 of some bytes, written as the releases give it.
fn sha256(bytes: &[u8]) -> Option<String> {
    let mut hash: [u8; 32] = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) }
        .ok()
        .ok()?;
    let digits: String = hash.iter().map(|byte: &u8| format!("{byte:02x}")).collect();
    Some(format!("sha256:{digits}"))
}

/// Asks GitHub for the latest release.
async fn latest_release() -> Result<Release, String> {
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
    let tag: String = release["tag_name"]
        .as_str()
        .ok_or("the release has no tag")?
        .to_string();
    let executable: Option<&Value> =
        release["assets"]
            .as_array()
            .and_then(|assets: &Vec<Value>| {
                assets
                    .iter()
                    .find(|asset: &&Value| asset["name"] == EXECUTABLE_NAME)
            });
    let field = |name: &str| -> Option<String> {
        executable
            .and_then(|asset: &Value| asset[name].as_str())
            .map(str::to_string)
    };
    Ok(Release {
        digest: field("digest"),
        uploaded_at: field("updated_at"),
        tag,
    })
}

/// The year and month of a tag such as `v27.01` or of a version such as `27.1.0`.
fn parse(version: &str) -> Option<Version> {
    let mut parts: std::str::Split<'_, char> = version.trim_start_matches('v').split('.');
    let year: u32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    Some((year, month))
}
