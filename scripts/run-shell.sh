#!/usr/bin/env bash
# Runs the interface and starts it again if it crashes. Programs that are open are not affected.
# Usage, as the command of the compositor: scripts/run-shell.sh [path of winux-shell]
# Stands in for winux-session, which is planned for a later phase.
shell=${1:-$(dirname "$0")/../target/debug/winux-shell}
socket=${XDG_RUNTIME_DIR:?}/${WAYLAND_DISPLAY:?}
crashes=0
# Without the compositor there is nothing to come back to.
while [ -S "$socket" ] && [ -x "$shell" ]; do
    started=$SECONDS
    "$shell"
    status=$?
    sleep 0.3
    [ -S "$socket" ] || break
    # A crash long after the start is a new problem, not the same one again.
    [ $((SECONDS - started)) -lt 30 ] || crashes=0
    crashes=$((crashes + 1))
    if [ $crashes -ge 5 ]; then
        echo "run-shell: the interface ended $crashes times in a row, giving up" >&2
        exit 1
    fi
    echo "run-shell: the interface ended with status $status, starting it again" >&2
done
