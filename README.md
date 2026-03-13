# tv

Voice input for the terminal. Speak, and it types.

```bash
tv                          # speak → text
tv | pbcopy                 # voice → clipboard
git commit -m "$(tv)"       # voice → commit message
tv >> journal.txt           # voice → append to file
```

Everything transcribes locally on your Mac. No API keys, no cloud, nothing leaves your machine.

## Install

```bash
brew install josharsh/tap/terminal-voice
```

Or via Cargo:

```bash
cargo install terminal-voice
```

Then set up shell integration:

```bash
tv setup
```

This adds hold-Space activation to your shell. Hold the spacebar for ~3 seconds and start talking. Press Ctrl+T as an alternative.

## How it works

`tv` records from your mic, feeds audio to Apple's on-device speech recognizer, and prints the result to stdout. All UI goes to stderr, so it composes cleanly with pipes, subshells, and redirects — like any Unix tool.

While you speak, you see a live transcription with a pulsing cursor. Hit Enter to accept, Esc to cancel, or just stop talking — it auto-accepts after a few seconds of silence.

## Shell integration

```bash
# Added automatically by `tv setup`, or add manually:
eval "$(tv init zsh)"       # zsh
eval "$(tv init bash)"      # bash
tv init fish | source       # fish
```

Two ways to activate inline:

- **Hold Space** (~3 seconds) — starts voice input right where your cursor is
- **Ctrl+T** — same thing, instant

The held spaces get cleaned up. Normal typing is completely unaffected.

## Configuration

`~/.config/tv/config.toml`

```toml
silence_timeout_ms = 2500
locale = "en-US"
```

Override with `TV_SILENCE_TIMEOUT` and `TV_LOCALE` env vars. Supports `NO_COLOR`.

## Requirements

- macOS 10.15+
- Microphone access (macOS prompts automatically)
- Speech Recognition enabled in System Settings → Privacy & Security

## License

MIT
