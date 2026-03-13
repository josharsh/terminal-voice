mod audio;
mod config;
mod first_run;
mod format;
mod setup;
mod shell;
mod transcribe;
mod ui;

use audio::{AudioCapture, AudioEvent};
use config::Config;
use transcribe::{AppleSpeechEngine, SpeechEngine, TranscriptionEvent};
use ui::{DisplayMode, TerminalUI, UserAction};
use ui::status::Status;

use clap::{Parser, Subcommand};
use std::io::{self, Write};
use tokio::sync::mpsc;

#[derive(Parser)]
#[command(
    name = "tv",
    about = "Terminal-native voice input. Voice is a pipe.",
    version,
    after_help = "Examples:\n  tv                    Record and print transcription\n  tv | pbcopy           Voice to clipboard\n  git commit -m \"$(tv)\" Voice to commit message\n  eval \"$(tv init zsh)\" Shell integration with Ctrl+T\n  tv --test-mic         Test microphone levels"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Compact inline mode (for shell integration)
    #[arg(long)]
    inline: bool,

    /// Test microphone levels and exit
    #[arg(long)]
    test_mic: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Output shell integration code
    Init {
        /// Shell type: zsh, bash, or fish
        shell: String,
    },
    /// Set up shell integration and check permissions
    Setup,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Handle subcommands
    match &cli.command {
        Some(Commands::Init { shell }) => {
            match shell::generate_init(shell) {
                Ok(code) => {
                    print!("{}", code);
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Setup) => {
            return setup::run_setup();
        }
        None => {}
    }

    // Load config
    let config = Config::load()?;

    // Handle --test-mic
    if cli.test_mic {
        return run_test_mic(&config);
    }

    // Determine display mode
    let display_mode = if cli.inline {
        DisplayMode::Inline
    } else if format::stdout_is_tty() {
        DisplayMode::Rich
    } else {
        DisplayMode::Compact
    };

    // First run check
    if !Config::is_initialized() && format::stderr_is_tty() {
        first_run::first_run(&config)?;
    }

    // Run the main recording loop
    run_recording(config, display_mode).await
}

fn run_test_mic(config: &Config) -> anyhow::Result<()> {
    let mut stderr = io::stderr();
    let no_color = config.no_color;

    eprintln!("  Testing microphone...");
    eprintln!("  Speak or make noise to test levels.");
    eprintln!("  Press Ctrl+C to stop.\n");

    let capture = AudioCapture::new()?;
    eprintln!("  Device: {}", capture.device_name());
    eprintln!("  Sample rate: {} Hz", capture.sample_rate());
    eprintln!("  Channels: {}\n", capture.channels());

    let (tx, mut rx) = mpsc::unbounded_channel();
    let _stream = capture.start(tx, 999_999)?;

    let mut waveform = ui::waveform::Waveform::new(40, config.ascii_only, no_color);

    crossterm::terminal::enable_raw_mode()?;

    loop {
        if crossterm::event::poll(std::time::Duration::from_millis(50))? {
            if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
                if key.code == crossterm::event::KeyCode::Char('c')
                    && key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL)
                {
                    break;
                }
            }
        }

        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Level(level) = event {
                waveform.push(level);
            }
        }

        let rendered = waveform.render();
        write!(stderr, "\r  {}", rendered)?;
        stderr.flush()?;
    }

    crossterm::terminal::disable_raw_mode()?;
    eprintln!("\n\n  Microphone test complete.");
    Ok(())
}

