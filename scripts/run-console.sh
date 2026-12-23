#!/usr/bin/env bash
# Builds Winux and runs it on the computer's own screen. Start it in a text console, for example after Ctrl+Alt+F3.
# Usage: scripts/run-console.sh [options of winux-compositor]
# It ends by itself after 60 seconds, or LIMIT=<seconds>, or never with LIMIT=0. A second program sees to that, so it
# holds even if Winux hangs. The desktop on the other console is not touched: Ctrl+Alt+F2 leads back to it.
# The log and a picture of the screen are kept in target/console/.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
    echo "This is inside a desktop. Use scripts/run.sh here, or go to a text console first." >&2
    exit 2
fi
limit=${LIMIT:-60}
out=$PWD/target/console
mkdir -p "$out"
cargo build -p winux-shell -p winux-settings -p winux-ai
cargo build -p winux-compositor --features test-input
# A copy, because any other build replaces the original.
cp --remove-destination target/debug/winux-compositor "$out/winux-compositor"
rm -f "$out/screen.ppm"
echo "6000 screenshot $out/screen.ppm" >"$out/script"
start=("$out/winux-compositor" --command "scripts/run-shell.sh & exec foot" --input-script "$out/script")
if [ "$limit" -gt 0 ]; then
    start=(timeout --kill-after=3 $((limit + 5)) "${start[@]}" --exit-after "$limit")
fi
status=0
RUST_LOG=${RUST_LOG:-warn,winux_compositor=debug,winux_shell=debug,smithay::backend=info} NO_COLOR=1 \
    "${start[@]}" "$@" >"$out/log" 2>&1 || status=$?
echo "Winux ended with status $status. Log: $out/log"
exit $status
