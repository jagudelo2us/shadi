# Shared launch and readiness checks for the DID and round-robin demos.

demo_agent_binary() {
  case "$1" in
    claude-code) printf '%s\n' claude ;;
    codex|copilot|cursor-agent|goose) printf '%s\n' "$1" ;;
    *) return 1 ;;
  esac
}

demo_preflight() {
  local agent binary seconds="${SHADI_DEMO_DELEGATE_TIMEOUT:-120}"
  if ! [[ "$seconds" =~ ^[1-9][0-9]{0,2}$ ]] || (( seconds < 6 || seconds > 305 )); then
    echo "SHADI_DEMO_DELEGATE_TIMEOUT must be a whole number from 6 to 305 seconds." >&2
    return 1
  fi
  DEMO_SUBPROCESS_TIMEOUT=$((seconds - 5))
  DEMO_TIMEOUT="$(command -v timeout || command -v gtimeout)" || {
    echo "The demo needs timeout (GNU coreutils)." >&2
    return 1
  }
  for agent in "$@"; do
    case "$agent" in
      ""|*[!a-z0-9-]*) echo "Invalid demo agent: $agent" >&2; return 1 ;;
    esac
    if [ -n "${AGENTBRIDGE_PROFILES_DIR:-}" ]; then
      [ -r "$AGENTBRIDGE_PROFILES_DIR/$agent.json" ] || {
        echo "Missing scripted profile: $agent.json" >&2
        return 1
      }
      continue
    fi
    binary="$(demo_agent_binary "$agent")" || {
      echo "Unsupported live demo agent: $agent" >&2
      return 1
    }
    command -v "$binary" >/dev/null || {
      echo "Install $binary and add it to PATH before running the live demo." >&2
      return 1
    }
  done
}

demo_listener_flags() {
  local agent="$1" state config host binary extra
  local -a state_dirs=()
  DEMO_LISTENER_PREFIX=()
  DEMO_REQUIRE_NET_PROXY=0
  DEMO_LISTENER_FLAGS=(--net-block --write "$SHADI_TMP_DIR")
  if [ -n "${AGENTBRIDGE_PROFILES_DIR:-}" ]; then
    DEMO_LISTENER_FLAGS+=(--read "$AGENTBRIDGE_PROFILES_DIR" --read "$PWD")
    return
  fi

  binary="$(demo_agent_binary "$agent")" || return 1
  binary="$(command -v "$binary")" || return 1
  case "$agent" in
    codex)
      state_dirs+=("${CODEX_HOME:-$HOME/.codex}")
      DEMO_LISTENER_FLAGS+=(--net-allow chatgpt.com:443 --net-allow api.openai.com:443)
      ;;
    claude-code)
      state_dirs+=("${CLAUDE_CONFIG_DIR:-$HOME/.claude}")
      config="$HOME/.claude.json"
      [ ! -f "$config" ] || DEMO_LISTENER_FLAGS+=(--read "$config")
      DEMO_LISTENER_FLAGS+=(--net-allow api.anthropic.com:443 --net-allow claude.ai:443)
      if [ "$(uname -s)" = Linux ]; then
        # Bun probes the descendant's stack through procfs. Mount a PID-scoped
        # view before SHADI grants access so the listener cannot see host tasks.
        DEMO_LISTENER_PREFIX=(unshare --user --map-current-user --pid --fork --kill-child --mount-proc)
        "${DEMO_LISTENER_PREFIX[@]}" /usr/bin/true || {
          echo "Claude needs unprivileged PID namespaces and a private procfs on Linux." >&2
          return 1
        }
        DEMO_LISTENER_FLAGS+=(--read /proc)
      fi
      ;;
    copilot)
      state_dirs+=("${XDG_CONFIG_HOME:-$HOME/.config}/gh" "$HOME/.copilot")
      ;;
    cursor-agent)
      state_dirs+=("$HOME/.cursor")
      ;;
    goose)
      state_dirs+=(
        "${XDG_CONFIG_HOME:-$HOME/.config}/goose"
        "${XDG_DATA_HOME:-$HOME/.local/share}/goose"
        "${XDG_STATE_HOME:-$HOME/.local/state}/goose"
      )
      ;;
  esac
  DEMO_REQUIRE_NET_PROXY=1
  DEMO_LISTENER_FLAGS+=(--read "$binary")
  for state in "${state_dirs[@]}"; do
    [ ! -d "$state" ] || DEMO_LISTENER_FLAGS+=(--write "$state")
  done
  config=""
  case "$agent" in
    codex) config="${SHADI_DEMO_CODEX_NET_ALLOW:-}" ;;
    claude-code) config="${SHADI_DEMO_CLAUDE_NET_ALLOW:-}" ;;
  esac
  for extra in "$config" "${2:-}"; do
    local -a extra_hosts
    IFS=',' read -r -a extra_hosts <<<"$extra"
    for host in "${extra_hosts[@]}"; do
      host="${host#"${host%%[![:space:]]*}"}"
      host="${host%"${host##*[![:space:]]}"}"
      [ -n "$host" ] || continue
      if ! [[ "$host" =~ ^(\*\.)?[A-Za-z0-9.-]+:[0-9]{1,5}$ ]]; then
        echo "Use host:port for $agent provider access: $host" >&2
        return 1
      fi
      DEMO_LISTENER_FLAGS+=(--net-allow "$host")
    done
  done
}

