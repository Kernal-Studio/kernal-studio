#!/bin/sh
# Runs the IDE under Xvfb with a scratch copy of the user's configuration, so that a GUI
# check never touches ~/.config/kernal-studio, and never shows on the user's desktop.
#
#   gui-check.sh start [project_folder] [--release]   build, start Xvfb :99 and the IDE
#   gui-check.sh shot <file.png>                       screenshot of the whole screen
#   gui-check.sh key <xdotool keys…>                   e.g. key ctrl+b   key F5
#   gui-check.sh type <text>                           type text in the focused widget
#   gui-check.sh click <x> <y>                         left click at screen coordinates
#   gui-check.sh log                                   stdout/stderr of the IDE
#   gui-check.sh stop                                  stop the IDE and Xvfb, check the real config
#
# State (scratch config, logs, pids) lives in target/gui-check/. Screen: 1600x1000x24.
# The native file dialogs do not open under Xvfb (desktop portal): open projects from the
# command line instead.
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/../../../.." && pwd)
state="$repo/target/gui-check"
export DISPLAY=:99

real_config="${XDG_CONFIG_HOME:-$HOME/.config}/kernal-studio"

case "${1:-}" in
start)
    shift
    project=
    profile=debug
    for a in "$@"; do
        case "$a" in
            --release) profile=release ;;
            *) project=$(CDPATH= cd -- "$a" && pwd) ;;
        esac
    done
    if [ "$profile" = release ]; then
        (cd "$repo" && cargo build -p c64-ide --release)
    else
        (cd "$repo" && cargo build -p c64-ide)
    fi
    mkdir -p "$state"
    rm -rf "$state/config" "$state/home"
    mkdir -p "$state/config/kernal-studio" "$state/home"
    # Copy what the IDE reads; test-resources are only paths in c64.toml.
    for f in c64.toml doc themes; do
        [ -e "$real_config/$f" ] && cp -r "$real_config/$f" "$state/config/kernal-studio/"
    done
    if [ ! -e "$state/config/kernal-studio/c64.toml" ] && [ -e "$repo/c64.toml" ]; then
        cp "$repo/c64.toml" "$state/config/kernal-studio/c64.toml"
    fi
    [ -e "$real_config/c64.toml" ] && stat -c %Y "$real_config/c64.toml" >"$state/real-mtime"
    if ! xdpyinfo -display :99 >/dev/null 2>&1; then
        Xvfb :99 -screen 0 1600x1000x24 >"$state/xvfb.log" 2>&1 &
        echo $! >"$state/xvfb.pid"
        sleep 1
    fi
    HOME="$state/home" XDG_CONFIG_HOME="$state/config" XDG_DATA_HOME="$state/home/.local/share" \
        "$repo/target/$profile/c64-ide" ${project:+"$project"} >"$state/ide.log" 2>&1 &
    echo $! >"$state/ide.pid"
    sleep 3
    echo "IDE started (pid $(cat "$state/ide.pid")), scratch config in $state/config/kernal-studio"
    ;;
shot)
    [ $# -eq 2 ] || { echo "Usage: $0 shot <file.png>" >&2; exit 2; }
    import -window root "$2"
    echo "$2"
    ;;
key)
    shift
    xdotool key --clearmodifiers "$@"
    ;;
type)
    shift
    xdotool type --delay 30 "$*"
    ;;
click)
    [ $# -eq 3 ] || { echo "Usage: $0 click <x> <y>" >&2; exit 2; }
    xdotool mousemove "$2" "$3" click 1
    ;;
log)
    cat "$state/ide.log"
    ;;
stop)
    for p in ide xvfb; do
        if [ -f "$state/$p.pid" ]; then
            kill "$(cat "$state/$p.pid")" 2>/dev/null || true
            rm -f "$state/$p.pid"
        fi
    done
    if [ -f "$state/real-mtime" ] && [ -e "$real_config/c64.toml" ]; then
        if [ "$(stat -c %Y "$real_config/c64.toml")" != "$(cat "$state/real-mtime")" ]; then
            echo "WARNING: $real_config/c64.toml changed during the check." >&2
            exit 1
        fi
    fi
    echo "Stopped; the user's configuration is unchanged."
    ;;
*)
    sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
