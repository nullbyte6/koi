//! Microphone capture, playback of recorded clips and the signal processing between them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

/// Loudest sample below which a clip is considered silence.
const SILENCE_PEAK: f32 = 0.02;

/// Gain that maps the loudness of speech to the range of a level meter.
const METER_GAIN: f32 = 8.0;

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

    /// Peaks of `bars` equal slices, scaled so that the loudest one is 1.
    pub fn waveform(&self, bars: usize) -> Vec<f32> {
        let slice: usize = self.samples.len().div_ceil(bars.max(1)).max(1);
        let peaks: Vec<f32> = self
            .samples
            .chunks(slice)
            .map(|chunk: &[f32]| {
                chunk
                    .iter()
                    .fold(0.0, |peak: f32, sample: &f32| peak.max(sample.abs()))
            })
            .collect();
        let loudest: f32 = peaks
            .iter()
            .fold(SILENCE_PEAK, |peak: f32, value: &f32| peak.max(*value));
        peaks.iter().map(|peak: &f32| peak / loudest).collect()
    }

    /// The clip as a WAV file of 16-bit mono samples.
    pub fn to_wav(&self) -> Vec<u8> {
        let size: u32 = (self.samples.len() * 2) as u32;
        let mut file: Vec<u8> = Vec::with_capacity(44 + self.samples.len() * 2);
        file.extend(b"RIFF");
        file.extend((36 + size).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(self.sample_rate.to_le_bytes());
        file.extend((self.sample_rate * 2).to_le_bytes());
        file.extend(2_u16.to_le_bytes());
        file.extend(16_u16.to_le_bytes());
        file.extend(b"data");
        file.extend(size.to_le_bytes());
        for sample in &self.samples {
            let value: i16 = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            file.extend(value.to_le_bytes());
        }
        file
    }

    /// Reads a WAV file of 16-bit mono samples, or nothing if `file` is not one.
    pub fn from_wav(file: &[u8]) -> Option<Self> {
        if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
            return None;
        }
        let mut sample_rate: Option<u32> = None;
        let mut position: usize = 12;
        loop {
            let name: &[u8] = file.get(position..position + 4)?;
            let size: [u8; 4] = file.get(position + 4..position + 8)?.try_into().ok()?;
            let size: usize = u32::from_le_bytes(size) as usize;
            let start: usize = position + 8;
            let content: &[u8] = &file[start..file.len().min(start.saturating_add(size))];
            if name == b"fmt " {
                let rate: [u8; 4] = content.get(4..8)?.try_into().ok()?;
                sample_rate = Some(u32::from_le_bytes(rate));
            } else if name == b"data" {
                let samples: Vec<f32> = content
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair: &[u8; 2]| {
                        f32::from(i16::from_le_bytes(*pair)) / f32::from(i16::MAX)
                    })
                    .collect();
                return Some(Self {
                    samples,
                    sample_rate: sample_rate?,
                });
            }
            position = start.saturating_add(size + size % 2);
        }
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
}

/// An open microphone that keeps everything it hears until finished or dropped.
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
        let config: StreamConfig = supported.config();
        let capture: Arc<Mutex<Capture>> = Arc::default();
        let stream: Stream = match supported.sample_format() {
            SampleFormat::F32 => input_stream::<f32>(&device, config, capture.clone()),
            SampleFormat::I16 => input_stream::<i16>(&device, config, capture.clone()),
            SampleFormat::I32 => input_stream::<i32>(&device, config, capture.clone()),
            SampleFormat::U16 => input_stream::<u16>(&device, config, capture.clone()),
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
        lock(&self.capture).level
    }

    /// Seconds captured so far.
    pub fn seconds(&self) -> f32 {
        lock(&self.capture).samples.len() as f32 / self.sample_rate.max(1) as f32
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

/// A clip being played through the default output, stopped when dropped.
pub struct Player {
    _stream: Stream,
    finished: Arc<AtomicBool>,
}

impl Player {
    /// Starts playing `clip`.
    pub fn play(clip: &Clip) -> Result<Self, String> {
        let device: Device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "no audio output found".to_string())?;
        let supported: cpal::SupportedStreamConfig = device
            .default_output_config()
            .map_err(|error: cpal::Error| error.to_string())?;
        let config: StreamConfig = supported.config();
        let samples: Vec<f32> = clip.resampled(config.sample_rate);
        let finished: Arc<AtomicBool> = Arc::default();
        let stream: Stream = match supported.sample_format() {
            SampleFormat::F32 => output_stream::<f32>(&device, config, samples, finished.clone()),
            SampleFormat::I16 => output_stream::<i16>(&device, config, samples, finished.clone()),
            SampleFormat::I32 => output_stream::<i32>(&device, config, samples, finished.clone()),
            SampleFormat::U16 => output_stream::<u16>(&device, config, samples, finished.clone()),
            format => Err(format!("unsupported output format: {format}")),
        }?;
        stream
            .play()
            .map_err(|error: cpal::Error| error.to_string())?;
        Ok(Self {
            _stream: stream,
            finished,
        })
    }

    /// Whether the whole clip has been sent to the device.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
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
            },
            |_: cpal::Error| {},
            None,
        )
        .map_err(|error: cpal::Error| error.to_string())
}

/// Opens an output stream that sends mono samples to every channel.
fn output_stream<T>(
    device: &Device,
    config: StreamConfig,
    samples: Vec<f32>,
    finished: Arc<AtomicBool>,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels: usize = usize::from(config.channels).max(1);
    let mut position: usize = 0;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels) {
                    let sample: f32 = samples.get(position).copied().unwrap_or(0.0);
                    position += 1;
                    frame.fill(T::from_sample_(sample));
                }
                if position >= samples.len() {
                    finished.store(true, Ordering::Relaxed);
                }
            },
            |_: cpal::Error| {},
            None,
        )
        .map_err(|error: cpal::Error| error.to_string())
}
