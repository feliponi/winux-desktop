#!/usr/bin/env bash
# Runs the nested compositor against real applications.
# Usage: scripts/smoke.sh [case ...]   Logs are kept in target/smoke/.
# Nothing appears on the screen: each case has a host of its own without one, which needs weston.
# With VISIBLE=1 the windows open in the session of the user instead.
set -uo pipefail
cd "$(dirname "$0")/.."
LOGS=$PWD/target/smoke
BIN=${WINUX_BIN:-$LOGS/winux-compositor}
mkdir -p "$LOGS"
# The Python of the system has the modules for the fake services; an active virtual environment does not.
export PATH=/usr/bin:$PATH
[ -n "${WINUX_BIN:-}" ] || cargo build -q -p winux-compositor --features test-input --bin winux-compositor --examples && cargo build -q -p winux-shell -p winux-settings -p winux-ai || exit 1
# A copy, because any other `cargo build` replaces the original with one that lacks --input-script.
[ -n "${WINUX_BIN:-}" ] || cp --remove-destination target/debug/winux-compositor "$BIN" || exit 1
# Download it before several cases need it at once.
scripts/test-sound-server.sh || exit 1
# Letters are typed by their place on an American keyboard, whatever the one of this computer is.
export XKB_DEFAULT_LAYOUT=us NO_COLOR=1 RUST_LOG=${RUST_LOG:-warn,winux_compositor=debug}

# run <log> <args...>: runs the compositor and fails unless it exits cleanly.
# Runs last 4 s, or 3 s longer than the input script, unless --exit-after says otherwise.
# Rendering errors fail every case.
OPAQUE='appearance.transparency = false'
run() {
    local log=$1 seconds=4; shift
    if [[ " $* " == *" --input-script "* ]]; then
        seconds=$(($(tail -n1 "${log%.log}.input" | cut -d' ' -f1) / 1000 + 4))
    fi
    # Colors are checked without transparency, except where it is what is tested.
    local config=${log%.log}.config/winux/config.toml
    [ -e "$config" ] || { mkdir -p "$(dirname "$config")"; echo "$OPAQUE" >"$config"; }
    timeout -k 2 25 "$BIN" --config "$config" --exit-after $seconds "$@" >"$log" 2>&1 || { echo "exit status $?"; return 1; }
    # The compositor ends with "frames=". After that, programs that lost it may complain.
    [ -n "${ALLOW_ERRORS:-}" ] || ! sed '/winux_compositor: frames=/q' "$log" | grep -E 'ERROR|could not draw' | tail -n1 | grep .
}
has() { grep -qF -- "$2" "$1" || { echo "missing in log: $2"; return 1; }; }

# script <log> <lines>: writes an input script beside the log and prints its path.
# Times are milliseconds after the first window appears.
script() { printf '%s\n' "$2" >"${1%.log}.input"; echo "${1%.log}.input"; }
# pixel <ppm> <x> <y>: prints the color in hexadecimal.
pixel() {
    python3 -I -c 'import sys
data = open(sys.argv[1], "rb").read(); x, y = map(int, sys.argv[2:])
header = data.index(b"\n") + 1; width = int(data.split()[1])
print(data[header + (y * width + x) * 3:][:3].hex())' "$@"
}

# layout <log> <n>: sets x y w h maximized from the nth "layout" line.
layout() {
    local line; line=$(grep -o 'layout app_id=.*' "$1" | sed -n "$2p")
    [ -n "$line" ] || { echo "layout line $2 missing"; return 1; }
    eval "$(grep -oE '\b(x|y|w|h|maximized|focused|keyboard)=[a-z0-9-]+' <<<"$line")"
}
# expect <description> <arithmetic or test expression>
expect() { if ! eval "$2"; then echo "expected $1; got x=$x y=$y w=$w h=$h maximized=$maximized keyboard=$keyboard"; return 1; fi; }

# The interface with its own settings directory, so the user's settings do not matter.
# shell_with <log> <settings> [fake]: prints the command that starts it. With `fake` there are fake
# system services, otherwise none: tests must not change the settings of this computer.
shell_with() {
    local system="env DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent PULSE_SERVER=unix:/nonexistent"
    [ -z "${3:-}" ] || system="python3 tests/fake_system.py ${1%.log}.system env"
    local dir=${1%.log}.config text=$2; mkdir -p "$dir/winux"
    [[ "$text" == *transparency* ]] || text="$OPAQUE"$'\n'"$text"
    printf '%s\n' "$text" >"$dir/winux/config.toml"
    echo "$system RUST_LOG=warn,sctk_adwaita=off,winux_shell=debug XDG_CONFIG_HOME=$dir XDG_STATE_HOME=$dir target/debug/winux-shell"
}

case_wallpaper() {
    python3 -I -c 'import struct, sys, zlib
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
row = b"\0" + b"\xff\0\0" * 640 + b"\0\0\xff" * 640
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", 1280, 800, 8, 2, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(row * 800)) + chunk(b"IEND", b""))' target/smoke/case_wallpaper.png
    run "$1" --command "$(shell_with "$1" "wallpaper.image = \"$LOGS/case_wallpaper.png\"") & exec foot" \
        --input-script "$(script "$1" \
'1500 screenshot target/smoke/case_wallpaper.ppm
1600 resize-host 1000 700
2500 screenshot target/smoke/case_wallpaper2.ppm')" || return 1
    local colors; colors="$(pixel target/smoke/case_wallpaper.ppm 30 700) $(pixel target/smoke/case_wallpaper.ppm 1250 20)"
    colors+=" $(pixel target/smoke/case_wallpaper2.ppm 30 600) $(pixel target/smoke/case_wallpaper2.ppm 990 20)"
    [ "$colors" = "ff0000 0000ff ff0000 0000ff" ] || { echo "wrong colors: $colors"; return 1; }
}

# The buttons below are 44 wide: with Start and two programs the row covers 574 to 706.
PINNED='taskbar.pinned = ["foot", "Alacritty"]'
click() { printf '%s move %s\n%s press left\n%s release left\n' "$1" "$2" $(($1 + 30)) $(($1 + 80)); }

case_taskbar_launch() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"$(click 2000 '684 776')
4500 state
4600 screenshot target/smoke/case_taskbar_launch.ppm")" || return 1
    has "$1" "window mapped app_id=Alacritty" && has "$1" "work_area=0,0,1280,752" || return 1
    layout "$1" 1 && expect "the new window in front" '[ $focused = false ]'
}

