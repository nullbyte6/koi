//! Sidebar of the window: connects its settings to the stored preferences and the voice,
//! and its danger zone to the data that Koi keeps.

use std::cell::{Cell, RefCell, RefMut};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, MutexGuard};

use koi::agent::Agent;
use koi::look::{Layer, MARKINGS, Swimming, TRAIT};
use koi::models::{self, Models};
use koi::profile::{self, Profiles};
use koi::settings::{
    ACCENTS, Accent, Appearance, CODE_SIZE, CONTEXT_STEP, CUSTOM_ACCENT, DEFAULT_CONTEXT_TOKENS,
    DENSITY, FACT_SIZE, GAIN, Header, IDLE_MINUTES, LANGUAGES, MIN_CONTEXT_TOKENS, ROUNDNESS,
    Settings, TEXT_SIZE, TOKENS_PER_STEP_UNIT, VOLUME, WIDTH,
};
use koi::slider::SliderRange;
use koi::speech::VoiceOutput;
use koi::store;
use koi::style::{Length, Mode, Personality, Tone};
use koi::translation::translate;
use koi::user_command::UserCommand;
use koi::voice_server;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::fonts::Fonts;
use crate::themes::{self, Theme as ColorTheme};
use crate::{
    AccentChoice, AppWindow, Chats, Conversing, Erasure, OwnCommand, Preferences, Session,
    SliderLimits, Switch, Theme, about, appearance, autostart, chats, display, lock, show_context,
    spotify_panel,
};

/// Folders of the application that the sidebar reads or erases.
pub struct Folders {
    pub data: PathBuf,
    pub workspace: PathBuf,
}

/// Typeface of the interface that comes with Koi.
const DEFAULT_FONT: &str = "Inter";

/// Typeface of code until the user chooses another one.
const DEFAULT_CODE_FONT: &str = "Consolas";

/// What the controls of the sidebar change.
struct Sidebar {
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    voices: Vec<String>,
    folders: Folders,
    conversing: Conversing,
    context_limit: Cell<Option<u64>>,
    fonts: RefCell<Fonts>,
    profiles: Profiles,
    themes: Vec<ColorTheme>,
}

impl Sidebar {
    /// Applies one change of the preferences, then saves and shows the result.
    fn change(&self, window: &AppWindow, apply: impl FnOnce(&mut Settings)) {
        let mut settings: RefMut<'_, Settings> = self.settings.borrow_mut();
        apply(&mut settings);
        self.conversing.speaker.set_output(VoiceOutput {
            voice: settings.voice.clone(),
            level: settings.voice_level(),
        });
        self.apply_to_conversation(window, &settings);
        self.show(window, &settings);
        if let Err(error) = settings.save(&self.settings_path) {
            window.set_error_text(format!("Could not save the settings: {error}").into());
        }
    }

    /// Makes the next reply follow the chosen style and mode.
    fn apply_to_conversation(&self, window: &AppWindow, settings: &Settings) {
        let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        session.conversation.set_style(settings.style());
        session
            .conversation
            .set_instructions(&settings.instructions);
        session.conversation.set_nickname(&settings.nickname);
        session.mode = settings.mode;
        session.fish_memory = settings.fish_memory;
        self.conversing
            .agent
            .set_automatic(settings.automatic_permissions);
        self.conversing.agent.set_models(settings.models());
        let capacity: u64 = settings.context_within(self.context_limit.get());
        self.conversing.agent.set_context(capacity);
        self.conversing
            .agent
            .set_idle_minutes(u64::from(settings.idle_minutes.unsigned_abs()));
        show_context(window, session.context_tokens, capacity);
    }

