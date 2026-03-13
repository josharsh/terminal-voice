use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub silence_timeout_ms: u64,
    pub locale: String,
    pub waveform_width: Option<usize>,
    pub no_color: bool,
    pub ascii_only: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            silence_timeout_ms: 2500,
            locale: "en-US".to_string(),
            waveform_width: None,
            no_color: false,
            ascii_only: false,
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let mut config = Self::default();

        // Load from config file if it exists
        if let Some(path) = Self::config_path() {
            if path.exists() {
                let content = std::fs::read_to_string(&path)?;
                config = toml::from_str(&content)?;
            }
        }

        // Environment variable overrides
        if let Ok(val) = std::env::var("TV_SILENCE_TIMEOUT") {
            if let Ok(ms) = val.parse() {
                config.silence_timeout_ms = ms;
            }
        }
        if let Ok(val) = std::env::var("TV_LOCALE") {
            config.locale = val;
        }
        if std::env::var("NO_COLOR").is_ok() {
            config.no_color = true;
        }

        Ok(config)
    }

    pub fn config_dir() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("tv"))
    }

    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("config.toml"))
    }

    pub fn initialized_marker() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join(".initialized"))
    }

    pub fn is_initialized() -> bool {
        Self::initialized_marker()
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    pub fn mark_initialized() -> Result<()> {
        if let Some(dir) = Self::config_dir() {
            std::fs::create_dir_all(&dir)?;
            if let Some(marker) = Self::initialized_marker() {
                std::fs::write(marker, "")?;
            }
        }
        Ok(())
    }
}