# Snaps need the bus of the host to start. Other programs must not get it.
# foot is not pinned, so three programs are in the row, which begins further left.
case_snap_bus() {
    local dir=${1%.log}.data name key; mkdir -p "$dir/applications"; rm -f "$dir"/*.bus
    for name in plain snapped; do
        [ $name = snapped ] && key=X-SnapInstanceName=snapped || key=
        printf '[Desktop Entry]\nType=Application\nName=%s\nExec=sh -c "echo \\\\$DBUS_SESSION_BUS_ADDRESS >%s"\n%s\n' \
            $name "$dir/$name.bus" "$key" >"$dir/applications/$name.desktop"
    done
    DBUS_SESSION_BUS_ADDRESS=unix:path=/host run "$1" --command "XDG_DATA_HOME=$dir $(shell_with "$1" 'taskbar.pinned = ["plain", "snapped"]') & exec foot" \
        --input-script "$(script "$1" \
"$(click 2000 '618 776')
$(click 2600 '662 776')
3300 state")" || return 1
    [ "$(cat "$dir/snapped.bus")" = unix:path=/host ] || { echo "the snap got: $(cat "$dir/snapped.bus")"; return 1; }
    grep -q . "$dir/plain.bus" && ! grep -q /host "$dir/plain.bus" || { echo "the other program got: $(cat "$dir/plain.bus")"; return 1; }
}

case_taskbar_click() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"$(click 2000 '640 776')
2700 state
$(click 2800 '640 776')
3500 state")" || return 1
    [ "$(grep -c 'layout app_id=foot' "$1")" = 1 ] || { echo "the first click has to minimize, the second restore"; return 1; }
    layout "$1" 1 && expect "the window restored with the keyboard" '[ $focused$keyboard = truetrue ]'
}

# A wallpaper that takes long to load must not hold up the list of windows. Reading a pipe waits
# until something opens it for writing, so this does not depend on the speed of the machine.
case_taskbar_slow_wallpaper() {
    local pipe=${1%.log}.pipe; rm -f "$pipe"; mkfifo "$pipe"
    run "$1" --command "$(shell_with "$1" "$PINNED
wallpaper.image = \"$pipe\"") & exec foot" --input-script "$(script "$1" \
"$(click 2000 '640 776')
2700 state
2800 run timeout 2 sh -c ': >$pipe'
4000 state")" || return 1
    has "$1" "layout empty" && has "$1" "wallpaper 1280x800" || return 1
    [ "$(grep -oE 'layout empty|wallpaper 1280x800' "$1" | head -n1)" = "layout empty" ] || { echo "the wallpaper did not wait"; return 1; }
}

case_taskbar_menu() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"2000 move 640 776
2030 press right
2080 release right
2800 screenshot target/smoke/case_taskbar_menu.ppm
$(click 3000 '640 681')
3500 move 684 776
3530 press right
3580 release right
$(click 4300 '684 715')")" || return 1
    has "$1" "window closed app_id=foot" || return 1
    grep -q 'pinned = \["Alacritty"\]' "${1%.log}.config/winux/config.toml" || { echo "not unpinned"; return 1; }
}

# Alt+S, typing and Enter start a program, which then has the keyboard. Escape gives it back.
case_start_keyboard() {
    rm -f "${1%.log}.config/winux/recent"
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"2000 key alt+s
2500 state
2600 screenshot target/smoke/case_start_keyboard.ppm
2700 key a
2750 key l
2800 key a
2850 key c
3100 screenshot target/smoke/case_start_search.ppm
3200 key enter
4500 state
4600 key alt+s
4900 key down
4950 key down
5200 screenshot target/smoke/case_start_recent.ppm
5300 key esc
5700 state")" || return 1
    layout "$1" 1 && expect "the keyboard in the menu" '[ $focused$keyboard = truefalse ]' || return 1
    has "$1" "window mapped app_id=Alacritty" && layout "$1" 3 &&
        expect "the new window with the keyboard" '[ $focused$keyboard = truetrue ]' || return 1
    layout "$1" 5 && expect "the keyboard back" '[ $focused$keyboard = truetrue ]' || return 1
    [ "$(cat "${1%.log}.config/winux/recent")" = Alacritty ] || { echo "not remembered"; return 1; }
}

# The menu closes on a second click, a click on a window, and a click on the empty desktop.
case_start_mouse() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"$(click 2000 '596 776')
2500 state
$(click 2600 '596 776')
3000 state
$(click 3100 '596 776')
$(click 3600 '100 200')
4000 state
$(click 4100 '596 776')
$(click 4600 '1240 60')
5000 state
$(click 5100 '596 776')
5600 screenshot target/smoke/case_start_mouse.ppm
$(click 5700 '442 150')
6800 state")" || return 1
    local open; open=$(grep -oE 'start (opened|closed)' "$1" | cut -d' ' -f2 | paste -sd' ')
    [ "$open" = "opened closed opened closed opened closed opened closed" ] || { echo "menu: $open"; return 1; }
    local states; states=$(grep -o 'layout app_id=foot.*' "$1" | grep -o 'keyboard=[a-z]*' | cut -d= -f2 | paste -sd' ')
    [ "$states" = "false true true true false" ] || { echo "keyboard: $states"; return 1; }
}

# focus_order <log>: the focused window at each "state", in one line.
focus_order() { grep -o 'layout app_id=.*focused=true' "$1" | grep -o 'app_id=[a-z]*' | cut -d= -f2 | paste -sd' '; }

# Alt+Q goes to the window used before, further presses go on, Shift goes back, Escape gives up. A
# minimized window can be chosen too. Used windows, latest first, are listed at each step.
SWITCH='200 run foot --app-id=two
900 run foot --app-id=three
2500 key alt+q
2700 state
2800 down alt
2850 key q
2900 key q
3300 screenshot target/smoke/case_switcher.ppm
3400 up alt
3600 state
3700 down alt
3750 key q
3800 down shift
3850 key q
3900 key q
3950 up shift
4000 up alt
4200 state
4300 down alt
4350 key q
4400 key esc
4450 up alt
4600 state
4700 key alt+shift+n
4900 down alt
4950 key q
5000 key q
5050 up alt
5300 state'
# three two one -> two three one -> one two three -> three one two -> (minimized) one two three
SWITCHED="two one three three three"

case_switcher() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot --app-id=one" \
        --input-script "$(script "$1" "$SWITCH")" || return 1
    [ "$(focus_order "$1")" = "$SWITCHED" ] || { echo "focus went $(focus_order "$1")"; return 1; }
    [ "$(pixel target/smoke/case_switcher.ppm 640 345)" = eef2f8 ] || { echo "the choice was not shown"; return 1; }
}

case_switcher_without_shell() {
    run "$1" --command 'foot --app-id=one' --input-script "$(script "$1" "$(grep -v screenshot <<<"$SWITCH")")" &&
        { [ "$(focus_order "$1")" = "$SWITCHED" ] || { echo "focus went $(focus_order "$1")"; return 1; }; }
}

# Quick presses must not leave the panel on the screen, nor may a window that closes meanwhile.
case_switcher_quick() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & foot --app-id=one & echo \$\$ >target/smoke/switcher.pid; exec foot --app-id=two" \
        --input-script "$(script "$1" \
"$(for i in 0 1 2 3 30 60 90 120 150 180; do echo "$((2000 + i)) key alt+q"; done)
2210 key alt+s
2215 key alt+s
2800 screenshot target/smoke/case_switcher_quick.ppm
2900 down alt
2950 key q
3300 run kill -9 \$(cat target/smoke/switcher.pid)
3700 up alt
4000 state
4100 screenshot target/smoke/case_switcher_quick2.ppm")" || return 1
    [ "$(focus_order "$1")" = one ] || { echo "focus went $(focus_order "$1")"; return 1; }
    local file; for file in case_switcher_quick case_switcher_quick2; do
        [ "$(pixel target/smoke/$file.ppm 640 335)" != eef2f8 ] || { echo "a panel stayed in $file"; return 1; }
    done
}

# Two screens of 900x800. New windows, menus and the switcher appear where the pointer is. When a
# screen goes, its windows move to the other one, and it gets a taskbar again when it returns.
case_outputs() {
    run "$1" --outputs 2 --command "$(shell_with "$1" "$PINNED") & exec foot --app-id=left" --input-script "$(script "$1" \
"2000 move 1300 300
2050 run foot --app-id=right
2900 state
3000 key alt+shift+m
3400 state
3500 key alt+s
3900 screenshot target/smoke/case_outputs.ppm
4000 key esc
4200 down alt
4250 key q
4600 screenshot target/smoke/case_outputs_switcher.ppm
4650 key esc
4700 up alt
4800 outputs 1
5600 state
5700 screenshot target/smoke/case_outputs_one.ppm
5800 key alt+shift+m
6200 state
6300 outputs 2
7300 screenshot target/smoke/case_outputs_again.ppm
$(click 7400 '1262 776')
8000 screenshot target/smoke/case_outputs_start.ppm")" || return 1
    local dir=target/smoke place; place() { layout "$1" "$2" && echo "$x,$y,$w,$h"; }
    [ "$(place "$1" 1) $(place "$1" 2 | cut -d, -f1,2)" = "0,0,696,526 932,32" ] || { echo "opened at $(place "$1" 1) $(place "$1" 2)"; return 1; }
    [ "$(place "$1" 4)" = 900,0,900,752 ] || { echo "maximized to $(place "$1" 4)"; return 1; }
    [ "$(pixel $dir/case_outputs.ppm 1100 38) $(pixel $dir/case_outputs_switcher.ppm 1350 335)" = "eef2f8 eef2f8" ] &&
        [ "$(pixel $dir/case_outputs.ppm 800 38)" != eef2f8 ] || { echo "menus on the wrong screen"; return 1; }
    [ "$(place "$1" 6) $(place "$1" 8 | cut -d, -f1,2)" = "0,0,1800,752 32,32" ] || { echo "moved to $(place "$1" 6), then $(place "$1" 8)"; return 1; }
    [ "$(pixel $dir/case_outputs_again.ppm 910 770) $(pixel $dir/case_outputs_again.ppm 10 770)" = "eef2f8 eef2f8" ] || { echo "a taskbar is missing"; return 1; }
    [ "$(pixel $dir/case_outputs_start.ppm 1100 38)" = eef2f8 ] || { echo "Start did not open on the new screen"; return 1; }
}

# A window can be dragged to the other screen, and in fullscreen covers only that one.
# Two screens that the settings swap, the first one with a scale of 2. In the picture it stays on the left.
case_outputs_scale() {
    local screens=$'\n[screens.winux-1]\nscale = 2\n[screens.winux-2]\nposition = [-900, 0]'
    run "$1" --outputs 2 --command "$(shell_with "$1" "$PINNED$screens") & exec foot --app-id=left" --input-script "$(script "$1" \
"2500 move 1000 200
2700 screenshot target/smoke/case_outputs_scale.ppm")" || return 1
    has "$1" 'screen "winux-1" at 900,0' && has "$1" 'screen "winux-2" at 0,0' || return 1
    has "$1" "work_area=0,0,900,752" && has "$1" "work_area=900,0,450,352" || return 1
    # The taskbar is 48 high: 96 pixels on the first screen.
    [ "$(pixel target/smoke/case_outputs_scale.ppm 4 712)" = eef2f8 ] && [ "$(pixel target/smoke/case_outputs_scale.ppm 904 712)" != eef2f8 ] &&
        [ "$(pixel target/smoke/case_outputs_scale.ppm 904 770)" = eef2f8 ] || { echo "the taskbars have the wrong size"; return 1; }
}
case_outputs_drag() {
    run "$1" --outputs 2 --command "$(shell_with "$1" "$PINNED") & exec foot -o key-bindings.fullscreen=F11" --input-script "$(script "$1" \
"1900 down alt
2000 move 100 100
2050 press left
2100 move 600 150
2150 move 1200 200
2200 release left
2250 up alt
2500 state
2600 key f11
3200 state
3300 screenshot target/smoke/case_outputs_drag.ppm")" || return 1
    layout "$1" 1 && expect "a move by 1100,100" '[ $x,$y = 1100,100 ]' &&
        layout "$1" 2 && expect "the second screen covered" '[ $x,$y,$w,$h = 900,0,900,800 ]' &&
        expect "a taskbar on the first screen only" '[ "$(pixel target/smoke/case_outputs_drag.ppm 10 770)" = eef2f8 ] && [ "$(pixel target/smoke/case_outputs_drag.ppm 910 770)" != eef2f8 ]'
}

# The interface crashes: programs it started stay open, switching still works, and it comes back.
case_shell_crash() {
    local settings; settings=$(shell_with "$1" "$PINNED"); settings=${settings% *}
    run "$1" --command "$settings scripts/run-shell.sh & exec foot" --input-script "$(script "$1" \
"$(click 2000 '684 776')
3500 state
3600 run pkill -9 -P \$(pgrep -P \$(pgrep -d, -P \$PPID) -f run-shell)
3750 key alt+q
3850 state
3900 screenshot target/smoke/case_shell_crash.ppm
6000 state
6100 screenshot target/smoke/case_shell_crash2.ppm
$(click 6200 '684 776')
6900 state")" || return 1
    grep -q 'run-shell: .* status 137' "$1" || { echo "the interface did not crash"; return 1; }
    local order; order=$(grep -o 'layout app_id=.*focused=true' "$1" | grep -oi 'app_id=[a-z]*' | cut -d= -f2 | paste -sd' ')
    [ "$order" = "Alacritty foot foot Alacritty" ] || { echo "focus went $order"; return 1; }
    [ "$(pixel target/smoke/case_shell_crash.ppm 10 770)" != eef2f8 ] && [ "$(pixel target/smoke/case_shell_crash2.ppm 10 770)" = eef2f8 ] ||
        { echo "the taskbar did not go and come back"; return 1; }
}

# Start is in front of a fullscreen window: it must not take the keyboard without being seen.
case_start_fullscreen() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec foot -o key-bindings.fullscreen=F11" --input-script "$(script "$1" \
"2000 key f11
2600 key alt+s
3100 screenshot target/smoke/case_start_fullscreen.ppm
3200 key esc
3600 state")" || return 1
    [ "$(pixel target/smoke/case_start_fullscreen.ppm 340 30)" = eef2f8 ] || { echo "the menu cannot be seen"; return 1; }
    layout "$1" 1 && expect "the keyboard back on the fullscreen window" '[ $h$keyboard = 800true ]'
}

# Alt+S while another program's menu holds the keyboard: that menu closes and Start can be used.
case_start_over_menu() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & $BAR & exec foot" --input-script "$(script "$1" \
"$(click 2000 '300 20')
2600 key alt+s
3200 key esc
3700 state")" || return 1
    has "$1" "bar: popup shown" && has "$1" "bar: popup done" && has "$1" "start closed" &&
        layout "$1" 1 && expect "the keyboard on the window" '[ $keyboard = true ]'
}

# Malformed names of X11 windows harm neither the compositor nor the interface.
case_x11_bad_titles() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & exec python3 tests/clients/x11_titles.py" --input-script "$(script "$1" \
"3500 state
3600 key alt+q
4000 screenshot target/smoke/case_x11_bad_titles.ppm")" || return 1
    has "$1" "titles: long title set" && has "$1" "layout app_id=Oddclient x=" || return 1
    [ "$(pixel target/smoke/case_x11_bad_titles.ppm 10 770)" = eef2f8 ] || { echo "the interface is gone"; return 1; }
}

# The volume follows the keys, the wheel and the menu above the loudspeaker.
case_sound() {
    # Devices of the last report: name, percent, muted, chosen.
    sound() { grep -o 'system Sound(Some.*' "$1" | tail -n1 | grep -oE '(name|percent|muted|chosen): [^,} ]*' | cut -d' ' -f2 | tr -d '"' | paste -sd' ' | sed 's/true/1/g; s/false/0/g'; }
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"3000 key volume-down
3050 key volume-down
3100 key volume-down
3200 move 1057 776
3250 scroll 2
3300 scroll -1
3500 key microphone-mute
3700 screenshot target/smoke/case_sound.ppm
3800 key mute
4100 screenshot target/smoke/case_sound_muted.ppm
$(click 4200 '1057 776')
4900 screenshot target/smoke/case_sound_menu.ppm
$(click 5000 '960 601')
$(click 5300 '1045 528')
5800 screenshot target/smoke/case_sound_menu2.ppm")" || return 1
    [ "$(sound <(sed '/ToggleMute/q;/percent: 83.*percent: 100, muted: true/q' "$1"))" = "speakers 83 0 1 headset 100 0 0 microphone 100 1 1 webcam 100 0 0" ] ||
        { echo "after keys and wheel: $(sound "$1")"; return 1; }
    [[ "$(sound "$1")" =~ ^"speakers 83 1 0 headset "(49|50|51)" 0 1 microphone 100 1 1 webcam 100 0 0"$ ]] || { echo "after the menu: $(sound "$1")"; return 1; }
    [ "$(pixel target/smoke/case_sound_menu.ppm 1190 510)" = eef2f8 ] || { echo "the menu is missing"; return 1; }
}

# type <time> <letters>: a line for each key, 40 ms apart.
type() { local at=$1 i; for ((i = 0; i < ${#2}; i++)); do echo "$((at + i * 40)) key ${2:i:1}"; done; }

# Connecting to a network from the panel, first with a wrong password.
case_network() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"$(click 3000 '1019 776')
3700 screenshot target/smoke/case_network.ppm
$(click 3800 '1000 409')
$(type 4100 flat)
4400 screenshot target/smoke/case_network_password.ppm
4450 key enter
5700 screenshot target/smoke/case_network_failed.ppm
$(type 5800 cassette)
6300 key enter
7500 screenshot target/smoke/case_network_connected.ppm
$(click 7600 '1230 321')
8100 screenshot target/smoke/case_network_off.ppm
8200 key esc
8700 state")" || return 1
    local link='name: "Home", strength: 3, security: Password, known: '
    has "$1" 'failed: Some("Home")' && has "$1" "${link}true, link: Connected" && has "$1" "enabled: false" || return 1
    [ "$(grep -o 'system Network.*' "$1" | tail -n1 | grep -o 'failed: .*')" = "failed: None }) }))" ] || { echo "it still counts as failed"; return 1; }
    ! grep -qE 'cassette|"flat' "$1" || { echo "the password is in the log"; return 1; }
    layout "$1" 1 && expect "the keyboard back on the window" '[ $keyboard = true ]'
}

# Connecting, disconnecting and turning Bluetooth off from its menu.
case_bluetooth() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"$(click 3000 '981 776')
3700 screenshot target/smoke/case_bluetooth.ppm
$(click 3800 '960 618')
$(click 4600 '960 664')
$(click 4900 '960 710')
5900 screenshot target/smoke/case_bluetooth_used.ppm
$(click 6000 '1089 578')
6600 screenshot target/smoke/case_bluetooth_off.ppm
6700 key esc
7200 screenshot target/smoke/case_bluetooth_closed.ppm")" || return 1
    [ "$(pixel target/smoke/case_bluetooth_off.ppm 1089 600)" = eef2f8 ] && [ "$(pixel target/smoke/case_bluetooth_closed.ppm 1089 600)" != eef2f8 ] || { echo "Escape does not close it"; return 1; }
    has "$1" 'name: "Headphones", link: Connecting' && has "$1" 'name: "Speaker", link: None, failed: true' || return 1
    local states
    states=$(grep -o 'system Bluetooth(Some.*' "$1" | tail -n2 | grep -oE '(enabled|link|failed): [A-Za-z]+' | cut -d' ' -f2 | paste -sd' ')
    [ "$states" = "true Connected false None false None false false None false None false None false" ] || { echo "Bluetooth: $states"; return 1; }
}

# The quick settings, opened with the keyboard and then with the mouse.
case_quick() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"3000 key alt+a
3700 screenshot target/smoke/case_quick.ppm
3800 key esc
4200 screenshot target/smoke/case_quick_closed.ppm
4300 state
$(click 4400 '943 776')
$(click 5000 '1000 502')
$(click 5200 '1160 502')
$(click 5400 '1000 566')
$(click 5600 '1155 668')
6200 screenshot target/smoke/case_quick_mouse.ppm
$(click 6300 '943 776')
6900 screenshot target/smoke/case_quick_again.ppm
$(click 7000 '943 776')
$(click 7700 '1080 502')
8400 screenshot target/smoke/case_quick_network.ppm")" || return 1
    local change; for change in 'Network.*enabled: false' 'Bluetooth\(.*enabled: false' '"microphone".*muted: true' 'Brightness\(Some\(7[0-9]\)\)'; do
        grep -qE "system .*$change" "$1" || { echo "missing in log: $change"; return 1; }
    done
    [ "$(pixel target/smoke/case_quick_again.ppm 1100 646)" != eef2f8 ] || { echo "the symbol does not close it"; return 1; }
    [ "$(pixel target/smoke/case_quick_network.ppm 1100 400)" = eef2f8 ] || { echo "no network panel"; return 1; }
    layout "$1" 1 && expect "the keyboard back on the window" '[ $keyboard = true ]'
}

# Notifications on the bus of the session: banners, a button, the panel, and no disturbance.
case_notifications() {
    local out=${1%.log}.out call="gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify"
    rm -f "$out"
    run "$1" --command "$(shell_with "$1" "$PINNED") & gdbus monitor --session --dest org.freedesktop.Notifications >$out & exec foot" --input-script "$(script "$1" \
"3000 run $call Mail 0 foot 'Three new messages' 'Ana: <b>lunch</b> at one?' \"['default', 'Open', 'reply', 'Reply', 'later', 'Later']\" '{}' 20000
3200 run $call Backup 0 '' 'Backup finished' 'All files were copied.' '[]' '{}' 20000
4000 screenshot target/smoke/case_notifications.ppm
4050 state
$(click 4100 '980 700')
4700 screenshot target/smoke/case_notifications_answered.ppm
$(click 4800 '1235 776')
5500 screenshot target/smoke/case_notifications_panel.ppm
$(click 5600 '1230 235')
5800 key esc
6000 run $call Chat 0 '' 'Quiet please' '' '[]' '{}' 20000
6200 run $call Power 0 '' 'Battery empty' 'Save your work.' '[]' \"{'urgency': <byte 2>}\" 20000
7000 screenshot target/smoke/case_notifications_quiet.ppm")" || return 1
    layout "$1" 1 && expect "the keyboard still on the window" '[ $keyboard = true ]' || return 1
    grep -q "ActivationToken (uint32 1, '..*')" "$out" && grep -q "ActionInvoked (uint32 1, 'reply')" "$out" &&
        grep -q "NotificationClosed (uint32 1, uint32 2)" "$out" || { echo "answers: $(tail -n +3 "$out" | tr '\n' ' ')"; return 1; }
    ! grep -q 'lunch' "$1" || { echo "the text is in the log"; return 1; }
    local places; places=$(for y in 500 632; do pixel target/smoke/case_notifications.ppm 1100 $y; pixel target/smoke/case_notifications_quiet.ppm 1100 $y; done | paste -sd' ')
    [[ "$places" =~ ^eef2f8\ [^e]*\ eef2f8\ eef2f8$ ]] || { echo "banners: $places"; return 1; }
}

# The settings application, whose changes the interface takes over at once.
case_settings() {
    local dir=${1%.log}.config system="DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent PULSE_SERVER=unix:/nonexistent"
    mkdir -p "$dir/Pictures"
    # A red picture.
    python3 -I -c 'import struct, sys, zlib
part = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
size = struct.pack(">2I5B", 32, 20, 8, 2, 0, 0, 0)
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", size) + part(b"IDAT", zlib.compress((b"\0" + b"\xc0\x20\x20" * 32) * 20)) + part(b"IEND", b""))' "$dir/Pictures/red.png"
    run "$1" --command "$(shell_with "$1" "# mine
$PINNED") & sleep 0.5; exec env -u RUST_LOG $system HOME=$dir XDG_CONFIG_HOME=$dir target/debug/winux-settings" --input-script "$(script "$1" \
"2500 screenshot target/smoke/case_settings.ppm
$(click 2600 '270 285')
3600 screenshot target/smoke/case_settings_picture.ppm
$(click 3700 '452 131')
6200 screenshot target/smoke/case_settings_color.ppm
$(click 6300 '100 90')
$(click 6700 '300 168')
7500 screenshot target/smoke/case_settings_taskbar.ppm")" || return 1
    local colors; colors=$(for name in "" _picture _color; do pixel target/smoke/case_settings$name.ppm 1270 10; done | paste -sd' ')
    [[ "$colors" =~ ^2[0-9a-f]{5}\ c02020\ [ab][0-9a-f]{5}$ ]] || { echo "wallpaper: $colors"; return 1; }
    [ "$(pixel target/smoke/case_settings.ppm 24 776)" = eef2f8 ] && [ "$(pixel target/smoke/case_settings_taskbar.ppm 22 772)" != eef2f8 ] || { echo "the taskbar did not move"; return 1; }
    grep -qx '# mine' "$dir/winux/config.toml" && grep -q 'alignment = "left"' "$dir/winux/config.toml" && ! grep -q image "$dir/winux/config.toml" || { echo "the file: $(cat "$dir/winux/config.toml")"; return 1; }
}

# The settings application opened from quick settings, with sound and network.
case_settings_system() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"3000 key alt+a
$(click 3500 '1236 710')
5200 state
$(click 5300 '100 158')
5900 screenshot target/smoke/case_settings_sound.ppm
$(click 6000 '100 194')
6600 screenshot target/smoke/case_settings_network.ppm
$(click 6700 '400 217')
$(type 7000 cassette)
7500 key enter
8700 screenshot target/smoke/case_settings_connected.ppm
$(click 8800 '100 230')
9300 screenshot target/smoke/case_settings_about.ppm
$(click 9400 '870 48')
10100 state")" || return 1
    layout "$1" 2 && [ $focused = true ] && [ $w = 860 ] || { echo "the window did not open"; return 1; }
    [ "$(grep -c 'layout app_id=org.winux.Settings' "$1")" = 1 ] || { echo "the window did not close"; return 1; }
    has "$1" 'name: "Home", strength: 3, security: Password, known: true, link: Connected' || return 1
    ! grep -q cassette "$1" || { echo "the password is in the log"; return 1; }
}

# A notification must not cover an open panel, where the user may be about to click.
case_notification_above_panel() {
    local call="gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify"
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"$(click 3000 '1019 776')
3700 screenshot target/smoke/case_notification_above_panel_before.ppm
3800 run $call Mail 0 foot Hello Text '[]' '{}' 20000
4800 screenshot target/smoke/case_notification_above_panel.ppm")" || return 1
    [ "$(pixel target/smoke/case_notification_above_panel_before.ppm 1100 230)" != eef2f8 ] &&
        [ "$(pixel target/smoke/case_notification_above_panel.ppm 1100 230)" = eef2f8 ] || { echo "no banner above the panel"; return 1; }
    cmp <(tail -c $((1280 * 3 * 480)) target/smoke/case_notification_above_panel_before.ppm | head -c $((1280 * 3 * 400))) \
        <(tail -c $((1280 * 3 * 480)) target/smoke/case_notification_above_panel.ppm | head -c $((1280 * 3 * 400))) || { echo "the panel is covered"; return 1; }
}

# All services crash while a panel is open, and come back.
case_services_crash() {
    local fake="python3 tests/fake_system.py ${1%.log}.system"
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"$(click 3000 '1019 776')
3600 run $fake crash
4600 screenshot target/smoke/case_services_crash.ppm
4650 state
4700 run $fake restart
8500 screenshot target/smoke/case_services_back.ppm
8600 key alt+a
9300 screenshot target/smoke/case_services_panel.ppm")" || return 1
    local kind last; for kind in Battery Network Bluetooth Sound; do
        last=$(grep -oE "system $kind\((None|Some)" "$1" | uniq | tail -n3 | grep -oE 'None|Some' | paste -sd' ')
        [ "$last" = "Some None Some" ] || { echo "$kind: $last"; return 1; }
    done
    layout "$1" 1 && expect "the keyboard back on the window" '[ $keyboard = true ]' || return 1
    [ "$(pixel target/smoke/case_services_crash.ppm 1100 400)" != eef2f8 ] || { echo "the network panel is still open"; return 1; }
}

# run-shell.sh must not enter a later session whose socket has the same name.
case_restart_other_session() {
    local dir=${1%.log}.run bind='import socket, sys; socket.socket(socket.AF_UNIX).bind(sys.argv[1])'
    rm -rf "$dir"; mkdir -p "$dir"
    # Stands in for the interface: while it runs, one session ends and another begins.
    printf '#!/bin/bash\ncd %q\necho start >>starts\nrm s\npython3 -I -c %q s\nexit 1\n' "$dir" "$bind" >"$dir/shell"
    chmod +x "$dir/shell"
    (cd "$dir" && python3 -I -c "$bind" s) || return 1
    XDG_RUNTIME_DIR=$dir WAYLAND_DISPLAY=s timeout 10 scripts/run-shell.sh "$dir/shell" >"$1" 2>&1
    [ "$(wc -l <"$dir/starts")" = 1 ] || { echo "started $(wc -l <"$dir/starts") times"; return 1; }
}

# The battery is beside the clock, changes with its state, and goes when there is none.
case_battery() {
    local change="python3 tests/fake_system.py ${1%.log}.system battery"
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"3000 screenshot target/smoke/case_battery.ppm
3050 run $change 1 97 yes
3700 screenshot target/smoke/case_battery_charging.ppm
3750 run $change 2 15 yes
4400 screenshot target/smoke/case_battery_low.ppm
4450 run $change 0 0 no
5100 screenshot target/smoke/case_battery_none.ppm")" || return 1
    has "$1" "Battery(Some(Battery { percent: 80, plugged: false }))" && has "$1" "percent: 97, plugged: true" || return 1
    local name colors=; for name in "" _charging _low _none; do
        colors+=" $(python3 -I -c 'import sys
data = open(sys.argv[1], "rb").read(); start = data.index(b"\n") + 1
row = lambda y: [data[start + (y * 1280 + x) * 3:][:3].hex() for x in range(1086, 1106)]
seen = {color for y in range(764, 790) for color in row(y)}
print("".join(name for name, color in (("k", "1b1b1b"), ("g", "2e8b3d"), ("r", "c42b1c")) if color in seen) or "-")' target/smoke/case_battery$name.ppm)"
    done
    # The symbol moves by some pixels with the font of the clock.
    # Without a battery, the symbol of the network with its red cross moves there.
    [ "$colors" = " k kg kr r" ] || { echo "battery colors:$colors"; return 1; }
}

# The brightness keys change the screen, through the service of the system.
case_brightness_keys() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
'3000 key brightness-up
3300 key brightness-up
3600 key brightness-down
4000 state')" || return 1
    [ "$(grep -o 'system Brightness(Some([0-9]*' "$1" | grep -o '[0-9]*$' | xargs)" = "50 55 60 55" ] &&
        [ "$(cat "${1%.log}.system/backlight/screen/brightness")" = 550 ] || { echo "wrong brightness"; return 1; }
}

case_taskbar_list() {
    run "$1" --command "$(shell_with "$1" "$PINNED") & foot & exec foot" --input-script "$(script "$1" \
"$(click 2000 '640 776')
2800 screenshot target/smoke/case_taskbar_list.ppm
2900 state
$(click 3000 '640 685')
3700 state")" || return 1
    layout "$1" 2 && expect "the newer window in front" '[ $x$focused = 32true ]' || return 1
    layout "$1" 4 && expect "the older window in front" '[ $x$focused = 0true ]'
}

case_foot()      { run "$1" --command foot && has "$1" "window mapped app_id=foot"; }
case_alacritty() { run "$1" --command alacritty && has "$1" "window mapped app_id=Alacritty"; }

case_client_killed() {
    run "$1" --command 'echo $$ >target/smoke/killed.pid; exec foot' \
        --input-script "$(script "$1" '1000 run kill -9 $(cat target/smoke/killed.pid)')" &&
        has "$1" "window closed app_id=foot"
}

case_killed_mid_drag() {
    run "$1" --command 'echo $$ >target/smoke/drag.pid; exec foot' --input-script "$(script "$1" \
'500 down alt
600 move 100 100
700 press left
800 move 150 150
900 run kill -9 $(cat target/smoke/drag.pid)
1400 move 200 200
1500 release left
1600 up alt
1700 run foot --app-id=second')" &&
        has "$1" "window closed app_id=foot" && has "$1" "window mapped app_id=second"
}

case_drag_moves() {
    run "$1" --command foot --input-script "$(script "$1" \
'400 state
500 down alt
600 move 100 100
700 press left
800 move 200 180
900 move 300 250
1000 release left
1100 up alt
1500 state')" || return 1
    layout "$1" 1 && local x0=$x y0=$y w0=$w h0=$h && layout "$1" 2 &&
        expect "a move by 200,150" '[ $x = $((x0 + 200)) ] && [ $y = $((y0 + 150)) ]' &&
        expect "an unchanged size" '[ $w = $w0 ] && [ $h = $h0 ]'
}

# Grows from the bottom right, then shrinks far past the minimum from the top left.
case_drag_resizes() {
    run "$1" --command foot --input-script "$(script "$1" \
'400 state
500 down alt
600 move 500 400
700 press right
800 move 600 460
900 release right
1500 state
1600 move 20 20
1700 press right
1800 move 1100 700
1900 release right
2000 up alt
2800 state')" || return 1
    layout "$1" 1 && local w0=$w h0=$h && layout "$1" 2 &&
        expect "growth of about 100x60" '[ $((w - w0)) -ge 80 ] && [ $((w - w0)) -le 100 ] && [ $((h - h0)) -ge 30 ]' &&
        local right=$((x + w)) bottom=$((y + h)) w1=$w && layout "$1" 3 &&
        expect "a smaller window" '[ $w -lt $w1 ] && [ $w -gt 0 ]' &&
        expect "right and bottom edges to stay at $right,$bottom" '[ $((x + w)) = $right ] && [ $((y + h)) = $bottom ]'
}

case_maximize_keys() {
    run "$1" --command foot --input-script "$(script "$1" \
'400 state
500 key alt+shift+m
1200 state
1300 key alt+shift+m
2000 state')" || return 1
    layout "$1" 1 && local w0=$w h0=$h x0=$x && layout "$1" 2 &&
        expect "a maximized window" '[ $maximized = true ] && [ $x = 0 ] && [ $w -gt $w0 ]' && layout "$1" 3 &&
        expect "the original geometry" '[ $maximized = false ] && [ $w = $w0 ] && [ $h = $h0 ] && [ $x = $x0 ]'
}

# Dragging a maximized window restores it under the pointer.
case_drag_unmaximizes() {
    run "$1" --command foot --input-script "$(script "$1" \
'400 state
500 key alt+shift+m
1100 down alt
1200 move 600 10
1300 press left
1400 move 620 110
1500 release left
1600 up alt
2200 state')" || return 1
    layout "$1" 1 && local w0=$w && layout "$1" 2 &&
        expect "a restored window under the pointer" '[ $maximized = false ] && [ $w = $w0 ] && [ $x -lt 620 ] && [ $((x + w)) -gt 620 ]'
}

case_minimize_restore_close() {
    run "$1" --command foot --input-script "$(script "$1" \
'500 key alt+shift+n
900 state
1000 key alt+shift+u
1400 state
1500 key alt+shift+q')" || return 1
    has "$1" "layout empty" && layout "$1" 1 && has "$1" "window closed app_id=foot"
}

case_focus_next() {
    run "$1" --command 'foot --app-id=one' --input-script "$(script "$1" \
'200 run foot --app-id=two
2500 state
2600 key alt+shift+j
3000 state')" || return 1
    has "$1" "layout app_id=two x=32 y=32" &&
        grep -o 'layout app_id=[a-z]*.*focused=true' "$1" | grep -o 'app_id=[a-z]*' | paste -sd' ' | grep -qx 'app_id=two app_id=one' || { echo "wrong focus order"; return 1; }
}

case_quit_key() {
    run "$1" --command foot --exit-after 15 --input-script "$(script "$1" '500 key alt+shift+e')" &&
        has "$1" "quit requested"
}

# max_frames <log> <limit>
max_frames() {
    local n; n=$(grep -oE 'frames=[0-9]+' "$1" | cut -d= -f2)
    [ -n "$n" ] && [ "$n" -ge 1 ] && [ "$n" -le "$2" ] || { echo "drew ${n:-an unknown number of} frames, allowed 1 to $2"; return 1; }
}

case_idle() { run "$1" --exit-after 8 --no-xwayland && max_frames "$1" 10; }
case_idle_client() { run "$1" --exit-after 8 --command foot && max_frames "$1" 30; }

# A busy client must keep drawing: redraw on demand may not lose frame callbacks.
case_busy_client() {
    run "$1" --exit-after 8 --command "foot sh -c 'while :; do echo \$RANDOM; sleep 0.05; done'" || return 1
    local n; n=$(grep -oE 'frames=[0-9]+' "$1" | cut -d= -f2)
    [ "${n:-0}" -ge 60 ] || { echo "only ${n:-0} frames for a busy client"; return 1; }
}

case_scale() {
    run "$1" --scale 1.5 --command foot && has "$1" "window mapped app_id=foot" &&
        has "$1" "preferred_scale=1.5"
}

BAR=target/debug/examples/layer_bar

# A 40 px bar at the top: maximized windows stop at it, its popup opens on a click and closes on a
# click elsewhere, and that click alone returns the keyboard to the window.
case_layer() {
    run "$1" --command "$BAR & exec foot" --input-script "$(script "$1" \
'800 key alt+shift+m
1500 state
1600 move 300 20
1700 press left
1750 release left
2200 screenshot target/smoke/case_layer.ppm
2300 move 600 500
2400 press left
2450 release left
2900 state')" || return 1
    has "$1" "work_area=0,40," && layout "$1" 1 &&
        expect "a maximized window below the bar" '[ $maximized = true ] && [ $y = 40 ]' &&
        has "$1" "bar: popup shown at 300,40" && has "$1" "bar: popup done" &&
        has "$1" "bar: keyboard entered bar" && layout "$1" 2 && expect "the keyboard back on foot" '[ $keyboard = true ]'
}

# A panel closes its own menu, as Start does after launching something: the window can be typed in.
case_layer_closes_menu() {
    run "$1" --command "$BAR & exec foot" --input-script "$(script "$1" \
'800 move 300 20
900 press left
950 release left
1500 key c
2000 state')" || return 1
    has "$1" "bar: popup closed by key" && layout "$1" 1 && expect "the keyboard back on foot" '[ $keyboard = true ]'
}

# A clicked panel gives the keyboard up when another window is opened or chosen.
case_layer_new_window() {
    run "$1" --command "$BAR & exec foot" --input-script "$(script "$1" \
'800 move 300 20
900 press right
950 release right
1200 state
1300 run foot --app-id=second
2200 state
2300 press right
2350 release right
2600 key alt+shift+j
2900 state')" || return 1
    layout "$1" 1 && expect "the keyboard on the bar" '[ $keyboard = false ]' &&
        layout "$1" 3 && expect "the keyboard on the new window" '[ $focused = true ] && [ $keyboard = true ]' &&
        layout "$1" 5 && expect "the keyboard on the chosen window" '[ $focused = true ] && [ $keyboard = true ]'
}

# Alt+Tab on the host: Alt is released while another program has the keyboard.
case_host_unfocus() {
    run "$1" --command foot --input-script "$(script "$1" \
'500 down alt
600 unfocus-host
700 move 200 100
800 press left
900 move 400 300
1000 release left
1300 state')" || return 1
    layout "$1" 1 && expect "a plain drag not to move the window" '[ $x = 0 ] && [ $y = 0 ]'
}

# Resizing upwards stops at the top of the screen, so the title bar stays in reach.
case_resize_top() {
    run "$1" --command foot --input-script "$(script "$1" \
'500 down alt
600 move 200 100
700 press left
800 move 200 150
900 release left
1000 press right
1100 move 200 5
1200 release right
1300 up alt
1800 state')" || return 1
    layout "$1" 1 && expect "the top edge on screen" '[ $y -ge 0 ] && [ $y -le 20 ]'
}

# The bar goes away: its space is given back.
case_layer_killed() {
    run "$1" --command "$BAR & echo \$! >target/smoke/bar.pid; exec foot" --input-script "$(script "$1" \
'500 key alt+shift+m
1200 state
1300 run kill -9 $(cat target/smoke/bar.pid)
2000 state')" || return 1
    layout "$1" 1 && expect "a window below the bar" '[ $y = 40 ]' && local h1=$h && layout "$1" 2 &&
        expect "a window using the whole output" '[ $y = 0 ] && [ $h = $((h1 + 40)) ]'
}

# The overlay layer stays above the top layer, whichever was created first.
case_layer_order() {
    run "$1" --command "$BAR overlay & sleep 0.5; $BAR cover & sleep 0.5; exec foot" \
        --input-script "$(script "$1" '500 screenshot target/smoke/case_layer_order.ppm')" || return 1
    local pixel; pixel=$(tail -c +17 target/smoke/case_layer_order.ppm | head -c 3 | od -An -tu1 | xargs)
    [ "$pixel" = "255 0 0" ] || { echo "expected the red overlay on top, got pixel $pixel"; return 1; }
}

# The host window shrinks: maximized windows refit, others stay reachable (unit tested in winux-wm).
case_host_resize() {
    run "$1" --command foot --input-script "$(script "$1" \
'500 key alt+shift+m
1200 state
1300 resize-host 800 552
2200 state')" || return 1
    layout "$1" 1 && local w1=$w && layout "$1" 2 &&
        expect "a maximized window that shrank from $w1 to 800x552" '[ $maximized = true ] && [ $w = 800 ] && [ $h = 552 ]'
}

TK="exec python3 tests/clients/x11.py"

case_x11() {
    run "$1" --command 'env -u WAYLAND_DISPLAY alacritty' && has "$1" "window mapped app_id=Alacritty x11"
}

# Keyboard, pointer, menus and resizing reach an X11 application.
case_x11_input() {
    run "$1" --command "$TK" --input-script "$(script "$1" \
'600 state
700 key v
800 move 150 120
900 press left
950 release left
1200 move 20 44
1300 press left
1350 release left
1900 screenshot target/smoke/case_x11_input.ppm
2000 move 40 68
2100 press left
2150 release left
2500 key alt+shift+m
3200 state')" || return 1
    has "$1" "window mapped app_id=Tkclient x11" && has "$1" "tk: key v" && has "$1" "tk: click" &&
        has "$1" "tk: menu opened" && has "$1" "tk: menu item chosen" &&
        layout "$1" 1 && expect "keyboard focus" '[ $keyboard = true ]' &&
        layout "$1" 2 && expect "a maximized window" '[ $maximized = true ] && [ $w = 1280 ]' &&
        has "$1" "tk: size 1280x"
}

# Moving and resizing an X11 window. The top left drag must not move the bottom right corner.
case_x11_drag() {
    run "$1" --command "$TK" --input-script "$(script "$1" \
'600 state
700 down alt
800 move 150 100
900 press left
1000 move 350 250
1100 release left
1200 state
1300 move 220 170
1400 press right
1500 move 180 150
1600 release right
1700 up alt
2200 state')" || return 1
    layout "$1" 1 && local x0=$x y0=$y && layout "$1" 2 &&
        expect "a move by 200,150" '[ $x = $((x0 + 200)) ] && [ $y = $((y0 + 150)) ]' &&
        local right=$((x + w)) bottom=$((y + h)) w1=$w && layout "$1" 3 &&
        expect "40 px more width" '[ $w = $((w1 + 40)) ]' &&
        expect "right and bottom edges to stay at $right,$bottom" '[ $((x + w)) = $right ] && [ $((y + h)) = $bottom ]'
}

# Closing the last X11 window must not end X11 support.
case_x11_reopen() {
    run "$1" --command "echo \$\$ >target/smoke/reopen.pid; $TK" --input-script "$(script "$1" \
"600 run kill -9 \$(cat target/smoke/reopen.pid)
1800 run $TK
3500 state")" || return 1
    [ "$(grep -c 'window mapped app_id=Tkclient x11' "$1")" = 2 ] || { echo "the second window did not open"; return 1; }
}

case_x11_missing() {
    local bin=$LOGS/bin; mkdir -p "$bin"; ln -sf "$(command -v sh)" "$(command -v foot)" "$bin/"
    PATH=$bin run_without_x11 "$1" && has "$1" "xwayland unavailable" && has "$1" "window mapped app_id=foot"
}
run_without_x11() {
    /usr/bin/timeout 20 "$BIN" --exit-after 4 --command foot >"$1" 2>&1
}

# Xwayland dies: its windows close, Wayland windows and the compositor carry on. Matched by parent
# process, since the host desktop has an Xwayland of its own.
case_x11_dies() {
    local ALLOW_ERRORS=1 # Losing the X server is reported as an error, as it should be.
    run "$1" --command "foot & $TK" --input-script "$(script "$1" \
'1500 run pkill -9 -P $PPID Xwayland
2500 state')" || return 1
    has "$1" "window closed app_id=Tkclient" && has "$1" "xwayland unavailable" && layout "$1" 1 &&
        has "$1" "layout app_id=foot" && ! grep -q 'layout app_id=Tkclient' "$1"
}

# Copy in one kind of application, paste in the other, in both directions.
case_x11_clipboard() {
    rm -f target/smoke/clipboard.txt
    run "$1" --command "foot python3 tests/clients/terminal_clipboard.py target/smoke/clipboard.txt" \
        --input-script "$(script "$1" \
"300 key c
700 run $TK
2200 key v
2700 key c
3000 key alt+shift+j
3300 key v
4000 state")" || return 1
    has "$1" "tk: clipboard wayland-text" && has target/smoke/clipboard.txt "terminal: clipboard x11-text"
}

EXAMPLES=$PWD/target/debug/examples

# A taskbar sees windows appear, change and close, and can control them.
case_taskbar() {
    local do="$EXAMPLES/toplevels"
    run "$1" --command "foot --title=One --app-id=one & sleep 0.5; $do watch & exec foot --title=Two --app-id=two" \
        --input-script "$(script "$1" \
"1000 run $do activate one
1400 state
1500 run $do minimize one
1900 state
2000 run $do maximize two
2400 state
2500 run $do activate one
2900 state
3000 run $do unmaximize two
3400 state
3500 run $do close two
4200 state")" || return 1
    has "$1" "toplevel one title=[One] states=[activated]" && has "$1" "toplevel one title=[One] states=[minimized]" &&
        has "$1" "toplevel two title=[Two] states=[maximized+activated]" && has "$1" "toplevel two closed" &&
        [ "$(grep -o 'layout app_id=[a-z]*' "$1" | cut -d= -f2 | paste -sd' ')" = "two one two two two one two one one" ] ||
        { echo "wrong windows: $(grep -o 'layout app_id=[a-z]*' "$1" | cut -d= -f2 | paste -sd' ')"; return 1; }
}

# X11 windows appear in the taskbar as well.
case_taskbar_x11() {
    run "$1" --command "$EXAMPLES/toplevels watch & $TK" --input-script "$(script "$1" \
"1000 run $EXAMPLES/toplevels close Tkclient
2000 state")" || return 1
    has "$1" "toplevel Tkclient title=[tkclient] states=[activated]" && has "$1" "toplevel Tkclient closed" && has "$1" "layout empty"
}

# An application may come to the front only as a result of user input.
case_activation() {
    run "$1" --command "$EXAMPLES/activation" --input-script "$(script "$1" \
'600 state
700 key v
1000 state
1100 key c
1400 state')" || return 1
    layout "$1" 2 && expect "the second window in front" '[ $focused = true ]' &&
        layout "$1" 4 && expect "no change without user input" '[ $focused = true ]' &&
        grep -o 'layout app_id=.*' "$1" | tail -1 | grep -q 'app_id=first .*keyboard=true' || { echo "the first window did not come to the front"; return 1; }
}

# Fullscreen covers panels too, and leaving it restores the window.
case_fullscreen() {
    run "$1" --command "$BAR & exec foot -o key-bindings.fullscreen=F11" --input-script "$(script "$1" \
'600 state
700 key f11
1300 state
1400 screenshot target/smoke/case_fullscreen.ppm
1500 key f11
2100 state')" || return 1
    layout "$1" 1 && local w0=$w h0=$h && layout "$1" 2 &&
        expect "a window covering the screen" '[ $x,$y,$w,$h = 0,0,1280,800 ]' &&
        layout "$1" 3 && expect "the old size below the bar" '[ $y = 40 ] && [ $w = $w0 ] && [ $h = $h0 ]' &&
        expect "no bar in the picture" '[ "$(pixel target/smoke/case_fullscreen.ppm 700 10)" != 2060c0 ]'
}

case_fullscreen_x11() {
    run "$1" --command "$TK" --input-script "$(script "$1" \
'600 key e
1500 state
1600 key e
2500 state')" || return 1
    layout "$1" 1 && expect "a window covering the screen" '[ $x,$y,$w,$h = 0,0,1280,800 ]' && has "$1" "tk: size 1280x" &&
        layout "$1" 2 && expect "the old size" '[ $w = 300 ]'
}

# A dialog opens in the middle of its window.
case_dialog() {
    run "$1" --command "$EXAMPLES/activation dialog" --input-script "$(script "$1" '600 state')" || return 1
    layout "$1" 2 && expect "a centered dialog" '[ $x,$y,$w = 100,100,200 ]'
}

# Applications choose the pointer's shape, by name or by picture.
case_cursor() {
    run "$1" --command "foot & exec python3 tests/clients/x11.py" --input-script "$(script "$1" \
'1500 move 650 450
2000 move 150 150
2300 screenshot target/smoke/case_cursor.ppm
2500 move 1200 700')" || return 1
    has "$1" "cursor=text" && has "$1" "cursor=picture" && has "$1" "cursor=default"
}

# The click that closes a menu also reaches the window that was clicked.
case_menu_click_through() {
    run "$1" --command "$BAR & foot --app-id=one & sleep 0.7; exec foot --app-id=two" --input-script "$(script "$1" \
'1500 state
1600 move 900 20
1700 press left
1750 release left
2200 move 10 200
2300 press left
2350 release left
2800 state')" || return 1
    layout "$1" 2 && expect "two on top first" '[ $focused = true ]' && has "$1" "bar: popup done" &&
        grep -o 'layout app_id=.*' "$1" | tail -1 | grep -q 'app_id=one .*keyboard=true' || { echo "the clicked window did not get the keyboard"; return 1; }
}

# An X11 application cannot take over a drag that began in another window.
case_x11_foreign_drag() {
    run "$1" --command "foot & exec python3 tests/clients/x11_grabber.py" --input-script "$(script "$1" \
'600 state
1000 move 500 400
1050 press left
2600 move 700 500
2700 release left
3000 state')" || return 1
    has "$1" "grabber: asked to be moved" &&
        [ "$(grep -o 'app_id=Grabber x=[0-9]* y=[0-9]*' "$1" | sort -u | wc -l)" = 1 ] || { echo "the X11 window moved"; return 1; }
}

# Title bars of our own: the window grows by 32 and the buttons work. foot lets us draw them.
case_title_bar() {
    run "$1" --command foot --input-script "$(script "$1" \
"900 state
1000 move 400 16
1050 press left
1100 move 460 66
1150 release left
1300 state
$(click 1900 '500 66')
$(click 2050 '500 66')
2500 state
$(click 2600 '1210 16')
3100 state
$(click 3200 '1165 16')
3500 state")" || return 1
    grep -q 'layout app_id=foot.*bar=true' "$1" || { echo "no title bar"; return 1; }
    layout "$1" 1 && local x0=$x y0=$y w0=$w h0=$h && layout "$1" 2 &&
        expect "a move by 60,50" "[ $x,$y,$w,$h = $((x0 + 60)),$((y0 + 50)),$w0,$h0 ]" &&
        layout "$1" 3 && expect "maximized by a double click" '[ $x,$y,$w,$h,$maximized = 0,0,1280,800,true ]' &&
        layout "$1" 4 && expect "restored by the button" "[ $x,$y,$w,$h,$maximized = $((x0 + 60)),$((y0 + 50)),$w0,$h0,false ]"
}

# Minimizing and closing with the buttons. A button left before the release does nothing.
case_title_bar_buttons() {
    run "$1" --command "foot --app-id=one & sleep 0.7; exec foot --app-id=two" --input-script "$(script "$1" \
"1600 key alt+shift+m
2000 state
2100 move 1257 16
2150 press left
2200 move 600 400
2250 release left
2400 state
$(click 2500 '1165 16')
2900 state
3000 key alt+shift+n
3200 state")" || return 1
    [ "$(grep -c 'window closed' "$1")" = 0 ] || { echo "a button worked that was left again"; return 1; }
    [ "$(focus_order "$1")" = "two two one" ] && has "$1" "layout empty" || { echo "focus went $(focus_order "$1")"; return 1; }
}

case_title_bar_close() {
    run "$1" --command foot --input-script "$(script "$1" \
"900 key alt+shift+m
$(click 1500 '1257 16')
2000 state")" || return 1
    has "$1" "window closed app_id=foot" && has "$1" "layout empty"
}

# The border outside the window can be dragged, and the application learns its new size.
case_title_bar_resize() {
    run "$1" --command foot --input-script "$(script "$1" \
"900 state
1000 move 703 300
1050 press left
1100 move 803 300
1150 release left
1600 state")" || return 1
    has "$1" "cursor=ew-resize" && layout "$1" 1 && local w0=$w && layout "$1" 2 &&
        expect "about 100 wider" "[ \$w -gt $((w0 + 80)) ] && [ \$w -le $((w0 + 100)) ]"
}

# Colors: with and without focus, and the close button under the pointer.
case_title_bar_colors() {
    run "$1" --command "foot --app-id=one & sleep 0.7; exec foot --app-id=two" --input-script "$(script "$1" \
"1500 key alt+shift+m
2000 move 1235 16
2300 screenshot target/smoke/case_title_bar_colors.ppm
2400 key alt+shift+m
2700 screenshot target/smoke/case_title_bar_colors2.ppm
2800 state")" || return 1
    local shot=target/smoke/case_title_bar_colors colors
    colors="$(pixel $shot.ppm 900 16) $(pixel $shot.ppm 1240 6) $(pixel ${shot}2.ppm 20 5)"
    [ "$colors" = "eef2f8 c42b1c f7f8fa" ] || { echo "colors: $colors"; return 1; }
    grep -q 'title drawn' "$1" || { echo "no title"; return 1; }
}

# Whoever draws a title bar alone keeps it. GTK asks through the protocol of KDE.
case_title_bar_choice() {
    run "$1" --command "foot -o csd.preferred=client --app-id=own & sleep 0.5; exec python3 tests/clients/gtk3.py" \
        --input-script "$(script "$1" "3000 state")" || return 1
    grep -q 'app_id=own .*bar=false' "$1" || { echo "a second title bar"; return 1; }
    grep -q 'app_id=gtk-plain .*bar=true' "$1" || { echo "no title bar for GTK"; return 1; }
    grep -q 'app_id=gtk-header .*bar=false' "$1" || { echo "a second title bar for GTK"; return 1; }
}

# X11 programs get a title bar unless they or the kind of their window forbid it.
case_title_bar_x11() {
    run "$1" --command "exec python3 tests/clients/x11_frames.py" --input-script "$(script "$1" \
"1200 state
4000 state")" || return 1
    local bars; bars=$(grep -o 'layout app_id=.*' "$1" | sed -E 's/.*app_id=([^ ]*) .* h=([0-9]+) .*bar=(.*)/\1:\2:\3/' | sort | uniq -c | awk '{print $1 $2}' | paste -sd' ')
    [ "$bars" = "2Bare:200:false 2Dialog:232:true 1Later:200:false 1Later:232:true 2Plain:232:true 2Splash:200:false 2Titled:232:true 2Untitled:200:false" ] ||
        { echo "title bars: $bars"; return 1; }
}

# The title bar of an X11 program works, and its picture shows the program below the bar.
case_title_bar_x11_buttons() {
    run "$1" --command "$TK" --input-script "$(script "$1" \
"800 state
1000 screenshot target/smoke/case_title_bar_x11_buttons.ppm
$(click 1100 '231 16')
1700 state
$(click 1800 '1211 16')
2400 state
2500 move 100 16
2550 press left
2600 move 200 76
2650 release left
2900 state
$(click 3000 '377 76')
3600 state")" || return 1
    local shot=target/smoke/case_title_bar_x11_buttons.ppm
    [ "$(pixel $shot 150 5) $(pixel $shot 150 150)" = "eef2f8 208040" ] || { echo "colors $(pixel $shot 150 5) $(pixel $shot 150 150)"; return 1; }
    layout "$1" 1 && local h0=$h && layout "$1" 2 && expect "maximized" '[ $maximized,$w,$h = true,1280,800 ]' &&
        has "$1" "tk: size 1280x" && layout "$1" 3 && expect "the old size" "[ \$maximized,\$w,\$h = false,300,$h0 ]" &&
        layout "$1" 4 && expect "a move by 100,60" "[ \$x,\$y,\$h = 100,60,$h0 ]" &&
        has "$1" "window closed app_id=Tkclient" && has "$1" "layout empty"
}

# A fullscreen window has no title bar, and gets it back.
case_title_bar_fullscreen() {
    run "$1" --command "foot -o key-bindings.fullscreen=F11" --input-script "$(script "$1" \
'900 state
1000 key f11
1500 state
1600 key f11
2100 state')" || return 1
    [ "$(grep -o 'layout.*' "$1" | grep -o 'bar=[a-z]*' | paste -sd' ')" = "bar=true bar=false bar=true" ] || { echo "wrong title bars"; return 1; }
    layout "$1" 1 && local h0=$h && layout "$1" 2 && expect "the whole screen" '[ $h = 800 ]' &&
        layout "$1" 3 && expect "the old size" "[ \$h = $h0 ]"
}

# weather_shell <log> <settings>: the interface with a weather service of our own and an empty cache.
weather_shell() {
    local dir=${1%.log}.config; rm -rf "$dir/cache"; mkdir -p "$dir/cache"
    echo "python3 tests/fake_weather.py ${1%.log}.weather env XDG_CACHE_HOME=$PWD/target/smoke/$(basename "$dir")/cache $(shell_with "$1" "$2")"
}
# type_text <time> <text>: one key every 40 ms.
type_text() {
    local time=$1 text=$2 i key
    for ((i = 0; i < ${#text}; i++)); do
        key=${text:i:1}; [ "$key" != " " ] || key=space
        echo "$((time + i * 40)) key $key"
    done
}

# A forecast in the Start menu. The city is asked for once, and the second time no connection is needed.
case_weather() {
    run "$1" --command "$(weather_shell "$1" "$PINNED") & exec foot" --input-script "$(script "$1" \
"2000 key alt+s
$(type_text 2600 'weather this week')
3500 screenshot target/smoke/case_weather_offer.ppm
3600 key enter
$(type_text 5000 nowhere)
5400 key enter
6000 screenshot target/smoke/case_weather_nowhere.ppm
7000 key ctrl+a
$(type_text 7100 lisboa)
7500 key enter
8300 screenshot target/smoke/case_weather.ppm
9300 key esc
9600 key alt+s
$(type_text 10200 'tempo')
10500 key enter
11300 screenshot target/smoke/case_weather_again.ppm
12300 key esc
12600 state")" || return 1
    local asked; asked=$(paste -sd' ' "${1%.log}.weather")
    [ "$asked" = "/v1/search nowhere /v1/search lisboa /v1/forecast 38.72 /v1/search lisboa /v1/forecast 38.72" ] || { echo "asked: $asked"; return 1; }
    grep -q 'city = "lisboa"' "${1%.log}.config/winux/config.toml" || { echo "the city was not saved"; return 1; }
    [ "$(grep -o 'weather answer=.*' "$1" | paste -sd' ')" = "weather answer=Err(Place) weather answer=Ok(14) weather answer=Ok(14)" ] || { echo "$(grep -o 'weather answer=.*' "$1" | paste -sd' ')"; return 1; }
    ! grep -qi lisboa "$1" || { echo "the city is in the log"; return 1; }
}

# Asking again needs no connection. Escape ends a search that takes long, and programs are still found.
case_weather_cancel() {
    run "$1" --command "$(weather_shell "$1" "$PINNED
weather.city = \"slow\"") & exec foot" --input-script "$(script "$1" \
"2000 key alt+s
$(type_text 2600 'weather in porto')
3300 key enter
4000 key esc
4300 key alt+s
$(type_text 4900 'weather in porto')
5600 key enter
6300 key esc
6600 key alt+s
$(type_text 7200 'weather')
7600 screenshot target/smoke/case_weather_cancel.ppm
$(click 7650 '640 130')
8400 key esc
8700 key alt+s
$(type_text 9300 alac)
9700 key enter
11000 state")" || return 1
    local asked; asked=$(paste -sd' ' "${1%.log}.weather")
    [ "$asked" = "/v1/search porto /v1/forecast 38.72 /v1/search slow cancelled" ] || { echo "asked: $asked"; return 1; }
    has "$1" "window mapped app_id=Alacritty"
}

case_weather_offline() {
    run "$1" --command "WINUX_WEATHER_URL=http://127.0.0.1:1 XDG_CACHE_HOME=$LOGS/no-cache $(shell_with "$1" "$PINNED") & exec foot" \
        --input-script "$(script "$1" \
"2000 key alt+s
$(type_text 2600 'weather in porto')
3400 key enter
4200 screenshot target/smoke/case_weather_offline.ppm")" || return 1
    has "$1" "weather answer=Err(Offline)"
}

# The city in the settings application, which the Start menu then uses without asking.
case_weather_settings() {
    local dir=${1%.log}.config system="DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent PULSE_SERVER=unix:/nonexistent"
    run "$1" --command "$(weather_shell "$1" "$PINNED") & sleep 0.5; exec env -u RUST_LOG $system HOME=$dir XDG_CONFIG_HOME=$dir target/debug/winux-settings" --input-script "$(script "$1" \
"$(click 2500 '100 234')
$(click 3000 '400 126')
$(type_text 3400 braga)
3800 key enter
4500 screenshot target/smoke/case_weather_settings.ppm
4600 key alt+s
$(type_text 5200 weather)
5700 key enter
6700 screenshot target/smoke/case_weather_settings_start.ppm")" || return 1
    grep -q 'city = "braga"' "$dir/winux/config.toml" || { echo "the file: $(cat "$dir/winux/config.toml")"; return 1; }
    [ "$(paste -sd' ' "${1%.log}.weather")" = "/v1/search braga /v1/forecast 38.72" ] || { echo "asked: $(paste -sd' ' "${1%.log}.weather")"; return 1; }
}

# The switch in the settings application changes the taskbar, Start and title bars at once, and is saved.
case_transparency() {
    local dir=${1%.log}.config system="DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent PULSE_SERVER=unix:/nonexistent" shot=target/smoke/case_transparency
    run "$1" --command "$(shell_with "$1" "$PINNED
$OPAQUE") & foot & sleep 1; exec env -u RUST_LOG $system HOME=$dir XDG_CONFIG_HOME=$dir target/debug/winux-settings appearance" --input-script "$(script "$1" \
"4000 screenshot $shot.ppm
5000 state
$(click 5000 '844 138')
6500 screenshot ${shot}_on.ppm
7500 key alt+s
8300 screenshot ${shot}_start.ppm
9300 key esc
$(click 9600 '844 138')
11000 screenshot ${shot}_off.ppm")" || return 1
    local name; for name in "" _on _off; do echo "$(pixel $shot$name.ppm 10 770)"; done | paste -sd' ' >"${1%.log}.colors"
    [[ "$(cat "${1%.log}.colors")" =~ ^eef2f8\ [^e]..... ]] && [[ "$(cat "${1%.log}.colors")" =~ \ eef2f8$ ]] || { echo "taskbar: $(cat "${1%.log}.colors")"; return 1; }
    [ "$(pixel ${shot}_start.ppm 900 700)" != eef2f8 ] || { echo "Start is not transparent"; return 1; }
    grep -q 'transparency = false' "$dir/winux/config.toml" || { echo "not saved"; return 1; }
}

# The right button on the taskbar, on the clock and in the quick settings leads to the settings. The toolkit tells
# where the pointer is only when it moves on a surface, not when it enters, so it moves twice.
case_settings_menu() {
    run "$1" --command "$(shell_with "$1" "$PINNED" fake) & exec foot" --input-script "$(script "$1" \
"2950 move 190 776
3000 move 200 776
3030 press right
3080 release right
3800 screenshot target/smoke/case_settings_menu.ppm
$(click 3900 '200 726')
6500 state
6600 key alt+shift+n
7000 key alt+a
7650 move 1090 660
7700 move 1100 660
7730 press right
7780 release right
8500 screenshot target/smoke/case_settings_menu_quick.ppm
8600 key esc
8850 move 1225 776
8900 move 1235 776
8930 press right
8980 release right
9700 screenshot target/smoke/case_settings_menu_clock.ppm")" || return 1
    has "$1" "window mapped app_id=org.winux.Settings" || return 1
    local place; for place in ":200" "_quick:1100" "_clock:1192"; do
        [ "$(pixel target/smoke/case_settings_menu${place%:*}.ppm ${place#*:} 706)" = eef2f8 ] || { echo "no menu $place"; return 1; }
    done
}

if [ $# -gt 0 ]; then cases=("$@"); else mapfile -t cases < <(compgen -A function case_); fi
# hidden <case>: runs it in a host without a screen, which ends with it.
hidden() {
    local name=winux-test-$$-$1 host result
    weston --backend=headless --renderer=gl --no-config --idle-time=0 --width=2800 --height=1000 --socket="$name" >"$LOGS/$1.host" 2>&1 & host=$!
    for _ in {1..100}; do [ -S "$XDG_RUNTIME_DIR/$name" ] && break; sleep 0.05; done
    if [ -S "$XDG_RUNTIME_DIR/$name" ]; then (unset DISPLAY WAYLAND_SOCKET; export WAYLAND_DISPLAY=$name; "$1" "$LOGS/$1.log"); result=$?
    else echo "weston did not start, see target/smoke/$1.host"; result=1; fi
    kill "$host" 2>/dev/null; wait "$host" 2>/dev/null
    return $result
}
if [ -z "${VISIBLE:-}" ]; then command -v weston >/dev/null || { echo "install weston, or set VISIBLE=1 to see the windows"; exit 1; }; fi
one() { if [ -n "${VISIBLE:-}" ]; then "$1" "$LOGS/$1.log"; else hidden "$1"; fi >"$LOGS/$1.out" 2>&1; }
# Few at a time: more would make timing unreliable on small machines, and slow down whoever works there.
pids=()
for c in "${cases[@]}"; do
    while [ "$(jobs -rp | wc -l)" -ge "${JOBS:-2}" ]; do wait -n 2>/dev/null; done
    one "$c" & pids+=($!)
done
again=()
for i in "${!cases[@]}"; do
    if wait "${pids[$i]}"; then echo "PASS ${cases[$i]}"; else again+=("${cases[$i]}"); fi
done
# Those that failed run once more, with nothing beside them. A defect fails twice, a busy computer does not.
failed=0
for c in "${again[@]}"; do
    first=$(tail -n1 "$LOGS/$c.out")
    if one "$c"; then echo "PASS $c, alone; before: $first"
    else echo "FAIL $c: $(tail -n1 "$LOGS/$c.out") (log: target/smoke/$c.log)"; failed=1; fi
done
exit $failed
