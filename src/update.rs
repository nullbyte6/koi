//! Looks for a newer release of Koi, or a newer build of its own version, when it opens and
//! once a day while it stays open. The release is downloaded, put in the place of the running
//! executable and started.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, ClientBuilder, Response};
use rusqlite::{Connection, Row};
use serde_json::Value;
use slint::{ComponentHandle, Timer, TimerMode, Weak};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

use crate::cli::UPDATED_ARGUMENT;
use crate::{AppWindow, Preferences, Update, UpdateStage};

/// Address that describes the latest release.
const LATEST_RELEASE: &str = "https://api.github.com/repos/nullbyte6/koi/releases/latest";

/// Page from which the latest release is downloaded.
const DOWNLOAD_PAGE: &str = "https://github.com/nullbyte6/koi/releases/latest";

/// Time between looks for a release.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Longest time that a look may take, and that a download may stay silent.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// Extension of the downloaded executable while it waits to be put in place.
const NEW_EXTENSION: &str = "new.exe";

/// Extension of the replaced executable, which Windows keeps in use until Koi ends.
const OLD_EXTENSION: &str = "old.exe";

/// File of a release that holds Koi.
const EXECUTABLE_NAME: &str = "koi.exe";

/// The latest release: its tag, such as `v27.01`, and the address, size, digest and upload
/// time of its executable, if it has one.
struct Release {
    tag: String,
    address: Option<String>,
    size: u64,
    digest: Option<String>,
    uploaded_at: Option<String>,
}

/// A version as its year and month, which sort in the order of the releases.
type Version = (u32, u32);

/// Looks for a release at once and then once a day, while the returned timer lives, and
/// installs it from the card. Koi starts again in `workspace`.
pub fn connect(window: &AppWindow, runtime: Handle, workspace: PathBuf) -> Timer {
    connect_card(window, runtime.clone(), workspace);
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

/// Downloads and installs from the card, stops a download and opens the download page when
/// installing fails.
fn connect_card(window: &AppWindow, runtime: Handle, workspace: PathBuf) {
    let download: Rc<RefCell<Option<JoinHandle<()>>>> = Rc::default();

    let handle: Weak<AppWindow> = window.as_weak();
    let started: Rc<RefCell<Option<JoinHandle<()>>>> = download.clone();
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
        let task: JoinHandle<()> = runtime.spawn(update_koi(window.as_weak(), workspace.clone()));
        *started.borrow_mut() = Some(task);
    });

    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Update>().on_cancel(move || {
        if let Some(task) = download.borrow_mut().take() {
            task.abort();
        }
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

/// Removes the executable that an update replaced, once nothing uses it.
pub fn remove_replaced() {
    if let Ok(executable) = std::env::current_exe() {
        let _ = fs::remove_file(executable.with_extension(OLD_EXTENSION));
    }
}

/// Replaces this Koi with the latest release and starts it, then ends this one. A failure is
/// shown on the screen of the update.
async fn update_koi(window: Weak<AppWindow>, workspace: PathBuf) {
    let outcome: Result<(), String> = download_and_start(&window, &workspace).await;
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
}

/// Downloads the released executable, checks it against its digest, puts it in the place of
/// the running one and starts it.
async fn download_and_start(window: &Weak<AppWindow>, workspace: &Path) -> Result<(), String> {
    let release: Release = latest_release().await?;
    let executable: PathBuf =
        std::env::current_exe().map_err(|error: std::io::Error| error.to_string())?;
    let downloaded: PathBuf = executable.with_extension(NEW_EXTENSION);
    download(window, &release, &downloaded).await?;
    let bytes: Vec<u8> = tokio::fs::read(&downloaded)
        .await
        .map_err(|error: std::io::Error| error.to_string())?;
    if release.digest.is_none() || sha256(&bytes) != release.digest {
        let _ = fs::remove_file(&downloaded);
        return Err("the downloaded file does not match the release".to_string());
    }
    let _ = window.upgrade_in_event_loop(|window: AppWindow| {
        window.global::<Update>().set_stage(UpdateStage::Installing);
    });
    install(&downloaded, &executable)?;
    Command::new(&executable)
        .arg(UPDATED_ARGUMENT)
        .arg(workspace)
        .spawn()
        .map_err(|error: std::io::Error| format!("Koi was updated but did not start: {error}"))?;
    Ok(())
}

/// Writes the released executable to `target`, showing how far it has got.
async fn download(
    window: &Weak<AppWindow>,
    release: &Release,
    target: &Path,
) -> Result<(), String> {
    let describe = |error: reqwest::Error| -> String { error.to_string() };
    let describe_file = |error: std::io::Error| -> String { error.to_string() };
    let address: &str = release
        .address
        .as_deref()
        .ok_or("the release has no executable")?;
    let mut response: Response = client()
        .read_timeout(CHECK_TIMEOUT)
        .build()
        .map_err(describe)?
        .get(address)
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(describe)?;
    let mut file: File = File::create(target).await.map_err(describe_file)?;
    let mut written: u64 = 0;
    let mut shown: u64 = 0;
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        file.write_all(&chunk).await.map_err(describe_file)?;
        written += chunk.len() as u64;
        let percent: u64 = (written * 100).checked_div(release.size).unwrap_or(0);
        if percent > shown {
            shown = percent;
            let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
                window
                    .global::<Update>()
                    .set_fraction(percent as f32 / 100.0);
            });
        }
    }
    file.flush().await.map_err(describe_file)
}

/// Puts the downloaded executable where the running one is, which is renamed because Windows
/// does not let it be overwritten. It is put back if the new one cannot take its place.
fn install(downloaded: &Path, executable: &Path) -> Result<(), String> {
    let describe = |error: std::io::Error| -> String { format!("cannot replace Koi: {error}") };
    let replaced: PathBuf = executable.with_extension(OLD_EXTENSION);
    let _ = fs::remove_file(&replaced);
    fs::rename(executable, &replaced).map_err(describe)?;
    if let Err(error) = fs::rename(downloaded, executable) {
        let _ = fs::rename(&replaced, executable);
        return Err(describe(error));
    }
    Ok(())
}

/// The start of a client of GitHub.
fn client() -> ClientBuilder {
    Client::builder()
        .user_agent("Koi")
        .connect_timeout(CHECK_TIMEOUT)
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
    let response: Response = client()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(describe)?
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
        address: field("browser_download_url"),
        size: executable
            .and_then(|asset: &Value| asset["size"].as_u64())
            .unwrap_or_default(),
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
