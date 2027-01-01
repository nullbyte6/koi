//! User preferences, stored as JSON.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::look::Look;
use crate::models::{DEFAULT_AGENT_MODEL, DEFAULT_CONVERSATION_MODEL, Models};
use crate::slider::SliderRange;
use crate::style::{Length, Mode, Personality, Style, Tone};
use crate::user_command::UserCommand;

/// Smallest interface zoom, in percent.
const MIN_ZOOM: u32 = 70;

/// Largest interface zoom, in percent.
const MAX_ZOOM: u32 = 200;

/// Zoom of an untouched interface, in percent.
const DEFAULT_ZOOM: u32 = 100;

/// Change applied by one zoom step, in percent.
const ZOOM_STEP: u32 = 10;

/// Voice used until the user chooses another one.
const DEFAULT_VOICE: &str = "voice-01.wav";

/// Volume of the voice, in percent.
pub const VOLUME: SliderRange = SliderRange {
    minimum: 0,
    maximum: 100,
    step: 5,
    default: 100,
};

/// Gain applied to the voice on top of its volume, in decibels.
pub const GAIN: SliderRange = SliderRange {
    minimum: -12,
    maximum: 12,
    step: 1,
    default: 0,
};

/// Size of the text of the interface, in pixels.
pub const TEXT_SIZE: SliderRange = SliderRange {
    minimum: 12,
    maximum: 18,
    step: 1,
    default: 14,
};

/// Size of the text of code, in pixels.
pub const CODE_SIZE: SliderRange = SliderRange {
    minimum: 11,
    maximum: 20,
    step: 1,
    default: 13,
};

/// Size of the text of the header of an empty chat, in pixels.
pub const FACT_SIZE: SliderRange = SliderRange {
    minimum: 12,
    maximum: 28,
    step: 1,
    default: 16,
};

/// Roundness of the corners of the interface, in percent.
pub const ROUNDNESS: SliderRange = SliderRange {
    minimum: 0,
    maximum: 150,
    step: 10,
    default: 100,
};

/// Room between and around the parts of the interface, in percent.
pub const DENSITY: SliderRange = SliderRange {
    minimum: 70,
    maximum: 140,
    step: 10,
    default: 100,
};

/// Width of the prompt box or of the conversation, in percent.
pub const WIDTH: SliderRange = SliderRange {
    minimum: 60,
    maximum: 200,
    step: 10,
    default: 100,
};

/// Time an unused model stays in memory, in minutes.
pub const IDLE_MINUTES: SliderRange = SliderRange {
    minimum: 1,
    maximum: 60,
    step: 1,
    default: 5,
};

/// Keys that open the mini window until the user chooses others.
pub const DEFAULT_MINI_SHORTCUT: &str = "Ctrl+Shift+K";

/// Smallest context window offered, in tokens, unless the models admit less.
pub const MIN_CONTEXT_TOKENS: u64 = 8 * TOKENS_PER_STEP_UNIT;

/// Context window of an untouched installation, in tokens.
pub const DEFAULT_CONTEXT_TOKENS: u64 = 32 * TOKENS_PER_STEP_UNIT;

/// Tokens of each `k` in which the context window is offered.
pub const TOKENS_PER_STEP_UNIT: u64 = 1024;

/// Positions of the context window, in `k`, from the smallest one.
pub const CONTEXT_STEP: i32 = 4;

/// Accent color that can replace the one of Windows.
pub struct Accent {
    pub name: &'static str,
    pub rgb: [u8; 3],
}

/// Accent colors offered besides the one of Windows, in the order of their hex codes.
pub const ACCENTS: [Accent; 7] = [
    Accent {
        name: "Teal",
        rgb: [13, 148, 136],
    },
    Accent {
        name: "Green",
        rgb: [22, 140, 70],
    },
    Accent {
        name: "Blue",
        rgb: [37, 99, 235],
    },
    Accent {
        name: "Purple",
        rgb: [124, 58, 237],
    },
    Accent {
        name: "Gold",
        rgb: [202, 138, 4],
    },
    Accent {
        name: "Orange",
        rgb: [217, 100, 20],
    },
    Accent {
        name: "Pink",
        rgb: [219, 39, 119],
    },
];

/// Name that the settings store when the user picked the accent color freely.
pub const CUSTOM_ACCENT: &str = "Custom";

