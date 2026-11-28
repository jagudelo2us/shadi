#!/usr/bin/env bash
# Run the DID group roll call and signed delegations with Codex and Claude.
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 1

BIN="${CARGO_TARGET_DIR:-target}/debug/shadictl"
[ -x "$BIN" ] || cargo build -p agntcy-shadi-cli || exit 1
AB="${CARGO_TARGET_DIR:-target}/debug/agentbridge"
if [ "${DID_GROUP_ONLY:-0}" != 1 ]; then
  [ -x "$AB" ] || cargo build -p agntcy-agentbridge-cli || exit 1
fi

AGENTS=(codex claude-code)
ALL_AGENTS=(avatar "${AGENTS[@]}")
source docs/content/demos/live-demo-common.sh
if [ "${DID_GROUP_ONLY:-0}" != 1 ]; then
  demo_preflight "${AGENTS[@]}" || exit 1
fi

SHADI_TMP_DIR_RAW="$(mktemp -d /tmp/shadi-did-demo.XXXXXX)" || exit 1
SHADI_TMP_DIR="$(cd "$SHADI_TMP_DIR_RAW" && pwd -P)" || exit 1
export SHADI_TMP_DIR SLIM_ENDPOINT="${SLIM_ENDPOINT:-127.0.0.1:47590}"
source docs/content/demos/demo-env.sh
bash tools/generate_slim_mtls_certs.sh "$SHADI_TMP_DIR/shadi-slim-mtls" >/dev/null 2>&1 || {
  echo "mTLS generation failed." >&2
  exit 1
}

CH="agntcy/shadi/dev-room"
LOG="$SHADI_TMP_DIR/logs"
WS="$SHADI_TMP_DIR/workspace"
mkdir -p "$LOG" "$WS" || exit 1
PIDS=()
cleanup() {
  demo_stop_processes "${PIDS[@]}"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "logs: $LOG"
"$BIN" slim start-node >"$LOG/node.log" 2>&1 &
PIDS+=("$!")
sleep 2
kill -0 "${PIDS[0]}" 2>/dev/null || { cat "$LOG/node.log" >&2; exit 1; }

echo "Part 1: creating the DID group and inviting Codex and Claude."
SHELL_PIDS=()
for agent in "${AGENTS[@]}"; do
  {
    printf '/slim join %s --timeout 60\n/slim whoami\n' "$CH"
    # An existing MLS participant must stay connected through the next invite.
    for ((attempt=0; attempt<60; attempt++)); do
      if [ -f "$LOG/avatar.log" ] &&
         grep -q 'invited agntcy/shadi/codex ' "$LOG/avatar.log" &&
         grep -q 'invited agntcy/shadi/claude-code ' "$LOG/avatar.log"; then
        break
      fi
      sleep 1
    done
    printf '/exit\n'
  } |
    SHADI_AGENT_ID="$agent" "$BIN" shell >"$LOG/$agent.log" 2>&1 &
  SHELL_PIDS+=("$!")
done
{
  printf '/slim create %s\n' "$CH"
  sleep 4
  for agent in "${AGENTS[@]}"; do printf '/slim invite agntcy/shadi/%s\n' "$agent"; done
  printf '/exit\n'
} | SHADI_AGENT_ID=avatar "$BIN" shell >"$LOG/avatar.log" 2>&1 &
SHELL_PIDS+=("$!")
PIDS+=("${SHELL_PIDS[@]}")
for pid in "${SHELL_PIDS[@]}"; do wait "$pid" || exit 1; done
for agent in "${AGENTS[@]}"; do
  if ! grep -q 'joined group session' "$LOG/$agent.log" ||
     ! grep -q "invited agntcy/shadi/$agent " "$LOG/avatar.log"; then
    echo "Missing invite or join for $agent. See $LOG." >&2
    exit 1
  fi
done

echo "Part 2: exchanging A2A roll calls."
PIDS=("${PIDS[0]}")
ROLL_CALL_PIDS=()
for agent in "${ALL_AGENTS[@]}"; do
  peers=()
  for peer in "${ALL_AGENTS[@]}"; do
    [ "$peer" = "$agent" ] || peers+=("$peer")
  done
  others="$(IFS=,; echo "${peers[*]}")"
  SHADI_AGENT_ID="$agent" "$BIN" slim a2a-collaborate --agent-id "$agent" \
    --peer-agent-ids "$others" --message "Roll call from $agent" --timeout-seconds 15 \
    >"$LOG/$agent-collaborate.log" 2>&1 &
  ROLL_CALL_PIDS+=("$!")
done
PIDS+=("${ROLL_CALL_PIDS[@]}")
for pid in "${ROLL_CALL_PIDS[@]}"; do wait "$pid" || exit 1; done
for agent in "${ALL_AGENTS[@]}"; do
  for peer in "${ALL_AGENTS[@]}"; do
    [ "$peer" = "$agent" ] && continue
    grep -q "^  .*Roll call from $peer" "$LOG/$agent-collaborate.log" || {
      echo "$agent did not receive $peer's roll call. See $LOG." >&2
      exit 1
    }
  done
done

if [ "${DID_GROUP_ONLY:-0}" = 1 ]; then
  echo "PASS: DID group and roll call."
  exit 0
fi

echo "Part 3: running signed synthetic delegations."
PIDS=("${PIDS[0]}")
for agent in "${AGENTS[@]}"; do
  demo_listener_flags "$agent" || exit 1
  DEMO_REGISTER_ARGS=(--slim-endpoint "$SLIM_ENDPOINT")
  demo_register "$agent" "$WS" --net-allow "$SLIM_ENDPOINT" \
    >"$LOG/$agent-agent.log" 2>&1 &
  PIDS+=("$!")
done
demo_wait_for_listeners 'slim://' "${AGENTS[@]}" || exit 1
status=0
for agent in "${AGENTS[@]}"; do demo_ping "$agent" || status=1; done
[ "$status" -eq 0 ] || exit "$status"
echo "PASS: DID group, roll call, and signed Codex and Claude delegations."
