# Demo: form a SLIM group by discovering members in the Agent Directory

This walkthrough forms a SLIM group where the **moderator** doesn't start out
knowing who's in it — it discovers members by capability (skill) or by an
already-known DID via the [AGNTCY Agent Directory](https://github.com/agntcy/dir)
(DIR). It can also invite an agent whose record appears after the group starts
when the moderator already trusts that agent's DID.

## What this shows

- **Real, connectable AgentCards in DIR** — `agentbridge register --dir-publish`
  publishes a real A2A `AgentCard` (real skills, real SLIM endpoint) wrapped in
  DIR's `integration/a2a` OASF module, with the agent's `did:key` as the
  record's `authors` entry — not a disconnected placeholder record.
- **Discovery by skill** — `agentbridge list --published` and `shadictl slim
  create-group --members skill:<skill>` resolve real `{name, did,
  slim_endpoint}` triples from a Directory search, not raw CLI output.
- **Discovery by already-known DID** — `--members did:<did>` resolves an
  agent's current name/endpoint from Directory when the moderator already
  trusts a specific DID but not necessarily anything else about it.
- **The fully-manual technique, formalized** — `--members
  explicit:<name>=<did>[@<endpoint>]` names an agent directly, no Directory
  round-trip at all, as a peer to the two discovery techniques above.
- **Dynamic growth** — `/slim invite-from <spec>` re-resolves a member source
  *live*, inside an already-running group session, and invites whichever
  matches are already in the group's trust set.

## Prerequisites

```bash
# 1. Build the CLIs
cargo build -p agntcy-shadi-cli -p agntcy-agentbridge-cli

# 2. Generate mTLS material for the SLIM transport (one CA + client/server certs)
export DEMO=/tmp/shadi-dir-demo
bash tools/generate_slim_mtls_certs.sh "$DEMO/shadi-slim-mtls"

# 3. Install dirctl if you don't already have it
brew tap agntcy/dir https://github.com/agntcy/dir/ && brew install dirctl
```

### Start a local Agent Directory node

`dirctl daemon start` runs a complete local DIR node in one process — API
server, reconciler, SQLite database, and a local content store — with no
Docker, Postgres, or external OCI registry required:

```bash
dirctl daemon start
dirctl daemon status   # "Daemon is running"
```

!!! warning "macOS: port 5000 conflicts with AirPlay Receiver"
    The daemon's embedded content store defaults to `localhost:5000` for its
    OCI-compatible registry, which on macOS is claimed by AirPlay Receiver by
    default — pushes fail with a `403 Forbidden` that has nothing to do with
    SHADI or DIR permissions. Either turn off AirPlay Receiver (System
    Settings → General → AirDrop & Handoff), or point the daemon at a
    different port with a custom config:

    ```bash
    cp $(brew --prefix dirctl 2>/dev/null || echo .)/../share/dirctl/daemon.config.yaml \
      ~/.agntcy/dir/daemon.config.yaml 2>/dev/null || \
    curl -s https://raw.githubusercontent.com/agntcy/dir/main/cli/cmd/daemon/daemon.config.yaml \
      -o ~/.agntcy/dir/daemon.config.yaml
    sed -i '' 's/registry_address: "localhost:5555"/registry_address: "localhost:5556"/' ~/.agntcy/dir/daemon.config.yaml
    dirctl daemon start --config ~/.agntcy/dir/daemon.config.yaml
    ```

Stop it later with `dirctl daemon stop`.

## 1. Shared environment (every terminal)

```bash
source docs/content/demos/demo-env-dir.sh
```

The script clears `SLIM_MEMBER_DIDS` so the moderator starts with Directory
discovery. It also exports `SHADI_DIR_DEMO_ROSTER` (avatar, Copilot, Codex)
and `SHADI_DIR_DEMO_CLAUDE_DID` for participant setup. Export a participant's
`SLIM_MEMBER_DIDS` after sourcing the script in that terminal.

## 2. Start the SLIM node

Start the SLIM node in a dedicated terminal.

```bash
source docs/content/demos/demo-env-dir.sh
target/debug/shadictl slim start-node
```

```text
started SLIM node on 127.0.0.1:47660
```

Leave this running for the rest of the demo.

## 3. Register two agents, publishing real AgentCards to DIR

Each participant's `SLIM_MEMBER_DIDS` must include the moderator, its own DID,
and the other expected members so MLS can verify the group's credentials. The
script supplies the roster for the demo seed. If you use a custom seed, export
it after sourcing the script and use `/slim whoami` to derive the roster.

```bash
source docs/content/demos/demo-env-dir.sh
for agent in avatar copilot codex claude-code; do
  printf '%s ' "$agent"
  printf '/slim whoami\n/exit\n' | SHADI_AGENT_ID="$agent" target/debug/shadictl shell | grep '  did:'
done
```

**Terminal copilot** and **Terminal codex** — register a real listener and
publish its AgentCard to the local DIR node. `agentbridge register
--slim-endpoint` refuses to start unless it's running under a SHADI sandbox with
network blocked by default — wrapping it in `shadictl` is enough to constrain
whatever CLI tool the adapter spawns to run a task, with no extra code:

```bash
source docs/content/demos/demo-env-dir.sh
export SLIM_MEMBER_DIDS="$SHADI_DIR_DEMO_ROSTER"
SHADI_AGENT_ID=copilot target/debug/shadictl --net-block \
  --net-allow "$SLIM_ENDPOINT" --net-allow "$SHADI_DIR_SERVER" \
  --net-allow schema.oasf.outshift.com:443 \
  --read "$SHADI_TMP_DIR" --allow "$SHADI_TMP_DIR/agentbridge-local" -- \
  target/debug/agentbridge register --tool copilot \
  --command "$(pwd)" --slim-endpoint "$SLIM_ENDPOINT" \
  --skill ai_ml_engineering/agent_orchestration/multi_agent_coordination \
  --dir-publish --dir-server "$SHADI_DIR_SERVER"
```

```text
Registered Copilot adapter (agent id: copilot)
Starting SLIM A2A listener on 127.0.0.1:47660 as agntcy/shadi/copilot-a2a ...
Publishing AgentCard for 'copilot' to 127.0.0.1:8888...
Published. CID: baeareiccmurazht4fdrmlcl3optjab7qvybnejojjappzfgjhmgqx6dd5u
[agentbridge] ready — listening on agntcy/shadi/copilot-a2a
```

`--allow "$SHADI_TMP_DIR/agentbridge-local"` lets each listener write its
lease there for `agentbridge list --local`; the rest of `$SHADI_TMP_DIR` (the
mTLS material) stays read-only.

Repeat in **Terminal codex** with `--tool codex`. An agent advertises only the
skills it is given: `--skill` names an [OASF](https://github.com/agntcy/oasf)
1.1.0 class, checked against the OASF schema server before the listener starts
(hence `--net-allow schema.oasf.outshift.com:443`), and the record
`--dir-publish` pushes carries it. Here both get
`ai_ml_engineering/agent_orchestration/multi_agent_coordination`, which step 5
searches for.

## 4. Discover them with `agentbridge list --published`

**Any terminal:**

```bash
source docs/content/demos/demo-env-dir.sh
target/debug/agentbridge list --published --dir-server "$SHADI_DIR_SERVER"
```

```text
Searching Agent Directory (127.0.0.1:8888) for published A2A agents...

codex     did=did:key:z6MkjFJX8CHfgsZKWpS2FfQz38KyzHkf2mDo1vKJ9rMfSUvg  slim://127.0.0.1:47660
copilot   did=did:key:z6MkfGB4nkEoDvT6KgdPbobdXqnWh5K8jQSy3Ho5Ga6CdJFb  slim://127.0.0.1:47660
```

Both entries are real, resolved from Directory records `agentbridge list`
pulled and parsed — not raw `dirctl` stdout.

`--published` shows every A2A agent in the Directory (records with an
`integration/a2a` module); `--skill <class>` (repeatable) narrows it to agents
with any of those skills:

```bash
target/debug/agentbridge list --published --dir-server "$SHADI_DIR_SERVER" \
  --skill ai_ml_engineering/agent_orchestration/multi_agent_coordination
```

Without `--published`, `agentbridge list` lists *running* agents instead: this
host's listeners, and agents announced to runtime discovery (see
[Runtime Discovery Demo](dir-runtime-discovery.md)).

Listeners on this host (no DIR) are listed the same way after
`register --slim-endpoint`:

```bash
target/debug/agentbridge list --local
```

`register --tool cursor-agent` works the same as copilot/codex.

## 5. Moderator: create a group by discovering its members

Open a separate terminal to create the group as the moderator.

```bash
source docs/content/demos/demo-env-dir.sh
SHADI_AGENT_ID=avatar target/debug/shadictl slim create-group \
  --members "skill:ai_ml_engineering/agent_orchestration/multi_agent_coordination" \
  --dir-server "$SHADI_DIR_SERVER" \
  agntcy/shadi/dir-room
```

```text
Resolved 2 candidate member(s):
  codex     did=did:key:z6MkjFJX8CHfgsZKWpS2FfQz38KyzHkf2mDo1vKJ9rMfSUvg  slim://127.0.0.1:47660
  copilot   did=did:key:z6MkfGB4nkEoDvT6KgdPbobdXqnWh5K8jQSy3Ho5Ga6CdJFb  slim://127.0.0.1:47660

shadi> /slim create agntcy/shadi/dir-room
created channel agntcy/shadi/dir-room as moderator agntcy/shadi/avatar (did:key:z6MkwE1Y6L4KLgaQMACssnKN9LSEGTJpgdJxATgvRJAgkF76)
```

`create-group` combines the discovered DIDs with any DIDs already in
`SLIM_MEMBER_DIDS`, adds the moderator's own DID to the runtime verifier for
MLS, and opens the interactive shell — `/slim invite <name>`, `/slim status`,
`/slim whoami`, etc. all work here exactly as in [the other demo](did-agent-group.md).

## 6. Members join, moderator invites

Keep the registration listeners running and open a separate SHADI shell for
each participant. Start the Codex group shell with the roster from step 1.

```bash
source docs/content/demos/demo-env-dir.sh
export SLIM_MEMBER_DIDS="$SHADI_DIR_DEMO_ROSTER"
SHADI_AGENT_ID=codex target/debug/shadictl shell
```

Repeat with `SHADI_AGENT_ID=copilot`, then run the join command in each shell.

```text
/slim join agntcy/shadi/dir-room --timeout 120
```

Send the invites from the moderator shell while both participants are waiting.

```text
/slim invite agntcy/shadi/copilot
/slim invite agntcy/shadi/codex
```

Each invite waits up to 30 seconds for SLIM to report completion. Confirm
that each participant's shell reports `joined group session`.

## 7. Dynamic growth: discover and invite a new agent mid-session

Register Claude Code after the group exists to see how live discovery uses
the verifier's existing trust set.

**Terminal claude-code** (opened now, after step 5):

```bash
source docs/content/demos/demo-env-dir.sh
export SLIM_MEMBER_DIDS="$SHADI_DIR_DEMO_ROSTER,$SHADI_DIR_DEMO_CLAUDE_DID"
SHADI_AGENT_ID=claude-code target/debug/shadictl --net-block \
  --net-allow "$SLIM_ENDPOINT" --net-allow "$SHADI_DIR_SERVER" \
  --net-allow schema.oasf.outshift.com:443 \
  --read "$SHADI_TMP_DIR" --allow "$SHADI_TMP_DIR/agentbridge-local" -- \
  target/debug/agentbridge register --tool claude-code \
  --command "$(pwd)" --slim-endpoint "$SLIM_ENDPOINT" \
  --skill ai_ml_engineering/agent_orchestration/multi_agent_coordination \
  --dir-publish --dir-server "$SHADI_DIR_SERVER"
```

Look up the newly published DID from the moderator shell in step 5.

```text
/slim invite-from did:did:key:z6MkkYR1mqCHqEutWUM6bKoqPsPj2diDu8ykXk3cZMGxeQV9
```

The live lookup finds `claude-code`. Its DID is outside the verifier's trust
set from step 5, so the shell reports that it skipped the invite.

```text
skipping claude-code (did:key:z6MkkYR1mqCHqEutWUM6bKoqPsPj2diDu8ykXk3cZMGxeQV9): not in this group's trust set — recreate the group with a broader --members set to include it
```

To admit Claude Code mid-session, start a fresh run and preapprove its DID
when creating the group in step 5. The `explicit:` spec works before the
agent publishes its Directory record.

```bash
SHADI_AGENT_ID=avatar target/debug/shadictl slim create-group \
  --members "skill:ai_ml_engineering/agent_orchestration/multi_agent_coordination" \
  --members "explicit:claude-code=$SHADI_DIR_DEMO_CLAUDE_DID" \
  --dir-server "$SHADI_DIR_SERVER" \
  agntcy/shadi/dir-room
```

For this run, use `export SLIM_MEMBER_DIDS="$SHADI_DIR_DEMO_ROSTER,$SHADI_DIR_DEMO_CLAUDE_DID"`
when starting the Copilot and Codex group shells in step 6. After Claude Code
registers and publishes, start its group shell with the same roster.

```bash
source docs/content/demos/demo-env-dir.sh
export SLIM_MEMBER_DIDS="$SHADI_DIR_DEMO_ROSTER,$SHADI_DIR_DEMO_CLAUDE_DID"
SHADI_AGENT_ID=claude-code target/debug/shadictl shell
```

Run `/slim join agntcy/shadi/dir-room --timeout 120` in the Claude Code shell.
While it waits, run the live lookup from the moderator shell.

```text
/slim invite-from did:did:key:z6MkkYR1mqCHqEutWUM6bKoqPsPj2diDu8ykXk3cZMGxeQV9
```

The moderator can now invite Claude Code into the running session using the
DID it preapproved at group creation.

## 8. The other member-source techniques

`--members`/`invite-from` accept three interchangeable spec forms, freely
combinable in one `--members` list:

| Spec | Technique |
|---|---|
| `skill:<skill>` | Discover by capability — `dirctl search --skill` under the hood |
| `did:<did>` | Discover by an already-known DID — `dirctl search --author` |
| `explicit:<name>=<did>[@<endpoint>]` | Fully manual, no Directory round-trip |

```bash
target/debug/shadictl slim create-group \
  --members "skill:ai_ml_engineering/agent_orchestration/multi_agent_coordination" \
  --members "did:did:key:z6MkkYR1mqCHqEutWUM6bKoqPsPj2diDu8ykXk3cZMGxeQV9" \
  --members "explicit:trusted-bot=did:key:z6Mk...@10.0.0.5:47560" \
  --dir-server "$SHADI_DIR_SERVER" \
  agntcy/shadi/multi-source-room
```

## Notes and limitations

- SLIM fixes each app's verifier key set when the app starts. `/slim invite-from`
  checks each resolved DID against the moderator's established trust set before
  inviting it. Each invite waits up to 30 seconds for completion.
- **Real OASF skill names are required.** `dirctl push` validates records
  against a live OASF schema server — invented skill strings are rejected.
  Browse valid classes at
  [github.com/agntcy/oasf](https://github.com/agntcy/oasf/tree/main/schema/skills)
  if you adapt this demo to different capabilities.
- **`/slim join` blocks** (listening for the moderator's invite) until
  invited or its `--timeout` elapses — give it a generous window, same as the
  other demo.

## Next steps

- Read the design rationale in the plan this demo exercises, or see
  [AgentBridge](../agentbridge.md) for the full CLI coding-agent interconnect.
- See [Secure Agent Group Demo](did-agent-group.md) for DID identity and A2A
  messaging.
- Look up exact `shadictl`/`agentbridge` flags in the [CLI Reference](../cli.md).
