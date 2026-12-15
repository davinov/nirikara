#!/bin/sh
# Run the shell in a nested niri session with no screen and no GPU, and save
# a screenshot. For CI: weston gives niri a fake screen, and Mesa renders in
# software. Usage: scripts/headless.sh [screenshot.png]
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=$(realpath "${1:-screenshot.png}")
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
cleanup() {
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
# shortcut: a fixed wait for the shell to draw. Upgrade if the shell gets a "ready" signal.
sleep "${HEADLESS_WAIT:-10}"
kill -0 "$nested" 2>/dev/null || fail "the session stopped"
WAYLAND_DISPLAY=$display grim "$out" || fail "the screenshot failed"
echo "headless: saved $out"
cat "$logs/session.log"
