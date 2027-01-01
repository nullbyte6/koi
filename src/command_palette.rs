//! Command palette: the commands it offers and how it searches and runs them. Text that
//! starts with `>` is run in PowerShell instead.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use koi::settings::Settings;
use koi::settings::{LANGUAGES, language_at};
use koi::store::Store;
use koi::translation::translate;
use koi::undo;
use koi::user_command::{SHORTCUTS, UserCommand};
use ollama_rs::generation::chat::ChatMessage;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{
    AppWindow, CommandMatch, Commands, Conversing, EntryKind, Preferences, Switch, VoiceMode, lock,
    own_commands, push_entry, shell, training_export,
};

/// Command whose shortcut is the one chosen in the settings.
const MINI_WINDOW: &str = "Mini window";

/// First character of the text that is a command of PowerShell.
const SHELL_PREFIX: char = '>';

/// What some commands work with besides the window.
pub struct Context {
    pub store: Arc<Store>,
    pub data: PathBuf,
    pub workspace: PathBuf,
    pub conversing: Conversing,
    pub settings: Rc<RefCell<Settings>>,
}

/// Something the user can run by its English name or its translations.
struct Command {
    name: &'static str,
    shortcut: &'static str,
    run: fn(&AppWindow, &Context),
}

/// A command without a keyboard shortcut.
const fn command(name: &'static str, run: fn(&AppWindow, &Context)) -> Command {
    shortcut(name, "", run)
}

/// A command that the keyboard also runs.
const fn shortcut(
    name: &'static str,
    shortcut: &'static str,
    run: fn(&AppWindow, &Context),
) -> Command {
    Command {
        name,
        shortcut,
        run,
    }
}

/// Every command of the palette, in the order it lists them. New commands are added here.
const COMMANDS: &[Command] = &[
    shortcut("New chat", "Ctrl + N", |window, _| window.invoke_new_chat()),
    command(MINI_WINDOW, |window, _| window.invoke_toggle_mini()),
    command("Stop the reply", |window, _| {
        if window.get_busy() {
            window.invoke_stop();
        }
    }),
    command("Continue in another chat", |window, _| {
        if !window.get_busy() {
            window.invoke_fork();
        }
    }),
    command("Copy the chat", |window, _| window.invoke_copy_chat()),
    command("Where did I leave off?", catch_up),
    command("Attach files", |window, _| window.invoke_attach()),
    command("Ask about a part of the screen", |window, _| {
        window.invoke_grab_screen()
    }),
    command("Dictate", |window, _| window.invoke_dictate()),
    command("Start live mode", |window, _| window.invoke_start_live()),
    command("Undo the last change", undo_last),
    command("Export training examples", export_examples),
    shortcut("History", "Ctrl + H", |window, _| {
        window.invoke_open_section(5)
    }),
    shortcut("Settings", "Ctrl + B, 1", |window, _| {
        window.invoke_open_section(1)
    }),
    command("Summary", |window, _| window.invoke_open_section(8)),
    shortcut("Memories", "Ctrl + B, 2", |window, _| {
        window.invoke_open_section(2)
    }),
    shortcut("Calendar", "Ctrl + B, 7", |window, _| {
        window.invoke_open_section(7)
    }),
    shortcut("Routines", "Ctrl + B, 6", |window, _| {
        window.invoke_open_section(6)
    }),
    shortcut("Danger zone", "Ctrl + B, 3", |window, _| {
        window.invoke_open_section(3)
    }),
    shortcut("About Koi", "Ctrl + B, 4", |window, _| {
        window.invoke_open_section(4)
    }),
    shortcut("Expand or collapse the sidebar", "Ctrl + B", |window, _| {
        window.invoke_toggle_sidebar()
    }),
    shortcut(
        "Hide or show the conversation",
        "Ctrl + Shift + C",
        |window, _| window.invoke_toggle_conversation(),
    ),
    shortcut("Zoom in", "Ctrl + +", |window, _| window.invoke_zoom(1)),
    shortcut("Zoom out", "Ctrl + -", |window, _| window.invoke_zoom(-1)),
    shortcut("Reset the zoom", "Ctrl + 0", |window, _| {
        window.invoke_zoom(0)
    }),
    command("Ask before acting, or act without asking", |window, _| {
        let on: bool = window.global::<Preferences>().get_automatic();
        flip(window, Switch::Automatic, !on);
    }),
    command("Water ripples on or off", |window, _| {
        let on: bool = window.global::<Preferences>().get_ripples();
        flip(window, Switch::Ripples, !on);
    }),
    command(
        "Tell me where I left off when I return, on or off",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_welcome_back();
            flip(window, Switch::WelcomeBack, !on);
        },
    ),
    command("Next color theme", |window, _| {
        window.global::<Preferences>().invoke_step_color_theme(1)
    }),
    command("Previous color theme", |window, _| {
        window.global::<Preferences>().invoke_step_color_theme(-1)
    }),
    command("High contrast on or off", |window, _| {
        let on: bool = window.global::<Preferences>().get_high_contrast();
        flip(window, Switch::HighContrast, !on);
    }),
    command("Narrator on or off", |window, _| {
        let on: bool = window.global::<Preferences>().get_narrator();
        flip(window, Switch::Narrator, !on);
    }),
    command("Listen for the name of Koi, on or off", |window, _| {
        let on: bool = window.global::<Preferences>().get_listening();
        flip(window, Switch::ListenForName, !on);
    }),
    command("Mode: automatic", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(0)
    }),
    command("Mode: conversation", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(1)
    }),
    command("Mode: agent", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(2)
    }),
    command("Language: English", |window, _| {
        window.global::<Preferences>().invoke_choose_language(0)
    }),
    command("Language: Spanish", |window, _| {
        window.global::<Preferences>().invoke_choose_language(1)
    }),
    command("Language: French", |window, _| {
        window.global::<Preferences>().invoke_choose_language(2)
    }),
    command("Language: Japanese", |window, _| {
        window.global::<Preferences>().invoke_choose_language(3)
    }),
    command("Language: Simplified Chinese", |window, _| {
        window.global::<Preferences>().invoke_choose_language(4)
    }),
    command("Accent: Windows", |window, _| choose_accent(window, -1)),
    command("Accent: teal", |window, _| choose_accent(window, 0)),
    command("Accent: green", |window, _| choose_accent(window, 1)),
    command("Accent: blue", |window, _| choose_accent(window, 2)),
    command("Accent: purple", |window, _| choose_accent(window, 3)),
    command("Accent: gold", |window, _| choose_accent(window, 4)),
    command("Accent: orange", |window, _| choose_accent(window, 5)),
    command("Accent: pink", |window, _| choose_accent(window, 6)),
    command("Accent: custom", |window, _| choose_accent(window, 7)),
    command("Open the working folder", |window, context| {
        open_folder(window, &context.workspace)
    }),
    command("Change the working folder", |window, _| {
        window.invoke_choose_folder()
    }),
    command("Commit or push with git", |window, _| {
        window.invoke_check_git()
    }),
    command("Open the data folder", |window, context| {
        open_folder(window, &context.data)
    }),
    command("Quit Koi", |window, _| {
        if let Err(error) = slint::quit_event_loop() {
            window.set_error_text(format!("Could not quit: {error}").into());
        }
    }),
];

