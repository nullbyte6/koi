//! Sidebar of the window: connects its settings to the stored preferences and the voice.

use std::cell::{RefCell, RefMut};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use koi::settings::{ACCENTS, Accent, GAIN, Settings, VOLUME};
use koi::slider::SliderRange;
use koi::speech::{Speaker, VoiceOutput};
use koi::voice_server;
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::{AccentChoice, AppWindow, Preferences, SliderLimits, Theme};

/// What the settings controls change.
struct Sidebar {
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    voices: Vec<String>,
    speaker: Speaker,
}

impl Sidebar {
    /// Applies one change of the preferences, then saves and shows the result.
    fn change(&self, window: &AppWindow, apply: impl FnOnce(&mut Settings)) {
        let mut settings: RefMut<'_, Settings> = self.settings.borrow_mut();
        apply(&mut settings);
        self.speaker.set_output(VoiceOutput {
            voice: settings.voice.clone(),
            level: settings.voice_level(),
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
        preferences.set_gain(settings.gain);

        let accent_index: Option<usize> = ACCENTS
            .iter()
            .position(|accent: &Accent| settings.accent.as_deref() == Some(accent.name));
        preferences.set_accent_index(accent_index.map_or(-1, |index: usize| index as i32));
        let theme: Theme<'_> = window.global::<Theme>();
        theme.set_custom_accent(accent_index.is_some());
        if let Some(index) = accent_index {
            theme.set_chosen_accent(color(&ACCENTS[index]));
        }
    }
}

/// Fills the sidebar with the stored preferences and reacts to its controls.
pub fn connect(
    window: &AppWindow,
    settings: Rc<RefCell<Settings>>,
    settings_path: PathBuf,
    data: &Path,
    speaker: Speaker,
) {
    let sidebar: Rc<Sidebar> = Rc::new(Sidebar {
        settings,
        settings_path,
        voices: voice_server::voices(data),
        speaker,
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
