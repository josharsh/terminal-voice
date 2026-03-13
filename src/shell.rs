/// Shell integration code generation for `tv init <shell>`

pub fn generate_init(shell: &str) -> Result<String, String> {
    match shell {
        "zsh" => Ok(generate_zsh()),
        "bash" => Ok(generate_bash()),
        "fish" => Ok(generate_fish()),
        _ => Err(format!(
            "Unsupported shell: '{}'. Supported: zsh, bash, fish",
            shell
        )),
    }
}

fn generate_zsh() -> String {
    r#"# terminal-voice (tv) shell integration for zsh
# Add to .zshrc: eval "$(tv init zsh)"

_tv_voice_input() {
  local result
  result=$(tv --inline 2>/dev/tty)
  if [[ -n "$result" ]]; then
    LBUFFER+="$result"
  fi
  zle redisplay
}
zle -N _tv_voice_input
bindkey '^T' _tv_voice_input
"#
    .to_string()
}

fn generate_bash() -> String {
    r#"# terminal-voice (tv) shell integration for bash
# Add to .bashrc: eval "$(tv init bash)"

_tv_voice_input() {
  local result
  result=$(tv --inline 2>/dev/tty)
  if [[ -n "$result" ]]; then
    READLINE_LINE="${READLINE_LINE:0:$READLINE_POINT}${result}${READLINE_LINE:$READLINE_POINT}"
    READLINE_POINT=$(( READLINE_POINT + ${#result} ))
  fi
}
bind -x '"\C-t": _tv_voice_input'
"#
    .to_string()
}

fn generate_fish() -> String {
    r#"# terminal-voice (tv) shell integration for fish
# Add to config.fish: tv init fish | source

function _tv_voice_input
  set -l result (tv --inline 2>/dev/tty)
  if test -n "$result"
    commandline -i "$result"
  end
end
bind \ct _tv_voice_input
"#
    .to_string()
}