    /// Writes the preferences into the controls and colors the window with the accent.
    fn show(&self, window: &AppWindow, settings: &Settings) {
        let preferences: Preferences<'_> = window.global::<Preferences>();
        let voice_index: Option<usize> = self
            .voices
            .iter()
            .position(|voice: &String| *voice == settings.voice);
        about::show_models(window, &settings.models());
        show_model_choices(&preferences, settings);
        self.show_context_choice(window, settings);
        preferences.set_voice_index(voice_index.map_or(-1, |index: usize| index as i32));
        preferences.set_volume(settings.volume);
        show_language(window, &settings.language);
        preferences.set_gain(settings.gain);
        preferences.set_personality_index(position(&Personality::ALL, settings.personality));
        preferences.set_tone_index(position(&Tone::ALL, settings.tone));
        preferences.set_length_index(position(&Length::ALL, settings.length));
        preferences.set_mode_index(position(&Mode::ALL, settings.mode));
        preferences.set_high_contrast(settings.high_contrast);
        preferences.set_narrator(settings.narrator);
        preferences.set_ripples(settings.ripples);
        preferences.set_listening(settings.listen_for_name);
        preferences.set_push_to_talk(settings.push_to_talk);
        preferences.set_automatic(settings.automatic_permissions);
        preferences.set_welcome_back(settings.welcome_back);
        preferences.set_git_suggestions(settings.git_suggestions);
        preferences.set_check_updates(settings.check_updates);
        preferences.set_free_for_games(settings.free_for_games);
        preferences.set_idle_minutes(settings.idle_minutes);
        preferences.set_fish_memory(settings.fish_memory);
        preferences.set_starts_with_windows(autostart::is_enabled());
        preferences.set_instructions(settings.instructions.as_str().into());
        preferences.set_nickname(settings.nickname.as_str().into());
        preferences.set_spotify_client_id(settings.spotify_client_id.as_str().into());
        show_commands(&preferences, &settings.commands);
        self.show_fonts(window, settings);
        show_shape(window, settings);
        show_input_choices(&preferences, settings);
        preferences.set_koi_swimming_index(position(&Swimming::ALL, settings.koi.swimming));
        preferences.set_koi_layer_index(position(&Layer::ALL, settings.koi.layer));
        preferences.set_koi_speed(settings.koi.pace);
        preferences.set_koi_girth(settings.koi.girth);
        preferences.set_koi_fins(settings.koi.fins);
        preferences.set_koi_tail(settings.koi.tail);
        preferences.set_koi_whiskers(settings.koi.whiskers);
        preferences.set_koi_eyes(settings.koi.eyes);
        preferences.set_koi_spots(settings.koi.markings);
        preferences.set_koi_bubbles(settings.koi.bubbles);
        preferences.set_koi_phrases(settings.koi.phrases.as_str().into());

        let accent_index: Option<usize> = match settings.accent.as_deref() {
            Some(CUSTOM_ACCENT) => Some(ACCENTS.len()),
            chosen => ACCENTS
                .iter()
                .position(|accent: &Accent| chosen == Some(accent.name)),
        };
        preferences.set_accent_index(accent_index.map_or(-1, |index: usize| index as i32));
        preferences.set_custom_accent(color(settings.custom_accent));
        preferences.set_appearance_index(position(&Appearance::ALL, settings.appearance));
        preferences.set_last_dark_index(position(&Appearance::ALL, settings.last_dark));
        self.show_themes(window, settings);
        let theme: Theme<'_> = window.global::<Theme>();
        theme.set_custom_accent(accent_index.is_some());
        if let Some(index) = accent_index {
            let rgb: [u8; 3] = ACCENTS
                .get(index)
                .map_or(settings.custom_accent, |accent: &Accent| accent.rgb);
            theme.set_chosen_accent(color(rgb));
        }
    }
}

impl Sidebar {
    /// Lists the color themes and dresses the window with the appearance and the chosen one.
    fn show_themes(&self, window: &AppWindow, settings: &Settings) {
        let preferences: Preferences<'_> = window.global::<Preferences>();
        let chosen: Option<usize> = self
            .themes
            .iter()
            .position(|theme: &ColorTheme| theme.name == settings.color_theme);
        let none: SharedString = translate(&settings.language, "ColorTheme", "None").into();
        let names: Vec<SharedString> = std::iter::once(none)
            .chain(
                self.themes
                    .iter()
                    .map(|theme: &ColorTheme| theme.name.as_str().into()),
            )
            .collect();
        preferences.set_color_themes(ModelRc::new(VecModel::from(names)));
        preferences.set_color_theme_index(chosen.map_or(0, |index: usize| index as i32 + 1));
        appearance::apply(
            window,
            settings.appearance,
            settings.high_contrast,
            chosen.map(|index: usize| &self.themes[index]),
        );
    }

    /// Lists the typefaces that can be chosen and draws the window with the chosen ones.
    fn show_fonts(&self, window: &AppWindow, settings: &Settings) {
        let added: Vec<String> = self.fonts.borrow().families();
        let preferences: Preferences<'_> = window.global::<Preferences>();
        let theme: Theme<'_> = window.global::<Theme>();

        let (names, index): (Vec<SharedString>, usize) =
            font_choice(DEFAULT_FONT, &added, &settings.font);
        theme.set_font(names[index].clone());
        preferences.set_font_index(index as i32);
        preferences.set_fonts(ModelRc::new(VecModel::from(names)));

        let (names, index): (Vec<SharedString>, usize) =
            font_choice(DEFAULT_CODE_FONT, &added, &settings.code_font);
        theme.set_code_font(names[index].clone());
        preferences.set_code_font_index(index as i32);
        preferences.set_code_fonts(ModelRc::new(VecModel::from(names)));

        let chosen: &str = if settings.fact_font.is_empty() {
            &settings.font
        } else {
            &settings.fact_font
        };
        let (names, index): (Vec<SharedString>, usize) = font_choice(DEFAULT_FONT, &added, chosen);
        theme.set_fact_font(names[index].clone());
        preferences.set_fact_font_index(index as i32);

        preferences.set_text_size(settings.text_size);
        preferences.set_code_size(settings.code_size);
        preferences.set_fact_size(settings.fact_size);
        theme.set_text_size(settings.text_size as f32);
        theme.set_code_size(settings.code_size as f32);
        theme.set_fact_size(settings.fact_size as f32);
    }

