//! Sidebar of the window: connects its settings to the stored preferences and the voice,
//! and its danger zone to the data that Koi keeps.

use std::cell::{RefCell, RefMut};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::MutexGuard;

use koi::chat::Conversation;
use koi::settings::{ACCENTS, Accent, GAIN, LANGUAGES, Settings, VOLUME};
use koi::slider::SliderRange;
use koi::speech::VoiceOutput;
use koi::voice_server;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::{
    AccentChoice, AppWindow, ChatEntry, Conversing, Erasure, Preferences, Session, SliderLimits,
    Switch, Theme, display, lock,
};

/// Folders of the application that the sidebar reads or erases.
pub struct Folders {
    pub data: PathBuf,
    pub workspace: PathBuf,
}

/// What the controls of the sidebar change.
struct Sidebar {
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    voices: Vec<String>,
    folders: Folders,
    conversing: Conversing,
}

impl Sidebar {
    /// Applies one change of the preferences, then saves and shows the result.
    fn change(&self, window: &AppWindow, apply: impl FnOnce(&mut Settings)) {
        let mut settings: RefMut<'_, Settings> = self.settings.borrow_mut();
        apply(&mut settings);
        self.conversing.speaker.set_output(VoiceOutput {
            voice: settings.voice.clone(),
            level: settings.voice_level(),
            muted: settings.muted,
        });
        self.show(window, &settings);
        if let Err(error) = settings.save(&self.settings_path) {
            window.set_error_text(format!("Could not save the settings: {error}").into());
        }
    }

    /// Writes the preferences into the controls and colors the window with the accent.
    fn show(&self, window: &AppWindow, settings: &Settings) {
        let preferences: Preferences<'_> = window.global::<Preferences>();
        let voice_index: Option<usize> = self
            .voices
            .iter()
            .position(|voice: &String| *voice == settings.voice);
        preferences.set_voice_index(voice_index.map_or(-1, |index: usize| index as i32));
        preferences.set_volume(settings.volume);
        show_language(window, &settings.language);
        preferences.set_gain(settings.gain);
        preferences.set_muted(settings.muted);
        preferences.set_high_contrast(settings.high_contrast);
        preferences.set_narrator(settings.narrator);
        preferences.set_listening(settings.listen_for_name);

        let accent_index: Option<usize> = ACCENTS
            .iter()
            .position(|accent: &Accent| settings.accent.as_deref() == Some(accent.name));
        preferences.set_accent_index(accent_index.map_or(-1, |index: usize| index as i32));
        let theme: Theme<'_> = window.global::<Theme>();
        theme.set_high_contrast(settings.high_contrast);
        theme.set_custom_accent(accent_index.is_some());
        if let Some(index) = accent_index {
            theme.set_chosen_accent(color(&ACCENTS[index]));
        }
    }
}

impl Sidebar {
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
        self.restart_conversation(window);
        self.change(window, |settings: &mut Settings| {
            *settings = Settings::default()
        });
        display::apply_zoom(window.window(), self.settings.borrow().zoom);
        Ok(())
    }

    /// Silences Koi and starts over with an empty conversation that remembers nothing.
    fn restart_conversation(&self, window: &AppWindow) {
        if window.get_playing_note() >= 0 {
            window.invoke_toggle_playback(window.get_playing_note());
        }
        self.conversing.hush();
        let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        session.conversation = Conversation::new(&self.folders.workspace, &[]);
        self.conversing.agent.forget_session();
        let entries: ModelRc<ChatEntry> = window.get_entries();
        if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
            model.set_vec(Vec::new());
        }
        window.set_error_text(SharedString::new());
    }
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
    let sidebar: Rc<Sidebar> = Rc::new(Sidebar {
        settings,
        settings_path,
        voices: voice_server::voices(&folders.data),
        folders,
        conversing,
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
        let accent: Option<String> = usize::try_from(index)
            .ok()
            .and_then(|index: usize| ACCENTS.get(index))
            .map(|accent: &Accent| accent.name.to_string());
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| settings.accent = accent);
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

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<Sidebar> = sidebar.clone();
    preferences.on_flip(move |switch: Switch, on: bool| {
        if let Some(window) = handle.upgrade() {
            shared.change(&window, |settings: &mut Settings| match switch {
                Switch::Mute => settings.muted = on,
                Switch::HighContrast => settings.high_contrast = on,
                Switch::Narrator => settings.narrator = on,
                Switch::ListenForName => settings.listen_for_name = on,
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
    preferences.on_change_gain(move |gain: i32| {
        if let Some(window) = handle.upgrade() {
            sidebar.change(&window, |settings: &mut Settings| {
                settings.gain = GAIN.snap(gain)
            });
        }
    });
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
            tint: color(accent),
        })
        .collect();
    preferences.set_accents(ModelRc::new(VecModel::from(accents)));
    preferences.set_volume_limits(limits(VOLUME));
    preferences.set_gain_limits(limits(GAIN));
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
fn color(accent: &Accent) -> Color {
    let [red, green, blue]: [u8; 3] = accent.rgb;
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