/// Codes of the languages of the interface, in the order they are offered.
pub const LANGUAGES: [&str; 5] = ["en", "es", "fr", "ja", "zh"];

/// Code of the language at `index` among the offered ones, or of the first if there is none.
pub fn language_at(index: i32) -> &'static str {
    usize::try_from(index)
        .ok()
        .and_then(|index: usize| LANGUAGES.get(index))
        .copied()
        .unwrap_or(LANGUAGES[0])
}

/// How dark the interface is, from light to pure black, or whether it follows Windows.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Automatic,
    Light,
    Soft,
    Dark,
    Deep,
    Black,
}

impl Appearance {
    /// Every choice: following Windows and then the levels from lightest to darkest.
    pub const ALL: [Self; 6] = [
        Self::Automatic,
        Self::Light,
        Self::Soft,
        Self::Dark,
        Self::Deep,
        Self::Black,
    ];

    /// Whether this is one of the dark levels.
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark | Self::Deep | Self::Black)
    }
}

/// What the header of an empty chat shows.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq)]
pub enum Header {
    Greeting,
    #[default]
    FunFact,
    Hidden,
}

impl Header {
    /// Every choice, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::Greeting, Self::FunFact, Self::Hidden];
}

/// Preferences that persist between sessions.
///
/// The accent is the name of a color chosen in the application, or `None` to follow
/// the accent color of Windows. With [`CUSTOM_ACCENT`] it is `custom_accent`, which is
/// kept while another accent is in use. The `last_dark` level is the one that the button of
/// the theme goes back to. The `color_theme` is the name of one that replaces the colors of
/// the appearance, or empty for none. An empty `font` or `code_font` is the one that
/// comes with Koi, and an empty `fact_font` is the one of the interface. An empty
/// `placeholder` is the text that comes with Koi. `fun_facts` is only read, from files that
/// predate `header`.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub zoom: u32,
    pub voice: String,
    pub volume: i32,
    pub gain: i32,
    pub appearance: Appearance,
    pub last_dark: Appearance,
    pub color_theme: String,
    pub font: String,
    pub code_font: String,
    pub text_size: i32,
    pub code_size: i32,
    pub fact_font: String,
    pub fact_size: i32,
    pub header: Header,
    #[serde(skip_serializing)]
    pub fun_facts: Option<bool>,
    pub roundness: i32,
    pub density: i32,
    pub box_width: i32,
    pub chat_width: i32,
    pub placeholder: String,
    pub ctrl_enter_sends: bool,
    pub mini_shortcut: String,
    pub accent: Option<String>,
    pub custom_accent: [u8; 3],
    pub high_contrast: bool,
    pub narrator: bool,
    pub ripples: bool,
    pub listen_for_name: bool,
    pub push_to_talk: bool,
    pub welcome_back: bool,
    pub git_suggestions: bool,
    pub check_updates: bool,
    pub summary_today: bool,
    pub summary_repositories: bool,
    pub summary_activity: bool,
    pub fish_memory: bool,
    pub language: String,
    pub personality: Personality,
    pub tone: Tone,
    pub length: Length,
    pub mode: Mode,
    pub automatic_permissions: bool,
    pub instructions: String,
    pub nickname: String,
    pub conversation_model: String,
    pub agent_model: String,
    pub context_tokens: u64,
    pub idle_minutes: i32,
    pub free_for_games: bool,
    pub spotify_client_id: String,
    pub koi: Look,
    pub commands: Vec<UserCommand>,
}

