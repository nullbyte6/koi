//! How Koi talks and which of its models answers, as the user chooses in the settings.

use serde::{Deserialize, Serialize};

/// Character that Koi takes on.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Personality {
    #[default]
    Balanced,
    Curious,
    Playful,
    Patient,
    Candid,
}

impl Personality {
    /// Every personality, in the order the settings offer them.
    pub const ALL: [Self; 5] = [
        Self::Balanced,
        Self::Curious,
        Self::Playful,
        Self::Patient,
        Self::Candid,
    ];

    /// What the model is told to be.
    fn instruction(self) -> &'static str {
        match self {
            Self::Balanced => "Be helpful and even-handed.",
            Self::Curious => {
                "Be curious: take an interest in what the user is doing and ask about it \
                 when it helps."
            }
            Self::Playful => "Be playful, with light humor that never gets in the way.",
            Self::Patient => {
                "Be a patient teacher: explain the reasons and go step by step when the \
                 user is learning."
            }
            Self::Candid => {
                "Be candid: give your own opinion with its reasons and point out flaws in \
                 the user's plan."
            }
        }
    }
}

/// Manner in which Koi words its replies.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Tone {
    #[default]
    Natural,
    Warm,
    Casual,
    Formal,
    Direct,
}

impl Tone {
    /// Every tone, in the order the settings offer them.
    pub const ALL: [Self; 5] = [
        Self::Natural,
        Self::Warm,
        Self::Casual,
        Self::Formal,
        Self::Direct,
    ];

    /// What the model is told about its wording.
    fn instruction(self) -> &'static str {
        match self {
            Self::Natural => "Use a natural, plain tone.",
            Self::Warm => "Use a warm, encouraging tone.",
            Self::Casual => "Use a casual, informal tone, like a friend.",
            Self::Formal => "Use a formal, courteous tone and no slang.",
            Self::Direct => "Be direct: no greetings, filler or closing offers.",
        }
    }
}

/// Size of the replies.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Length {
    #[default]
    Short,
    Medium,
    Long,
}

impl Length {
    /// Every length, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::Short, Self::Medium, Self::Long];

    /// What the model is told about how much to write.
    fn instruction(self) -> &'static str {
        match self {
            Self::Short => "Answer briefly: one to three sentences unless more is asked for.",
            Self::Medium => "Answer in a few short paragraphs, with the context that helps.",
            Self::Long => "Answer in detail, with explanations and examples.",
        }
    }
}

/// Which model answers.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Automatic,
    Conversation,
    Agent,
}

impl Mode {
    /// Every mode, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Conversation, Self::Agent];
}

/// The three choices that shape the wording of the replies.
#[derive(Clone, Copy, Default)]
pub struct Style {
    pub personality: Personality,
    pub tone: Tone,
    pub length: Length,
}

impl Style {
    /// The part of the system instructions that describes this style.
    pub fn instructions(self) -> String {
        format!(
            "{} {} {}",
            self.personality.instruction(),
            self.tone.instruction(),
            self.length.instruction()
        )
    }
}
