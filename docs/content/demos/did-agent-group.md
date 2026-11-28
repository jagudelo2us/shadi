# Demo: a DID-identified group of coding-agent CLIs

This walkthrough forms a SLIM group where a **moderator** (bound to a human identity)
creates a channel and invites four coding-agent CLIs — **claude-code**, **codex**,
**copilot**, **cursor-agent** — as members. Every participant authenticates with its
own `did:key`, and every DID is **derived from the same human key**, so the mesh can
tell which human an agent belongs to.

It uses only `shadictl` shell commands. You can run it two ways:

- **One command:** Run `bash docs/content/demos/run-demo.sh` for the moderator,
  Codex and Claude group, A2A roll call, and signed synthetic delegations.
  Use `DID_GROUP_ONLY=1` to run the local group and roll call. The script prints
  its log directory. Use `bash docs/content/demos/watch-demo.sh` in another
  terminal to follow the logs.
- **By hand:** drive the `shadictl` shell across a terminal per agent (steps 1–6
  below). Best for exploring; note `/slim join` blocks, so mind the choreography and
  use generous `--timeout` values.

## What this shows

- **Per-agent DID identity** — each CLI proves itself with a `did:key`/EdDSA JWT
  instead of a shared secret.
- **Human ↔ agent binding** — all five agents are HKDF-derived from one human root
  key (salt `shadi-agent-derive`), so they share one **human DID**.
- **Moderator role** — the channel creator/inviter is the human's `avatar`; members
  join and are admitted against a DID allow-list.
- **Role-visible UX** — `create`, `invite`, and `whoami` surface the DID, the human
  it belongs to, and the moderator/participant role.
- **A2A-native group messaging** — `/slim a2a-collaborate` broadcasts and receives
  through A2A's `Message` type (SLIM's group/multicast is used underneath A2A via
  the SLIMRPC `Collaborate` RPC, not instead of it), with `slim-src` attribution.
- **Real coding-agent CLIs in the loop** — `agentbridge` wraps the actual `claude`/
  `codex`/`copilot`/`cursor-agent` binaries as SLIM/A2A listeners under the same
  DID identity, so a delegated task really executes on that CLI, not a mock.
  Outbound A2A text is DID-signed; `list --local` shows the listeners on this host.

## Prerequisites

```bash
# 1. Build the CLI
cargo build -p agntcy-shadi-cli   # produces target/debug/shadictl

# 2. Generate mTLS material for the SLIM transport (one CA + client/server certs)
export DEMO=/tmp/shadi-did-demo
bash tools/generate_slim_mtls_certs.sh "$DEMO/shadi-slim-mtls"
```

## 1. Shared environment (every terminal)

The whole group shares one human root secret and one allow-list, provided in
[`demo-env.sh`](demo-env.sh). From the repo root, `source` it in **every** terminal
below:

```bash
source docs/content/demos/demo-env.sh
```

It sets `SHADI_SLIM_AUTH=did`, `SLIM_HUMAN_SEED`, `SLIM_HUMAN_DID`, `SHADI_TMP_DIR`,
`SLIM_ENDPOINT`, the shared transport cert (`SLIM_TLS_CERT`/`SLIM_TLS_KEY`), and the
`SLIM_MEMBER_DIDS` allow-list — the DID of every member (moderator + 4 agents).
Each agent's DID is derived from `SLIM_HUMAN_SEED` + its `SHADI_AGENT_ID`:

| `SHADI_AGENT_ID` | role | `did:key` |
|---|---|---|
| `avatar`       | moderator   | `z6Mkix7tAk25UD8f4Uy7tTxn1FAErhGZ7rfifBgrvdKgzM82` |
| `claude-code`  | participant | `z6MkhRuJgsaipjWB6No8RUGD4P7fnn8qGBZKK5C5zGJjPZa1` |
| `codex`        | participant | `z6MkmaFFysqqMsE1q5M6E7LDuoJMaSBv3PkNHz5SwwwnuGr6` |
| `copilot`      | participant | `z6MkmJUcT1F6BK21nQv1C2zo46gJJA9hsMGnbdpiN2LrMnwT` |
| `cursor-agent` | participant | `z6MktdzQzm171sAoRZc6cCUPDa8XWxaG8Bi6R3Y4ohP7qS5Q` |
| `goose`        | participant | `z6MkjiDFxXFe2sM4vXZH8fT3XYLmjNDeVobo4VgNayc7aEKD` |

