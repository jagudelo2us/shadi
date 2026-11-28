# SHADI Interactive Shell Demo

This walkthrough demonstrates how to use `shadictl shell` to inspect and
manage a sandboxed agent process in real time.

## Prerequisites

Run the commands from the SHADI checkout on Linux with Landlock TCP support
or on macOS. Install Bash, curl, and Python 3, then build `shadictl`.

```bash
cargo build -p agntcy-shadi-cli
```

The Rust shell ticker is also available as a separate example.

```bash
cargo run -p shadi_demo_bot -- shell-ticker
```

## Step 1 — Start the HTTP fixture and launch the agent

In the **first terminal**, serve an empty file over loopback. The fixture
returns HTTP 200 without relying on an external service or DNS.

```bash
fixture_dir=$(mktemp -d /tmp/shadi-policy-watch-http.XXXXXX)
: > "$fixture_dir/health.txt"
python3 -m http.server 18765 --bind 127.0.0.1 --directory "$fixture_dir"
```

In the **second terminal**, create a disposable file outside the checkout and
the sandbox's default read paths. Confirm the host can read it before launch.

```bash
read_dir=$(mktemp -d /tmp/shadi-policy-watch-read.XXXXXX)
read_dir=$(cd "$read_dir" && pwd -P)
read_file="$read_dir/marker.txt"
printf '%s\n' 'policy-watch read fixture' > "$read_file"
cat "$read_file"
```

Check that the fixture returns `200`. If port 18765 is in use, start the
fixture on another free port and use it in both URLs below.

```bash
curl --disable --silent --show-error --noproxy '*' \
    --write-out '%{http_code}\n' http://127.0.0.1:18765/health.txt
```

Check command blocking with a direct launch. The `rm` invocation has no file
operands, and `shadictl` rejects it with `blocked command: rm` and exit status 2.

```bash
target/debug/shadictl --policy examples/shell_demo/policy.json -- rm
printf 'exit status: %s\n' "$?"
```

Launch the demo agent with the same policy and the two fixtures.

```bash
DEMO_PROBE_FILE="$read_file" DEMO_NETWORK_URL=http://127.0.0.1:18765/health.txt \
    target/debug/shadictl \
        --policy examples/shell_demo/policy.json \
        --watch-policy \
        -- bash examples/shell_demo/demo_agent.sh
```

The first tick should show both denials. The exact error text depends on the
platform and curl version.

```
control socket: /tmp/shadi-ctl-12345.sock
[demo-agent] starting — press Ctrl-C to stop
[demo-agent] pid=12346
[demo-agent] http probe=http://127.0.0.1:18765/health.txt
[demo-agent] probe file=/tmp/shadi-policy-watch-read.ABCDEF/marker.txt
[demo-agent] tick    1  14:30:00
[demo-agent] http probe           result: rc=97  curl: (97) ... (2) | http_code=000
[demo-agent] file probe           result: rc=1   head: ... Permission denied
```

Curl typically reports `rc=97` when the SOCKS5 proxy denies the destination
with reply code `0x02`. `http_code=000` means curl received no HTTP response.
Confirm that the file probe reports a permission error before applying the
read patch. Leave the fixture and agent running and note the control socket
path printed by `shadictl`.

## Step 2 — Open the interactive shell

In a **third terminal**, open the SHADI shell.

```bash
target/debug/shadictl shell
```

You'll see the SHADI banner and prompt:

```
+------------------------------------------------------------------------+
| [DEFENSE] SHADI                                                        |
|                                                                        |
| Sandbox Hardening for AI Developer Infrastructure  v0.1.0              |
| type '/help' for commands, '/exit' to quit, '<cmd> --help' for details |
+------------------------------------------------------------------------+

shadi>
```

## Step 3 — Discover and attach to the running session

```
shadi> /sessions
found 1 session(s):
  /tmp/shadi-ctl-12345.sock (reachable)

shadi> /attach /tmp/shadi-ctl-12345.sock
attached to /tmp/shadi-ctl-12345.sock

shadi(shadi-ctl-12345)>
```

The prompt changes to show you're connected.

## Step 4 — Inspect the sandbox policy

```
shadi(shadi-ctl-12345)> /status
session: attached
socket:  /tmp/shadi-ctl-12345.sock
policy:  connected (query ok)

shadi(shadi-ctl-12345)> /policy query
{
  "allow_command": [],
  "allow_read": ["/path/to/project", "/usr/local", "/usr/bin", ...],
  "block_command": ["rm", "sudo", "wget", ...],
  "net_blocked": true,
  ...
}
```

## Step 5 — Patch the policy at runtime

### Patch network policy without restarting the process

The HTTP probe uses SHADI's SOCKS5 proxy even if `NO_PROXY` includes
loopback. Allow the fixture's IP in the live proxy allowlist.

