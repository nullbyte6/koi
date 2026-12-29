//! Command palette: the commands it offers and how it searches and runs them. Text that
//! starts with `>` is run in PowerShell instead.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use koi::settings::Settings;
use koi::store::Store;
use koi::undo;
use koi::user_command::{SHORTCUTS, UserCommand};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{
    AppWindow, CommandMatch, Commands, Conversing, EntryKind, Preferences, Switch, VoiceMode,
    own_commands, push_entry, shell,
};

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

/// Something the user can run by its name, which can be searched in either language.
struct Command {
    english: &'static str,
    spanish: &'static str,
    shortcut: &'static str,
    run: fn(&AppWindow, &Context),
}

/// A command without a keyboard shortcut.
const fn command(
    english: &'static str,
    spanish: &'static str,
    run: fn(&AppWindow, &Context),
) -> Command {
    shortcut(english, spanish, "", run)
}

/// A command that the keyboard also runs.
const fn shortcut(
    english: &'static str,
    spanish: &'static str,
    shortcut: &'static str,
    run: fn(&AppWindow, &Context),
) -> Command {
    Command {
        english,
        spanish,
        shortcut,
        run,
    }
}

/// Every command of the palette, in the order it lists them. New commands are added here.
const COMMANDS: &[Command] = &[
    shortcut("New chat", "Nuevo chat", "Ctrl + N", |window, _| {
        window.invoke_new_chat()
    }),
    shortcut(
        "Mini window",
        "Mini ventana",
        "Ctrl + Shift + K",
        |window, _| window.invoke_toggle_mini(),
    ),
    command("Stop the reply", "Parar la respuesta", |window, _| {
        if window.get_busy() {
            window.invoke_stop();
        }
    }),
    command(
        "Continue in another chat",
        "Continuar en otro chat",
        |window, _| {
            if !window.get_busy() {
                window.invoke_fork();
            }
        },
    ),
    command("Copy the chat", "Copiar el chat", |window, _| {
        window.invoke_copy_chat()
    }),
    command("Where did I leave off?", "¿Dónde me quedé?", catch_up),
    command("Attach files", "Adjuntar archivos", |window, _| {
        window.invoke_attach()
    }),
    command("Dictate", "Dictar", |window, _| window.invoke_dictate()),
    command(
        "Record a voice note",
        "Grabar una nota de voz",
        |window, _| {
            if !window.get_busy() && window.get_voice_mode() == VoiceMode::Idle {
                window.invoke_record_note();
            }
        },
    ),
    command(
        "Undo the last change",
        "Deshacer el último cambio",
        undo_last,
    ),
    shortcut("History", "Historial", "Ctrl + H", |window, _| {
        window.invoke_open_section(5)
    }),
    shortcut("Settings", "Ajustes", "Ctrl + B, 1", |window, _| {
        window.invoke_open_section(1)
    }),
    shortcut("Memories", "Recuerdos", "Ctrl + B, 2", |window, _| {
        window.invoke_open_section(2)
    }),
    shortcut("Tasks", "Tareas", "Ctrl + B, 7", |window, _| {
        window.invoke_open_section(7)
    }),
    shortcut("Routines", "Rutinas", "Ctrl + B, 6", |window, _| {
        window.invoke_open_section(6)
    }),
    shortcut(
        "Danger zone",
        "Zona de peligro",
        "Ctrl + B, 3",
        |window, _| window.invoke_open_section(3),
    ),
    shortcut("About Koi", "Acerca de Koi", "Ctrl + B, 4", |window, _| {
        window.invoke_open_section(4)
    }),
    shortcut(
        "Expand or collapse the sidebar",
        "Expandir o contraer la barra lateral",
        "Ctrl + B",
        |window, _| window.invoke_toggle_sidebar(),
    ),
    shortcut(
        "Hide or show the conversation",
        "Ocultar o mostrar la conversación",
        "Ctrl + Shift + C",
        |window, _| window.invoke_toggle_conversation(),
    ),
    shortcut("Zoom in", "Ampliar", "Ctrl + +", |window, _| {
        window.invoke_zoom(1)
    }),
    shortcut("Zoom out", "Reducir", "Ctrl + -", |window, _| {
        window.invoke_zoom(-1)
    }),
    shortcut(
        "Reset the zoom",
        "Restablecer el zoom",
        "Ctrl + 0",
        |window, _| window.invoke_zoom(0),
    ),
    command(
        "Ask before acting, or act without asking",
        "Preguntar antes de actuar, o actuar sin preguntar",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_automatic();
            flip(window, Switch::Automatic, !on);
        },
    ),
    command(
        "Mute or unmute Koi",
        "Silenciar o activar a Koi",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_muted();
            flip(window, Switch::Mute, !on);
        },
    ),
    command(
        "Water ripples on or off",
        "Ondas del agua sí o no",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_ripples();
            flip(window, Switch::Ripples, !on);
        },
    ),
    command(
        "Tell me where I left off when I return, on or off",
        "Decirme dónde me quedé al volver, sí o no",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_welcome_back();
            flip(window, Switch::WelcomeBack, !on);
        },
    ),
    command(
        "High contrast on or off",
        "Alto contraste sí o no",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_high_contrast();
            flip(window, Switch::HighContrast, !on);
        },
    ),
    command("Narrator on or off", "Narrador sí o no", |window, _| {
        let on: bool = window.global::<Preferences>().get_narrator();
        flip(window, Switch::Narrator, !on);
    }),
    command(
        "Listen for the name of Koi, on or off",
        "Escuchar el nombre de Koi, sí o no",
        |window, _| {
            let on: bool = window.global::<Preferences>().get_listening();
            flip(window, Switch::ListenForName, !on);
        },
    ),
    command("Mode: automatic", "Modo: automático", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(0)
    }),
    command("Mode: conversation", "Modo: conversación", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(1)
    }),
    command("Mode: agent", "Modo: agente", |window, _| {
        window.global::<Preferences>().invoke_choose_mode(2)
    }),
    command("Language: English", "Idioma: inglés", |window, _| {
        window.global::<Preferences>().invoke_choose_language(0)
    }),
    command("Language: Spanish", "Idioma: español", |window, _| {
        window.global::<Preferences>().invoke_choose_language(1)
    }),
    command("Accent: Windows", "Acento: el de Windows", |window, _| {
        choose_accent(window, -1)
    }),
    command("Accent: teal", "Acento: verde azulado", |window, _| {
        choose_accent(window, 0)
    }),
    command("Accent: green", "Acento: verde", |window, _| {
        choose_accent(window, 1)
    }),
    command("Accent: blue", "Acento: azul", |window, _| {
        choose_accent(window, 2)
    }),
    command("Accent: purple", "Acento: morado", |window, _| {
        choose_accent(window, 3)
    }),
    command("Accent: gold", "Acento: dorado", |window, _| {
        choose_accent(window, 4)
    }),
    command("Accent: orange", "Acento: naranja", |window, _| {
        choose_accent(window, 5)
    }),
    command("Accent: pink", "Acento: rosa", |window, _| {
        choose_accent(window, 6)
    }),
    command("Accent: custom", "Acento: personalizado", |window, _| {
        choose_accent(window, 7)
    }),
    command(
        "Open the working folder",
        "Abrir la carpeta de trabajo",
        |window, context| open_folder(window, &context.workspace),
    ),
    command(
        "Change the working folder",
        "Cambiar la carpeta de trabajo",
        |window, _| window.invoke_choose_folder(),
    ),
    command(
        "Commit or push with git",
        "Hacer commit o push con git",
        |window, _| window.invoke_check_git(),
    ),
    command(
        "Open the data folder",
        "Abrir la carpeta de datos",
        |window, context| open_folder(window, &context.data),
    ),
    command("Quit Koi", "Salir de Koi", |window, _| {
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
    let spanish: bool = window.global::<Preferences>().get_language_index() == 1;
    let question: &str = if spanish {
        "¿Dónde me quedé?"
    } else {
        "Where did I leave off?"
    };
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
    fn item(&self, spanish: bool) -> CommandMatch {
        match self {
            Match::BuiltIn(command) => CommandMatch {
                name: if spanish {
                    command.spanish.into()
                } else {
                    command.english.into()
                },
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

/// Shows the matching commands in the language of the interface.
fn list(window: &AppWindow, matches: &[Match]) {
    let spanish: bool = window.global::<Preferences>().get_language_index() == 1;
    let items: Vec<CommandMatch> = matches
        .iter()
        .map(|found: &Match| found.item(spanish))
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
    let spanish: bool = window.global::<Preferences>().get_language_index() == 1;
    let name: SharedString = match command {
        "" if spanish => "Escribe un comando de PowerShell".into(),
        "" => "Write a PowerShell command".into(),
        _ if spanish => format!("Ejecutar: {command}").into(),
        _ => format!("Run: {command}").into(),
    };
    let item: CommandMatch = CommandMatch {
        name,
        shortcut: "Enter".into(),
    };
    window
        .global::<Commands>()
        .set_matches(ModelRc::new(VecModel::from(vec![item])));
}

/// The commands of the user and then those of Koi whose name, in either language, contains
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
                command.english.to_lowercase().contains(&wanted)
                    || command.spanish.to_lowercase().contains(&wanted)
            })
            .map(Match::BuiltIn),
    );
    found
}
