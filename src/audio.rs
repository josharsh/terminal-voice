use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Audio events sent from the capture thread
#[derive(Debug, Clone)]
pub enum AudioEvent {
    /// RMS level (0.0 - 1.0)
    Level(f32),
    /// Raw PCM samples (f32, mono, 16kHz)
    Samples(Vec<f32>),
    /// Silence detected for the configured duration AFTER speech was heard
    SilenceDetected,
}

/// Ring buffer for RMS computation over sliding windows
struct RmsBuffer {
    samples: Vec<f32>,
    write_pos: usize,
    window_size: usize,
}

impl RmsBuffer {
    fn new(window_size: usize) -> Self {
        Self {
            samples: vec![0.0; window_size],
            write_pos: 0,
            window_size,
        }
    }

    fn push(&mut self, sample: f32) {
        self.samples[self.write_pos] = sample;
        self.write_pos = (self.write_pos + 1) % self.window_size;
    }

    fn rms(&self) -> f32 {
        let sum: f32 = self.samples.iter().map(|s| s * s).sum();
        (sum / self.window_size as f32).sqrt()
    }
}

pub struct AudioCapture {
    device: Device,
    config: StreamConfig,
}

impl AudioCapture {
    /// Create a new AudioCapture using the default input device
    pub fn new() -> Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| anyhow!("No microphone found. Check System Settings > Sound > Input."))?;

        let supported = device.default_input_config()?;

        // We want mono 16kHz for speech recognition, but cpal gives us what the device supports.
        let config = StreamConfig {
            channels: 1,
            sample_rate: cpal::SampleRate(16000),
            buffer_size: cpal::BufferSize::Default,
        };

        // Try 16kHz mono first, fall back to device default
        let config = match device.supported_input_configs() {
            Ok(mut configs) => {
                if configs.any(|c| {
                    c.channels() == 1
                        && c.min_sample_rate().0 <= 16000
                        && c.max_sample_rate().0 >= 16000
                }) {
                    config
                } else {
                    let default = supported;
                    StreamConfig {
                        channels: default.channels(),
                        sample_rate: default.sample_rate(),
                        buffer_size: cpal::BufferSize::Default,
                    }
                }
            }
            Err(_) => config,
        };

        Ok(Self { device, config })
    }

    pub fn device_name(&self) -> String {
        self.device
            .name()
            .unwrap_or_else(|_| "Unknown Microphone".to_string())
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate.0
    }

    pub fn channels(&self) -> u16 {
        self.config.channels
    }

    /// Start capturing audio. Returns a stream handle and sends events via the channel.
    pub fn start(
        &self,
        event_tx: mpsc::UnboundedSender<AudioEvent>,
        silence_timeout_ms: u64,
    ) -> Result<Stream> {
        let sample_rate = self.config.sample_rate.0 as usize;
        let channels = self.config.channels as usize;

        // RMS window: ~50ms worth of samples
        let rms_window = sample_rate / 20;
        let rms_buffer = Arc::new(Mutex::new(RmsBuffer::new(rms_window)));

        // Silence detection — only triggers AFTER speech is first detected
        let speech_threshold = 0.015; // RMS above this = speech detected
        let silence_threshold = 0.008; // RMS below this = silence
        let silence_samples_needed = (silence_timeout_ms as usize * sample_rate) / 1000;
        let silence_counter = Arc::new(Mutex::new(0usize));
        let silence_fired = Arc::new(AtomicBool::new(false));
        let speech_detected = Arc::new(AtomicBool::new(false));

        // Level update throttle: send ~20 updates per second
        let level_interval = sample_rate / 20;
        let sample_counter = Arc::new(Mutex::new(0usize));

        let supported = self.device.default_input_config()?;

        let stream = match supported.sample_format() {
            SampleFormat::F32 => self.build_stream::<f32>(
                &event_tx,
                rms_buffer,
                silence_counter,
                silence_fired,
                speech_detected,
                sample_counter,
                speech_threshold,
                silence_threshold,
                silence_samples_needed,
                level_interval,
                channels,
                |s| s,
            )?,
            SampleFormat::I16 => self.build_stream::<i16>(
                &event_tx,
                rms_buffer,
                silence_counter,
                silence_fired,
                speech_detected,
                sample_counter,
                speech_threshold,
                silence_threshold,
                silence_samples_needed,
                level_interval,
                channels,
                |s| s as f32 / i16::MAX as f32,
            )?,
            SampleFormat::U16 => self.build_stream::<u16>(
                &event_tx,
                rms_buffer,
                silence_counter,
                silence_fired,
                speech_detected,
                sample_counter,
                speech_threshold,
                silence_threshold,
                silence_samples_needed,
                level_interval,
                channels,
                |s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0,
            )?,
            format => return Err(anyhow!("Unsupported sample format: {:?}", format)),
        };

        stream.play()?;
        Ok(stream)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_stream<T: cpal::SizedSample + Send + 'static>(
        &self,
        event_tx: &mpsc::UnboundedSender<AudioEvent>,
        rms_buffer: Arc<Mutex<RmsBuffer>>,
        silence_counter: Arc<Mutex<usize>>,
        silence_fired: Arc<AtomicBool>,
        speech_detected: Arc<AtomicBool>,
        sample_counter: Arc<Mutex<usize>>,
        speech_threshold: f32,
        silence_threshold: f32,
        silence_samples_needed: usize,
        level_interval: usize,
        channels: usize,
        convert: impl Fn(T) -> f32 + Send + 'static,
    ) -> Result<Stream> {
        let tx = event_tx.clone();

        let stream = self.device.build_input_stream(
            &self.config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut samples_f32 = Vec::with_capacity(data.len() / channels);

                for chunk in data.chunks(channels) {
                    let mono: f32 = chunk.iter().map(|s| convert(*s)).sum::<f32>() / channels as f32;
                    samples_f32.push(mono);
                }

                // Update RMS buffer and compute level
                {
                    let mut rms = rms_buffer.lock().unwrap();
                    for &s in &samples_f32 {
                        rms.push(s);
                    }

                    let mut count = sample_counter.lock().unwrap();
                    *count += samples_f32.len();

                    if *count >= level_interval {
                        *count = 0;
                        let level = rms.rms();
                        let _ = tx.send(AudioEvent::Level(level));

                        // Track whether we've heard speech yet
                        if level >= speech_threshold {
                            speech_detected.store(true, Ordering::Relaxed);
                        }

                        // Silence detection — only after speech was detected
                        if speech_detected.load(Ordering::Relaxed) {
                            let mut silence = silence_counter.lock().unwrap();
                            if level < silence_threshold {
                                *silence += level_interval;
                                if *silence >= silence_samples_needed
                                    && !silence_fired.load(Ordering::Relaxed)
                                {
                                    silence_fired.store(true, Ordering::Relaxed);
                                    let _ = tx.send(AudioEvent::SilenceDetected);
                                }
                            } else {
                                *silence = 0;
                                silence_fired.store(false, Ordering::Relaxed);
                            }
                        }
                    }
                }

                // Send samples for transcription
                let _ = tx.send(AudioEvent::Samples(samples_f32));
            },
            move |err| {
                eprintln!("  Audio error: {}", err);
            },
            None,
        )?;

        Ok(stream)
    }

    /// Quick mic test: capture briefly and return peak RMS
    pub fn test_mic(&self) -> Result<f32> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let stream = self.start(tx, 999_999)?;

        let mut peak: f32 = 0.0;
        let start = std::time::Instant::now();

        while start.elapsed() < std::time::Duration::from_secs(1) {
            if let Ok(event) = rx.try_recv() {
                if let AudioEvent::Level(level) = event {
                    peak = peak.max(level);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        drop(stream);
        Ok(peak)
    }
}
