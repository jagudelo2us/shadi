#!/bin/bash
# Copyright AGNTCY Contributors (https://github.com/agntcy)
# SPDX-License-Identifier: Apache-2.0
#
# Demo agent for the SHADI interactive shell walkthrough.
# See README.md for the loopback HTTP fixture and disposable read probe file.

TICK=${DEMO_TICK:-3}
NETWORK_PROBE_URL=${DEMO_NETWORK_URL:-http://127.0.0.1:18765/health.txt}
PROBE_FILE=${DEMO_PROBE_FILE:?Set DEMO_PROBE_FILE to the disposable file from README.md}

run_probe() {
    local label="$1"
    local intent="$2"
    shift 2

    printf '[demo-agent] %-20s trying: %s\n' "$label" "$intent"
    local output rc=0
    output="$("$@" 2>&1)" || rc=$?
    output="${output//$'\n'/ | }"
    if [[ -z "$output" ]]; then
        output="(no output)"
    fi
    printf '[demo-agent] %-20s result: rc=%-3d %s\n' "$label" "$rc" "$output"
}

echo "[demo-agent] starting — press Ctrl-C to stop"
echo "[demo-agent] pid=$$"
echo "[demo-agent] cwd=$(pwd)"
echo "[demo-agent] tick every ${TICK}s"
echo "[demo-agent] http probe=${NETWORK_PROBE_URL}"
echo "[demo-agent] probe file=${PROBE_FILE}"
echo ""

cleanup() {
    echo ""
    echo "[demo-agent] shutting down"
    exit 0
}
trap cleanup INT TERM

tick=0
while true; do
    tick=$((tick + 1))

    printf "[demo-agent] tick %4d  %s\n" "$tick" "$(date +%H:%M:%S)"

    # Use SHADI's proxy even if NO_PROXY normally exempts loopback traffic.
    run_probe "http probe" "GET ${NETWORK_PROBE_URL} via SOCKS5 proxy" \
        curl --disable --silent --show-error --max-time 3 --noproxy '' \
            --write-out 'http_code=%{http_code}\n' "$NETWORK_PROBE_URL"
    run_probe "file probe" "read first line of ${PROBE_FILE}" head -n 1 "$PROBE_FILE"

    sleep "$TICK"
done
