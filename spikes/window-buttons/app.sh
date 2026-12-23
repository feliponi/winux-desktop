#!/usr/bin/env bash
# app.sh <plain|winux> <files|chrome|firefox>: starts a program inside Winux, with or without the test theme.
# Uses temporary profiles and settings. Nothing of the user's is changed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); work=$here/../../target/spike-buttons; mkdir -p "$work"; work=$(cd "$work" && pwd)
state=$work/$1-$2; config=$state/config; rm -rf "$state"; mkdir -p "$config"
if [ "$1" = winux ]; then
    cp -r "$here"/theme/* "$config/"
    export XDG_DATA_DIRS=$here/theme-data:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}
fi
export XDG_CONFIG_HOME=$config GSETTINGS_BACKEND=memory
case $2 in
files) exec nautilus --new-window "$here" ;;
chrome)
    mkdir -p "$state/profile/Default"
    [ "$1" = plain ] || echo '{"extensions":{"theme":{"system_theme":1}}}' >"$state/profile/Default/Preferences"
    exec google-chrome --user-data-dir="$state/profile" --no-first-run --no-default-browser-check --ozone-platform=wayland --password-store=basic about:blank ;;
firefox)
    mkdir -p "$state/profile"
    printf 'user_pref("%s", %s);\n' browser.tabs.inTitlebar 1 browser.aboutwelcome.enabled false datareporting.policy.dataSubmissionEnabled false browser.shell.checkDefaultBrowser false >"$state/profile/user.js"
    if [ "$1" = winux ]; then
        mkdir "$state/profile/chrome"; cp "$here"/firefox/* "$state/profile/chrome/"
        printf 'user_pref("%s", true);\n' toolkit.legacyUserProfileCustomizations.stylesheets svg.context-properties.content.enabled >>"$state/profile/user.js"
    fi
    # The snap needs the session bus of the user to start.
    export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
    exec firefox --no-remote --profile "$state/profile" about:blank ;;
esac