    /// Puts the context window on its slider, within what the models admit.
    fn show_context_choice(&self, window: &AppWindow, settings: &Settings) {
        let limit: Option<u64> = self.context_limit.get();
        let capacity: u64 = settings.context_within(limit);
        let largest: u64 = limit.unwrap_or_else(|| capacity.max(DEFAULT_CONTEXT_TOKENS));
        let preferences: Preferences<'_> = window.global::<Preferences>();
        preferences.set_context_limits(SliderLimits {
            minimum: in_units(MIN_CONTEXT_TOKENS.min(largest)),
            maximum: in_units(largest),
            step: CONTEXT_STEP,
        });
        preferences.set_context_size(in_units(capacity));
        about::show_context_window(window, capacity);
    }

    /// Marks which profiles hold something.
    fn show_profiles(&self, window: &AppWindow) {
        let saved: Vec<bool> = (0..profile::SLOTS)
            .map(|slot: usize| self.profiles.is_saved(slot))
            .collect();
        window
            .global::<Preferences>()
            .set_saved_profiles(ModelRc::new(VecModel::from(saved)));
    }

    /// Takes the look and the layout of a profile and shows them at once.
    fn load_profile(&self, window: &AppWindow, slot: usize) {
        let loaded: std::io::Result<Settings> = self.profiles.load(slot, &self.settings.borrow());
        match loaded {
            Ok(loaded) => {
                window
                    .global::<Preferences>()
                    .set_commands(ModelRc::default());
                self.change(window, |settings: &mut Settings| *settings = loaded);
                window.invoke_reload_layout();
            }
            Err(error) => {
                window.set_error_text(format!("Could not load the profile: {error}").into());
            }
        }
    }

    /// Erases the chosen data and tells how it went.
    fn erase(&self, window: &AppWindow, erasure: Erasure) {
        let result: Result<(), String> = match erasure {
            Erasure::Memories => self.erase_memories(window),
            Erasure::Logs => self.erase_logs(),
            Erasure::Everything => self.erase_everything(window),
        };
        let outcome: SharedString = match result {
            Ok(()) => "Deleted".into(),
            Err(error) => format!("Could not delete: {error}").into(),
        };
        window.global::<Preferences>().set_outcome(outcome);
    }

    /// Erases the memories, including those the current conversation carries.
    fn erase_memories(&self, window: &AppWindow) -> Result<(), String> {
        self.conversing
            .store
            .erase_memories()
            .map_err(|error: rusqlite::Error| error.to_string())?;
        self.restart_conversation(window);
        Ok(())
    }

    /// Empties the audit log and the log of the voice server.
    fn erase_logs(&self) -> Result<(), String> {
        self.conversing.agent.erase_audit_log()?;
        let voice_log: PathBuf = self.folders.data.join("log").join("voice.log");
        if voice_log.is_file() {
            File::create(voice_log).map_err(|error: std::io::Error| error.to_string())?;
        }
        Ok(())
    }

    /// Erases everything the user produced, keeping their documents and what is installed.
    fn erase_everything(&self, window: &AppWindow) -> Result<(), String> {
        self.conversing
            .store
            .erase_all()
            .map_err(|error: rusqlite::Error| error.to_string())?;
        self.erase_logs()?;
        erase_folder(&self.folders.data.join("backups"))?;
        for slot in 0..profile::SLOTS {
            self.profiles
                .delete(slot)
                .map_err(|error: std::io::Error| error.to_string())?;
        }
        self.show_profiles(window);
        self.restart_conversation(window);
        spotify_panel::disconnect(window);
        self.change(window, |settings: &mut Settings| {
            *settings = Settings::default()
        });
        display::apply_zoom(window.window(), self.settings.borrow().zoom);
        window.invoke_apply_shortcut(self.settings.borrow().mini_shortcut.as_str().into());
        window.invoke_show_widgets();
        Ok(())
    }

    /// Starts over with an empty chat that remembers nothing and refreshes the history.
    fn restart_conversation(&self, window: &AppWindow) {
        chats::clear(window, &self.conversing, &self.folders.workspace);
        window.global::<Chats>().invoke_refresh();
    }
}

/// Writes into the controls how the prompt box and the mini window are used.
fn show_input_choices(preferences: &Preferences<'_>, settings: &Settings) {
    preferences.set_header_index(position(&Header::ALL, settings.header));
    preferences.set_ctrl_enter_sends(settings.ctrl_enter_sends);
    preferences.set_placeholder(settings.placeholder.as_str().into());
    preferences.set_mini_shortcut(settings.mini_shortcut.replace('+', " + ").into());
}

/// Puts the shape of the interface on its sliders and draws the window with it.
fn show_shape(window: &AppWindow, settings: &Settings) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.set_roundness(settings.roundness);
    preferences.set_density(settings.density);
    preferences.set_box_width(settings.box_width);
    preferences.set_chat_width(settings.chat_width);
    let theme: Theme<'_> = window.global::<Theme>();
    theme.set_roundness(settings.roundness as f32 / 100.0);
    theme.set_density(settings.density as f32 / 100.0);
}