/// Asks Koi where the user left off, keeping what was being written in the prompt.
fn catch_up(window: &AppWindow, _: &Context) {
    if window.get_busy() || window.get_voice_mode() != VoiceMode::Idle {
        return;
    }
    let question: &str = translate(shown_language(window), "Welcome", "Where did I leave off?");
    let draft: SharedString = window.get_prompt();
    window.set_prompt(question.into());
    window.invoke_send();
    window.set_prompt(draft);
}

/// Turns one of the switches of the settings on or off.
fn flip(window: &AppWindow, switch: Switch, on: bool) {
    window.global::<Preferences>().invoke_flip(switch, on);
}

/// Chooses the accent color at `index` in the settings, or the one of Windows with -1.
fn choose_accent(window: &AppWindow, index: i32) {
    window.global::<Preferences>().invoke_choose_accent(index);
}

/// Reverts the newest change of a file, memory, reminder, task or routine.
fn undo_last(window: &AppWindow, context: &Context) {
    if window.get_busy() {
        return;
    }
    match undo::undo_last(&context.store, &context.data.join("backups")) {
        Ok(summary) => push_entry(window, EntryKind::Tool, summary.into()),
        Err(error) => window.set_error_text(format!("Could not undo: {error}").into()),
    }
}

/// Writes the saved chats as training examples, with the instructions the model gets now.
fn export_examples(window: &AppWindow, context: &Context) {
    let instructions: String = lock(&context.conversing.session)
        .conversation
        .messages()
        .first()
        .map(|message: &ChatMessage| message.content.clone())
        .unwrap_or_default();
    let folder: PathBuf = context.data.join("training");
    match training_export::export(&context.store, &folder, &instructions) {
        Ok(summary) => {
            push_entry(window, EntryKind::Tool, summary.into());
            open_folder(window, &folder);
        }
        Err(error) => window.set_error_text(format!("Could not export: {error}").into()),
    }
}

/// Shows a folder in the file manager of Windows.
fn open_folder(window: &AppWindow, folder: &Path) {
    if let Err(error) = std::process::Command::new("explorer").arg(folder).spawn() {
        window.set_error_text(format!("Could not open the folder: {error}").into());
    }
}

