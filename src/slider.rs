//! Ranges of the values that the user adjusts with a slider.

/// Limits of a slider, the distance between its positions and its untouched value.
#[derive(Clone, Copy)]
pub struct SliderRange {
    pub minimum: i32,
    pub maximum: i32,
    pub step: i32,
    pub default: i32,
}

impl SliderRange {
    /// Position of the slider closest to `value`.
    pub fn snap(self, value: i32) -> i32 {
        let bounded: i32 = value.clamp(self.minimum, self.maximum);
        let steps: i32 = (bounded - self.minimum + self.step / 2) / self.step;
        (self.minimum + steps * self.step).min(self.maximum)
    }
}
