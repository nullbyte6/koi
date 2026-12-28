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
        let mut guard: MutexGuard<'_, Option<WhisperContext>> = self.context.lock().unwrap_or_else(
            |poisoned: PoisonError<MutexGuard<'_, Option<WhisperContext>>>| poisoned.into_inner(),
        );
        let context: &WhisperContext = match &mut *guard {
            Some(context) => context,
            empty => empty.insert(self.load()?),
        };
        let mut samples: Vec<f32> = clip.resampled(WHISPER_SAMPLE_RATE);
        samples.resize(samples.len().max(MIN_SAMPLES), 0.0);

        let mut params: FullParams<'_, '_> =
            FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("auto"));
        params.set_n_threads(THREADS);
        params.set_no_context(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);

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
        Ok(text.trim().to_string())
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
