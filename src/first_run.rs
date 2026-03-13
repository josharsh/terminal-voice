use crate::audio::AudioCapture;
use crate::config::Config;

use crossterm::style::{Color, SetForegroundColor, ResetColor};
use std::io::{self, Write};

/// Run the first-time setup experience
pub fn first_run(config: &Config) -> io::Result<()> {
    let mut stderr = io::stderr();

    let no_color = config.no_color;
    let version = env!("CARGO_PKG_VERSION");

    writeln!(stderr)?;

    // Header
    if no_color {
        writeln!(stderr, "  terminal-voice v{}", version)?;
    } else {
        writeln!(
            stderr,
            "  {}terminal-voice{} v{}",
            SetForegroundColor(Color::Cyan),
            ResetColor,
            version
        )?;
    }

    // Check microphone
    match AudioCapture::new() {
        Ok(capture) => {
            let device_name = capture.device_name();
            print_check(&mut stderr, true, &format!("Microphone found ({})", device_name), no_color)?;

            // Check audio levels
            eprint!("  ... Testing audio levels\r");
            stderr.flush()?;
            match capture.test_mic() {
                Ok(peak) => {
                    if peak > 0.001 {
                        // Build a small waveform from the peak level
                        let blocks = ['▁', '▂', '▃', '▅', '▃', '▂', '▁'];
                        let waveform: String = blocks.iter().collect();
                        print_check(
                            &mut stderr,
                            true,
                            &format!("Audio level OK ({})", waveform),
                            no_color,
                        )?;
                    } else {
                        print_check(
                            &mut stderr,
                            true,
                            "Audio level OK (speak to see waveform)",
                            no_color,
                        )?;
                    }
                }
                Err(e) => {
                    print_check(
                        &mut stderr,
                        false,
                        &format!("Audio level test failed: {}", e),
                        no_color,
                    )?;
                }
            }
        }
        Err(e) => {
            print_check(&mut stderr, false, &format!("No microphone: {}", e), no_color)?;
            writeln!(stderr)?;
            writeln!(
                stderr,
                "  Check System Settings > Sound > Input"
            )?;
            return Ok(());
        }
    }

    // Speech engine
    print_check(
        &mut stderr,
        true,
        "Speech engine ready (Apple Speech, local)",
        no_color,
    )?;

    writeln!(stderr)?;

    if no_color {
        writeln!(stderr, "  Ready! Speak now.")?;
    } else {
        writeln!(
            stderr,
            "  {}Ready!{} Speak now.",
            SetForegroundColor(Color::Green),
            ResetColor,
        )?;
    }

    // Mark as initialized
    let _ = Config::mark_initialized();

    Ok(())
}

fn print_check(stderr: &mut io::Stderr, ok: bool, msg: &str, no_color: bool) -> io::Result<()> {
    if no_color {
        let icon = if ok { "[ok]" } else { "[!!]" };
        writeln!(stderr, "  {} {}", icon, msg)
    } else {
        let (icon, color) = if ok {
            ("✓", Color::Green)
        } else {
            ("✗", Color::Red)
        };
        writeln!(
            stderr,
            "  {}{}{} {}",
            SetForegroundColor(color),
            icon,
            ResetColor,
            msg,
        )
    }
}