async fn run_recording(config: Config, display_mode: DisplayMode) -> anyhow::Result<()> {
    let (audio_tx, mut audio_rx) = mpsc::unbounded_channel::<AudioEvent>();
    let (transcription_tx, mut transcription_rx) = mpsc::unbounded_channel::<TranscriptionEvent>();

    // Initialize audio capture
    let capture = AudioCapture::new()?;
    let sample_rate = capture.sample_rate();

    // Initialize speech engine (this also spawns the RunLoop thread)
    let engine = match AppleSpeechEngine::new(
        transcription_tx.clone(),
        &config.locale,
        sample_rate,
    ) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("  Error: {}", e);
            eprintln!("  Make sure Speech Recognition is enabled in System Settings.");
            std::process::exit(1);
        }
    };

    // Request authorization and wait for response.
    // We tick the RunLoop so the authorization callback fires.
    engine.request_authorization();

    let mut authorized = false;
    let auth_start = std::time::Instant::now();
    while auth_start.elapsed() < std::time::Duration::from_secs(5) {
        // Tick the RunLoop to deliver the authorization callback
        engine.tick();

        match transcription_rx.try_recv() {
            Ok(TranscriptionEvent::Error(e)) => {
                eprintln!("  Error: {}", e);
                std::process::exit(1);
            }
            Ok(TranscriptionEvent::Ready) => {
                authorized = true;
                break;
            }
            _ => {}
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    if !authorized {
        // Authorization didn't respond — may already be authorized, proceed anyway
    }

    // Start the recognition task
    if let Err(e) = engine.start() {
        eprintln!("  Error starting speech recognition: {}", e);
        std::process::exit(1);
    }

    // Start audio capture
    let _stream = capture.start(audio_tx, config.silence_timeout_ms)?;

    // Initialize UI
    let mut ui = TerminalUI::new(display_mode, config.no_color, config.ascii_only);
    if format::stderr_is_tty() {
        ui.enable_raw_mode()?;
    }

    // Draw initial state
    ui.draw()?;

    // Track transcription segments. Apple Speech may reset its partial text
    // after a pause — the new partial won't start with the old text. When we
    // detect that, we save the previous segment so nothing is lost.
    let mut confirmed_segments: Vec<String> = Vec::new();
    let mut segment_best = String::new();
    let mut accepted = false;
    let mut running = true;
    // Track when we last received a transcription update.
    // Don't auto-finalize while the recognizer is still actively producing results.
    let mut last_transcript_time: Option<std::time::Instant> = None;

    /// Check if `new_text` is a continuation/correction of `old_text`
    /// (they share a common prefix of at least ~40% of the shorter string).
    fn is_continuation(old: &str, new: &str) -> bool {
        if old.is_empty() || new.is_empty() {
            return true;
        }
        let common_len = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let min_len = old.chars().count().min(new.chars().count());
        common_len > min_len * 2 / 5
    }

    fn build_display(segments: &[String], current: &str) -> String {
        let mut parts: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
        if !current.is_empty() {
            parts.push(current);
        }
        parts.join(" ")
    }

    /// Process a transcription text (partial or final). Returns the new segment_best.
    fn process_transcript(
        text: &str,
        segment_best: &mut String,
        confirmed_segments: &mut Vec<String>,
    ) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }

        if segment_best.is_empty() {
            // First text in this segment
            *segment_best = text.to_string();
        } else if is_continuation(segment_best, text) {
            // Same segment, update to latest (Apple may extend or correct)
            *segment_best = text.to_string();
        } else {
            // New segment — save previous one and start fresh
            confirmed_segments.push(segment_best.clone());
            *segment_best = text.to_string();
        }
    }

    // Main loop — ~20fps
    while running {
        // Tick the RunLoop so speech recognition callbacks fire
        engine.tick();

        // Process audio events
        while let Ok(event) = audio_rx.try_recv() {
            match event {
                AudioEvent::Level(level) => {
                    ui.update_level(level);
                }
                AudioEvent::Samples(samples) => {
                    let _ = engine.feed_audio(&samples);
                }
                AudioEvent::SilenceDetected => {
                    let display = build_display(&confirmed_segments, &segment_best);
                    // Only auto-finalize if:
                    // 1. We have some transcript text
                    // 2. The recognizer hasn't sent a result in the last 2 seconds
                    //    (meaning it's truly done, not just a natural pause)
                    let recognizer_idle = last_transcript_time
                        .map(|t| t.elapsed() > std::time::Duration::from_secs(2))
                        .unwrap_or(true);

                    if !display.is_empty() && recognizer_idle {
                        ui.set_status(Status::Finalizing);
                        ui.draw()?;
                        let _ = engine.finish();

                        // Tick RunLoop and drain remaining results
                        let finalize_start = std::time::Instant::now();
                        while finalize_start.elapsed()
                            < std::time::Duration::from_millis(800)
                        {
                            engine.tick();
                            while let Ok(event) = transcription_rx.try_recv() {
                                match event {
                                    TranscriptionEvent::Final(text)
                                    | TranscriptionEvent::Partial(text) => {
                                        process_transcript(
                                            &text,
                                            &mut segment_best,
                                            &mut confirmed_segments,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        accepted = true;
                        running = false;
                    }
                }
            }
        }

        // Process transcription events
        while let Ok(event) = transcription_rx.try_recv() {
            match event {
                TranscriptionEvent::Partial(text) | TranscriptionEvent::Final(text) => {
                    last_transcript_time = Some(std::time::Instant::now());
                    process_transcript(&text, &mut segment_best, &mut confirmed_segments);
                    let display = build_display(&confirmed_segments, &segment_best);
                    ui.update_transcript(&display);
                }
                TranscriptionEvent::Error(e) => {
                    ui.set_status(Status::Error);
                    ui.draw()?;
                    ui.restore()?;
                    eprintln!("\n  Error: {}", e);
                    std::process::exit(1);
                }
                TranscriptionEvent::Ready => {}
            }
        }

        // Handle keyboard input
        if format::stderr_is_tty() {
            match ui.poll_input()? {
                UserAction::Accept => {
                    ui.set_status(Status::Finalizing);
                    ui.draw()?;
                    let _ = engine.finish();

                    let finalize_start = std::time::Instant::now();
                    while finalize_start.elapsed()
                        < std::time::Duration::from_millis(500)
                    {
                        engine.tick();
                        while let Ok(event) = transcription_rx.try_recv() {
                            match event {
                                TranscriptionEvent::Final(text)
                                | TranscriptionEvent::Partial(text) => {
                                    process_transcript(
                                        &text,
                                        &mut segment_best,
                                        &mut confirmed_segments,
                                    );
                                }
                                _ => {}
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    accepted = true;
                    running = false;
                }
                UserAction::Cancel | UserAction::Interrupt => {
                    accepted = false;
                    running = false;
                }
                UserAction::None => {}
            }
        }

        // Redraw UI
        if running {
            ui.draw()?;
        }

        // ~20fps frame rate
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    }

    // Final UI state
    ui.draw_final(accepted)?;
    ui.restore()?;

    // Output to stdout
    let result = build_display(&confirmed_segments, &segment_best);
    if accepted && !result.is_empty() {
        let output = format::format_output(&result);
        print!("{}", output);
        io::stdout().flush()?;
    } else if !accepted {
        std::process::exit(130);
    }

    Ok(())
}