/// Writes a combination of keys such as `Ctrl+Shift+K`. Gives `None` for a modifier alone,
/// for a key without a name and for one that would be taken from typing.
fn shortcut_text(key: &str, control: bool, alt: bool, shift: bool, meta: bool) -> Option<String> {
    let character: char = key.chars().next()?;
    let function_key: bool = ('\u{F704}'..='\u{F71B}').contains(&character);
    let name: String = match character {
        ' ' => "Space".to_string(),
        _ if function_key => format!("F{}", u32::from(character) - 0xF703),
        '\0'..' ' | '\u{7F}' | '\u{F700}'..='\u{F8FF}' => return None,
        _ => character.to_uppercase().collect(),
    };
    if !(control || alt || meta || function_key) {
        return None;
    }
    let modifiers: [(bool, &str); 4] = [
        (control, "Ctrl"),
        (alt, "Alt"),
        (shift, "Shift"),
        (meta, "Super"),
    ];
    let mut parts: Vec<&str> = modifiers
        .iter()
        .filter(|(held, _): &&(bool, &str)| *held)
        .map(|(_, modifier): &(bool, &str)| *modifier)
        .collect();
    parts.push(&name);
    Some(parts.join("+"))
}

/// Saves the shape of the interface, the text of the prompt box and the shortcut of the
/// mini window, which is kept only if Windows accepts it.
fn connect_input_choices(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.on_change_roundness(change_trait(window, sidebar, ROUNDNESS, |settings| {
        &mut settings.roundness
    }));
    preferences.on_change_density(change_trait(window, sidebar, DENSITY, |settings| {
        &mut settings.density
    }));
    preferences.on_change_box_width(change_trait(window, sidebar, WIDTH, |settings| {
        &mut settings.box_width
    }));
    preferences.on_change_chat_width(change_trait(window, sidebar, WIDTH, |settings| {
        &mut settings.chat_width
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_placeholder(move |placeholder: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.placeholder = placeholder.to_string()
            });
        }
    });

    connect_shortcut_recording(window, sidebar);
}

/// Keeps the combination of keys pressed for the mini window, if it can be used.
fn connect_shortcut_recording(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let handle: Weak<AppWindow> = window.as_weak();
    window.global::<Preferences>().on_record_shortcut(
        move |key: SharedString, control: bool, alt: bool, shift: bool, meta: bool| {
            let keys: Option<String> = shortcut_text(&key, control, alt, shift, meta);
            if let (Some(window), Some(keys)) = (handle.upgrade(), keys) {
                window.invoke_keep_shortcut(keys.into());
            }
        },
    );

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    window.on_keep_shortcut(move |keys: SharedString| {
        let Some(window) = handle.upgrade() else {
            return;
        };
        window.global::<Preferences>().set_recording_shortcut(false);
        if window.invoke_apply_shortcut(keys.clone()) {
            shared.change(&window, |settings: &mut Settings| {
                settings.mini_shortcut = keys.to_string()
            });
        }
    });
}

/// The typefaces offered, the one that comes with Koi first, and the position of the
/// chosen one, or of the first if it is no longer there.
fn font_choice(default: &str, added: &[String], chosen: &str) -> (Vec<SharedString>, usize) {
    let names: Vec<SharedString> = std::iter::once(default)
        .chain(
            added
                .iter()
                .map(String::as_str)
                .filter(|name: &&str| *name != default),
        )
        .map(SharedString::from)
        .collect();
    let index: usize = names
        .iter()
        .position(|name: &SharedString| name == chosen)
        .unwrap_or_default();
    (names, index)
}

