#!/bin/sh
# Turn modules off and on again in a running shell, by writing its config file,
# as the Settings app does. Checks that the shell survives, with no GTK critical
# and no panic, and gets back the same layer windows as at the start.
# Usage: scripts/modules-test.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
# A config of our own: the user's config stays untouched.
export XDG_CONFIG_HOME="$dir/config"
mkdir -p "$XDG_CONFIG_HOME/nirikara"
# A GTK critical stops the shell (a panic already does), so the checks below see it.
export G_DEBUG=fatal-criticals
# dock and background have windows on each screen, clipboard has an island page.
cat >"$dir/check" <<SH
set -eu
layers() { niri msg -j layers | python3 -c 'import json, sys; [print(sorted(l.items())) for l in sorted(json.load(sys.stdin), key=str)]'; }
modules() { printf '[modules]\\ndisabled = [%s]\\n' "\$1" >"$dir/new.toml"; mv "$dir/new.toml" "$XDG_CONFIG_HOME/nirikara/config.toml"; sleep 3; }
layers >"$dir/start"
[ -s "$dir/start" ] || { echo "modules-test: the shell has no window at the start: it stopped or never started" >&2; exit 1; }
modules '"dock", "background", "clipboard"'
layers >"$dir/off"
modules ''
# A window fades out before it goes. niri sends few frames to a window it does not
# show (the overview backdrop), so on a slow machine this can take a few seconds.
for _ in \$(seq 15); do
    layers >"$dir/end"
    ! cmp -s "$dir/start" "$dir/end" || break
    sleep 1
done
echo "modules-test: layer windows at start, with modules off, at end: \$(wc -l <"$dir/start") \$(wc -l <"$dir/off") \$(wc -l <"$dir/end")"
[ -s "$dir/end" ] || { echo "modules-test: the shell stopped: a panic or a GTK critical" >&2; exit 1; }
! cmp -s "$dir/start" "$dir/off" || { echo "modules-test: no window went away" >&2; exit 1; }
diff "$dir/start" "$dir/end" || { echo "modules-test: the windows differ from the start" >&2; exit 1; }
SH
"$root/scripts/headless.sh" "$dir/screenshot.png" --run "sh $dir/check"
