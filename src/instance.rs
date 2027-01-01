//! A single Koi per user: a second start shows the one already running, which may be
//! in the notification area, instead of opening another. Both talk through a named pipe.
//!
//! Starting Koi in another folder makes the running one give way, unless it is busy.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use slint::{ComponentHandle, Weak};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use crate::cli::{self, Request};
use crate::{AppWindow, VoiceMode, tray};

/// Answer of the running Koi when it shows itself.
const SHOWN: &str = "shown";

/// Answer of the running Koi when it quits to let the new one start.
const GIVING_WAY: &str = "giving way";

/// Longest wait for the answer of the running Koi.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Pause between attempts to take the place of a Koi that is quitting.
const RETRY_PAUSE: Duration = Duration::from_millis(200);

/// Attempts to take that place before starting without it.
const RETRIES: u32 = 50;

/// How this start of Koi goes on.
pub enum Claim {
    /// It is the only one, and listens for the next ones on the pipe.
    Only(NamedPipeServer),
    /// The running one has shown itself, so this one has nothing to do.
    HandedOver,
    /// The pipe cannot be used, so this one starts without knowing about others.
    Unknown,
}

/// Name of the pipe, one for each user of the computer.
fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\koi-{user}")
}

/// Creates the pipe, which only works while no other Koi holds it.
fn listen() -> io::Result<NamedPipeServer> {
    ServerOptions::new()
        .first_pipe_instance(true)
        .create(pipe_name())
}

/// Takes the place of the only Koi, or passes the `request` of the command line to the
/// running one, which shows itself. After an update it waits for the replaced one instead.
pub async fn claim(request: &Request) -> Claim {
    if let Ok(server) = listen() {
        return Claim::Only(server);
    }
    if request.updated {
        return take_over().await;
    }
    match ask(request).await {
        Ok(answer) if answer == GIVING_WAY => take_over().await,
        Ok(_) => Claim::HandedOver,
        Err(_) => Claim::Unknown,
    }
}

/// Tells the running Koi what was requested and returns what it answers.
async fn ask(request: &Request) -> io::Result<String> {
    let client: NamedPipeClient = ClientOptions::new().open(pipe_name())?;
    let mut pipe: BufReader<NamedPipeClient> = BufReader::new(client);
    let folder: Option<PathBuf> = request
        .folder
        .as_deref()
        .map(|folder: &Path| PathBuf::from(canonical(folder)));
    let sent: String = serde_json::to_string(&Request {
        folder,
        ask: request.ask.clone(),
        ..*request
    })?;
    pipe.write_all(format!("{sent}\n").as_bytes()).await?;
    let mut answer: String = String::new();
    tokio::time::timeout(ANSWER_TIMEOUT, pipe.read_line(&mut answer)).await??;
    Ok(answer.trim_end().to_string())
}

/// Waits for the Koi that is quitting to let go of the pipe.
async fn take_over() -> Claim {
    for _ in 0..RETRIES {
        tokio::time::sleep(RETRY_PAUSE).await;
        if let Ok(server) = listen() {
            return Claim::Only(server);
        }
    }
    Claim::Unknown
}

/// The folder written the same way however it was named.
fn canonical(folder: &Path) -> String {
    std::fs::canonicalize(folder)
        .unwrap_or_else(|_: io::Error| folder.to_path_buf())
        .display()
        .to_string()
}

/// Answers the later starts of Koi for as long as this one runs.
pub fn serve(window: &AppWindow, server: NamedPipeServer, runtime: &Handle, workspace: PathBuf) {
    let handle: Weak<AppWindow> = window.as_weak();
    let own_folder: String = canonical(&workspace);
    runtime.spawn(async move {
        let mut server: NamedPipeServer = server;
        loop {
            if server.connect().await.is_err() {
                return;
            }
            let Ok(next) = ServerOptions::new().create(pipe_name()) else {
                return;
            };
            let connected: NamedPipeServer = std::mem::replace(&mut server, next);
            let _ =
                tokio::time::timeout(ANSWER_TIMEOUT, answer(connected, &handle, &own_folder)).await;
        }
    });
}

/// Reads one request, shows the window or makes way, and says which of the two.
async fn answer(
    server: NamedPipeServer,
    window: &Weak<AppWindow>,
    own_folder: &str,
) -> io::Result<()> {
    let mut pipe: BufReader<NamedPipeServer> = BufReader::new(server);
    let mut line: String = String::new();
    pipe.read_line(&mut line).await?;
    let request: Request = serde_json::from_str(&line)?;
    let elsewhere: bool = request
        .folder
        .as_deref()
        .is_some_and(|folder: &Path| !folder.to_string_lossy().eq_ignore_ascii_case(own_folder));

    let (decision, decided): (oneshot::Sender<bool>, oneshot::Receiver<bool>) = oneshot::channel();
    let _ = window.upgrade_in_event_loop(move |window: AppWindow| {
        let _ = decision.send(show_or_give_way(&window, elsewhere, &request));
    });
    let gives_way: bool = decided.await.unwrap_or(false);
    let reply: &str = if gives_way { GIVING_WAY } else { SHOWN };
    pipe.write_all(format!("{reply}\n").as_bytes()).await?;
    pipe.flush().await?;
    if gives_way {
        let _ = window.upgrade_in_event_loop(|window: AppWindow| {
            if let Err(error) = slint::quit_event_loop() {
                window.set_error_text(format!("Could not quit: {error}").into());
            }
        });
    }
    Ok(())
}

/// Whether to quit for a Koi asked to work `elsewhere`. When not, the window is shown and
/// does what was requested.
fn show_or_give_way(window: &AppWindow, elsewhere: bool, request: &Request) -> bool {
    let busy: bool = window.get_busy() || window.get_voice_mode() != VoiceMode::Idle;
    if elsewhere && !busy {
        return true;
    }
    tray::reveal(window);
    if elsewhere {
        window.set_error_text("Wait for Koi to finish to open another folder".into());
    } else {
        cli::run(window, request);
    }
    false
}