impl Default for Settings {
    /// Preferences of an untouched installation.
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            voice: DEFAULT_VOICE.to_string(),
            volume: VOLUME.default,
            gain: GAIN.default,
            appearance: Appearance::default(),
            last_dark: Appearance::Dark,
            color_theme: String::new(),
            font: String::new(),
            code_font: String::new(),
            text_size: TEXT_SIZE.default,
            code_size: CODE_SIZE.default,
            fact_font: String::new(),
            fact_size: FACT_SIZE.default,
            header: Header::default(),
            fun_facts: None,
            roundness: ROUNDNESS.default,
            density: DENSITY.default,
            box_width: WIDTH.default,
            chat_width: WIDTH.default,
            placeholder: String::new(),
            ctrl_enter_sends: false,
            mini_shortcut: DEFAULT_MINI_SHORTCUT.to_string(),
            accent: None,
            custom_accent: ACCENTS[2].rgb,
            high_contrast: false,
            narrator: false,
            ripples: true,
            listen_for_name: false,
            push_to_talk: false,
            welcome_back: true,
            git_suggestions: true,
            check_updates: true,
            summary_today: true,
            summary_repositories: true,
            summary_activity: true,
            fish_memory: false,
            language: LANGUAGES[0].to_string(),
            personality: Personality::default(),
            tone: Tone::default(),
            length: Length::default(),
            mode: Mode::default(),
            automatic_permissions: false,
            instructions: String::new(),
            nickname: String::new(),
            conversation_model: DEFAULT_CONVERSATION_MODEL.to_string(),
            agent_model: DEFAULT_AGENT_MODEL.to_string(),
            context_tokens: DEFAULT_CONTEXT_TOKENS,
            idle_minutes: IDLE_MINUTES.default,
            free_for_games: true,
            spotify_client_id: String::new(),
            koi: Look::default(),
            commands: Vec::new(),
        }
    }
}

impl Settings {
    /// Reads the file, using the defaults if it is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        let stored: Option<Self> = fs::read_to_string(path)
            .ok()
            .and_then(|text: String| serde_json::from_str(&text).ok());
        stored.unwrap_or_default().kept_valid()
    }

    /// The same preferences with every number within bounds and the old switch of the fun
    /// facts turned into the header it stood for.
    pub fn kept_valid(self) -> Self {
        let header: Header = match self.fun_facts {
            Some(true) => Header::FunFact,
            Some(false) => Header::Hidden,
            None => self.header,
        };
        Self {
            header,
            fun_facts: None,
            zoom: self.zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            volume: VOLUME.snap(self.volume),
            gain: GAIN.snap(self.gain),
            text_size: TEXT_SIZE.snap(self.text_size),
            code_size: CODE_SIZE.snap(self.code_size),
            fact_size: FACT_SIZE.snap(self.fact_size),
            roundness: ROUNDNESS.snap(self.roundness),
            density: DENSITY.snap(self.density),
            box_width: WIDTH.snap(self.box_width),
            chat_width: WIDTH.snap(self.chat_width),
            koi: self.koi.snapped(),
            idle_minutes: IDLE_MINUTES.snap(self.idle_minutes),
            context_tokens: self.context_tokens.max(MIN_CONTEXT_TOKENS),
            ..self
        }
    }

    /// Takes the chosen appearance, remembering it if it is a dark level, and leaves any
    /// color theme.
    pub fn choose_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
        self.color_theme.clear();
        if appearance.is_dark() {
            self.last_dark = appearance;
        }
    }

    /// Models that answer.
    pub fn models(&self) -> Models {
        Models {
            conversation: self.conversation_model.clone(),
            agent: self.agent_model.clone(),
        }
    }

    /// Context window to ask for: the chosen one, within what the models admit if known.
    pub fn context_within(&self, limit: Option<u64>) -> u64 {
        limit.map_or(self.context_tokens, |limit: u64| {
            self.context_tokens.min(limit)
        })
    }

    /// Personality, tone and length of the replies.
    pub fn style(&self) -> Style {
        Style {
            personality: self.personality,
            tone: self.tone,
            length: self.length,
        }
    }

    /// Factor that the volume and the gain apply to the samples of the voice.
    pub fn voice_level(&self) -> f32 {
        let volume: f32 = self.volume as f32 / VOLUME.maximum as f32;
        volume * 10f32.powf(self.gain as f32 / 20.0)
    }

    /// Writes the file, creating its folder if needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let folder: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
        fs::create_dir_all(folder)?;
        fs::write(path, serde_json::to_string_pretty(self)?)
    }

    /// Enlarges the interface if `direction` is positive, shrinks it if negative and
    /// restores the default if zero.
    pub fn step_zoom(&mut self, direction: i32) {
        self.zoom = match direction.signum() {
            1 => (self.zoom + ZOOM_STEP).min(MAX_ZOOM),
            -1 => self.zoom.saturating_sub(ZOOM_STEP).max(MIN_ZOOM),
            _ => DEFAULT_ZOOM,
        };
    }
}
