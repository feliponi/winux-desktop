#!/usr/bin/env bash
# Builds Winux and opens it in a window, with the interface and a terminal.
# Usage: scripts/run.sh [options of winux-compositor]
# Under WSL it also works around two limits, without root and without changing the system.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build
start=(target/debug/winux-compositor --command "scripts/run-shell.sh & exec foot" "$@")
if [ -e /dev/dxg ]; then
    # There is no driver that OpenGL could use. Asking for software drawing avoids failed attempts.
    export LIBGL_ALWAYS_SOFTWARE=${LIBGL_ALWAYS_SOFTWARE:-1} WGPU_BACKEND=${WGPU_BACKEND:-gl}
fi
if [ -d /tmp/.X11-unix ] && findmnt -no OPTIONS -M /tmp/.X11-unix | grep -qw ro; then
    # Xwayland needs a socket there, so give Winux a folder of its own.
    exec unshare --user --map-current-user --mount --keep-caps sh -c \
        'mount -t tmpfs -o mode=1777 tmpfs /tmp/.X11-unix && exec "$@"' sh "${start[@]}"
fi
exec "${start[@]}"
