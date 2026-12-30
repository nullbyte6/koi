//! Tells the voice of the user from the echo of what the computer is playing, by comparing
//! the microphone with a copy of the sound of the speakers.

use std::collections::VecDeque;

use koi::audio::Recorder;

/// Looks of the speakers kept, which covers the time their sound takes to reach the
/// microphone.
const DELAY_TICKS: usize = 8;

/// Looks louder than the echo that are taken to be the user.
const CUT_IN_TICKS: u32 = 5;

/// Loudness of the speakers from which the echo can be measured.
const MEASURABLE: f32 = 0.1;

/// How many times louder than the expected echo the user has to be.
const MARGIN: f32 = 1.6;

/// Loudness added to the expected echo to allow for the noise of the room.
const NOISE: f32 = 0.05;

/// Weight of each new measure when the echo gets weaker.
const ADAPTATION: f32 = 0.05;

/// What has been learnt about the echo.
pub(super) struct EchoGate {
    speakers: Option<Recorder>,
    recent: VecDeque<f32>,
    coupling: f32,
    louder: u32,
}

impl Default for EchoGate {
    /// Starts by expecting the microphone to hear the speakers as loud as they play.
    fn default() -> Self {
        Self {
            speakers: None,
            recent: VecDeque::new(),
            coupling: 1.0,
            louder: 0,
        }
    }
}

impl EchoGate {
    /// Starts to follow the speakers. Without them the user is never told apart.
    pub(super) fn open(&mut self) {
        self.speakers = Recorder::start_loopback().ok();
        self.recent.clear();
        self.louder = 0;
    }

    /// Stops following the speakers.
    pub(super) fn close(&mut self) {
        self.speakers = None;
    }

    /// Whether the microphone, now at `level`, has been hearing the user over the speakers
    /// for long enough.
    pub(super) fn hears_user(&mut self, level: f32, loud: f32) -> bool {
        let Some(speakers) = self.speakers.as_ref() else {
            return false;
        };
        self.recent.push_back(speakers.level());
        speakers.keep_last(0.0);
        if self.recent.len() > DELAY_TICKS {
            self.recent.pop_front();
        }
        let played: f32 = self
            .recent
            .iter()
            .fold(0.0, |peak: f32, value: &f32| peak.max(*value));
        if level > loud && level > played * self.coupling * MARGIN + NOISE {
            self.louder += 1;
        } else {
            self.louder = self.louder.saturating_sub(1);
        }
        if self.louder == 0 && played > MEASURABLE {
            let measured: f32 = level / played;
            self.coupling = if measured > self.coupling {
                measured
            } else {
                self.coupling + (measured - self.coupling) * ADAPTATION
            };
        }
        self.louder >= CUT_IN_TICKS
    }
}
