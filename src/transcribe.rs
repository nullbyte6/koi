//! Local speech to text with Whisper.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::audio::Clip;

/// Sample rate that Whisper expects.
const WHISPER_SAMPLE_RATE: u32 = 16_000;

/// Shortest input accepted, in samples; shorter clips are padded with silence.
const MIN_SAMPLES: usize = 17_600;

/// Threads used for one transcription.
const THREADS: i32 = 8;

/// Threads used to look for the name, few so that listening leaves the computer free.
const SPOTTING_THREADS: i32 = 2;

/// Audio positions that the model examines while looking for the name, 50 per second.
/// Fewer make it quicker; these cover the longest utterance listened to at once.
const SPOTTING_CONTEXT: i32 = 384;

/// Language assumed while looking for the name. Detecting it would cost as much as
/// examining thirty seconds of audio, and English spells the name well.
const SPOTTING_LANGUAGE: &str = "en";

/// Audio positions that the model examines for each second of audio.
const POSITIONS_PER_SECOND: f32 = 50.0;

/// Audio positions examined beyond the end of a spoken turn.
const TURN_MARGIN: i32 = 128;

/// Fewest audio positions examined for a spoken turn; with less the model starts to repeat
/// itself.
const TURN_CONTEXT_FLOOR: i32 = 768;

/// Audio positions of the thirty seconds that the model hears at once.
const FULL_CONTEXT: i32 = 1500;

/// Turns clips into text, loading the model the first time it is needed.
pub struct Transcriber {
    model_path: PathBuf,
    context: Mutex<Option<WhisperContext>>,
}

impl Transcriber {
    /// Creates a transcriber for the model file at `model_path`.
    pub fn new(model_path: PathBuf) -> Self {
        whisper_rs::install_logging_hooks();
        Self {
            model_path,
            context: Mutex::new(None),
        }
    }

    /// Returns what is said in `clip`, detecting the language. Blocks while it works.
    pub fn transcribe(&self, clip: &Clip) -> Result<String, String> {
        let mut params: FullParams<'_, '_> = parameters();
        params.set_language(Some("auto"));
        params.set_n_threads(THREADS);
        Ok(self.run(clip, params)?.0)
    }

    /// Returns what is said in a turn of a spoken conversation and the language it was
    /// taken to be in. Only as much audio as the clip holds is examined, and giving the
    /// `language` saves the work of detecting it. Blocks while it works.
    pub fn transcribe_turn(
        &self,
        clip: &Clip,
        language: Option<&str>,
    ) -> Result<(String, Option<&'static str>), String> {
        let mut params: FullParams<'_, '_> = parameters();
        params.set_language(Some(language.unwrap_or("auto")));
        params.set_n_threads(THREADS);
        let positions: i32 = (clip.seconds() * POSITIONS_PER_SECOND) as i32 + TURN_MARGIN;
        params.set_audio_ctx(positions.clamp(TURN_CONTEXT_FLOOR, FULL_CONTEXT));
        let (text, spoken): (String, i32) = self.run(clip, params)?;
        Ok((text, whisper_rs::get_lang_str(spoken)))
    }

    /// Loads the model now, so that the next transcription does not wait for it.
    pub fn warm_up(&self) -> Result<(), String> {
        let mut guard: MutexGuard<'_, Option<WhisperContext>> = self.lock_context();
        if guard.is_none() {
            guard.replace(self.load()?);
        }
        Ok(())
    }

    /// Returns a rough text of a short `clip`, enough to tell whether it names Koi, at a
    /// small part of the cost of `transcribe`. Blocks while it works.
    pub fn spot(&self, clip: &Clip) -> Result<String, String> {
        let mut params: FullParams<'_, '_> = parameters();
        params.set_language(Some(SPOTTING_LANGUAGE));
        params.set_n_threads(SPOTTING_THREADS);
        params.set_audio_ctx(SPOTTING_CONTEXT);
        params.set_single_segment(true);
        params.set_no_timestamps(true);
        params.set_temperature_inc(0.0);
        Ok(self.run(clip, params)?.0)
    }

    /// Locks the model, which stays usable even if another holder panicked.
    fn lock_context(&self) -> MutexGuard<'_, Option<WhisperContext>> {
        self.context.lock().unwrap_or_else(
            |poisoned: PoisonError<MutexGuard<'_, Option<WhisperContext>>>| poisoned.into_inner(),
        )
    }

    /// Runs the model over `clip`, loading it first if needed, and returns the text and
    /// the number of its language.
    fn run(&self, clip: &Clip, params: FullParams<'_, '_>) -> Result<(String, i32), String> {
        let mut guard: MutexGuard<'_, Option<WhisperContext>> = self.lock_context();
        let context: &WhisperContext = match &mut *guard {
            Some(context) => context,
            empty => empty.insert(self.load()?),
        };
        let mut samples: Vec<f32> = clip.resampled(WHISPER_SAMPLE_RATE);
        samples.resize(samples.len().max(MIN_SAMPLES), 0.0);

        let mut state: whisper_rs::WhisperState = context
            .create_state()
            .map_err(|error: whisper_rs::WhisperError| error.to_string())?;
        state
            .full(params, &samples)
            .map_err(|error: whisper_rs::WhisperError| error.to_string())?;

        let mut text: String = String::new();
        for index in 0..state.full_n_segments() {
            if let Some(segment) = state.get_segment(index) {
                let part: std::borrow::Cow<'_, str> = segment
                    .to_str_lossy()
                    .map_err(|error: whisper_rs::WhisperError| error.to_string())?;
                text.push_str(&part);
            }
        }
        Ok((text.trim().to_string(), state.full_lang_id_from_state()))
    }

    /// Reads the model from disk.
    fn load(&self) -> Result<WhisperContext, String> {
        if !self.model_path.is_file() {
            return Err(format!(
                "the speech model is missing at {}",
                self.model_path.display()
            ));
        }
        WhisperContext::new_with_params(&self.model_path, WhisperContextParameters::default())
            .map_err(|error: whisper_rs::WhisperError| error.to_string())
    }
}

/// Settings shared by every transcription.
fn parameters<'a, 'b>() -> FullParams<'a, 'b> {
    let mut params: FullParams<'a, 'b> = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_no_context(true);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params
}
