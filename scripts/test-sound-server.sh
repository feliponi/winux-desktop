#!/usr/bin/env bash
# test-sound-server.sh <socket>: runs a sound server for tests, with two outputs and two microphones
# that do nothing. Without <socket> it only makes sure that the program is there.
#
# The program is downloaded into target/tools and not installed: a second sound server on the system
# would get in the way of PipeWire.
set -euo pipefail
mkdir -p "$(dirname "$0")/../target/tools"
tools=$(cd "$(dirname "$0")/../target/tools" && pwd)
server=$tools/pulseaudio
(
    flock 9
    [ ! -d "$server" ] || exit 0
    new=$(mktemp -d "$tools/new.XXXXXX")
    trap 'rm -rf "$new"' EXIT
    cd "$new"
    # The server, and those of its libraries that a desktop may lack.
    apt-get -qq download pulseaudio libltdl7 liborc-0.4-0t64 libsoxr0 libspeexdsp1 libtdb1 libwrap0 >&2
    for package in *.deb; do dpkg -x "$package" root; done
    mv root "$server"
) 9>"$tools/lock"
[ $# -gt 0 ] || exit 0

modules=$(dirname "$server"/usr/lib/pulse-*/modules/module-null-sink.so)
libraries=$(dirname "$server"/usr/lib/*/pulseaudio/libpulsecore-*.so)
export LD_LIBRARY_PATH=$libraries:$(dirname "$libraries"):$modules
export PULSE_RUNTIME_PATH=$1.d PULSE_STATE_PATH=$1.d
# It must not take the place of the real one on the user's message bus.
export DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent
exec "$server/usr/bin/pulseaudio" -n --daemonize=no --use-pid-file=no --exit-idle-time=-1 \
    --disable-shm=yes --log-level=error --dl-search-path="$modules" \
    -L "module-null-sink sink_name=speakers sink_properties=device.description=Speakers" \
    -L "module-null-sink sink_name=headset sink_properties=device.description=Headset" \
    -L "module-null-source source_name=microphone description=Microphone" \
    -L "module-null-source source_name=webcam description=Webcam" \
    -L "module-native-protocol-unix auth-anonymous=1 socket=$1"
