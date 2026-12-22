#!/usr/bin/env bash
# Usage: measure.sh <pid>...
# Prints each process's memory (PSS plus swapped PSS) and average CPU use over 20 s.
set -euo pipefail
[ $# -gt 0 ] || { echo "usage: $0 <pid>..." >&2; exit 2; }
SETTLE=${SETTLE:-5} SAMPLE=${SAMPLE:-20}
hz=$(getconf CLK_TCK)

# User plus system time in clock ticks. The name can contain spaces, so skip past its bracket.
ticks() { sed 's/.*) //' "/proc/$1/stat" | awk '{ print $12 + $13 }'; }

sleep "$SETTLE"
declare -A before
start=$(date +%s%N)
for pid in "$@"; do before[$pid]=$(ticks "$pid"); done
sleep "$SAMPLE"
for pid in "$@"; do
    used=$(($(ticks "$pid") - before[$pid]))
    elapsed=$(($(date +%s%N) - start))
    pss=$(awk '/^(Pss|SwapPss):/ { kb += $2 } END { printf "%.1f", kb / 1024 }' "/proc/$pid/smaps_rollup")
    cpu=$(awk -v u="$used" -v hz="$hz" -v ns="$elapsed" 'BEGIN { printf "%.2f", u / hz / (ns / 1e9) * 100 }')
    echo "pid=$pid name=$(cat "/proc/$pid/comm") pss_mib=$pss cpu_percent=$cpu"
done
