//! What Koi is asked to do on its command line, and the console where it answers.

use std::ffi::OsString;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

use crate::{AppWindow, Chats, Setup, VoiceMode, autostart, send_option};

/// Text printed by `--help`.
const HELP: &str = "Usage: koi [folder] [options]

  folder              Folder to work in, the home folder by default
  -a, --ask <text>    Send a message, or one of your /commands
  -n, --new           Start a new chat
  -l, --live          Open the live mode to talk
      --background    Start without opening the window
  -h, --help          Show this help
  -V, --version       Show the version";

/// Argument of the Koi that an update starts, which waits for the replaced one to end.
pub const UPDATED_ARGUMENT: &str = "--updated";

/// What to do once Koi is open, also sent to the Koi that is already running.
#[derive(Serialize, Deserialize, Default)]
pub struct Request {
    pub folder: Option<PathBuf>,
    pub ask: Option<String>,
    pub new_chat: bool,
    pub live: bool,
    #[serde(default)]
    pub updated: bool,
}

impl Request {
    /// Whether something has to be done in the window besides opening it.
    pub fn acts(&self) -> bool {
        self.ask.is_some() || self.new_chat || self.live
    }
}

/// How a command line was understood.
pub enum Command {
    /// Open Koi, without its window if `background`, and do what was requested.
    Open { request: Request, background: bool },
    /// Print the text and leave.
    Print(String),
    /// Print what is wrong with the command line and leave.
    Reject(String),
}

/// Reads the arguments that follow the name of the program.
pub fn parse(mut arguments: impl Iterator<Item = OsString>) -> Command {
    let mut request: Request = Request::default();
    let mut background: bool = false;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("-h" | "--help") => return Command::Print(HELP.to_string()),
            Some("-V" | "--version") => {
                return Command::Print(format!("Koi {}", env!("CARGO_PKG_VERSION")));
            }
            Some("-n" | "--new") => request.new_chat = true,
            Some("-l" | "--live") => request.live = true,
            Some(autostart::BACKGROUND_ARGUMENT) => background = true,
            Some(UPDATED_ARGUMENT) => request.updated = true,
            Some("-a" | "--ask") => match arguments.next() {
                Some(text) => request.ask = Some(text.to_string_lossy().into_owned()),
                None => return Command::Reject("--ask needs a text".to_string()),
            },
            Some(option) if option.starts_with('-') => {
                return Command::Reject(format!("unknown option {option}"));
            }
            _ if request.folder.is_some() => {
                return Command::Reject("only one folder can be opened".to_string());
            }
            _ => request.folder = Some(PathBuf::from(argument)),
        }
    }
    if request.ask.is_some() && request.live {
        return Command::Reject("--ask and --live cannot go together".to_string());
    }
    Command::Open {
        request,
        background,
    }
}

/// Does in the window what was requested, unless Koi is busy. During the first start the
/// message is only written in the prompt box.
pub fn run(window: &AppWindow, request: &Request) {
    if !request.acts() {
        return;
    }
    if window.global::<Setup>().get_active() {
        if let Some(text) = &request.ask {
            window.set_prompt(text.into());
        }
        return;
    }
    if window.get_busy() || window.get_voice_mode() != VoiceMode::Idle {
        window.set_error_text("Wait for Koi to finish before asking from the terminal".into());
        return;
    }
    if request.new_chat {
        window.global::<Chats>().invoke_start();
    }
    if let Some(text) = &request.ask {
        send_option(window, text.into());
    }
    if request.live {
        window.invoke_start_live();
    }
}

/// Prints `text` in the terminal that started Koi, which has no console of its own.
pub fn print(text: &str) {
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    println!("{text}");
}
