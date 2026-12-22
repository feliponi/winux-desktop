#!/usr/bin/env bash
# Usage: measure.sh <cpu|gpu> <run>
# One measured session of about 75 s in the nested compositor, at the size and scale of a
# 2560x1600 laptop screen. Do not run anything else meanwhile.
set -euo pipefail
cd "$(dirname "$0")/../.."
bar=$PWD/spikes/taskbar/target/taskbar-$1 out=$PWD/target/spike/$1-$2
mkdir -p target/spike; rm -f "$out".*
measure() { echo "$1 run sh -c '$2 scripts/measure.sh \$(cat $out.pid) >$out.$3'"; }
click() { echo "$1 move $2"; echo "$(($1 + 20)) press left"; echo "$(($1 + 60)) release left"; }
start="755 1043" outside="100 900"
{
    echo "500 resize-host 2560 1600"
    measure 3000 "" closed
    click 29000 "$start"
    measure 30000 "" open
    click 56000 "$outside"
    measure 56500 "SETTLE=0 SAMPLE=1" before
    for i in $(seq 0 19); do
        click $((58000 + i * 600)) "$start"
        click $((58300 + i * 600)) "$outside"
    done
    measure 70500 "SETTLE=0 SAMPLE=1" after
    click 72000 "$start"
    echo "73000 key c"
    echo "73200 key e"
    echo "74000 screenshot $out.ppm"
} >"$out.input"
timeout 90 target/release/winux-compositor --scale 1.5 --exit-after 77 --input-script "$out.input" \
    --command "$bar & echo \$! >$out.pid; exec foot" >"$out.log" 2>&1
sed -n 's/.*pss_mib=\([^ ]*\) cpu_percent=\(.*\)/\1 \2/p' "$out".{closed,open,before,after} | paste -sd' ' |
    awk -v name="$1-$2" '{ printf "%s: closed %s MiB %s%% CPU, open %s MiB %s%% CPU, 20 reopenings %+.1f MiB, ", name, $1, $2, $3, $4, $7 - $5 }'
sed 's/\x1b\[[0-9;]*m//g' "$out.log" | sed -n 's/.*menu_ms=//p' | sort -n |
    awk '{ v[NR] = $1 } END { printf "menu median %d ms, worst %d ms (%d openings)\n", v[int((NR + 1) / 2)], v[NR], NR }'
grep '^taskbar: search ce$' "$out.log" || echo "typing did not reach the search field"
