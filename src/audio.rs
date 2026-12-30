//! Capture of the microphone and of the speakers, and the processing of what was captured.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

/// Loudest sample below which a clip is considered silence.
const SILENCE_PEAK: f32 = 0.02;

/// Gain that maps the loudness of speech to the range of a level meter.
const METER_GAIN: f32 = 8.0;

/// Time without new audio after which a capture is taken to be silent. A loopback capture
/// receives nothing while nothing plays.
const STALE: Duration = Duration::from_millis(200);

/// Mono audio kept in memory.
#[derive(Clone)]
pub struct Clip {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl Clip {
    /// Length in seconds.
    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / self.sample_rate.max(1) as f32
    }

    /// Whether nothing audible was captured.
    pub fn is_silent(&self) -> bool {
        self.samples
            .iter()
            .all(|sample: &f32| sample.abs() < SILENCE_PEAK)
    }

    /// Samples converted to another sample rate.
    ///
    /// Downsampling averages each window to limit aliasing; upsampling interpolates.
    pub fn resampled(&self, sample_rate: u32) -> Vec<f32> {
        let ratio: f64 = f64::from(self.sample_rate) / f64::from(sample_rate.max(1));
        let length: usize = (self.samples.len() as f64 / ratio) as usize;
        let last: usize = self.samples.len().saturating_sub(1);
        (0..length)
            .map(|index: usize| {
                let position: f64 = index as f64 * ratio;
                let start: usize = (position as usize).min(last);
                if ratio > 1.0 {
                    let end: usize = ((position + ratio) as usize).clamp(start + 1, last + 1);
                    self.samples[start..end].iter().sum::<f32>() / (end - start) as f32
                } else {
                    let weight: f32 = (position - start as f64) as f32;
                    let next: f32 = self.samples[(start + 1).min(last)];
                    self.samples[start] * (1.0 - weight) + next * weight
                }
            })
            .collect()
    }
}

/// What the capture callback has collected so far.
#[derive(Default)]
struct Capture {
    samples: Vec<f32>,
    level: f32,
    updated: Option<Instant>,
}

/// An open microphone, or a copy of the sound of the computer, that keeps everything it hears until finished or dropped.
pub struct Recorder {
    _stream: Stream,
    capture: Arc<Mutex<Capture>>,
    sample_rate: u32,
}

impl Recorder {
    /// Starts capturing from the default microphone.
    pub fn start() -> Result<Self, String> {
        let device: Device = cpal::default_host()
            .default_input_device()
            .ok_or_else(|| "no microphone found".to_string())?;
        let supported: cpal::SupportedStreamConfig = device
            .default_input_config()
            .map_err(|error: cpal::Error| error.to_string())?;
        Self::capture(&device, supported)
    }

    /// Starts capturing what the default output is playing.
    pub fn start_loopback() -> Result<Self, String> {
        let device: Device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "no audio output found".to_string())?;
        let supported: cpal::SupportedStreamConfig = device
            .default_output_config()
            .map_err(|error: cpal::Error| error.to_string())?;
        Self::capture(&device, supported)
    }

    /// Starts a capture of `device` in the format it works in.
    fn capture(device: &Device, supported: cpal::SupportedStreamConfig) -> Result<Self, String> {
        let config: StreamConfig = supported.config();
        let capture: Arc<Mutex<Capture>> = Arc::default();
        let stream: Stream = match supported.sample_format() {
            SampleFormat::F32 => input_stream::<f32>(device, config, capture.clone()),
            SampleFormat::I16 => input_stream::<i16>(device, config, capture.clone()),
            SampleFormat::I32 => input_stream::<i32>(device, config, capture.clone()),
            SampleFormat::U16 => input_stream::<u16>(device, config, capture.clone()),
            format => Err(format!("unsupported microphone format: {format}")),
        }?;
        stream
            .play()
            .map_err(|error: cpal::Error| error.to_string())?;
        Ok(Self {
            _stream: stream,
            capture,
            sample_rate: config.sample_rate,
        })
    }

    /// Current loudness between 0 and 1.
    pub fn level(&self) -> f32 {
        let capture: MutexGuard<'_, Capture> = lock(&self.capture);
        let fresh: bool = capture
            .updated
            .is_some_and(|updated: Instant| updated.elapsed() < STALE);
        if fresh { capture.level } else { 0.0 }
    }

    /// Seconds captured so far.
    pub fn seconds(&self) -> f32 {
        lock(&self.capture).samples.len() as f32 / self.sample_rate.max(1) as f32
    }

    /// Returns a copy of what was captured so far.
    pub fn snapshot(&self) -> Clip {
        Clip {
            samples: lock(&self.capture).samples.clone(),
            sample_rate: self.sample_rate,
        }
    }

    /// Returns what was captured so far and keeps listening.
    pub fn drain(&self) -> Clip {
        Clip {
            samples: std::mem::take(&mut lock(&self.capture).samples),
            sample_rate: self.sample_rate,
        }
    }

    /// Forgets everything but the last `seconds` of audio.
    pub fn keep_last(&self, seconds: f32) {
        let wanted: usize = (seconds * self.sample_rate as f32) as usize;
        let mut capture: MutexGuard<'_, Capture> = lock(&self.capture);
        let excess: usize = capture.samples.len().saturating_sub(wanted);
        capture.samples.drain(..excess);
    }

    /// Closes the microphone and returns what was captured.
    pub fn finish(self) -> Clip {
        let samples: Vec<f32> = std::mem::take(&mut lock(&self.capture).samples);
        Clip {
            samples,
            sample_rate: self.sample_rate,
        }
    }
}

/// Locks the capture, which stays usable even if the audio thread panicked.
fn lock(capture: &Mutex<Capture>) -> MutexGuard<'_, Capture> {
    capture
        .lock()
        .unwrap_or_else(|poisoned: PoisonError<MutexGuard<'_, Capture>>| poisoned.into_inner())
}

/// Opens an input stream that mixes all channels into one.
fn input_stream<T>(
    device: &Device,
    config: StreamConfig,
    capture: Arc<Mutex<Capture>>,
) -> Result<Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels: usize = usize::from(config.channels).max(1);
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut capture: MutexGuard<'_, Capture> = lock(&capture);
                let mut energy: f32 = 0.0;
                for frame in data.chunks(channels) {
                    let sum: f32 = frame
                        .iter()
                        .map(|sample: &T| f32::from_sample_(*sample))
                        .sum();
                    let mixed: f32 = sum / channels as f32;
                    energy += mixed * mixed;
                    capture.samples.push(mixed);
                }
                let frames: usize = (data.len() / channels).max(1);
                capture.level = ((energy / frames as f32).sqrt() * METER_GAIN).min(1.0);
                capture.updated = Some(Instant::now());
            },
            |_: cpal::Error| {},
            None,
        )
        .map_err(|error: cpal::Error| error.to_string())
}
