#!/bin/sh
# noctalia's GTK theme lives in ~/.config/gtk-{3,4}.0/gtk.css and pins fixed
# colors on every GTK app. This moves it aside for niri-gtk-shell, so dark
# style and the accent color work, and puts it back for noctalia.
#   gtk-css.sh shell     before niri-gtk-shell starts
#   gtk-css.sh noctalia  before noctalia starts
# Apps read gtk.css when they start: open apps keep their old colors.
set -eu
config=${XDG_CONFIG_HOME:-$HOME/.config}
for dir in "$config/gtk-3.0" "$config/gtk-4.0"; do
    case ${1:-} in
    shell) [ -e "$dir/gtk.css" ] && mv -f "$dir/gtk.css" "$dir/gtk.css.noctalia" ;;
    noctalia) [ -e "$dir/gtk.css.noctalia" ] && mv -f "$dir/gtk.css.noctalia" "$dir/gtk.css" ;;
    *)
        echo "usage: $0 shell|noctalia" >&2
        exit 2
        ;;
    esac || true
done
