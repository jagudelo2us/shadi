# Demo: round-robin Rust, two lines per turn

**Codex** and **Claude Code** write a small Rust library. The moderator (`avatar`) owns
the file and starts the first hop. Each turn an agent may output **at most two
lines of code**; a third line is discarded by the orchestrator, even if the
model dumps a whole file. The same reply names the **next peer** (`NEXT
<id>` or `DONE`). That finishing agent is the A2A *client* for the handoff —
`avatar` does not pick the order.

The default problem is a Vec-backed LRU cache with many stubs. `get` and
`put` cannot finish in one two-line hop, so a live run typically needs
multiple turns. The default cap is `MAX_CYCLES × N`, or 16 hops for
two agents. Optional `fifo` is a shorter queue if you only want to
smoke-test the token path.

| Problem | Goal | Starting stub |
|---|---|---|
| `lru` (default) | `Lru<K, V>` — `items[0]` is LRU, last is MRU; scan the `Vec` only | `None` / `0` / `false` / empty `put` |
| `fifo` | `Fifo<T>` with `push` / `pop` / `len` / `is_empty` | no-op methods |

## One command

From the repo root:

```bash
bash docs/content/demos/run-collab-demo.sh
```

In a second terminal:

```bash
bash docs/content/demos/watch-collab-demo.sh
```

Select a problem and transport:

```bash
PROBLEM=lru bash docs/content/demos/run-collab-demo.sh
PROBLEM=fifo MAX_CYCLES=6 bash docs/content/demos/run-collab-demo.sh
PROBLEM=both MAX_CYCLES=10 bash docs/content/demos/run-collab-demo.sh
TRANSPORT=grpc PROBLEM=fifo bash docs/content/demos/run-collab-demo.sh
```

Live listeners require the SHADI provider proxy. Add exact destinations with
`SHADI_DEMO_CODEX_NET_ALLOW` or `SHADI_DEMO_CLAUDE_NET_ALLOW`.
Both listeners must return a bounded `PONG` before the coding turns begin.
Use `COLLAB_AGENTS` to select other installed profiles, such as
`goose,claude-code`. Set `COLLAB_NET_ALLOW` to a comma-separated list of
additional provider `host:port` destinations for the selected live profiles.
The WSL live validation covered Codex and Claude Code.

The script starts a SLIM node (unless `TRANSPORT=grpc`), registers the adapters under
`shadictl --net-block` (DID-signed A2A, `list --local` leases), then
token-passes: `avatar` `delegate`s the coding prompt → the finishing
listener A2A-dispatches `NEXT` to the chosen peer → apply-capped-edit →
`cargo test` → `avatar` follows that choice for the next coding hop.

`TRANSPORT=grpc` (or `jsonrpc` / `http+json`) skips the SLIM node and uses
`register --a2a-listen --a2a-binding` plus DID→locator lookup for the same
fifo/lru finishing condition. A no-CLI loopback run that reproduces that
fifo `cargo test` outcome is [A2A unicast](a2a-grpc.md)
([sample run](a2a-grpc-sample.md)).

## Against a remote SLIM node

If `SLIM_ENDPOINT` names a host other than loopback, the script starts no
local node and generates no certificates. If the node checks a bearer token
on the connection, give the token file. For example, `slimctl login` writes
`~/.slimctl/token`:

```bash
SLIM_ENDPOINT=node.example.com:443 SLIM_AUTH_TOKEN_FILE=~/.slimctl/token \
  COLLAB_AGENTS=goose,claude-code PROBLEM=fifo MAX_CYCLES=6 \
  bash docs/content/demos/run-collab-demo.sh
```

With a token, no client certificate is sent, and the node's certificate is
checked against the system roots. To use a CA file instead, set
`SLIM_TLS_CA`; to also send a certificate, set `SLIM_TLS_CERT` and
`SLIM_TLS_KEY`. Run the cheap `fifo` smoke test above first, then drop
`COLLAB_AGENTS` and `PROBLEM` for the full five-agent LRU run. Each new
connection presents the token, so log in again before a run that could
outlast it. An expired token shows up as a `link negotiation error` right
after connecting.

