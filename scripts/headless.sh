#!/bin/sh
# Run the shell in a nested niri session with no screen and no GPU, and save
# a screenshot. For CI: weston gives niri a fake screen, and Mesa renders in
# software. Usage: scripts/headless.sh [screenshot.png [steps...] [command...]]
# A command runs in the session before the screenshot. For a gallery story:
#   scripts/headless.sh quick.png target/debug/nirikara-gallery --story "Quick settings"
# Steps run in order once the shell is up, inside the session (its D-Bus bus,
# niri and display):
#   --do CMD     run a shell command, then wait a second. To open a shell page:
#                --do 'gapplication action dev.nirikara.Shell quick-settings'
#                Keys: --do 'wtype -k Down'. niri: --do 'niri msg action focus-workspace 2'
#                Pointer, in logical pixels: --do 'nirikara-pointer move 960 0',
#                --do 'nirikara-pointer click' (or click right), --do 'nirikara-pointer scroll 3'
#   --shot FILE  take a screenshot now
#   --run CMD    run a shell command outside the session, with its niri
#                socket, and wait for it. The test fails if it fails.
#   --mock NAME  before the session starts, run a fake system service from
#                python-dbusmock, on a system bus of its own: upower,
#                networkmanager, bluez5 or power_profiles_daemon. Repeat it for
#                several. NAME may also be a template file, like
#                scripts/mocks/bolt.py (its header says how to use it).
#                Then give them devices with steps, for example:
#                --do 'gdbus call --system -d org.freedesktop.UPower -o /org/freedesktop/UPower
#                      -m org.freedesktop.DBus.Mock.AddDischargingBattery BAT0 Battery 30.0 3600'
#                --do 'gdbus call --system -d org.freedesktop.NetworkManager
#                      -o /org/freedesktop/NetworkManager
#                      -m org.freedesktop.DBus.Mock.AddWiFiDevice wlan0 wlan0 100'
#                --do 'gdbus call --system -d org.bluez -o / -m org.bluez.Mock.AddAdapter hci0 laptop'
#                The other mock methods are in dbusmock's templates.
#                Notifications need no mock: --do 'notify-send Hello'.
# For example, quick settings in the real shell:
#   scripts/headless.sh shots/qs.png --do 'gapplication action dev.nirikara.Shell quick-settings'
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$(dirname "${1:-.}")"
out=$(realpath "${1:-screenshot.png}")
[ $# -gt 0 ] && shift
logs=$(mktemp -d)
# Steps go to a file, one per line: POSIX sh has no arrays.
mocks=
while [ $# -gt 1 ]; do
    case $1 in
    --mock) mocks="$mocks $2"; shift 2; continue ;;
    --do) printf 'do %s\n' "$2" ;;
    --run) printf 'run %s\n' "$2" ;;
    --shot) mkdir -p "$(dirname "$2")"; printf 'shot %s\n' "$(realpath "$2")" ;;
    *) break ;;
    esac >>"$logs/steps"
    shift 2
done
export LIBGL_ALWAYS_SOFTWARE=1
# A runtime folder of its own: the only Wayland sockets in it are ours, and a
# real session's niri stays out of reach.
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
unset NIRI_SOCKET WAYLAND_DISPLAY
cargo build --manifest-path "$root/Cargo.toml"
# The steps find our tools, such as nirikara-pointer, by name.
PATH=$root/target/debug:$PATH

# Each one in its own process group, so the cleanup also stops their children.
setsid weston --backend=headless --shell=kiosk --socket=headless-host --width=1920 --height=1080 \
    >"$logs/weston.log" 2>&1 &
weston=$!
nested=
app=
mock_pids=
cleanup() {
    for pid in $mock_pids; do kill -- "-$pid" 2>/dev/null; done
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

if [ -n "$mocks" ]; then
    # A bus of our own as the system bus: the mocks never meet the real services.
    DBUS_SYSTEM_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/system-bus
    export DBUS_SYSTEM_BUS_ADDRESS
    setsid dbus-daemon --session --nofork --address="$DBUS_SYSTEM_BUS_ADDRESS" >"$logs/system-bus.log" 2>&1 &
    mock_pids=$!
    wait_for "the system bus" '[ -S "$XDG_RUNTIME_DIR/system-bus" ]'
    for mock in $mocks; do
        setsid python3 -m dbusmock --system --template "$mock" >"$logs/mock-$(basename "$mock").log" 2>&1 &
        mock_pids="$mock_pids $!"
    done
    # The shell must find the services when it starts.
    sleep 2
    for pid in $mock_pids; do kill -0 "$pid" 2>/dev/null || fail "a mock stopped (is python-dbusmock installed?)"; done
fi

# The shell's pid and output, from nested.sh.
export NIRIKARA_SHELL="$logs/shell"
shell_alive() { kill -0 "$(cat "$logs/shell.pid" 2>/dev/null)" 2>/dev/null || fail "the shell stopped"; }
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
if [ -s "$logs/steps" ]; then
    NIRI_SOCKET=$(ls "$XDG_RUNTIME_DIR"/niri.*.sock | head -n 1)
    export NIRI_SOCKET
    while read -r step arg; do
        echo "headless: $step $arg"
        case $step in
        do) niri msg action spawn-sh -- "$arg" || fail "niri msg failed"; sleep 1 ;;
        shot) shell_alive; WAYLAND_DISPLAY=$display grim "$arg" || fail "the screenshot failed" ;;
        run) sh -c "$arg" </dev/null || fail "the step failed" ;;
        esac
    done <"$logs/steps"
fi
[ -z "$app" ] || kill -0 "$app" 2>/dev/null || fail "the command stopped"
shell_alive
WAYLAND_DISPLAY=$display grim "$out" || fail "the screenshot failed"
echo "headless: saved $out"
cat "$logs"/*.log