/// Saves the typefaces and sizes that the user picks and reads the fonts folder again.
fn connect_fonts(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.on_choose_font(change_font(window, sidebar, "", |settings| {
        &mut settings.font
    }));
    preferences.on_choose_code_font(change_font(window, sidebar, "", |settings| {
        &mut settings.code_font
    }));
    preferences.on_choose_fact_font(change_font(window, sidebar, DEFAULT_FONT, |settings| {
        &mut settings.fact_font
    }));
    preferences.on_change_text_size(change_trait(window, sidebar, TEXT_SIZE, |settings| {
        &mut settings.text_size
    }));
    preferences.on_change_code_size(change_trait(window, sidebar, CODE_SIZE, |settings| {
        &mut settings.code_size
    }));
    preferences.on_change_fact_size(change_trait(window, sidebar, FACT_SIZE, |settings| {
        &mut settings.fact_size
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_refresh_fonts(move || {
        if let Some(window) = handle.upgrade() {
            shared.fonts.borrow_mut().refresh();
            shared.show_fonts(&window, &shared.settings.borrow());
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_open_fonts_folder(move || {
        let opened: std::io::Result<std::process::Child> = std::process::Command::new("explorer")
            .arg(shared.fonts.borrow().folder())
            .spawn();
        if let (Some(window), Err(error)) = (handle.upgrade(), opened) {
            window.set_error_text(format!("Could not open the folder: {error}").into());
        }
    });
}

/// Handler of a dropdown that saves the typeface picked in it, the first being saved as
/// `first`.
fn change_font(
    window: &AppWindow,
    sidebar: &Rc<Sidebar>,
    first: &'static str,
    field: fn(&mut Settings) -> &mut String,
) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |index: i32| {
        let Some(window) = handle.upgrade() else {
            return;
        };
        let added: Vec<String> = shared.fonts.borrow().families();
        let (names, _): (Vec<SharedString>, usize) = font_choice(first, &added, "");
        let name: Option<&SharedString> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| names.get(index));
        if let Some(name) = name {
            shared.change(&window, |settings: &mut Settings| {
                *field(settings) = name.to_string()
            });
        }
    }
}

/// Place of a choice in the list that offers it.
fn position<T: PartialEq>(choices: &[T], chosen: T) -> i32 {
    choices
        .iter()
        .position(|choice: &T| *choice == chosen)
        .map_or(-1, |index: usize| index as i32)
}

/// Translates the interface at once and marks the chosen language.
fn show_language(window: &AppWindow, language: &str) {
    let index: usize = LANGUAGES
        .iter()
        .position(|code: &&str| *code == language)
        .unwrap_or_default();
    window
        .global::<Preferences>()
        .set_language_index(index as i32);
    if let Err(error) = slint::select_bundled_translation(LANGUAGES[index]) {
        window.set_error_text(format!("Could not change the language: {error}").into());
    }
}

/// Tokens in the `k` that the slider of the context window counts.
fn in_units(tokens: u64) -> i32 {
    i32::try_from(tokens / TOKENS_PER_STEP_UNIT).unwrap_or(i32::MAX)
}

/// Asks Ollama in the background how large a context window the chosen models admit.
fn read_context_limit(window: &AppWindow, sidebar: &Sidebar) {
    let handle: Weak<AppWindow> = window.as_weak();
    let agent: Arc<Agent> = sidebar.conversing.agent.clone();
    let chosen: Models = sidebar.settings.borrow().models();
    sidebar.conversing.runtime.spawn(async move {
        if agent.start_server().await.is_err() {
            return;
        }
        let Some(limit) = models::context_limit(&chosen).await else {
            return;
        };
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            window
                .global::<Preferences>()
                .invoke_context_limit_read(in_units(limit));
        });
    });
}

/// Marks the chosen models in their lists, adding to them one that is not installed.
fn show_model_choices(preferences: &Preferences<'_>, settings: &Settings) {
    let mut names: Vec<SharedString> = preferences.get_installed_models().iter().collect();
    for chosen in [&settings.conversation_model, &settings.agent_model] {
        if !names.iter().any(|name: &SharedString| name == chosen) {
            names.push(chosen.into());
        }
    }
    let index_of = |chosen: &str| -> i32 {
        names
            .iter()
            .position(|name: &SharedString| name == chosen)
            .map_or(-1, |index: usize| index as i32)
    };
    let conversation: i32 = index_of(&settings.conversation_model);
    let agent: i32 = index_of(&settings.agent_model);
    preferences.set_models(ModelRc::new(VecModel::from(names)));
    preferences.set_conversation_model_index(conversation);
    preferences.set_agent_model_index(agent);
}

/// Asks Ollama for its models at startup and when the settings are created, and keeps the
/// chosen ones marked. The first request is made here because the settings are created with
/// the window, before anything answers them.
fn connect_models(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_refresh_models(move || {
        if let Some(window) = handle.upgrade() {
            read_context_limit(&window, &shared);
        }
        let handle: Weak<AppWindow> = handle.clone();
        let agent: Arc<Agent> = shared.conversing.agent.clone();
        shared.conversing.runtime.spawn(async move {
            if agent.start_server().await.is_err() {
                return;
            }
            let Ok(installed) = models::installed().await else {
                return;
            };
            let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
                let names: Vec<SharedString> =
                    installed.into_iter().map(SharedString::from).collect();
                let preferences: Preferences<'_> = window.global::<Preferences>();
                preferences.set_installed_models(ModelRc::new(VecModel::from(names)));
                preferences.invoke_models_listed();
            });
        });
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_models_listed(move || {
        if let Some(window) = handle.upgrade() {
            show_model_choices(&window.global::<Preferences>(), &shared.settings.borrow());
        }
    });
    preferences.invoke_refresh_models();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_conversation_model(move |index: i32| {
        if let Some(window) = handle.upgrade()
            && let Some(model) = listed_model(&window, index)
        {
            shared.change(&window, |settings: &mut Settings| {
                settings.conversation_model = model
            });
            read_context_limit(&window, &shared);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_agent_model(move |index: i32| {
        if let Some(window) = handle.upgrade()
            && let Some(model) = listed_model(&window, index)
        {
            shared.change(&window, |settings: &mut Settings| {
                settings.agent_model = model
            });
            read_context_limit(&window, &shared);
        }
    });
}

/// Keeps the context window within what the models admit and saves the one that is chosen.
fn connect_context(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_context_limit_read(move |limit: i32| {
        if let Some(window) = handle.upgrade() {
            let tokens: u64 = u64::try_from(limit).unwrap_or_default() * TOKENS_PER_STEP_UNIT;
            shared.context_limit.set(Some(tokens));
            let settings: std::cell::Ref<'_, Settings> = shared.settings.borrow();
            shared.apply_to_conversation(&window, &settings);
            shared.show_context_choice(&window, &settings);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_context(move |size: i32| {
        if let Some(window) = handle.upgrade() {
            let tokens: u64 = u64::try_from(size).unwrap_or_default() * TOKENS_PER_STEP_UNIT;
            shared.change(&window, |settings: &mut Settings| {
                settings.context_tokens = tokens
            });
        }
    });
    read_context_limit(window, sidebar);
}

/// Name of the model at a position of the list offered.
fn listed_model(window: &AppWindow, index: i32) -> Option<String> {
    let index: usize = usize::try_from(index).ok()?;
    window
        .global::<Preferences>()
        .get_models()
        .row_data(index)
        .map(String::from)
}

/// Removes a folder and its content, if it exists.
fn erase_folder(folder: &Path) -> Result<(), String> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Fills the sidebar with the stored preferences and reacts to its controls.
pub fn connect(
    window: &AppWindow,
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    folders: Folders,
    conversing: Conversing,
) {
    let fonts_folder: PathBuf = folders.data.join("fonts");
    let profiles: Profiles = Profiles::new(folders.data.join("json"));
    let themes: Vec<ColorTheme> = themes::load(&folders.data);
    let sidebar: Rc<Sidebar> = Rc::new(Sidebar {
        themes,
        settings,
        settings_path,
        voices: voice_server::voices(&folders.data),
        folders,
        conversing,
        context_limit: Cell::new(None),
        fonts: RefCell::new(Fonts::open(fonts_folder)),
        profiles,
    });
    list_choices(window, &sidebar.voices);
    sidebar.show(window, &sidebar.settings.borrow());

    let preferences: Preferences<'_> = window.global::<Preferences>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_voice(move |index: i32| {
        let voice: Option<&String> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| shared.voices.get(index));
        if let (Some(window), Some(voice)) = (handle.upgrade(), voice) {
            shared.change(&window, |settings: &mut Settings| {
                settings.voice = voice.clone()
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_language(move |index: i32| {
        let language: Option<&&str> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| LANGUAGES.get(index));
        if let (Some(window), Some(language)) = (handle.upgrade(), language) {
            shared.change(&window, |settings: &mut Settings| {
                settings.language = language.to_string()
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_accent(move |index: i32| {
        let accent: Option<String> = usize::try_from(index).ok().map(|index: usize| {
            ACCENTS
                .get(index)
                .map_or(CUSTOM_ACCENT, |accent: &Accent| accent.name)
                .to_string()
        });
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| settings.accent = accent);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_choose_custom_accent(move |tint: Color| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.custom_accent = [tint.red(), tint.green(), tint.blue()];
                settings.accent = Some(CUSTOM_ACCENT.to_string());
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_volume(move |volume: i32| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.volume = VOLUME.snap(volume)
            });
        }
    });

    preferences.on_change_idle_minutes(change_trait(window, &sidebar, IDLE_MINUTES, |settings| {
        &mut settings.idle_minutes
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_flip(move |switch: Switch, on: bool| {
        if let Some(window) = handle.upgrade() {
            if switch == Switch::StartWithWindows
                && let Err(error) = autostart::set_enabled(on)
            {
                window.set_error_text(format!("Could not change the startup: {error}").into());
            }
            shared.change(&window, |settings: &mut Settings| match switch {
                Switch::HighContrast => settings.high_contrast = on,
                Switch::Narrator => settings.narrator = on,
                Switch::Ripples => settings.ripples = on,
                Switch::ListenForName => settings.listen_for_name = on,
                Switch::PushToTalk => settings.push_to_talk = on,
                Switch::Automatic => settings.automatic_permissions = on,
                Switch::WelcomeBack => settings.welcome_back = on,
                Switch::GitSuggestions => settings.git_suggestions = on,
                Switch::CheckUpdates => settings.check_updates = on,
                Switch::FreeForGames => settings.free_for_games = on,
                Switch::FishMemory => settings.fish_memory = on,
                Switch::KoiBubbles => settings.koi.bubbles = on,
                Switch::CtrlEnterSends => settings.ctrl_enter_sends = on,
                Switch::StartWithWindows => {}
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_erase(move |erasure: Erasure| {
        if let Some(window) = handle.upgrade() {
            shared.erase(&window, erasure);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_instructions(move |instructions: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.instructions = instructions.to_string()
            });
        }
    });
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_nickname(move |nickname: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.nickname = nickname.to_string()
            });
        }
    });
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_spotify_client_id(move |client_id: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.spotify_client_id = client_id.trim().to_string()
            });
        }
    });

    connect_choices(window, &sidebar);
    connect_models(window, &sidebar);
    connect_context(window, &sidebar);
    window
        .global::<Preferences>()
        .on_matches(|query: SharedString, words: SharedString| {
            store::fold(&words).contains(&store::fold(query.trim()))
        });
    connect_koi(window, &sidebar);
    connect_commands(window, &sidebar);
    connect_fonts(window, &sidebar);
    connect_input_choices(window, &sidebar);
    connect_profiles(window, &sidebar);

    let handle: Weak<AppWindow> = window.as_weak();
    preferences.on_change_gain(move |gain: i32| {
        if let Some(window) = handle.upgrade() {
            sidebar.change(&window, |settings: &mut Settings| {
                settings.gain = GAIN.snap(gain)
            });
        }
    });
}

/// Loads, saves and deletes the profiles that the user asks for.
fn connect_profiles(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    sidebar.show_profiles(window);
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_load_profile(move |slot: i32| {
        if let (Some(window), Ok(slot)) = (handle.upgrade(), usize::try_from(slot)) {
            shared.load_profile(&window, slot);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_save_profile(move |slot: i32| {
        if let (Some(window), Ok(slot)) = (handle.upgrade(), usize::try_from(slot)) {
            if let Err(error) = shared.profiles.save(slot, &shared.settings.borrow()) {
                window.set_error_text(format!("Could not save the profile: {error}").into());
            }
            shared.show_profiles(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_delete_profile(move |slot: i32| {
        if let (Some(window), Ok(slot)) = (handle.upgrade(), usize::try_from(slot)) {
            if let Err(error) = shared.profiles.delete(slot) {
                window.set_error_text(format!("Could not delete the profile: {error}").into());
            }
            shared.show_profiles(&window);
        }
    });
}

/// Stores the appearance, personality, tone, length and mode that the user picks.
fn connect_choices(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.on_choose_appearance(choose_appearance(window, sidebar));
    preferences.on_choose_color_theme(choose_color_theme(window, sidebar));
    preferences.on_step_color_theme(step_color_theme(window, sidebar));
    preferences.on_choose_personality(choose(window, sidebar, &Personality::ALL, |settings| {
        &mut settings.personality
    }));
    preferences.on_choose_tone(choose(window, sidebar, &Tone::ALL, |settings| {
        &mut settings.tone
    }));
    preferences.on_choose_length(choose(window, sidebar, &Length::ALL, |settings| {
        &mut settings.length
    }));
    preferences.on_choose_header(choose(window, sidebar, &Header::ALL, |settings| {
        &mut settings.header
    }));
    preferences.on_choose_mode(choose(window, sidebar, &Mode::ALL, |settings| {
        &mut settings.mode
    }));
}

/// Stores the level of darkness at `index`, or that the theme follows Windows.
fn choose_appearance(window: &AppWindow, sidebar: &Rc<Sidebar>) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |index: i32| {
        let choice: Option<&Appearance> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| Appearance::ALL.get(index));
        if let (Some(window), Some(choice)) = (handle.upgrade(), choice) {
            shared.change(&window, |settings: &mut Settings| {
                settings.choose_appearance(*choice)
            });
        }
    }
}

/// Stores the color theme at `index` of the list, where the first entry stands for none.
fn choose_color_theme(window: &AppWindow, sidebar: &Rc<Sidebar>) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |index: i32| {
        if let Some(window) = handle.upgrade() {
            let name: String = usize::try_from(index - 1)
                .ok()
                .and_then(|index: usize| shared.themes.get(index))
                .map(|theme: &ColorTheme| theme.name.clone())
                .unwrap_or_default();
            shared.change(&window, |settings: &mut Settings| {
                settings.color_theme = name;
            });
        }
    }
}

/// Moves some places along the list of color themes, going around the ends.
fn step_color_theme(window: &AppWindow, sidebar: &Rc<Sidebar>) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let mut choose = choose_color_theme(window, sidebar);
    let count: i32 = sidebar.themes.len() as i32 + 1;
    move |places: i32| {
        if let Some(window) = handle.upgrade() {
            let current: i32 = window.global::<Preferences>().get_color_theme_index();
            choose((current + places).rem_euclid(count));
        }
    }
}

/// Saves what the user changes of the koi.
fn connect_koi(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    preferences.on_choose_koi_swimming(choose(window, sidebar, &Swimming::ALL, |settings| {
        &mut settings.koi.swimming
    }));
    preferences.on_choose_koi_layer(choose(window, sidebar, &Layer::ALL, |settings| {
        &mut settings.koi.layer
    }));

    preferences.on_change_koi_speed(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.pace
    }));
    preferences.on_change_koi_girth(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.girth
    }));
    preferences.on_change_koi_fins(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.fins
    }));
    preferences.on_change_koi_tail(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.tail
    }));
    preferences.on_change_koi_whiskers(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.whiskers
    }));
    preferences.on_change_koi_eyes(change_trait(window, sidebar, TRAIT, |settings| {
        &mut settings.koi.eyes
    }));
    preferences.on_change_koi_spots(change_trait(window, sidebar, MARKINGS, |settings| {
        &mut settings.koi.markings
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_change_koi_phrases(move |phrases: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.koi.phrases = phrases.to_string()
            });
        }
    });
}

/// Lists the commands of the user. Only adding or deleting one rebuilds the list, so that
/// the field being written keeps the keyboard.
fn show_commands(preferences: &Preferences<'_>, commands: &[UserCommand]) {
    if preferences.get_commands().row_count() == commands.len() {
        return;
    }
    let rows: Vec<OwnCommand> = commands
        .iter()
        .map(|command: &UserCommand| OwnCommand {
            name: command.name.as_str().into(),
            action: command.action.as_str().into(),
            button: command.button,
        })
        .collect();
    preferences.set_commands(ModelRc::new(VecModel::from(rows)));
}

/// Saves the commands that the user adds, writes and deletes.
fn connect_commands(window: &AppWindow, sidebar: &Rc<Sidebar>) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_add_command(move || {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                settings.commands.push(UserCommand::default())
            });
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_remove_command(move |index: i32| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                if let Ok(index) = usize::try_from(index)
                    && index < settings.commands.len()
                {
                    settings.commands.remove(index);
                }
            });
            window.invoke_show_widgets();
        }
    });

    preferences
        .on_change_command_name(change_command(window, sidebar, |command| &mut command.name));
    preferences.on_change_command_action(change_command(window, sidebar, |command| {
        &mut command.action
    }));

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_show_command_button(move |index: i32, on: bool| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                if let Some(command) = usize::try_from(index)
                    .ok()
                    .and_then(|index: usize| settings.commands.get_mut(index))
                {
                    command.button = on;
                    command.placement.enabled = true;
                }
            });
            window.invoke_show_widgets();
        }
    });
}

