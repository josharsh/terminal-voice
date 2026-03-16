# Contributing

Thanks for your interest in `tv`. Here's how to help.

## Quick setup

```bash
git clone https://github.com/josharsh/terminal-voice.git
cd terminal-voice
cargo build
cargo run -- --help
```

Requires macOS 10.15+ and a working microphone.

## What to work on

Check [issues labeled `good first issue`](https://github.com/josharsh/terminal-voice/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22). These are scoped, self-contained, and have context in the description.

## Submitting changes

1. Fork the repo and create a branch
2. Make your changes
3. Run `cargo build` — it should compile cleanly
4. Open a PR with a short description of what and why

Keep PRs focused. One thing per PR.

## Code style

- Follow existing patterns in the codebase
- No unnecessary dependencies
- UI output goes to stderr, data goes to stdout

## Questions?

Open a [discussion](https://github.com/josharsh/terminal-voice/discussions) or file an issue.
