/// Shell integration code generation for `tv init <shell>`
///
/// Supports two activation methods:
/// 1. Long-press Space (~3s hold) — detected via key-repeat pattern
/// 2. Ctrl+T — secondary binding, always available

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
# Activation: hold Space ~3s or press Ctrl+T

zmodload zsh/datetime

# --- Voice input core ---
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

# --- Long-press Space detection ---
# macOS key-repeat fires at ~30Hz (~33ms). Normal typing gaps are >100ms.
# We detect the repeat pattern and trigger after ~3 seconds of holding.

typeset -g _tv_hold_start=0
typeset -g _tv_hold_count=0
typeset -g _tv_last_space=0

_tv_space_widget() {
  local now=$EPOCHREALTIME
  local delta

  if (( _tv_last_space > 0 )); then
    delta=$(( now - _tv_last_space ))
  else
    delta=1
  fi

  if (( delta < 0.080 )); then
    # Key repeat detected (< 80ms gap)
    if (( _tv_hold_count == 0 )); then
      _tv_hold_start=$now
    fi
    (( _tv_hold_count++ ))

    local elapsed=$(( now - _tv_hold_start ))
    if (( elapsed >= 3.0 )); then
      # Remove accumulated spaces from the buffer
      local remove=$_tv_hold_count
      if (( remove > ${#LBUFFER} )); then
        remove=${#LBUFFER}
      fi
      LBUFFER="${LBUFFER[1,-$((remove + 1))]}"

      # Reset state
      _tv_hold_start=0
      _tv_hold_count=0
      _tv_last_space=0

      # Launch voice input
      _tv_voice_input
      return
    fi
  else
    # Normal space press — reset tracking
    _tv_hold_start=0
    _tv_hold_count=0
  fi

  _tv_last_space=$now
  LBUFFER+=" "
  zle redisplay
}
zle -N _tv_space_widget
bindkey ' ' _tv_space_widget
"#
    .to_string()
}

fn generate_bash() -> String {
    r#"# terminal-voice (tv) shell integration for bash
# Add to .bashrc: eval "$(tv init bash)"
# Activation: hold Space ~3s (bash 5+) or press Ctrl+T

# --- Voice input core ---
_tv_voice_input() {
  local result
  result=$(tv --inline 2>/dev/tty)
  if [[ -n "$result" ]]; then
    READLINE_LINE="${READLINE_LINE:0:$READLINE_POINT}${result}${READLINE_LINE:$READLINE_POINT}"
    READLINE_POINT=$(( READLINE_POINT + ${#result} ))
  fi
}
bind -x '"\C-t": _tv_voice_input'

# --- Long-press Space detection (bash 5+ only) ---
if [[ "${BASH_VERSINFO[0]}" -ge 5 ]]; then

  _tv_hold_start=0
  _tv_hold_count=0
  _tv_last_space=0

  _tv_space_handler() {
    local now=$EPOCHREALTIME
    local delta

    if (( $(echo "$_tv_last_space > 0" | bc -l) )); then
      delta=$(echo "$now - $_tv_last_space" | bc -l)
    else
      delta=1
    fi

    if (( $(echo "$delta < 0.080" | bc -l) )); then
      # Key repeat detected
      if (( _tv_hold_count == 0 )); then
        _tv_hold_start=$now
      fi
      (( _tv_hold_count++ ))

      local elapsed=$(echo "$now - $_tv_hold_start" | bc -l)
      if (( $(echo "$elapsed >= 3.0" | bc -l) )); then
        # Remove accumulated spaces
        local before="${READLINE_LINE:0:$READLINE_POINT}"
        local after="${READLINE_LINE:$READLINE_POINT}"
        local remove=$_tv_hold_count
        if (( remove > ${#before} )); then
          remove=${#before}
        fi
        local trimmed="${before:0:${#before}-$remove}"
        READLINE_LINE="${trimmed}${after}"
        READLINE_POINT=${#trimmed}

        # Reset and launch
        _tv_hold_start=0
        _tv_hold_count=0
        _tv_last_space=0
        _tv_voice_input
        return
      fi
    else
      _tv_hold_start=0
      _tv_hold_count=0
    fi

    _tv_last_space=$now
    READLINE_LINE="${READLINE_LINE:0:$READLINE_POINT} ${READLINE_LINE:$READLINE_POINT}"
    READLINE_POINT=$(( READLINE_POINT + 1 ))
  }
  bind -x '" ": _tv_space_handler'

fi
"#
    .to_string()
}

fn generate_fish() -> String {
    r#"# terminal-voice (tv) shell integration for fish
# Add to config.fish: tv init fish | source
# Activation: hold Space ~3s or press Ctrl+T

# --- Voice input core ---
function _tv_voice_input
  set -l result (tv --inline 2>/dev/tty)
  if test -n "$result"
    commandline -i "$result"
  end
end
bind \ct _tv_voice_input

# --- Long-press Space detection ---
set -g _tv_hold_start 0
set -g _tv_hold_count 0
set -g _tv_last_space 0

# Prefer python3 for sub-second timestamps; fall back to date +%s
if command -q python3
  function _tv_now
    python3 -c "import time; print(time.time())"
  end

  function _tv_space_handler
    set -l now (_tv_now)
    set -l delta 1

    if test "$_tv_last_space" != "0"
      set delta (python3 -c "print($now - $_tv_last_space)")
    end

    if test (python3 -c "print(1 if $delta < 0.080 else 0)") = "1"
      # Key repeat detected
      if test "$_tv_hold_count" = "0"
        set -g _tv_hold_start $now
      end
      set -g _tv_hold_count (math "$_tv_hold_count + 1")

      set -l elapsed (python3 -c "print($now - $_tv_hold_start)")
      if test (python3 -c "print(1 if $elapsed >= 3.0 else 0)") = "1"
        # Remove accumulated spaces from command line
        set -l buf (commandline)
        set -l pos (commandline -C)
        set -l remove $_tv_hold_count
        if test $remove -gt $pos
          set remove $pos
        end
        set -l new_pos (math "$pos - $remove")
        set -l before (string sub -l $new_pos -- "$buf")
        set -l after (string sub -s (math "$pos + 1") -- "$buf")
        commandline -r -- "$before$after"
        commandline -C $new_pos

        # Reset and launch
        set -g _tv_hold_start 0
        set -g _tv_hold_count 0
        set -g _tv_last_space 0
        _tv_voice_input
        return
      end
    else
      set -g _tv_hold_start 0
      set -g _tv_hold_count 0
    end

    set -g _tv_last_space $now
    commandline -i " "
  end
  bind ' ' _tv_space_handler
else
  # No python3 — space-hold disabled, Ctrl+T still works
  bind ' ' 'commandline -i " "'
end
"#
    .to_string()
}