## 2. Discover a member's DID (optional)

You don't have to precompute the table — any agent prints its own DID with `whoami`.
In a fresh terminal, `source demo-env.sh`, then:

```bash
SHADI_AGENT_ID=claude-code target/debug/shadictl shell
# in the shell:
/slim whoami
#   agent agntcy/shadi/claude-code
#     auth:  did
#     role:  none
#     did:   did:key:z6MkhRuJgsaipjWB6No8RUGD4P7fnn8qGBZKK5C5zGJjPZa1
#     human: did:key:z6MkhVTmZLk7g6zRXm8DF2u2Y5b2WCkC75n16xuoJDN1X4Bp
/exit
```

Collect each agent's `did:` line to build `SLIM_MEMBER_DIDS`.

## 3. Moderator: start the node and open the channel

**Terminal M** (`source demo-env.sh` first):

```bash
SHADI_AGENT_ID=avatar target/debug/shadictl shell
```

```text
/slim start node
started SLIM node on 127.0.0.1:47560

/slim create agntcy/shadi/dev-room
created channel agntcy/shadi/dev-room as moderator agntcy/shadi/avatar
  (did:key:z6Mkix7tAk25UD8f4Uy7tTxn1FAErhGZ7rfifBgrvdKgzM82) — human did:key:z6MkhVT…

/slim whoami
  agent agntcy/shadi/avatar
    auth:  did
    role:  moderator
    did:   did:key:z6Mkix7tAk25UD8f4Uy7tTxn1FAErhGZ7rfifBgrvdKgzM82
    human: did:key:z6MkhVTmZLk7g6zRXm8DF2u2Y5b2WCkC75n16xuoJDN1X4Bp
```

## 4. Each agent joins the channel

Open a terminal per agent (`source demo-env.sh` first). Each `join` blocks, listening
for the moderator's invite; give it a generous timeout so it stays up while you invite
everyone in step 5.

**Terminal claude-code:**

```bash
SHADI_AGENT_ID=claude-code target/debug/shadictl shell
```

```text
/slim join agntcy/shadi/dev-room --timeout 120
joined group session for channel agntcy/shadi/dev-room as agntcy/shadi/claude-code

/slim whoami
  agent agntcy/shadi/claude-code
    auth:  did
    role:  participant
    did:   did:key:z6MkhRuJgsaipjWB6No8RUGD4P7fnn8qGBZKK5C5zGJjPZa1
    human: did:key:z6MkhVTmZLk7g6zRXm8DF2u2Y5b2WCkC75n16xuoJDN1X4Bp
```

Repeat in three more terminals with `SHADI_AGENT_ID=codex`, `copilot`, and
`cursor-agent` (same `/slim join agntcy/shadi/dev-room --timeout 120`).

## 5. Moderator: invite the four agents

Back in **Terminal M**, invite each agent by name. Each `invite` completes as that
agent's `join` (step 4) responds and the MLS join finishes:

```text
/slim invite agntcy/shadi/claude-code
invited agntcy/shadi/claude-code to agntcy/shadi/dev-room (moderator did:key:z6Mkix7t…)
/slim invite agntcy/shadi/codex
invited agntcy/shadi/codex to agntcy/shadi/dev-room (moderator did:key:z6Mkix7t…)
/slim invite agntcy/shadi/copilot
invited agntcy/shadi/copilot to agntcy/shadi/dev-room (moderator did:key:z6Mkix7t…)
/slim invite agntcy/shadi/cursor-agent
invited agntcy/shadi/cursor-agent to agntcy/shadi/dev-room (moderator did:key:z6Mkix7t…)
```

Each agent terminal reports `joined group session …` — the group is now formed: one
human's moderator plus its four coding-agent CLIs, every member cryptographically
identified by a `did:key` admitted against the shared allow-list.

## 6. Roll call — every agent introduces itself