The agent names (`agntcy/shadi/<tool>-a2a`) and the DID seed in
`demo-env.sh` are fixed and public. On a node shared with others, run one
demo at a time, and expect that anyone else who can connect can also reach
your listeners.

## What this shows

- **Token-passing collaboration** — the same listeners as the
  [DID agent-group demo](did-agent-group.md). `avatar`
  starts hop 1; each agent chooses who codes next. A missing or invalid
  `NEXT` falls back to the next name in the list. `MAX_CYCLES` (default 8)
  caps hops at `MAX_CYCLES × N` (N is the agent count).
  Live and scripted runs can select profile names with `COLLAB_AGENTS`.
- **Agents are A2A servers and clients** — the coding prompt is an A2A
  `SendMessage` from `avatar` to `agntcy/shadi/<tool>-a2a`. After the CLI
  replies with `NEXT <peer>`, that same `register` process sends the
  **turn** (last `REPLACE`/`NEXT`, goal, `src/lib.rs`, last `cargo test`)
  as `HANDOFF from …` (`…/<tool>-a2a-client` → `…/<peer>-a2a`). The
  receiver stores that packet and does not run the coding CLI on it.
  `avatar` does not run `handoff`. The client name is distinct so the
  listener does not `SendMessage` to itself.
- **Hard two-line cap** — `collab-apply.py` accepts `REPLACE` / `INSERT` /
  `APPEND` plus at most two Rust lines. `NEXT` / `DONE` are routing and are
  not written into the crate.
- **Host still owns the file** — apply and `cargo test` stay in the
  orchestrator. The prompt forbids replacing signatures or tests. The LRU
  crate asserts the impl does not use `HashMap`, `BTreeMap`, `HashSet`,
  `BTreeSet`, `VecDeque`, or `LinkedList`.
- **DID and sandbox** — listeners use the same signed admission as the
  DID demo. Each live listener gets its own provider destinations, demo
  workspace, and CLI state path. Network or tool errors leave the source intact.

## Turn protocol

The prompt forbids markdown and explanation. A legal reply is:

```text
REPLACE 22
        self.cap
NEXT copilot
```

or

```text
INSERT 48
        self.items.push((key, value));
NEXT cursor-agent
```

or

```text
APPEND
    pub fn is_empty(&self) -> bool { self.items.is_empty() }
DONE
```

`REPLACE n` swaps the single line `n` for one or two lines (it does not
eat the neighbor). `INSERT n` splices before that line. `APPEND` adds at
the end. In every case the apply step keeps **two code lines max**.
`NEXT` / `DONE` are stripped before the file is written.

## Prerequisites

Build `shadictl` and `agentbridge`, and authenticate `claude` and `codex`
on `PATH`. A failed `delegate` is logged and its turn is skipped. A solve
requires a successful `cargo test` exit status.

## After a run

The summary prints each turn's apply note and `diff`, the final `src/lib.rs`,
and the last `cargo test`. Logs live under `/tmp/shadi-collab-demo.*/logs`
(`lru-turns.log`, `fifo-turns.log`, per-turn `.prompt` / `.reply` / `.apply`).

A live 17-hop `PROBLEM=lru` transcript (and a shorter fifo run) is in
[Sample run: round-robin Rust](collab-rust-sample.md). Hop counts and
peer choices vary on every live run.

## Next steps

- The identity and roll-call that precede this loop:
  [Secure Agent Group Demo](did-agent-group.md).
- Autonomous propose/vote (no two-line cap): `agentbridge coordinate`.
- Flags: [CLI Reference](../cli.md), [AgentBridge](../agentbridge.md).
- Call the same CLI from inside a harness (no new Rust): the
  [agentbridge skill](https://github.com/agntcy/shadi/tree/main/skills/agentbridge)
  (`list --local` / `delegate` / `handoff`). See
  [Use from a harness](../agentbridge.md#use-from-a-harness).