/// Handler of a field that saves what is written into a part of a command.
fn change_command(
    window: &AppWindow,
    sidebar: &Rc<Sidebar>,
    field: fn(&mut UserCommand) -> &mut String,
) -> impl FnMut(i32, SharedString) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |index: i32, text: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                if let Some(command) = usize::try_from(index)
                    .ok()
                    .and_then(|index: usize| settings.commands.get_mut(index))
                {
                    *field(command) = text.to_string();
                }
            });
            window.invoke_show_widgets();
        }
    }
}

/// Handler of a slider that saves its position into a trait of the koi.
fn change_trait(
    window: &AppWindow,
    sidebar: &Rc<Sidebar>,
    range: SliderRange,
    field: fn(&mut Settings) -> &mut i32,
) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |value: i32| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| {
                *field(settings) = range.snap(value)
            });
        }
    }
}

/// Handler of a dropdown that saves the picked choice into the field of the settings.
fn choose<T: Copy + 'static>(
    window: &AppWindow,
    sidebar: &Rc<Sidebar>,
    choices: &'static [T],
    field: fn(&mut Settings) -> &mut T,
) -> impl FnMut(i32) + 'static {
    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    move |index: i32| {
        let choice: Option<&T> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| choices.get(index));
        if let (Some(window), Some(choice)) = (handle.upgrade(), choice) {
            shared.change(&window, |settings: &mut Settings| {
                *field(settings) = *choice
            });
        }
    }
}

