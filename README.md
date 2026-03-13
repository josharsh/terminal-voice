# tv — Terminal Voice

Terminal-native voice input. **Voice is a pipe.**

```bash
tv                          # speak → text on stdout
tv | pbcopy                 # voice → clipboard
git commit -m "$(tv)"       # voice → commit message
tv >> notes.txt             # voice → file
```

`tv` captures your voice, transcribes it locally using macOS Speech Recognition, and prints the text to stdout. All UI goes to stderr, so it composes with every Unix tool.

## Install

```bash
cargo install terminal-voice
```

Or build from source:

```bash
git clone https://github.com/josharsh/terminal-voice.git
cd terminal-voice
cargo install --path .
```

## Requirements

- macOS 10.15+ (uses Apple Speech Framework — no API key, no internet, fully private)
- Microphone permission (macOS will prompt on first use)
- Speech Recognition permission (System Settings → Privacy & Security → Speech Recognition)

## Usage

```bash
# Basic — speak and get text
tv

# Pipe to anything
tv | pbcopy                     # clipboard
tv | tr '[:upper:]' '[:lower:]' # lowercase
echo "$(tv)" | wc -w           # word count

# Shell integration (Ctrl+T to voice-input mid-prompt)
eval "$(tv init zsh)"
eval "$(tv init bash)"
tv init fish | source

# Test your microphone
tv --test-mic
```

### Controls

| Key | Action |
|-----|--------|
| `Enter` | Accept transcription |
| `Esc` | Cancel |
| `Ctrl+C` | Abort |
| *(silence)* | Auto-accept after 2.5s of silence |

### How it looks

While recording, you see a pulsing cursor:

```
  _                     ← waiting for speech
  hello world_          ← transcribing in real-time
  hello world           ← done
  ✓ 11 chars
```

All UI renders to stderr. Only the final text goes to stdout.

## Configuration

Config file: `~/.config/tv/config.toml`

```toml
silence_timeout_ms = 2500   # auto-accept after this much silence
locale = "en-US"            # speech recognition locale
no_color = false            # disable colors
ascii_only = false          # use ASCII instead of Unicode symbols
```

### Environment variables

| Variable | Description |
|----------|-------------|
| `TV_SILENCE_TIMEOUT` | Silence timeout in ms (overrides config) |
| `TV_LOCALE` | Speech recognition locale |
| `NO_COLOR` | Disable all colors (standard) |

## How it works

```
Microphone → cpal audio capture → PCM samples → Apple SFSpeechRecognizer
                                → RMS levels  → Terminal UI (stderr)
                                                        ↓
                                              partial results → live preview (stderr)
                                              final text      → stdout
```

- **Audio**: `cpal` for cross-platform mic capture
- **Speech**: macOS native `SFSpeechRecognizer` via Objective-C FFI — zero config, fully local
- **UI**: `crossterm` for terminal rendering with raw mode key handling
- **Async**: `tokio` for concurrent audio + transcription + UI

## License

MIT
