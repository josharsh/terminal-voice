use crossterm::style::{Color, SetForegroundColor, ResetColor};

/// Recording state indicators
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// Red pulsing dot — actively recording
    Recording,
    /// Yellow dot — finalizing transcription
    Finalizing,
    /// Green checkmark — done
    Done,
    /// Red X — error
    Error,
}

#[allow(dead_code)]
impl Status {
    pub fn render(&self, no_color: bool, ascii_only: bool) -> String {
        match self {
            Status::Recording => {
                let icon = if ascii_only { "(*)" } else { "●" };
                let label = "Listening...";
                if no_color {
                    format!("  {} {}", icon, label)
                } else {
                    format!(
                        "  {}{}{} {}",
                        SetForegroundColor(Color::Red),
                        icon,
                        ResetColor,
                        label
                    )
                }
            }
            Status::Finalizing => {
                let icon = if ascii_only { "(o)" } else { "◉" };
                let label = "Finalizing...";
                if no_color {
                    format!("  {} {}", icon, label)
                } else {
                    format!(
                        "  {}{}{} {}",
                        SetForegroundColor(Color::Yellow),
                        icon,
                        ResetColor,
                        label
                    )
                }
            }
            Status::Done => {
                let icon = if ascii_only { "[ok]" } else { "✓" };
                if no_color {
                    format!("  {}", icon)
                } else {
                    format!(
                        "  {}{}{}",
                        SetForegroundColor(Color::Green),
                        icon,
                        ResetColor,
                    )
                }
            }
            Status::Error => {
                let icon = if ascii_only { "[err]" } else { "✗" };
                if no_color {
                    format!("  {}", icon)
                } else {
                    format!(
                        "  {}{}{}",
                        SetForegroundColor(Color::Red),
                        icon,
                        ResetColor,
                    )
                }
            }
        }
    }

    /// Render the hint keys shown on the right side
    pub fn render_hints(&self, no_color: bool) -> String {
        match self {
            Status::Recording => {
                if no_color {
                    "[Enter] Done  [Esc] Cancel".to_string()
                } else {
                    format!(
                        "{}[Enter]{} Done  {}[Esc]{} Cancel",
                        SetForegroundColor(Color::DarkGrey),
                        ResetColor,
                        SetForegroundColor(Color::DarkGrey),
                        ResetColor,
                    )
                }
            }
            _ => String::new(),
        }
    }
}