```
shadi(shadi-ctl-12345)> /policy patch --force --add-net-allow 127.0.0.1
{
  "accepted": true,
  "network": "applied",
  "pending_restart": []
}
```

The next tick should show `http probe ... result: rc=0   http_code=200`.
The agent PID stays the same.

### Update the live command list

Remove `rm` from the attached session's block list and query the live policy.

```
shadi(shadi-ctl-12345)> /policy patch --force --remove-block-command rm
{
  "accepted": true,
  "filesystem": "unchanged",
  "commands": "applied",
  "network": "unchanged",
  "message": "patch applied",
  "pending_restart": []
}
shadi(shadi-ctl-12345)> /policy query
```

`rm` disappears from `block_command` immediately. This patch updates the
attached session's command list. The direct `shadictl -- rm` check in Step 1
exercises the launcher's check on the top-level command. Commands spawned
inside the running Bash process are outside that check, and new direct
launches resolve their command lists from the policy file and CLI options.
Omit `--force` to see the patch and confirm it interactively.

### Allow the disposable file and watch the agent restart

Confirm the latest file probe still shows a permission error. Copy the
absolute path printed on the `probe file=` line into both commands below.
The dry run previews the patch.

```
shadi(shadi-ctl-12345)> /policy patch --dry-run --add-read /tmp/shadi-policy-watch-read.ABCDEF/marker.txt
shadi(shadi-ctl-12345)> /policy patch --force --add-read /tmp/shadi-policy-watch-read.ABCDEF/marker.txt
{
  "accepted": true,
  "filesystem": "pending_restart",
  "commands": "unchanged",
  "network": "unchanged",
  "message": "patch accepted; staged axes (filesystem) require manual process restart",
  "pending_restart": ["filesystem"]
}
```

`pending_restart` means the file allowance takes effect on relaunch. The
patch response uses the phrase `manual process restart`. With
`--watch-policy`, `shadictl` handles the relaunch automatically and keeps the
same control socket. Watch for a new agent PID and
`file probe ... result: rc=0   policy-watch read fixture`. The HTTP probe
should still return 200.

## Step 6 — Inspect local configuration

```
shadi(shadi-ctl-12345)> /config
{
  "effective_policy": { ... },
  "profile": "balanced",
  ...
}

shadi(shadi-ctl-12345)> /policy explain
{
  "effective_policy": { ... },
  "sources": {
    "cli_overrides": { ... },
    "policy_file": { ... },
    "profile": { "name": "balanced", ... }
  }
}

shadi(shadi-ctl-12345)> /policy diff profile:strict
{
  "against": "profile:strict",
  "diff": { ... }
}
```

## Step 7 — Detach and exit

```
shadi(shadi-ctl-12345)> /detach
detached

shadi> /exit
```

Press **Ctrl-C** in the second terminal to stop the demo agent, then remove
its disposable file and directory.

```bash
rm -- "$read_file"
rmdir -- "$read_dir"
```

Press **Ctrl-C** in the first terminal to stop the HTTP fixture, then clean up
its files.

```bash
rm -- "$fixture_dir/health.txt"
rmdir -- "$fixture_dir"
```

## Available commands

| Command | Aliases | Description |
|---------|---------|-------------|
| `/help [cmd]` | `/h` | Show all commands, or detailed help for one |
| `/status` | `/s` | Show current session status |
| `/attach <path>` | | Attach to a running sandbox session |
| `/detach` | | Detach from the current session |
| `/sessions` | | Discover running SHADI control sockets |
| `/config` | | Show effective runtime configuration |
| `/policy query` | | Query the attached session's policy |
| `/policy patch` | | Patch the policy (see flags below) |
| `/policy explain` | | Explain resolved policy and sources |
| `/policy diff` | | Diff against a baseline profile |
| `/trace list` | | List recent trace entries |
| `/trace summary` | | Summarize traces by span name |
| `/history` | | Show command history |
| `/clear` | | Clear the screen |
| `/exit` | `/q`, `/quit` | Exit the shell |

Type `<cmd> --help` for per-command usage, e.g. `/policy patch --help`.

### Policy patch flags

```
--add-read PATH
--add-write PATH
--add-allow PATH
--add-allow-command CMD
--remove-allow-command CMD
--add-block-command CMD
--remove-block-command CMD
--add-net-allow DEST
--remove-net-allow DEST
--force           skip confirmation prompt
--dry-run         preview patch JSON without applying
```

## Files

| File | Purpose |
|------|---------|
| `demo_agent.sh` | Bash demo agent with HTTP and file-read probes |
| `../shadi_demo_bot` | Rust shell ticker plus a full SHADI feature bot with sandbox, memory, secrets, and SLIM checks |
| `policy.json` | Demo policy with checkout access, network blocking, and a direct-launch command block list |
