#!/usr/bin/env bash
# Runs the interface and starts it again if it crashes. Programs that are open are not affected.
# Usage, as the command of the compositor: scripts/run-shell.sh [path of winux-shell]
# Stands in for winux-session, which is planned for a later phase.
shell=${1:-$(dirname "$0")/../target/debug/winux-shell}
socket=${XDG_RUNTIME_DIR:?}/${WAYLAND_DISPLAY:?}
# A new session soon after this one may use the same name, so compare the file itself.
session() { stat -c '%d %i %w %z' "$socket" 2>/dev/null; }
first=$(session) || exit 1
crashes=0
while [ -x "$shell" ]; do
    started=$SECONDS
    "$shell"
    status=$?
    sleep 0.3
    # Without the compositor there is nothing to come back to.
    [ "$(session)" = "$first" ] || break
    # A crash long after the start is a new problem, not the same one again.
    [ $((SECONDS - started)) -lt 30 ] || crashes=0
    crashes=$((crashes + 1))
    if [ $crashes -ge 5 ]; then
        echo "run-shell: the interface ended $crashes times in a row, giving up" >&2
        exit 1
    fi
    echo "run-shell: the interface ended with status $status, starting it again" >&2
done
