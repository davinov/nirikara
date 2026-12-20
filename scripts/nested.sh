#!/bin/sh
# Run the shell in a nested niri window, to test without touching the
# real session. It gets its own D-Bus session bus, so it does not fight
# the running shell for notifications or the tray. Close the window to stop.
#
# Inside the window, Mod is Alt. The shell's shortcuts are the ones from
# Settings > Keyboard (by default Alt+Space launcher, Alt+V clipboard, Alt+S
# quick settings, Alt+N calendar, Alt+Escape power menu, Alt+L lock in demo
# mode: the password is "demo"). Also Alt+Return terminal, Alt+Shift+E quit.
# The shell does not touch the real session's logind here, and its lock
# button and idle lock start the demo lock instead of locking the real session.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml"
bin="$root/target/debug/nirikara"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
# niri drops the output of what it starts: the shell writes its pid and output
# to $NIRIKARA_SHELL.pid and .log. headless.sh reads them.
shell=${NIRIKARA_SHELL:-$dir/shell}

# The nested window is a screen of its own, at scale 1 by default: on a HiDPI
# screen everything looks tiny. Use the scale of the screen it opens on.
scale=$(niri msg -j focused-output 2>/dev/null | grep -o '"scale":[0-9.]*' | cut -d: -f2)

cat "$root/contrib/niri.kdl" > "$dir/config.kdl"
cat >> "$dir/config.kdl" <<KDL
hotkey-overlay { skip-at-startup; }
// Explicit: in the host, Super belongs to the real session.
input { mod-key-nested "Alt"; }
output "winit" { scale ${scale:-1}; }
prefer-no-csd
// Apps started through D-Bus (most GNOME apps) take the bus's environment. The
// private bus was started from the real session, so give it this niri's display.
// No --systemd: the real session's user manager is left alone.
spawn-at-startup "dbus-update-activation-environment" "--all"
// GTK_A11Y=none: there is no accessibility bus in the private D-Bus session.
spawn-sh-at-startup "echo \$\$ >$shell.pid; GTK_A11Y=none NIRIKARA_NESTED=1 exec $bin >>$shell.log 2>&1"
binds {
    Mod+Return { spawn-sh "\${TERMINAL:-ghostty}"; }
    Mod+Shift+E { quit skip-confirmation=true; }
}
// One binds block per file: the shell's are in their own file.
include "binds.kdl"
KDL
# The shell's shortcuts, as the Keyboard page sets them. The lock shortcut
# starts the demo lock: loginctl would lock the real session.
"$root/target/debug/nirikara-settings" --print-binds \
    | sed -e "s|spawn \"loginctl\" \"lock-session\"|spawn \"$root/target/debug/nirikara-lock\" \"--demo\"|" \
          -e "s|spawn \"nirikara-settings\"|spawn \"$root/target/debug/nirikara-settings\"|" \
    > "$dir/binds.kdl"
dbus-run-session niri -c "$dir/config.kdl"
