/// `tv setup` — one-time shell integration setup

use crate::config::Config;
use crate::first_run;

use crossterm::style::{Color, ResetColor, SetForegroundColor};
use std::io::{self, Write};
use std::path::PathBuf;

/// Detect the user's shell from $SHELL
fn detect_shell() -> Option<String> {
    std::env::var("SHELL").ok().and_then(|s| {
        let base = s.rsplit('/').next()?;
        match base {
            "zsh" | "bash" | "fish" => Some(base.to_string()),
            _ => None,
        }
    })
}

/// Get the config file path for a given shell
fn shell_config_path(shell: &str) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    match shell {
        "zsh" => Some(home.join(".zshrc")),
        "bash" => {
            // Prefer .bashrc, fall back to .bash_profile
            let bashrc = home.join(".bashrc");
            if bashrc.exists() {
                Some(bashrc)
            } else {
                Some(home.join(".bash_profile"))
            }
        }
        "fish" => Some(home.join(".config/fish/config.fish")),
        _ => None,
    }
}

/// The eval line to add for each shell
fn eval_line(shell: &str) -> &'static str {
    match shell {
        "zsh" => r#"eval "$(tv init zsh)""#,
        "bash" => r#"eval "$(tv init bash)""#,
        "fish" => "tv init fish | source",
        _ => "",
    }
}

/// Check if the config file already contains the tv init line
fn already_configured(path: &PathBuf) -> bool {
    if let Ok(contents) = std::fs::read_to_string(path) {
        contents.contains("tv init")
    } else {
        false
    }
}

pub fn run_setup() -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    let config = Config::load()?;
    let no_color = config.no_color;

    writeln!(stderr)?;
    if no_color {
        writeln!(stderr, "  tv setup")?;
    } else {
        writeln!(
            stderr,
            "  {}tv setup{}",
            SetForegroundColor(Color::Cyan),
            ResetColor,
        )?;
    }
    writeln!(stderr)?;

    // Step 1: Detect shell
    let shell = match detect_shell() {
        Some(s) => s,
        None => {
            writeln!(
                stderr,
                "  Could not detect shell from $SHELL."
            )?;
            writeln!(
                stderr,
                "  Manually add to your shell config:"
            )?;
            writeln!(stderr, "    zsh:  eval \"$(tv init zsh)\"")?;
            writeln!(stderr, "    bash: eval \"$(tv init bash)\"")?;
            writeln!(stderr, "    fish: tv init fish | source")?;
            return Ok(());
        }
    };

    print_step(&mut stderr, 1, &format!("Detected shell: {}", shell), no_color)?;

    // Step 2: Add to shell config
    let config_path = shell_config_path(&shell).unwrap();
    let line = eval_line(&shell);

    if already_configured(&config_path) {
        print_step(
            &mut stderr,
            2,
            &format!(
                "Shell integration already in {}",
                config_path.display()
            ),
            no_color,
        )?;
    } else {
        // Ensure parent directory exists (for fish)
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Append the eval line
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&config_path)?;

        writeln!(file)?;
        writeln!(file, "# terminal-voice shell integration")?;
        writeln!(file, "{}", line)?;

        print_step(
            &mut stderr,
            2,
            &format!("Added to {}", config_path.display()),
            no_color,
        )?;
    }

    // Step 3: Run first-run checks (mic, permissions)
    print_step(&mut stderr, 3, "Checking microphone & permissions...", no_color)?;
    first_run::first_run(&config)?;

    // Step 4: Success
    writeln!(stderr)?;
    if no_color {
        writeln!(stderr, "  Setup complete!")?;
    } else {
        writeln!(
            stderr,
            "  {}Setup complete!{}",
            SetForegroundColor(Color::Green),
            ResetColor,
        )?;
    }
    writeln!(stderr)?;
    writeln!(stderr, "  Restart your shell or run:")?;
    match shell.as_str() {
        "fish" => writeln!(stderr, "    source {}", config_path.display())?,
        _ => writeln!(stderr, "    source {}", config_path.display())?,
    }
    writeln!(stderr)?;
    writeln!(stderr, "  Then hold Space (~3s) or press Ctrl+T to voice-type.")?;
    writeln!(stderr)?;

    Ok(())
}

fn print_step(stderr: &mut io::Stderr, n: u8, msg: &str, no_color: bool) -> io::Result<()> {
    if no_color {
        writeln!(stderr, "  [{}] {}", n, msg)
    } else {
        writeln!(
            stderr,
            "  {}[{}]{} {}",
            SetForegroundColor(Color::Cyan),
            n,
            ResetColor,
            msg,
        )
    }
}
