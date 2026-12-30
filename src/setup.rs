//! Shows the screen that downloads the speech models until they are all there, then starts
//! the voice.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use koi::model_download::{self, ModelFile, Progress};
use koi::voice_server;
use slint::{ComponentHandle, Weak};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;

use crate::{AppWindow, Setup};

/// Pause between updates of the progress on screen.
const UPDATE_INTERVAL: Duration = Duration::from_millis(200);

/// Bytes in the gigabyte that the screen counts in.
const GIGABYTE: f64 = 1_000_000_000.0;

/// Starts the voice if the models are there, and otherwise shows their download first.
pub fn connect(window: &AppWindow, runtime: Handle, data: PathBuf) {
    if model_download::missing(&data).is_empty() {
        start_voice(window, &data);
        return;
    }
    let task: Rc<RefCell<JoinHandle<()>>> =
        Rc::new(RefCell::new(start(window, &runtime, data.clone())));
    let setup: Setup<'_> = window.global::<Setup>();

    let handle: Weak<AppWindow> = window.as_weak();
    let running: Rc<RefCell<JoinHandle<()>>> = task.clone();
    let folder: PathBuf = data.clone();
    setup.on_retry(move || {
        if let Some(window) = handle.upgrade() {
            running.replace(start(&window, &runtime, folder.clone()));
        }
    });

    setup.on_warn(play_warning_sound);

    let handle: Weak<AppWindow> = window.as_weak();
    setup.on_skip(move || {
        task.borrow().abort();
        if let Some(window) = handle.upgrade() {
            window.global::<Setup>().set_active(false);
            window.invoke_focus_prompt();
            start_voice(&window, &data);
        }
    });
}

/// Plays the sound that Windows uses for warnings.
fn play_warning_sound() {
    let _ = unsafe { MessageBeep(MB_ICONWARNING) };
}

/// Shows the screen and downloads what is missing in the background.
fn start(window: &AppWindow, runtime: &Handle, data: PathBuf) -> JoinHandle<()> {
    let setup: Setup<'_> = window.global::<Setup>();
    setup.set_error("".into());
    setup.set_active(true);

    let handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        let files: Vec<ModelFile> = model_download::missing(&data);
        let mut updated: Option<Instant> = None;
        let outcome: Result<(), String> =
            model_download::download(&files, |progress: Progress<'_>| {
                let due: bool =
                    updated.is_none_or(|updated: Instant| updated.elapsed() >= UPDATE_INTERVAL);
                if due || progress.downloaded == progress.total {
                    updated = Some(Instant::now());
                    show(&handle, &progress);
                }
            })
            .await;
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| match outcome {
            Ok(()) if window.global::<Setup>().get_active() => {
                window.global::<Setup>().set_active(false);
                window.invoke_focus_prompt();
                start_voice(&window, &data);
            }
            Ok(()) => {}
            Err(error) => window.global::<Setup>().set_error(error.into()),
        });
    })
}

/// Puts the progress of the download on the screen.
fn show(handle: &Weak<AppWindow>, progress: &Progress<'_>) {
    let file: String = progress.file.to_string();
    let downloaded: u64 = progress.downloaded;
    let total: u64 = progress.total;
    let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
        let setup: Setup<'_> = window.global::<Setup>();
        setup.set_file(file.into());
        setup.set_fraction((downloaded as f64 / total as f64) as f32);
        setup.set_downloaded(gigabytes(downloaded).into());
        setup.set_total(gigabytes(total).into());
    });
}

/// A number of bytes in gigabytes with one decimal.
fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GIGABYTE)
}

/// Launches the voice server and shows why if it cannot be launched.
fn start_voice(window: &AppWindow, data: &Path) {
    if let Err(message) = voice_server::start(data) {
        window.set_error_text(message.into());
    }
}