demo_register() {
  local agent="$1" workspace="$2"
  shift 2
  local -a runtime_env=(
    SHADI_AGENT_ID="$agent" TMPDIR="$SHADI_TMP_DIR"
    SHADI_REQUIRE_NET_PROXY="$DEMO_REQUIRE_NET_PROXY"
    AGENTBRIDGE_SUBPROCESS_TIMEOUT_SECS="$DEMO_SUBPROCESS_TIMEOUT"
    NO_PROXY=localhost,127.0.0.1,::1 no_proxy=localhost,127.0.0.1,::1
  )
  if [ "$agent" = codex ] && [ -n "${SHADI_DEMO_CODEX_MODEL:-}" ]; then
    runtime_env+=(CODEX_ARGS="${CODEX_ARGS:+$CODEX_ARGS }--model $SHADI_DEMO_CODEX_MODEL")
  fi
  exec env "${runtime_env[@]}" "${DEMO_LISTENER_PREFIX[@]}" "$BIN" \
    "${DEMO_LISTENER_FLAGS[@]}" "$@" -- \
    "$AB" register --tool "$agent" --command "$workspace" "${DEMO_REGISTER_ARGS[@]}"
}

demo_wait_for_listeners() {
  local scheme="$1" attempt agent ready
  shift
  for ((attempt=0; attempt<15; attempt++)); do
    ready=1
    SHADI_AGENT_ID=avatar "$AB" list --local >"$LOG/list-local.log" 2>&1 || ready=0
    for agent in "$@"; do
      awk -v name="$agent" -v scheme="$scheme" \
        '$1 == name && index($NF, scheme) == 1 { found = 1 } END { exit !found }' \
        "$LOG/list-local.log" || ready=0
    done
    [ "$ready" -eq 0 ] || return 0
    sleep 1
  done
  echo "Missing expected listeners. See $LOG/list-local.log and the per-agent logs." >&2
  return 1
}

demo_delegate() {
  local agent="$1" prompt="$2" log="$3"
  local -a endpoint_args=()
  [ -z "${SLIM_ENDPOINT:-}" ] || endpoint_args=(--endpoint "$SLIM_ENDPOINT")
  "$DEMO_TIMEOUT" -- "${SHADI_DEMO_DELEGATE_TIMEOUT:-120}s" env SHADI_AGENT_ID=avatar \
    "$AB" delegate "$prompt" --to "$agent" --agent-id avatar "${endpoint_args[@]}" >"$log" 2>&1
}

demo_ping() {
  local agent="$1" log="$LOG/$1-ping.log"
  if demo_delegate "$agent" 'PING. Reply with exactly PONG. Do not use tools or read files.' "$log" &&
     sed 's/\x1b\[[0-9;]*m//g' "$log" | grep -qx 'PONG'; then
    return 0
  fi
  echo "$agent did not return PONG. See $log." >&2
  return 1
}

demo_stop_processes() {
  local pid attempt running
  for pid in "$@"; do kill -TERM "$pid" 2>/dev/null || true; done
  for ((attempt=0; attempt<20; attempt++)); do
    running=0
    for pid in "$@"; do
      if kill -0 "$pid" 2>/dev/null; then running=1; fi
    done
    [ "$running" -eq 1 ] || break
    sleep 0.2
  done
  for pid in "$@"; do
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  done
}
