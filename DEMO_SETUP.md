# SHADI Demo Setup and Validation

Use this guide to prepare and run the demos on WSL2 Linux.

## Environment

Run the commands from the root of your SHADI checkout. The project pins its
Rust toolchain in [rust-toolchain.toml](rust-toolchain.toml).

```bash
cd "$(git rev-parse --show-toplevel)"
source "$HOME/.cargo/env"
# Optional for Python tooling, after creating the environment below.
source .venv/bin/activate
```

## Installation

Rust and the pinned project toolchain:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
rustup toolchain install stable
rustup default stable
```

Python virtual environment:

```bash
python3.12 -m venv .venv
source .venv/bin/activate
python --version
pip --version
```

Python workflow tool and repository task runner:

```bash
curl -LsSf https://astral.sh/uv/install.sh | sh
source "$HOME/.local/bin/env"
cargo install just --locked
```

Check Docker if you use it for supporting services:

```bash
docker --version
docker compose version
```

Linux native build prerequisites:

```bash
sudo apt-get update
sudo apt-get install -y build-essential cmake pkg-config
```

If the build reports that bindgen cannot find `libclang`, install:

```bash
sudo apt-get update
sudo apt-get install -y clang libclang-dev
```

`cmake` and `libclang-dev` are needed by the native build of `aws-lc-sys`.

## Baseline validation

```bash
cargo build
just test
just lint
just docs-lint
```

## Run the demos

Run these commands from the repository root. Repeat the [environment setup](#environment)
in each new WSL terminal.

### SHADI feature bot

Run the full feature check or skip SLIM and A2A:

```bash
cargo run -p shadi_demo_bot -- feature-bot
cargo run -p shadi_demo_bot -- feature-bot --no-slim
```

For a manual two-terminal echo or streaming run, see the
[feature bot README](examples/shadi_demo_bot/README.md#run-the-a2a-example-manually).

### AgentBridge mock scenarios

Run all three scenarios or select one:

```bash
cargo build -p agentbridge_demo
cargo run -p agentbridge_demo
cargo run -p agentbridge_demo -- --scenario handoff
cargo run -p agentbridge_demo -- --scenario coordination
cargo run -p agentbridge_demo -- --scenario bridge
```

### Scripted A2A unicast

Use the default gRPC binding or one of the alternate bindings with the
separate loopback ports validated on WSL:

```bash
bash docs/content/demos/run-a2a-grpc-demo.sh
TRANSPORT=jsonrpc COPILOT_LISTEN=127.0.0.1:51151 \
  CODEX_LISTEN=127.0.0.1:51152 COPILOT_LISTEN_2=127.0.0.1:51161 \
  bash docs/content/demos/run-a2a-grpc-demo.sh
TRANSPORT=http+json COPILOT_LISTEN=127.0.0.1:52151 \
  CODEX_LISTEN=127.0.0.1:52152 COPILOT_LISTEN_2=127.0.0.1:52161 \
  bash docs/content/demos/run-a2a-grpc-demo.sh
```

### Policy-watch shell

In terminal 1, build and launch the sandboxed demo agent:

```bash
cargo build -p agntcy-shadi-cli
target/debug/shadictl \
  --policy examples/shell_demo/policy.json \
  --watch-policy \
  -- bash examples/shell_demo/demo_agent.sh
```

In terminal 2, open the SHADI shell:

```bash
target/debug/shadictl shell
```

Inside the SHADI shell, replace `<socket-path>` with the control socket
printed in terminal 1:

```text
/sessions
/attach <socket-path>
/status
/policy query
```

The [policy-watch walkthrough](examples/shell_demo/README.md) starts a
loopback HTTP fixture and supplies a disposable file for the agent to read.
Use its terminal setup for the complete validation.

### DID agent group

The one-command demo generates its own mTLS certificates. Its two live
adapters are authenticated Codex and Claude Code. Use the default account
model or export `SHADI_DEMO_CODEX_MODEL` to select a supported model for
this run.

```bash
bash docs/content/demos/run-demo.sh
DID_GROUP_ONLY=1 bash docs/content/demos/run-demo.sh
```

For the [manual walkthrough](docs/content/demos/did-agent-group.md), prepare
the certificates and source the environment in each participating terminal:

```bash
export SHADI_TMP_DIR="$(mktemp -d)"
bash tools/generate_slim_mtls_certs.sh "$SHADI_TMP_DIR/shadi-slim-mtls"
source docs/content/demos/demo-env.sh
```

### Round-robin Rust

For a live FIFO run, use authenticated Codex and Claude Code. Both
listeners must pass a signed synthetic `PONG` before editing starts.

```bash
cargo build -p agntcy-shadi-cli -p agntcy-agentbridge-cli
PROBLEM=fifo bash docs/content/demos/run-collab-demo.sh
```

For a local run without provider calls, generate the two profile overrides
from the repository root:

```bash
demo_profiles="$(mktemp -d)"
python3 - "$demo_profiles" <<'PY'
import json
from pathlib import Path
import sys

profiles = Path(sys.argv[1])
script = Path.cwd() / "docs/content/demos/a2a-grpc-stdio.py"
for agent in ("codex", "claude-code"):
    profile = {
        "id": agent,
        "bin": sys.executable,
        "pin_tmpdir": False,
        "current_dir_workdir": True,
        "stdin_null": True,
        "execute": {"args": [str(script), "--prompt", "{prompt}"]},
        "result": {"kind": "stdout"},
    }
    (profiles / f"{agent}.json").write_text(json.dumps(profile), encoding="utf-8")
