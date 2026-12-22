#!/usr/bin/env bash
# Runs the nested compositor against real applications. Needs a graphical session.
# Usage: scripts/smoke.sh [case ...]   Logs are kept in target/smoke/.
set -uo pipefail
cd "$(dirname "$0")/.."
BIN=${WINUX_BIN:-$PWD/target/debug/winux-compositor}
LOGS=$PWD/target/smoke
mkdir -p "$LOGS"
export RUST_LOG=${RUST_LOG:-info} NO_COLOR=1

# run <log> <args...>: runs the compositor for 8 s; fails unless it exits cleanly.
run() { local log=$1; shift; timeout -k 2 20 "$BIN" --exit-after 8 "$@" >"$log" 2>&1; }
has() { grep -qF -- "$2" "$1" || { echo "missing in log: $2"; return 1; }; }

case_foot()      { run "$1" --command foot && has "$1" "window mapped app_id=foot"; }
case_alacritty() { run "$1" --command alacritty && has "$1" "window mapped app_id=Alacritty"; }

if [ $# -gt 0 ]; then cases=("$@"); else mapfile -t cases < <(compgen -A function case_); fi
pids=()
for c in "${cases[@]}"; do "$c" "$LOGS/$c.log" >"$LOGS/$c.out" 2>&1 & pids+=($!); done
failed=0
for i in "${!cases[@]}"; do
    if wait "${pids[$i]}"; then echo "PASS ${cases[$i]}"
    else echo "FAIL ${cases[$i]}: $(tail -n1 "$LOGS/${cases[$i]}.out") (log: target/smoke/${cases[$i]}.log)"; failed=1; fi
done
exit $failed
