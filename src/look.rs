//! How the user wants their koi: its shape, face and markings, how it swims and what it says.

use serde::{Deserialize, Serialize};

use crate::slider::SliderRange;

/// A trait of the koi on a slider from 1 to 100, whose middle is the classic koi.
pub const TRAIT: SliderRange = SliderRange {
    minimum: 1,
    maximum: 100,
    step: 1,
    default: 50,
};

/// How spotted the back is, where the start of the slider means no spots.
pub const MARKINGS: SliderRange = SliderRange {
    default: 1,
    ..TRAIT
};

/// Where the koi goes while it swims.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Swimming {
    #[default]
    Free,
    Circles,
    Edges,
    Pointer,
}

impl Swimming {
    /// Every way of swimming, in the order the settings offer them.
    pub const ALL: [Self; 4] = [Self::Free, Self::Circles, Self::Edges, Self::Pointer];
}

/// Whether the koi swims under the interface, over it or comes up once Koi is left idle.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Layer {
    Below,
    #[default]
    Above,
    Surfacing,
}

impl Layer {
    /// Every layer, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::Below, Self::Above, Self::Surfacing];
}

/// Everything about the koi that the user chooses, with its traits from 1 to 100. The
/// phrases are those it says while resting, separated by `|`, with its own ones when
/// empty.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub scale: i32,
    pub pace: i32,
    pub girth: i32,
    pub fins: i32,
    pub tail: i32,
    pub whiskers: i32,
    pub eyes: i32,
    pub markings: i32,
    pub swimming: Swimming,
    pub layer: Layer,
    pub bubbles: bool,
    pub phrases: String,
}

impl Look {
    /// The same look with every trait inside its slider.
    pub fn snapped(self) -> Self {
        Self {
            scale: TRAIT.snap(self.scale),
            pace: TRAIT.snap(self.pace),
            girth: TRAIT.snap(self.girth),
            fins: TRAIT.snap(self.fins),
            tail: TRAIT.snap(self.tail),
            whiskers: TRAIT.snap(self.whiskers),
            eyes: TRAIT.snap(self.eyes),
            markings: MARKINGS.snap(self.markings),
            ..self
        }
    }

    /// How many times as large as the classic one the koi is.
    pub fn size_factor(&self) -> f32 {
        between(self.scale, 0.5, 1.0, 1.8)
    }

    /// How many times as fast as the classic one the koi swims.
    pub fn speed_factor(&self) -> f32 {
        between(self.pace, 0.2, 1.0, 2.2)
    }
}

impl Default for Look {
    /// The koi of an untouched installation.
    fn default() -> Self {
        Self {
            scale: TRAIT.default,
            pace: TRAIT.default,
            girth: TRAIT.default,
            fins: TRAIT.default,
            tail: TRAIT.default,
            whiskers: TRAIT.default,
            eyes: TRAIT.default,
            markings: MARKINGS.default,
            swimming: Swimming::default(),
            layer: Layer::default(),
            bubbles: true,
            phrases: String::new(),
        }
    }
}

/// The measure for a position of a slider: `low` at its start, `middle` at its middle and
/// `high` at its end, changing evenly between them.
pub fn between(value: i32, low: f32, middle: f32, high: f32) -> f32 {
    let (minimum, center, maximum): (f32, f32, f32) = (
        TRAIT.minimum as f32,
        TRAIT.default as f32,
        TRAIT.maximum as f32,
    );
    let value: f32 = (value as f32).clamp(minimum, maximum);
    if value < center {
        low + (middle - low) * (value - minimum) / (center - minimum)
    } else {
        middle + (high - middle) * (value - center) / (maximum - center)
    }
}