/// A row of the palette: one of the commands of Koi, or one of the user with its place in
/// the list of theirs.
#[derive(Clone)]
enum Match {
    BuiltIn(&'static Command),
    Own(usize, UserCommand),
}

impl Match {
    /// What the row shows.
    fn item(&self, language: &str) -> CommandMatch {
        match self {
            Match::BuiltIn(command) => CommandMatch {
                name: translate(language, "Command", command.name).into(),
                shortcut: command.shortcut.into(),
            },
            Match::Own(place, command) => CommandMatch {
                name: command.name.trim().into(),
                shortcut: if *place < SHORTCUTS {
                    format!("Ctrl + {}", place + 1).into()
                } else {
                    SharedString::new()
                },
            },
        }
    }
}

/// Fills the palette and reacts to what the user types and picks in it.
pub fn connect(window: &AppWindow, context: Context) {
    let shown: Rc<RefCell<Vec<Match>>> = Rc::default();
    let commands: Commands<'_> = window.global::<Commands>();

    let typed: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let handle: Weak<AppWindow> = window.as_weak();
    let matches: Rc<RefCell<Vec<Match>>> = shown.clone();
    let settings: Rc<RefCell<Settings>> = context.settings.clone();
    let written: Rc<RefCell<Option<String>>> = typed.clone();
    commands.on_search(move |query: SharedString| {
        let Some(window) = handle.upgrade() else {
            return;
        };
        written.replace(shell_command(&query));
        match written.borrow().as_deref() {
            Some(command) => offer(&window, command),
            None => {
                matches.replace(search(&query, &settings.borrow().commands));
                list(&window, &matches.borrow());
            }
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    commands.on_run(move |index: i32| {
        if let Some(written) = typed.borrow().as_deref() {
            if let Some(window) = handle.upgrade()
                && !written.is_empty()
            {
                shell::run(
                    &window,
                    &context.conversing,
                    &context.workspace,
                    written.to_string(),
                );
            }
            return;
        }
        let chosen: Option<Match> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| shown.borrow().get(index).cloned());
        match (handle.upgrade(), chosen) {
            (Some(window), Some(Match::BuiltIn(command))) => (command.run)(&window, &context),
            (Some(window), Some(Match::Own(_, command))) => own_commands::run(
                &window,
                &context.conversing,
                &context.workspace,
                &command.with(""),
            ),
            _ => {}
        }
    });
}

/// Code of the language of the interface.
fn shown_language(window: &AppWindow) -> &'static str {
    language_at(window.global::<Preferences>().get_language_index())
}

/// Shows the matching commands in the language of the interface.
fn list(window: &AppWindow, matches: &[Match]) {
    let language: &str = shown_language(window);
    let mini: SharedString = window.global::<Preferences>().get_mini_shortcut();
    let items: Vec<CommandMatch> = matches
        .iter()
        .map(|found: &Match| {
            let mut item: CommandMatch = found.item(language);
            if matches!(found, Match::BuiltIn(command) if command.name == MINI_WINDOW) {
                item.shortcut = mini.clone();
            }
            item
        })
        .collect();
    window
        .global::<Commands>()
        .set_matches(ModelRc::new(VecModel::from(items)));
}

/// The command of PowerShell written after the prefix, if the text starts with it.
fn shell_command(query: &str) -> Option<String> {
    let command: &str = query.trim_start().strip_prefix(SHELL_PREFIX)?;
    Some(command.trim().to_string())
}

/// Shows, as the only match, the command that Enter runs.
fn offer(window: &AppWindow, command: &str) {
    let language: &str = shown_language(window);
    let name: SharedString = if command.is_empty() {
        translate(language, "Command", "Write a PowerShell command").into()
    } else {
        translate(language, "Command", "Run: {}")
            .replace("{}", command)
            .into()
    };
    let item: CommandMatch = CommandMatch {
        name,
        shortcut: "Enter".into(),
    };
    window
        .global::<Commands>()
        .set_matches(ModelRc::new(VecModel::from(vec![item])));
}

/// The commands of the user and then those of Koi whose name, in any language, contains
/// `query`, ignoring case.
fn search(query: &str, own: &[UserCommand]) -> Vec<Match> {
    let wanted: String = query.trim().trim_start_matches('/').to_lowercase();
    let mut found: Vec<Match> = own
        .iter()
        .enumerate()
        .filter(|(_, command): &(usize, &UserCommand)| {
            command.is_ready() && command.name.to_lowercase().contains(&wanted)
        })
        .map(|(place, command): (usize, &UserCommand)| Match::Own(place, command.clone()))
        .collect();
    found.extend(
        COMMANDS
            .iter()
            .filter(|command: &&Command| {
                LANGUAGES.iter().any(|language: &&str| {
                    translate(language, "Command", command.name)
                        .to_lowercase()
                        .contains(&wanted)
                })
            })
            .map(Match::BuiltIn),
    );
    found
}
