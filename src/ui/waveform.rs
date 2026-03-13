use std::collections::VecDeque;

use crossterm::style::Color;

/// Unicode block characters for waveform display, ordered by height
const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const ASCII_BLOCKS: [char; 8] = ['_', '.', '-', '~', '=', '#', '#', '#'];

/// Colors for amplitude levels (cyan → green gradient)
const LEVEL_COLORS: [Color; 8] = [
    Color::DarkCyan,
    Color::DarkCyan,
    Color::Cyan,
    Color::Cyan,
    Color::DarkGreen,
    Color::Green,
    Color::Green,
    Color::Yellow,
];

pub struct Waveform {
    /// Ring buffer of recent amplitude levels (0.0 - 1.0)
    levels: VecDeque<f32>,
    /// Display width in characters
    width: usize,
    /// Whether to use ASCII-only characters
    ascii_only: bool,
    /// Whether color is disabled
    no_color: bool,
}

impl Waveform {
    pub fn new(width: usize, ascii_only: bool, no_color: bool) -> Self {
        let mut levels = VecDeque::with_capacity(width);
        for _ in 0..width {
            levels.push_back(0.0);
        }
        Self {
            levels,
            width,
            ascii_only,
            no_color,
        }
    }

    /// Push a new amplitude level
    pub fn push(&mut self, level: f32) {
        if self.levels.len() >= self.width {
            self.levels.pop_front();
        }
        self.levels.push_back(level.clamp(0.0, 1.0));
    }

    /// Update the display width (used by handle_resize)
    #[allow(dead_code)]
    pub fn set_width(&mut self, width: usize) {
        self.width = width;
        while self.levels.len() > width {
            self.levels.pop_front();
        }
        while self.levels.len() < width {
            self.levels.push_front(0.0);
        }
    }

    /// Render the waveform to a string (for writing to stderr)
    pub fn render(&self) -> String {
        let blocks = if self.ascii_only { &ASCII_BLOCKS } else { &BLOCKS };
        let mut output = String::with_capacity(self.width * 4);

        for &level in &self.levels {
            // Map 0.0-1.0 to block index 0-7
            // Apply some amplification for visual appeal
            let amplified = (level * 5.0).clamp(0.0, 1.0);
            let idx = (amplified * 7.0) as usize;
            let idx = idx.min(7);

            if self.no_color {
                output.push(blocks[idx]);
            } else {
                output.push_str(&format!(
                    "{}{}",
                    crossterm::style::SetForegroundColor(LEVEL_COLORS[idx]),
                    blocks[idx]
                ));
            }
        }

        if !self.no_color {
            output.push_str(&format!("{}", crossterm::style::ResetColor));
        }

        output
    }
}
