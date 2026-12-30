//! The speakers.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::SharedMixer;

/// How long to wait before trying again if there is no device.
const RETRY: Duration = Duration::from_secs(3);

/// What the project wants from the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputSettings {
    /// Samples per second. Another number is used if the device does not support it.
    pub rate: u32,
    /// Both ears hear the same.
    pub is_mono: bool,
}

/// Plays a mixer. The device is opened when there is something to hear.
#[derive(Default)]
pub struct AudioOutput {
    pub mixer: SharedMixer,
    stream: Option<Stream>,
    /// What the stream was opened with.
    settings: Option<OutputSettings>,
    /// Set by the stream if it has stopped, for example because headphones were removed.
    is_broken: Arc<AtomicBool>,
    retry_at: Option<Instant>,
    updated_at: Option<Instant>,
}

impl AudioOutput {
    /// Opens the device if necessary, and forgets sounds that have ended. Call in every frame
    /// in which sounds may be playing.
    pub fn update(&mut self, settings: OutputSettings) {
        let now = Instant::now();
        let elapsed = self.updated_at.replace(now).map(|last| now - last);
        self.mixer.lock().remove_finished();
        if self.is_broken.swap(false, Ordering::Relaxed) || self.settings != Some(settings) {
            self.stream = None;
        }
        if !self.mixer.lock().has_voices() {
            return;
        }
        if self.stream.is_some() {
            return;
        }
        if self.retry_at.is_none_or(|retry_at| now >= retry_at) {
            self.settings = Some(settings);
            match open(&self.mixer, settings, self.is_broken.clone()) {
                Ok(stream) => {
                    self.stream = Some(stream);
                    self.retry_at = None;
                    return;
                }
                Err(error) => {
                    if self.retry_at.is_none() {
                        log::warn!("sounds cannot be heard: {error}");
                    }
                    self.retry_at = Some(now + RETRY);
                }
            }
        }
        // Without a device, sounds still have to end for the scripts of the game.
        let elapsed = elapsed.unwrap_or_default().min(Duration::from_millis(250));
        const SILENT_RATE: u32 = 8000;
        let count = (elapsed.as_secs_f32() * SILENT_RATE as f32) as usize;
        self.mixer
            .lock()
            .mix(&mut vec![[0.0; 2]; count], SILENT_RATE);
    }
}

fn open(
    mixer: &SharedMixer,
    settings: OutputSettings,
    is_broken: Arc<AtomicBool>,
) -> Result<Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("there is no device")?;
    let config = choose(&device, settings.rate)?;
    let stream = match config.sample_format() {
        SampleFormat::I16 => start::<i16>(&device, &config, mixer, settings, is_broken),
        SampleFormat::I32 => start::<i32>(&device, &config, mixer, settings, is_broken),
        SampleFormat::U8 => start::<u8>(&device, &config, mixer, settings, is_broken),
        SampleFormat::U16 => start::<u16>(&device, &config, mixer, settings, is_broken),
        SampleFormat::F32 => start::<f32>(&device, &config, mixer, settings, is_broken),
        format => return Err(format!("the device needs the format {format}")),
    };
    let stream = stream.map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(stream)
}

/// The usual configuration of the device, with another rate if it supports that.
fn choose(device: &Device, rate: u32) -> Result<SupportedStreamConfig, String> {
    let usual = device
        .default_output_config()
        .map_err(|error| error.to_string())?;
    if usual.sample_rate() == rate {
        return Ok(usual);
    }
    let others = device.supported_output_configs();
    let other = others.into_iter().flatten().find(|config| {
        config.channels() == usual.channels()
            && config.sample_format() == usual.sample_format()
            && (config.min_sample_rate()..=config.max_sample_rate()).contains(&rate)
    });
    Ok(other.map_or(usual, |config| config.with_sample_rate(rate)))
}

fn start<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &SupportedStreamConfig,
    mixer: &SharedMixer,
    settings: OutputSettings,
    is_broken: Arc<AtomicBool>,
) -> Result<Stream, cpal::Error> {
    let (channels, rate) = (usize::from(config.channels()), config.sample_rate());
    let mixer = mixer.clone();
    let mut mixed: Vec<[f32; 2]> = Vec::new();
    let write = move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
        mixed.resize(output.len() / channels.max(1), [0.0; 2]);
        mixer.lock().mix(&mut mixed, rate);
        for (frame, [left, right]) in output.chunks_exact_mut(channels.max(1)).zip(&mixed) {
            let middle = (left + right) / 2.0;
            for (channel, sample) in frame.iter_mut().enumerate() {
                let value = match channel {
                    _ if channels == 1 || (settings.is_mono && channel < 2) => middle,
                    0 => *left,
                    1 => *right,
                    // Only the speakers in front are used.
                    _ => 0.0,
                };
                *sample = T::from_sample(value);
            }
        }
    };
    let on_error = move |error: cpal::Error| {
        use cpal::ErrorKind;
        // The stream goes on after these.
        if !matches!(
            error.kind(),
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
        ) {
            log::warn!("the sound device has stopped: {error}");
            is_broken.store(true, Ordering::Relaxed);
        }
    };
    device.build_output_stream(config.config(), write, on_error, None)
}
