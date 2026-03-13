/// Output formatting and context detection

use std::io::IsTerminal;

/// Detect if stdout is a TTY (interactive mode) or pipe (pipeline mode)
pub fn stdout_is_tty() -> bool {
    std::io::stdout().is_terminal()
}

/// Check if stderr is a TTY (can show UI)
pub fn stderr_is_tty() -> bool {
    std::io::stderr().is_terminal()
}

/// Format the final transcription output for stdout
pub fn format_output(text: &str) -> String {
    text.trim().to_string()
}
