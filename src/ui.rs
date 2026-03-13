pub mod status;
pub mod waveform;

use crate::ui::status::Status;
use crate::ui::waveform::Waveform;

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
    style::{Color, ResetColor, SetForegroundColor},
    terminal::{self, ClearType},
    ExecutableCommand, QueueableCommand,
};
use std::io::{self, Write};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum UserAction {
    Accept,
    Cancel,
    Interrupt,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DisplayMode {
    Rich,
    Compact,
    Inline,
}

/// Terminal UI manager — all output goes to stderr.
///
/// Rich mode uses a minimal floating-cursor UX:
///   `_`              — pulsing cursor while waiting for speech
///   `some text_`     — text with cursor = still listening
///   `some text`      — cursor gone = done
pub struct TerminalUI {
    pub waveform: Waveform,
    pub status: Status,
    pub display_mode: DisplayMode,
    pub no_color: bool,
    #[allow(dead_code)]
    pub ascii_only: bool,
    pub transcript: String,
    origin_row: Option<u16>,
    max_lines_drawn: u16,
    raw_mode_enabled: bool,
    frame_count: u64,
}

impl TerminalUI {
    pub fn new(display_mode: DisplayMode, no_color: bool, ascii_only: bool) -> Self {
        let term_width = terminal::size().map(|(w, _)| w as usize).unwrap_or(80);
        let waveform_width = match display_mode {
            DisplayMode::Rich => (term_width - 4).min(40),
            DisplayMode::Compact => (term_width - 20).min(30),
            DisplayMode::Inline => (term_width - 10).min(20),
        };

        Self {
            waveform: Waveform::new(waveform_width, ascii_only, no_color),
            status: Status::Recording,
            display_mode,
            no_color,
            ascii_only,
            transcript: String::new(),
            origin_row: None,
            max_lines_drawn: 0,
            raw_mode_enabled: false,
            frame_count: 0,
        }
    }

    pub fn enable_raw_mode(&mut self) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        let mut stderr = io::stderr();
        stderr.execute(cursor::Hide)?;
        self.raw_mode_enabled = true;
        Ok(())
    }

    pub fn restore(&mut self) -> io::Result<()> {
        let mut stderr = io::stderr();
        if self.raw_mode_enabled {
            terminal::disable_raw_mode()?;
            self.raw_mode_enabled = false;
        }
        stderr.execute(cursor::Show)?;
        Ok(())
    }

    pub fn update_level(&mut self, level: f32) {
        self.waveform.push(level);
    }

    pub fn update_transcript(&mut self, text: &str) {
        self.transcript = text.to_string();
    }

    pub fn set_status(&mut self, status: Status) {
        self.status = status;
    }

    pub fn draw(&mut self) -> io::Result<()> {
        let mut stderr = io::stderr();
        self.frame_count += 1;

        if self.origin_row.is_none() {
            let (_, row) = cursor::position()?;
            let (_, term_rows) = terminal::size()?;
            let needed = 10u16;
            let available = term_rows.saturating_sub(row);
            if available < needed {
                let scroll = needed - available;
                for _ in 0..scroll {
                    write!(stderr, "\r\n")?;
                }
                self.origin_row = Some(row.saturating_sub(scroll));
            } else {
                self.origin_row = Some(row);
            }
            stderr.flush()?;
        }

        let origin = self.origin_row.unwrap();

        // Clear previously drawn region
        stderr.queue(cursor::MoveTo(0, origin))?;
        for _ in 0..self.max_lines_drawn {
            stderr.queue(terminal::Clear(ClearType::CurrentLine))?;
            stderr.queue(cursor::MoveDown(1))?;
        }
        stderr.queue(cursor::MoveTo(0, origin))?;

        let lines = match self.display_mode {
            DisplayMode::Rich => self.render_rich(&mut stderr)?,
            DisplayMode::Compact => self.render_compact(&mut stderr)?,
            DisplayMode::Inline => self.render_inline(&mut stderr)?,
        };

        if lines > self.max_lines_drawn {
            self.max_lines_drawn = lines;
        }

        stderr.flush()?;
        Ok(())
    }

    /// Render the pulsing cursor character.
    /// Pulses between bright and dim at ~2Hz (every 10 frames at 20fps).
    fn cursor_char(&self) -> String {
        let visible = (self.frame_count / 10) % 2 == 0; // ~2Hz blink
        if !visible {
            return " ".to_string();
        }
        if self.no_color {
            "_".to_string()
        } else {
            format!("{}_{}",
                SetForegroundColor(Color::Green),
                ResetColor,
            )
        }
    }

    fn render_rich(&self, stderr: &mut io::Stderr) -> io::Result<u16> {
        let term_width = terminal::size().map(|(w, _)| w as usize).unwrap_or(80);
        let indent = 2;
        let max_width = term_width.saturating_sub(indent + 2); // room for cursor

        match self.status {
            Status::Recording => {
                if self.transcript.is_empty() {
                    // No speech yet — just show pulsing cursor
                    let cursor = self.cursor_char();
                    write!(stderr, "  {}\r\n", cursor)?;
                    Ok(1)
                } else {
                    // Show transcript with cursor at the end
                    let cursor = self.cursor_char();
                    let wrapped = wrap_text(&self.transcript, max_width);
                    let max_lines = 8;
                    let show = wrapped.len().min(max_lines);
                    let start = wrapped.len().saturating_sub(max_lines);
                    let mut lines = 0u16;
                    for (i, line) in wrapped[start..start + show].iter().enumerate() {
                        if i == show - 1 {
                            // Last line — append cursor
                            write!(stderr, "  {}{}\r\n", line, cursor)?;
                        } else {
                            write!(stderr, "  {}\r\n", line)?;
                        }
                        lines += 1;
                    }
                    Ok(lines)
                }
            }
            Status::Finalizing => {
                // Show transcript with a dimmed cursor
                let cursor = if self.no_color {
                    "…".to_string()
                } else {
                    format!("{}…{}", SetForegroundColor(Color::DarkGrey), ResetColor)
                };
                if self.transcript.is_empty() {
                    write!(stderr, "  {}\r\n", cursor)?;
                    Ok(1)
                } else {
                    let wrapped = wrap_text(&self.transcript, max_width);
                    let max_lines = 8;
                    let show = wrapped.len().min(max_lines);
                    let start = wrapped.len().saturating_sub(max_lines);
                    let mut lines = 0u16;
                    for (i, line) in wrapped[start..start + show].iter().enumerate() {
                        if i == show - 1 {
                            write!(stderr, "  {}{}\r\n", line, cursor)?;
                        } else {
                            write!(stderr, "  {}\r\n", line)?;
                        }
                        lines += 1;
                    }
                    Ok(lines)
                }
            }
            Status::Done => {
                if self.transcript.is_empty() {
                    return Ok(0);
                }
                let wrapped = wrap_text(&self.transcript, max_width);
                let max_lines = 8;
                let show = wrapped.len().min(max_lines);
                let start = wrapped.len().saturating_sub(max_lines);
                let mut lines = 0u16;
                for line in &wrapped[start..start + show] {
                    write!(stderr, "  {}\r\n", line)?;
                    lines += 1;
                }
                // Summary line
                let check = if self.no_color {
                    "[ok]".to_string()
                } else {
                    format!("{}✓{}", SetForegroundColor(Color::Green), ResetColor)
                };
                write!(stderr, "  {} {} chars\r\n", check, self.transcript.len())?;
                lines += 1;
                Ok(lines)
            }
            Status::Error => {
                let x = if self.no_color {
                    "[err]".to_string()
                } else {
                    format!("{}✗{}", SetForegroundColor(Color::Red), ResetColor)
                };
                write!(stderr, "  {} cancelled\r\n", x)?;
                Ok(1)
            }
        }
    }

    fn render_compact(&self, stderr: &mut io::Stderr) -> io::Result<u16> {
        let cursor = if self.status == Status::Recording {
            self.cursor_char()
        } else {
            String::new()
        };

        if !self.transcript.is_empty() {
            write!(stderr, "  {}{}\r\n", self.transcript, cursor)?;
        } else {
            write!(stderr, "  {}\r\n", cursor)?;
        }

        Ok(1)
    }

    fn render_inline(&self, stderr: &mut io::Stderr) -> io::Result<u16> {
        let cursor = if self.status == Status::Recording {
            self.cursor_char()
        } else {
            String::new()
        };

        if !self.transcript.is_empty() {
            write!(stderr, "{}{}\r\n", self.transcript, cursor)?;
        } else {
            write!(stderr, "{}\r\n", cursor)?;
        }

        Ok(1)
    }

    pub fn draw_final(&mut self, accepted: bool) -> io::Result<()> {
        if accepted {
            self.set_status(Status::Done);
        } else {
            self.set_status(Status::Error);
        }
        self.draw()?;

        let mut stderr = io::stderr();
        let origin = self.origin_row.unwrap_or(0);
        stderr.queue(cursor::MoveTo(0, origin + self.max_lines_drawn))?;
        write!(stderr, "\r\n")?;
        stderr.flush()?;
        Ok(())
    }

    pub fn poll_input(&self) -> io::Result<UserAction> {
        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                return Ok(match key {
                    KeyEvent {
                        code: KeyCode::Enter,
                        ..
                    } => UserAction::Accept,
                    KeyEvent {
                        code: KeyCode::Esc, ..
                    } => UserAction::Cancel,
                    KeyEvent {
                        code: KeyCode::Char('c'),
                        modifiers: KeyModifiers::CONTROL,
                        ..
                    } => UserAction::Interrupt,
                    _ => UserAction::None,
                });
            }
        }
        Ok(UserAction::None)
    }

    #[allow(dead_code)]
    pub fn handle_resize(&mut self) {
        let term_width = terminal::size().map(|(w, _)| w as usize).unwrap_or(80);
        let waveform_width = match self.display_mode {
            DisplayMode::Rich => (term_width - 4).min(40),
            DisplayMode::Compact => (term_width - 20).min(30),
            DisplayMode::Inline => (term_width - 10).min(20),
        };
        self.waveform.set_width(waveform_width);
    }
}

impl Drop for TerminalUI {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current_line = String::new();

    for word in text.split_whitespace() {
        if current_line.is_empty() {
            current_line = word.to_string();
        } else if current_line.len() + 1 + word.len() <= max_width {
            current_line.push(' ');
            current_line.push_str(word);
        } else {
            lines.push(current_line);
            current_line = word.to_string();
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
