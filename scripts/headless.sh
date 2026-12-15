#!/bin/sh
# Run the shell in a nested niri session with no screen and no GPU, and save
# a screenshot. For CI: weston gives niri a fake screen, and Mesa renders in
# software. Usage: scripts/headless.sh [screenshot.png [command...]]
# A command runs in the session before the screenshot. For a gallery story:
#   scripts/headless.sh quick.png target/debug/nirikara-gallery --story "Quick settings"
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$(dirname "${1:-.}")"
out=$(realpath "${1:-screenshot.png}")
[ $# -gt 0 ] && shift
export LIBGL_ALWAYS_SOFTWARE=1
# A runtime folder of its own: the only Wayland sockets in it are ours, and a
# real session's niri stays out of reach.
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
unset NIRI_SOCKET WAYLAND_DISPLAY
logs=$(mktemp -d)
cargo build --manifest-path "$root/Cargo.toml"

# Each one in its own process group, so the cleanup also stops their children.
setsid weston --backend=headless --socket=headless-host --width=1920 --height=1080 \
    >"$logs/weston.log" 2>&1 &
weston=$!
nested=
app=
cleanup() {
    [ -n "$app" ] && kill -- "-$app" 2>/dev/null
    [ -n "$nested" ] && kill -- "-$nested" 2>/dev/null
    kill -- "-$weston" 2>/dev/null
    rm -rf "$logs" "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT
fail() {
    echo "headless: $1" >&2
    tail -n 50 "$logs"/*.log >&2
    exit 1
}
wait_for() { # $1: what, $2: test
    i=0
    until eval "$2"; do
        i=$((i + 1))
        [ "$i" -lt 30 ] || fail "$1 did not start"
        sleep 1
    done
}
wait_for weston '[ -S "$XDG_RUNTIME_DIR/headless-host" ]'

WAYLAND_DISPLAY=headless-host setsid "$root/scripts/nested.sh" >"$logs/session.log" 2>&1 &
nested=$!
wait_for niri 'display=$(cd "$XDG_RUNTIME_DIR" && ls wayland-* 2>/dev/null | grep -v lock | head -n 1); [ -n "$display" ]'
if [ $# -gt 0 ]; then
    # Its own D-Bus session bus: the gallery is a unique app, and must not reach one that runs on the real bus.
    WAYLAND_DISPLAY=$display GTK_A11Y=none setsid dbus-run-session -- "$@" >"$logs/app.log" 2>&1 &
    app=$!
fi
# shortcut: a fixed wait for the shell to draw. Upgrade if the shell gets a "ready" signal.
sleep "${HEADLESS_WAIT:-10}"
kill -0 "$nested" 2>/dev/null || fail "the session stopped"
[ -z "$app" ] || kill -0 "$app" 2>/dev/null || fail "the command stopped"
WAYLAND_DISPLAY=$display grim "$out" || fail "the screenshot failed"
echo "headless: saved $out"
cat "$logs"/*.log