Messaging always goes through **A2A**, not raw SLIM bytes: `/slim a2a-collaborate`
drives the SLIMRPC `Collaborate` RPC — an A2A operation that broadcasts each
`Message` you send to every other member of a SLIM group channel, and streams back
everyone else's messages with `metadata["slim-src"]` identifying the sender. Every
member (moderator included) both sends its own intro and listens for everyone
else's, in one call — no `/slim create`/`invite`/`join` needed for this step, since
`Collaborate` forms its own group session (it's independent of the moderator/role
session from steps 3–5 above).

**Each terminal — moderator and all four agents — runs the same shape (e.g. claude-code):**

```text
/slim a2a-collaborate codex,copilot,cursor-agent,avatar --message Hi, I am claude-code — reporting in --timeout 15
broadcast "Hi, I am claude-code — reporting in" to 4 peer(s); received:
  Hi, I am codex — reporting in
  Hi, I am copilot — reporting in
  Hi, I am cursor-agent — reporting in
  Hi, I am avatar — reporting in
```

Give every terminal the peer-list of the *other* four members and start them all
within the timeout window — this is a genuine mesh: every member reaches every
other member directly, not just moderator → members.

## 7. Verify live Codex and Claude delegation

With authenticated `codex` and `claude` in `PATH`, run the one-command demo:

```bash
cargo build -p agntcy-shadi-cli -p agntcy-agentbridge-cli
bash docs/content/demos/run-demo.sh
```

The live listeners run in temporary workspaces with blocked network access and
provider-specific proxy destinations. Each listener must return `PONG` to a
signed A2A request. Registration alone does not establish that its provider is
reachable. Adjust the time limit with `SHADI_DEMO_DELEGATE_TIMEOUT` (seconds).
See the per-agent `*-agent.log` and `*-ping.log` for failed runs.

Use `SHADI_DEMO_CODEX_NET_ALLOW` or `SHADI_DEMO_CLAUDE_NET_ALLOW` to add exact
`host:port` entries for a locally configured provider. The launcher supports
SOCKS5 and HTTPS CONNECT through the same allowlist. On Linux, the Claude
listener needs `unshare` and unprivileged PID namespaces for its private
procfs. Use `SHADI_DEMO_CODEX_MODEL` to select an account-supported model
for this demo run.

## How admission works (under the hood)

- The moderator's `create`/`invite` control messages carry its DID-JWT; each
  participant verifies that JWT against `SLIM_MEMBER_DIDS` (the allow-list) before
  replying — a non-member DID is dropped, so only invited agents can be admitted.
- Because every DID is HKDF-derived from `SLIM_HUMAN_SEED`, the `human:` line is the
  same for all five, which is how the mesh attributes each agent to its human.
- Switching the whole group back to the legacy shared secret is just
  `unset SHADI_SLIM_AUTH` (then the shell uses `SLIM_SHARED_SECRET`); the same
  `create`/`invite`/`join` commands work, without the DID lines.

## Notes and limitations

- `/slim join` **blocks** (listening for the moderator's invite) — an agent terminal
  will appear to "hang" until invited, or the timeout elapses. That is expected.
- `/slim a2a-collaborate` also blocks for its `--timeout`, since it stays listening
  for other members' broadcasts for that whole window after sending its own intro.
- Verified live with the full 5-member group (moderator + 4 coding-agent CLIs):
  every member reliably receives all four peers' intros, in either order, across
  repeated runs.
- Server-side listener attribution is a known gap in the current SLIMRPC
  `Collaborate` implementation: a member's *own* broadcast gets proper `slim-src`
  attribution on its reply-observer stream, but messages surfaced purely through the
  passive listener path have no per-message sender tag yet (the message text itself
  states the sender, which is enough for this demo).
- `agentbridge register --tool claude-code|codex|copilot|cursor-agent` needs that
  CLI actually installed (and authenticated) on PATH. A `delegate` failure
  usually means the target CLI itself errored (auth, unsupported model, etc.),
  not the SLIM/A2A wiring — the response text includes the real error from that
  CLI so it's easy to tell apart.

## Next steps

- Continue with a multi-turn coding loop (two lines of Rust per agent, round-robin until tests pass) in the [Round-robin Rust Demo](collab-rust.md).
- Read the concept-level model behind this demo in [SLIM and A2A](../slim_a2a.md).
- See [AgentBridge](../agentbridge.md) for the full CLI coding-agent interconnect this demo exercises.
- Look up exact `shadictl`/`agentbridge` flags in the [CLI Reference](../cli.md).
