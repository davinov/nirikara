# niri-gtk-shell

A discreet desktop shell for [niri](https://github.com/YaLTeR/niri), in Rust
with GTK4 and libadwaita. It looks like GNOME and is built around a "dynamic island".

- **Island** (top center): the clock and the status icons (network, sound,
  battery). A click on the clock opens the calendar, a click on the icons opens
  quick settings. It grows to show volume and brightness
  changes and new notifications. It opens into quick settings, the calendar and
  notification list, the app launcher, the clipboard history and the power menu.
- **Left wing**: workspaces of this monitor, as a vertical glass pane on the left edge, like niri's vertical list.
- **Right wing**: the system tray. Hidden when no app has a tray icon.
- **Floating or attached**: the glass panes float near the screen edges, or touch them
  ("Attached to Screen Edges" in the settings); the tray then sits in the top-right
  corner. The switch animates. Attached glass panes curve into the edge. niri blurs the
  whole surface with round corners, so a light haze shows in the curves and in the
  corners on the edge. Set `blur false` in the niri rule for no haze.
- **Login intro**: when the shell starts, the wallpaper fades in once its image is
  loaded, then the island drops in from the top and the wings slide in from their
  edges. Turning a module on later does not replay it.
- **Background**: an image and a color, or a generative background: soft colors that
  drift slowly, with a fold, like GNOME's amber wallpaper. Its colors (with presets, and a second palette for dark style),
  speed and swirl are in the settings' Background tab. A GPU shader draws it at 30
  frames a second; the shell then uses about 4% of one core in a release build. It also shows, blurred, behind the workspaces in the overview, with the
  `niri-gtk-shell-backdrop` rule from `contrib/niri.kdl`.
- **Lock screen**: `niri-gtk-shell-lock`, its own binary. It shows the blurred
  wallpaper, the clock and a password field, and checks the password with PAM.
  It uses niri's session lock, so the screens stay locked even if it crashes.
  The shell starts it on `loginctl lock-session` (the lock button), before sleep,
  and after idle time (5 minutes by default). It turns the screens off 30 s
  later. Both delays are in Settings > Shell > Screen Lock.
- **Media controls** (MPRIS): while a player is playing or paused, its cover and three
  bars show at the start of the island. The bars follow the bass, mids and highs of
  what the speakers play (`parec` reads levels only, nothing is stored). A click
  opens the media page: cover, title, artist, a progress bar you can drag, previous,
  play/pause and next, and arrows to switch between players.
- **Sound glow**: while an app plays sound, a soft prism glow (cyan, violet, pink)
  rises from the bottom of each screen, in front of the wallpaper and behind the
  windows. Bass lifts it, mids and highs ripple it. A shader draws it, and its
  windows hide in silence, so it costs nothing then. Turn it off in Settings >
  Shell > Modules ("Sound Glow").
- **Sound devices**: the arrow next to the volume slider opens a page to pick the
  output and the input. A Bluetooth device also gets a profile drop-down: high
  fidelity (A2DP) with each codec it supports (SBC, AAC, LDAC…), or headset mode.
- **Bluetooth**: the quick settings page lists paired devices (click to connect or
  disconnect, the trash button twice to forget). While it is open, it scans, and
  other devices can find the computer: click a new device to pair, trust and connect
  it, or pair from the other device. A phone asks to check a code, a keyboard to type one.
- **Clipboard history**: the last 50 copies, text and images, in an island page
  (Mod+V in `contrib/niri.kdl`). Type to filter, Enter or click to copy one back.
  It needs `wl-clipboard`; without it, the page says so. The history stays in memory only, and copies that password
  managers mark as secret are skipped.
- **Settings app**: `niri-gtk-shell-settings` edits the config file. The shell reloads it at once.
  It also sets dark style, the accent color (GNOME presets), fonts and text size for every
  GTK app. These are the GNOME settings, so GNOME and the shell share them.
- **Keyboard shortcuts**: the settings app's Keyboard tab sets the shell's shortcuts
  (launcher, clipboard, quick settings, calendar, power menu, lock). niri runs binds, so
  the app writes them to `~/.config/niri/niri-gtk-shell-binds.kdl` and checks the file with
  `niri validate`. Include it once, at the end of `config.kdl`:
  `include optional=true "niri-gtk-shell-binds.kdl"`. Your niri config is shared by both
  sessions, so these shortcuts also exist under noctalia, where they do nothing, except Lock.

## Layout

| Crate | What it holds |
|---|---|
| `crates/config` | The TOML config, shared by the shell and the settings app |
| `crates/core` | The framework: the island, quick settings and wings hosts, the module API, niri and dark style, shared widgets |
| `crates/modules` | The features, one folder each: `network/`, `bluetooth/`, `sound/`, `battery/`, `brightness/`, `power_profiles/`, `dark_style/`, `notifications/`, `launcher/`, `clipboard/`, `power/`, `workspaces/`, `tray/`, `background/` |
| `crates/shell` | The shell binary: starts the modules |
| `crates/settings` | The settings app |
| `crates/gallery` | The gallery: each component on fake data, for design work |

A module holds everything about one feature: its service, its status icon,
tile, island page or wing, its CSS, its settings rows, and its gallery knobs
and stories. It registers these pieces in a `Registry`; the hosts in `core`
place them. The order is the list in `crates/modules/src/lib.rs`.

To leave a module out, list its id in the config, or use the switches in the
settings app (Shell tab). A module that is off does not run at all. A change
applies at once: the shell stops or starts the module, without restarting.

```toml
[modules]
disabled = ["tray", "bluetooth"]
```

Services expose their state as an `Observable`. UI code subscribes to it.

## Requirements

GTK 4.20+, libadwaita 1.8+, gtk4-layer-shell, niri 26.04+ (for layer blur),
and at runtime: NetworkManager (`nmcli`), PipeWire (`wpctl`, `pactl`), UPower,
BlueZ, power-profiles-daemon, logind.

## Try it in a nested session

```sh
./scripts/nested.sh
```

This builds the shell and opens it in a niri window, with its own D-Bus
session, so it does not touch your real session or fight noctalia for
notifications and the tray. In that window, Mod is Alt:

| Keys | Action |
|---|---|
| Alt+Space | Launcher |
| Alt+V | Clipboard history |
| Alt+S | Quick settings |
| Alt+N | Calendar and notifications |
| Alt+Escape | Power menu |
| Alt+L | Lock, in demo mode: the password is "demo" |
| Alt+Return | Terminal (`$TERMINAL`, or ghostty) |
| Alt+Shift+E | Quit |

An open panel closes with Escape, a click outside it, or the same key again.

Some things are still real: volume, brightness, Wi-Fi, Bluetooth, dark style and the
power buttons act on your machine. The lock is the exception: there, the lock button
and the idle lock start the demo lock, and the shell leaves logind alone.

## Gallery

A "storybook" for the shell: the real components, in a normal window, on fake data.

```sh
cargo run -p niri-gtk-shell-gallery
```

- Left: the stories (island idle, OSD, notifications, quick settings, calendar, launcher, clipboard,
  power menu, lock screen, settings window). Click one again to replay it.
- The settings window shows inside the preview, on fake storage: config changes apply live to the island,
  and GNOME settings (accent, fonts) go to a memory backend, not to your system.
- Right: knobs that change the fake data. "Hardware" has one section per part (battery,
  Wi-Fi, Bluetooth, sound, backlight, power profiles). Its switch removes the part, to see a
  machine without it. Its rows set the part's state, and follow the tiles and sliders.
- The style sheets (`crates/core/src/style.css` and each module's `style.css`) reload on each save. `GTK_DEBUG=interactive` opens the GTK Inspector.
- The services run in fake mode: nothing touches your system, so it is safe in your real session.
  The tiles and sliders change the fake data only.
- No blur: only the compositor can blur. Tray icons are fake: their clicks reach no app.

## Install

```sh
cargo install --path crates/shell --root ~/.local
cargo install --path crates/settings --root ~/.local
cargo install --path crates/lock --root ~/.local
sudo cp contrib/pam.d/niri-gtk-shell-lock /etc/pam.d/   # optional: else PAM's "login" service
cp contrib/niri.kdl ~/.config/niri/niri-gtk-shell.kdl   # then include it from config.kdl
# The Keyboard tab writes your shortcuts to niri-gtk-shell-binds.kdl: include that too.
cp contrib/niri-gtk-shell.service ~/.config/systemd/user/
install -m755 contrib/gtk-css.sh ~/.local/bin/niri-gtk-shell-gtk-css
mkdir -p ~/.config/systemd/user/noctalia.service.d
cp contrib/noctalia.service.d/gtk-css.conf ~/.config/systemd/user/noctalia.service.d/
systemctl --user daemon-reload
```

## Switching with noctalia

Both services conflict, so starting one stops the other:

```sh
systemctl --user start niri-gtk-shell   # try it (stops noctalia)
systemctl --user start noctalia         # back to noctalia
```

noctalia's GTK theme (`~/.config/gtk-{3,4}.0/gtk.css`) pins fixed dark colors on every
GTK app. When niri-gtk-shell starts, it moves that file aside (`gtk.css.noctalia`); when
noctalia starts, the drop-in puts it back. Apps read it when they start, so apps
already open keep their colors until you restart them.

To make it the default at login: `systemctl --user disable noctalia && systemctl --user enable niri-gtk-shell`.

## If the lock screen crashes

niri keeps the screens locked and shows a plain color. Start the lock again from
another TTY (Ctrl+Alt+F3, log in), then unlock with your password:

```sh
WAYLAND_DISPLAY=wayland-1 niri-gtk-shell-lock
```

(`wayland-1` is the usual name; `ls $XDG_RUNTIME_DIR` shows yours.)

## Commands

`niri-gtk-shell` starts the shell. The running shell has one action per page:
`launcher`, `clipboard`, `quick-settings`, `calendar`, `power-menu`, and `quit`.

For keybinds, call them over D-Bus. It takes about 10 ms:

```sh
gapplication action dev.nirigtk.Shell launcher
```

`niri-gtk-shell launcher` does the same, but starts a new process first (about 75 ms).

## Not done yet

- Bluetooth: no typed PIN for old devices (use `bluetoothctl`).
- Lock screen: fingerprint and smart cards, notifications on the lock screen.
- Dark style and accent: they set the GNOME `color-scheme` and `accent-color`. Apps
  follow them, unless a `gtk.css` forces fixed colors (see "Switching with noctalia").
- Custom accent colors: GNOME only has presets, so a custom color needs a `gtk.css` override.
- Clipboard: no pinned entries, no removing one entry (only Clear History).
