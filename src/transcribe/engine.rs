/// Events emitted by a speech engine
#[derive(Debug, Clone)]
pub enum TranscriptionEvent {
    /// Partial (in-progress) transcription result
    Partial(String),
    /// Final transcription result
    Final(String),
    /// Engine is ready to receive audio
    Ready,
    /// Error from the engine
    Error(String),
}

/// Trait for pluggable speech engines
#[allow(dead_code)]
pub trait SpeechEngine: Send {
    /// Feed PCM audio samples (f32, mono) to the engine
    fn feed_audio(&self, samples: &[f32]) -> Result<(), String>;

    /// Signal that audio input is complete and request final results
    fn finish(&self) -> Result<(), String>;

    /// Get the engine name for display
    fn name(&self) -> &str;

    /// Get the engine description for display
    fn description(&self) -> &str;
}
