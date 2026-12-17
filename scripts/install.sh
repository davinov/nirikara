#!/bin/sh
# Build nirikara and install it for the current user, in ~/.local. Run it
# again to update: it restarts the shell if it runs. It never uses sudo: the
# steps that need it are printed at the end.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --release --manifest-path "$root/Cargo.toml"
release="$root/target/release"
bin="$HOME/.local/bin" # the systemd unit starts %h/.local/bin/nirikara
data="${XDG_DATA_HOME:-$HOME/.local/share}/nirikara"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
todo=""

mkdir -p "$bin"
for b in nirikara nirikara-settings nirikara-lock; do
    install -m755 "$release/$b" "$bin/$b"
done
echo "Installed the shell, settings and lock in $bin"

# The settings app's launcher entry and icon. Exec gets the full path:
# ~/.local/bin is not always on the session's PATH.
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$apps"
sed "s|^Exec=nirikara-settings|Exec=$bin/nirikara-settings|" "$root/contrib/dev.nirikara.Settings.desktop" > "$apps/dev.nirikara.Settings.desktop"
echo "Installed the settings app's entry in $apps"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
for f in scalable/apps/dev.nirikara.Shell.svg symbolic/apps/dev.nirikara.Shell-symbolic.svg scalable/status/nirikara-memory-symbolic.svg scalable/status/nirikara-hot-symbolic.svg scalable/status/nirikara-busy-symbolic.svg; do
    install -Dm644 "$root/contrib/icons/hicolor/$f" "$icons/$f"
done
echo "Installed the icons in $icons"

# Each plugin: its .plugin file, its icons (SVG files next to it), and the
# library its Module= line names.
for info in "$root"/plugins/*/*.plugin; do
    module=$(sed -n 's/^Module=//p' "$info")
    dir="$data/plugins/$module"
    mkdir -p "$dir"
    install -m644 "$info" "$dir/"
    find "$(dirname "$info")" -maxdepth 1 -name '*.svg' -exec install -m644 -t "$dir" {} +
    install -m755 "$release/lib$module.so" "$dir/"
    echo "Installed the $module plugin in $dir"
done

# The layer rules (blur, overview) change with the shell: always the latest.
if [ -d "$config/niri" ]; then
    install -m644 "$root/contrib/niri.kdl" "$config/niri/nirikara.kdl"
    echo "Installed the niri rules in $config/niri/nirikara.kdl"
    for f in nirikara.kdl nirikara-binds.kdl; do
        grep -qs "\"$f\"" "$config/niri/config.kdl" ||
            todo="$todo\n  Add to the end of $config/niri/config.kdl:  include optional=true \"$f\""
    done
fi

# A unit that already exists may be the user's own: it is kept.
unit="$config/systemd/user/nirikara.service"
if [ ! -e "$unit" ]; then
    install -Dm644 "$root/contrib/nirikara.service" "$unit"
    echo "Installed the systemd unit in $unit"
fi
systemctl --user daemon-reload
# "static" (no [Install]) means something else starts it: nothing to suggest.
[ "$(systemctl --user is-enabled nirikara.service 2>/dev/null)" != disabled ] ||
    todo="$todo\n  Start nirikara with niri (stop your other shell first):  systemctl --user enable --now nirikara"
systemctl --user try-restart nirikara.service 2>/dev/null || true

# Optional: without them the lock uses PAM's "login" service, and no fingerprint.
for f in "$root"/contrib/pam.d/*; do
    case "$f" in *fingerprint) why="with a fingerprint reader" ;; *) why="for the lock screen" ;; esac
    cmp -s "$f" "/etc/pam.d/${f##*/}" ||
        todo="$todo\n  Optional, $why:  sudo install -m644 $f /etc/pam.d/"
done

if [ -n "$todo" ]; then
    printf "\nLeft to do:$todo\n"
fi
