//! How the user wants their koi: its shape and markings, how it swims and what it says.

use serde::{Deserialize, Serialize};

use crate::slider::SliderRange;

/// Size of the koi, in percent.
pub const SIZE: SliderRange = SliderRange {
    minimum: 60,
    maximum: 180,
    step: 10,
    default: 100,
};

/// Speed of the koi, in percent.
pub const SPEED: SliderRange = SliderRange {
    minimum: 40,
    maximum: 200,
    step: 10,
    default: 100,
};

/// Outline of the body and fins.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Classic,
    Slender,
    Round,
    LongFins,
}

impl Shape {
    /// Every shape, in the order the settings offer them.
    pub const ALL: [Self; 4] = [Self::Classic, Self::Slender, Self::Round, Self::LongFins];
}

/// How marked the back of the koi is.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Spots {
    #[default]
    None,
    Few,
    Many,
}

impl Spots {
    /// Every amount, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::None, Self::Few, Self::Many];
}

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

/// Everything about the koi that the user chooses. The phrases are those it says while
/// resting, separated by `|`, with its own ones when empty.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub shape: Shape,
    pub spots: Spots,
    pub swimming: Swimming,
    pub size: i32,
    pub speed: i32,
    pub bubbles: bool,
    pub phrases: String,
}

impl Default for Look {
    /// The koi of an untouched installation.
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            spots: Spots::default(),
            swimming: Swimming::default(),
            size: SIZE.default,
            speed: SPEED.default,
            bubbles: true,
            phrases: String::new(),
        }
    }
}
