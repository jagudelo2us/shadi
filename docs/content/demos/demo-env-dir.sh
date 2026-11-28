# Shared environment for the Agent Directory discovery demo
# (docs/content/demos/dir-group-discovery.md). Source this in EVERY terminal:
#   source docs/content/demos/demo-env-dir.sh
#
# The moderator's `create-group` command builds its verifier from discovery,
# any explicitly trusted DIDs, and its own DID. Participant terminals export
# SLIM_MEMBER_DIDS with the full MLS roster after sourcing this file.

export SHADI_SLIM_AUTH=did                         # select DID-JWT admission
export SLIM_HUMAN_SEED="shadi-dir-demo-human-root-secret"

export SHADI_TMP_DIR="${SHADI_TMP_DIR:-/tmp/shadi-dir-demo}"
mkdir -p "$SHADI_TMP_DIR"
# Resolve to the real path (macOS /tmp is a symlink to /private/tmp) so it
# matches exactly what shadictl's sandbox --read/--write policy resolves to —
# Seatbelt's subpath rules don't match a path accessed through the /tmp
# symlink if the rule was generated for the canonicalized /private/tmp form.
export SHADI_TMP_DIR="$(cd "$SHADI_TMP_DIR" && pwd -P)"
# Listeners record themselves here for `agentbridge list --local`. Agent
# terminals grant only this directory to the sandbox (--allow), so create it
# up front: inside the sandbox its parent is read-only.
mkdir -p "$SHADI_TMP_DIR/agentbridge-local"
export SLIM_ENDPOINT="${SLIM_ENDPOINT:-127.0.0.1:47660}"

# One transport cert is fine for the demo — identity is the DID, not the TLS CN.
export SLIM_TLS_CERT="$SHADI_TMP_DIR/shadi-slim-mtls/client-avatar.crt"
export SLIM_TLS_KEY="$SHADI_TMP_DIR/shadi-slim-mtls/client-avatar.key"

# The local `dirctl daemon` instance every dirctl/agentbridge/shadictl call
# in this demo talks to (see the Prerequisites section for how to start it).
export SHADI_DIR_SERVER=127.0.0.1:8888

# Initial participant verifier roster (avatar, copilot, codex) and the optional
# Claude Code DID. Re-derive these with `/slim whoami` if you change the seed.
export SHADI_DIR_DEMO_ROSTER="\
did:key:z6MkwE1Y6L4KLgaQMACssnKN9LSEGTJpgdJxATgvRJAgkF76,\
did:key:z6MkfGB4nkEoDvT6KgdPbobdXqnWh5K8jQSy3Ho5Ga6CdJFb,\
did:key:z6MkjFJX8CHfgsZKWpS2FfQz38KyzHkf2mDo1vKJ9rMfSUvg"
export SHADI_DIR_DEMO_CLAUDE_DID="did:key:z6MkkYR1mqCHqEutWUM6bKoqPsPj2diDu8ykXk3cZMGxeQV9"

unset SLIM_MEMBER_DIDS