/// Fills the lists of voices and accents and the limits of the sliders.
fn list_choices(window: &AppWindow, voices: &[String]) {
    let preferences: Preferences<'_> = window.global::<Preferences>();
    let names: Vec<SharedString> = voices.iter().map(|voice: &String| title(voice)).collect();
    preferences.set_voices(ModelRc::new(VecModel::from(names)));
    let accents: Vec<AccentChoice> = ACCENTS
        .iter()
        .map(|accent: &Accent| AccentChoice {
            name: accent.name.into(),
            tint: color(accent.rgb),
        })
        .collect();
    preferences.set_accents(ModelRc::new(VecModel::from(accents)));
    preferences.set_volume_limits(limits(VOLUME));
    preferences.set_idle_limits(limits(IDLE_MINUTES));
    preferences.set_gain_limits(limits(GAIN));
    preferences.set_koi_trait_limits(limits(TRAIT));
    preferences.set_text_size_limits(limits(TEXT_SIZE));
    preferences.set_code_size_limits(limits(CODE_SIZE));
    preferences.set_fact_size_limits(limits(FACT_SIZE));
    preferences.set_roundness_limits(limits(ROUNDNESS));
    preferences.set_density_limits(limits(DENSITY));
    preferences.set_width_limits(limits(WIDTH));
}

/// Name shown for a voice file, such as `Voice 01` for `voice-01.wav`.
fn title(voice: &str) -> SharedString {
    let name: String = voice.trim_end_matches(".wav").replace('-', " ");
    let mut characters: std::str::Chars<'_> = name.chars();
    let initial: String = characters
        .next()
        .map(|first: char| first.to_uppercase().collect())
        .unwrap_or_default();
    format!("{initial}{}", characters.as_str()).into()
}

/// Color of an accent as the interface understands it.
fn color(rgb: [u8; 3]) -> Color {
    let [red, green, blue]: [u8; 3] = rgb;
    Color::from_rgb_u8(red, green, blue)
}

/// Limits of a range as the slider understands them.
fn limits(range: SliderRange) -> SliderLimits {
    SliderLimits {
        minimum: range.minimum,
        maximum: range.maximum,
        step: range.step,
    }
}