PY
```

```bash
AGENTBRIDGE_PROFILES_DIR="$demo_profiles" PROBLEM=fifo MAX_CYCLES=3 \
  bash docs/content/demos/run-collab-demo.sh
AGENTBRIDGE_PROFILES_DIR="$demo_profiles" bash docs/content/demos/run-demo.sh
```

### Agent Directory

Build the CLIs and prepare the SLIM certificates:

```bash
cargo build -p agntcy-shadi-cli -p agntcy-agentbridge-cli
export SHADI_TMP_DIR="$(mktemp -d)"
bash tools/generate_slim_mtls_certs.sh "$SHADI_TMP_DIR/shadi-slim-mtls"
```

On x86-64 WSL, download the validated Linux release if `dirctl` is missing.
Start the daemon in one terminal. Set the same `SHADI_TMP_DIR` value in
every terminal that participates in this run.

```bash
export SHADI_DIRCTL_BINARY="$SHADI_TMP_DIR/dirctl"
curl -fL https://github.com/agntcy/dir/releases/download/v1.9.2/dirctl-linux-amd64 \
  -o "$SHADI_DIRCTL_BINARY"
chmod u+x "$SHADI_DIRCTL_BINARY"
"$SHADI_DIRCTL_BINARY" daemon start --data-dir "$SHADI_TMP_DIR/directory"
```

For scripted agent registrations, use profiles with IDs that match the
chosen Directory participants. Set `SHADI_DIRCTL_BINARY` in each terminal
when using the downloaded binary. Set `TMPDIR` to
`$SHADI_TMP_DIR`, grant `--write "$SHADI_TMP_DIR"`, and grant `--read` for
the CLI and the profile directory in the sandbox. Without the writable
temporary directory, AgentCard publication failed with `Permission denied`.
Set `SHADI_AGENT_ID=avatar` for `slim create-group` to use the moderator DID
listed in the walkthrough.

Source `docs/content/demos/demo-env-dir.sh` in each participating terminal.
Follow the [Directory walkthrough](docs/content/demos/dir-group-discovery.md)
to start SLIM, register the two adapters, and create the group as moderator.
Both join shells need the full DID roster exported by the moderator.

### Codex and Copilot sandbox presets

The [CLI preset README](examples/cli_presets_demo/README.md) gives the
launch commands for Codex and Copilot and the second-terminal attach steps.
Use an installed, authenticated CLI and existing local paths for the
documented `--read` and `--allow` flags.

## External requirements

The basic Rust, feature-bot, scripted A2A, and local AgentBridge demos do not
require paid coding-agent CLIs. The live DID group and round-robin demos need
authenticated `claude` and `codex` CLIs and GNU `timeout`. On Linux the Claude
listener uses `unshare` to mount a private procfs. Set
`SHADI_DEMO_CODEX_NET_ALLOW` or `SHADI_DEMO_CLAUDE_NET_ALLOW` for additional
exact provider `host:port` entries required by your login mode.

The Agent Directory demo additionally needs `dirctl`. Docker is available for
supporting services, but the documented local `dirctl daemon start` does not
require Docker.

## Validation record

The following checks passed on WSL2. Each demo prints its log directory at
startup.

- [x] Workspace build
- [x] Workspace tests
- [x] Feature bot (8 passed, 0 failed)
- [x] Feature bot without SLIM (6 passed, 2 skipped, 0 failed)
- [x] AgentBridge demo scenarios: handoff, coordination, bridge
- [x] Scripted A2A gRPC (PONG, DID rejection, URL move, FIFO solved)
- [x] Scripted A2A JSON-RPC (alternate loopback ports)
- [x] Scripted A2A HTTP+JSON (alternate loopback ports)
- [x] Basic policy inspection, sandboxed command, and interactive shell startup
- [x] Policy-watch control socket and loopback HTTP: proxy rejection (`rc=97`)
  changed to HTTP 200 (`rc=0`) after a live patch with the same child PID.
- [x] Policy-watch filesystem restart: a disposable file was denied before
  `/policy patch --force --add-read <file>`. The child restarted with a new
  PID and read the file successfully.
- [x] Policy-watch command list changed through the control socket. A fresh
  direct launch rejected `rm` with exit 2.
- [x] DID group demo: SLIM node, channel, invites, and four-agent roll call passed
- [x] Scripted DID group: both joins, roll call, and signed `PONG` from
  scripted Codex and Claude.
- [x] Scripted round-robin over SLIM: two peers, three stored handoffs, four
  applied edits, both FIFO tests passed.
- [x] Agent Directory: a local v1.9.2 daemon resolved scripted Codex by skill
  and Claude by DID. Both joined through MLS, an untrusted DID was skipped,
  and an offline invite returned after 30 seconds. The temporary daemon
  disabled external schema validation for this local smoke test.
- [x] Claude startup under SHADI on WSL: the descendant aborted without the
  private procfs and returned its version with the isolated procfs.
- [x] Live DID group: both joins, roll call, and successful signed
  `PONG` requests through the scoped proxy.
- [x] Live FIFO round-robin: both providers returned `PONG`, both edited the
  scaffold, three handoffs were received, and both tests passed after four
  turns.
- [x] Scoped proxy: host and port matching, refusal to launch without
  TCP enforcement, and loopback CONNECT and SOCKS5 tests.

The A2A, collaboration, and DID-group scripts now omit nonexistent macOS
paths on Linux/WSL (`/opt/homebrew`, `/Library`, and the macOS keychain).
