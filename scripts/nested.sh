#!/bin/sh
# Run the shell in a nested niri window, to test without touching the
# real session. It gets its own D-Bus session bus, so it does not fight
# noctalia for notifications or the tray. Close the window to stop.
#
# Inside the window, Mod is Alt:
#   Alt+Space launcher, Alt+S quick settings, Alt+N calendar,
#   Alt+Escape power menu, Alt+Return terminal, Alt+Shift+E quit.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml"
bin="$root/target/debug/niri-gtk-shell"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

cat "$root/contrib/niri.kdl" > "$dir/config.kdl"
cat >> "$dir/config.kdl" <<KDL
hotkey-overlay { skip-at-startup; }
prefer-no-csd
// GTK_A11Y=none: there is no accessibility bus in the private D-Bus session.
spawn-sh-at-startup "GTK_A11Y=none $bin"
binds {
    Mod+Space { spawn "gapplication" "action" "dev.nirigtk.Shell" "launcher"; }
    Mod+S { spawn "gapplication" "action" "dev.nirigtk.Shell" "quick-settings"; }
    Mod+N { spawn "gapplication" "action" "dev.nirigtk.Shell" "calendar"; }
    Mod+Escape { spawn "gapplication" "action" "dev.nirigtk.Shell" "power-menu"; }
    Mod+Return { spawn-sh "\${TERMINAL:-ghostty}"; }
    Mod+Shift+E { quit skip-confirmation=true; }
}
KDL
dbus-run-session niri -c "$dir/config.kdl"
