# nirikara

A discreet desktop shell for [niri](https://github.com/YaLTeR/niri), in Rust
with GTK4 and libadwaita. It looks like GNOME and is built around a "dynamic island".

- **Island** (top center): the clock and the status icons (network, sound,
  battery). A click on the clock opens the calendar, a click on the icons opens
  quick settings. Scroll over the sound icon to change the volume; right click it
  to mute. Icons also show while Do Not Disturb or Keep Awake is on. It grows to show new notifications. Volume and brightness changes show
  in a small pane that slides out under it. It opens into quick settings, the calendar and
  notification list, the app launcher, the clipboard history and the power menu.
  Settings > App Launcher can add a launcher button at the start of the island.
- **Left wing**: workspaces of this monitor, as a vertical glass pane on the left edge, like niri's vertical list.
  Click a dot to go there, or scroll over the pane (Settings > Workspaces can turn scrolling off).
- **Right wing**: the system tray. Hidden when no app has a tray icon.
- **Dock**: pinned and running apps at the bottom edge, with a dot per window. A click
  opens the app or goes to its next window. Right-click for its windows, New Window and
  the app's own actions, pin or unpin, and Quit. Drag an icon to move a pin, or drop a
  running app among the pins to pin it there. With GNOME Shell installed, the pins are
  GNOME's favorite apps. By default it hides while a window of that screen has the focus,
  and shows on an empty workspace, in the overview, or when the pointer reaches the
  bottom edge (Settings > Dock: Smart, Always or Never, and the icon size). niri 26.04 gives no
  place for tiled windows; with a newer niri, the focused window must also be under it.
- **Floating or attached**: the glass panes float near the screen edges, or touch them
  ("Attached to Screen Edges" in the settings); the tray then sits in the top-right
  corner. The switch animates. Attached glass panes curve into the edge ("Curved
  Corners" turns the curves off; the tray curves only into the top edge). The blur
  follows the glass exactly: GTK asks niri for it through `backdrop-filter`
  (ext-background-effect-v1). The small curves are blurred too, row by row.
- **Always dark**: like GNOME Shell, the shell stays dark in light style too. Apps and
  the wallpaper still follow the style. "Always Dark" in Settings > Appearance turns it off.
  "Glass Light" there turns off the faint light and light rim on the glass.
- **Login intro**: when the shell starts, the wallpaper fades in once its image is
  loaded, then the island drops in from the top and the wings slide in from their
  edges. Turning a module on later does not replay it.
- **Background**: an image and a color, or a generative background: soft colors that
  drift slowly, with a fold (like GNOME's amber wallpaper) or with see-through glass
  hexagons over them. Its colors (with presets, and a second palette for dark style),
  speed and swirl are in Settings > Background. A GPU shader draws it at 30
  frames a second; the shell then uses about 4% of one core in a release build. It stops
  moving in power-saver mode, and on a screen whose focused window covers it whole
  (fullscreen); it keeps its last frame. It also shows, blurred, behind the workspaces in the overview, with the
  `nirikara-backdrop` rule from `contrib/niri.kdl`.
- **Lock screen**: `nirikara-lock`, its own binary. It shows the blurred
  wallpaper, the clock and a password field, and checks the password with PAM. It
  shows PAM's own questions and messages, so a security key or a smart card work when
  PAM has them. With the optional fingerprint PAM file, the finger and the password
  work at the same time.
  It uses niri's session lock, so the screens stay locked even if it crashes.
  The shell starts it on `loginctl lock-session` (the lock button), before sleep,
  and after idle time (5 minutes by default). It turns the screens off 30 s
  later. Both delays are in Settings > Modules > Screen Lock.
  Notifications show under the date, as Settings > Notifications > On the Lock
  Screen allows: hidden, a count (the default), the apps that sent them, or in full.
  The shell sends the lock only what it may show.
- **Authentication agent** (polkit): when an app asks for admin rights (`pkexec`, GNOME
  Disks…), the island asks for the password. The other screens are dimmed and blurred,
  and a click outside does nothing; Escape cancels. polkit's own helper checks the
  password through PAM, so fingerprint or a security key work when PAM has them. Only
  one agent runs per session: turn this module off if another shell provides one. The
  dim needs the `nirikara-modal` rule from `contrib/niri.kdl`.
- **Media controls** (MPRIS): while a player is playing or paused, its cover and three
  bars show at the start of the island. The bars follow the bass, mids and highs of
  what the speakers play (`parec` reads levels only, nothing is stored). A click
  opens the media page: cover, title, artist, a progress bar you can drag, previous,
  play/pause and next, and arrows to switch between players.
- **Sound glow**: while an app plays sound, a soft prism glow (cyan, violet, pink)
  rises from the bottom of each screen, in front of the wallpaper and behind the
  windows. Bass lifts it, mids and highs ripple it. A shader draws it, and its
  windows hide in silence, so it costs nothing then. Turn it off in Settings >
  Modules > Sound Glow.
- **Sound devices**: the arrow next to the volume slider opens a page to pick the
  output and the input. A Bluetooth device also gets a profile drop-down: high
  fidelity (A2DP) with each codec it supports (SBC, AAC, LDAC…), or headset mode.
- **Bluetooth**: the quick settings page lists paired devices (click to connect or
  disconnect, the trash button twice to forget). While it is open, it scans, and
  other devices can find the computer: click a new device to pair, trust and connect
  it, or pair from the other device. A phone asks to check a code, a keyboard to type one.
- **System monitor**: a Monitor page in the island, opened from a button in the quick
  settings header or with `gapplication action dev.nirikara.Shell monitor`: rings for CPU, memory, temperature and disk, the network
  and battery drain, and the three busiest apps, each with a button to end it. A button
  opens Resources (or GNOME System Monitor, or Mission Center), or the app chosen in its
  settings. Alerts show in the
  island only when something matters: an app busy for 2 minutes, memory or disk almost
  full, a very hot CPU. Each one has Ignore, "Don't Warn Again", and End App or Show.
  The limits are in Settings > Modules > System Monitor. It reads `/proc` and `/sys`
  every 5 s (every second while the page shows), with no daemon.
- **Screen capture**: a camera button in the quick settings header opens a small page
  (also `gapplication action dev.nirikara.Shell capture`). Screenshot opens niri's own screenshot
  UI. Record Screen asks the ScreenCast portal for a screen or a window, then records it
  with the desktop sound to `~/Videos/Screencasts/` (MP4: H.264 and Opus). Record Sound
  records the microphone to `~/Music/Recordings/` (Ogg Opus). While recording, a red dot
  and the time show in the island, and the camera button turns red; a click on the dot stops. It needs GStreamer
  (`gst-launch-1.0`, with the `pipewire`, `pulse`, `openh264` and `opus` plugins) and a
  ScreenCast portal (xdg-desktop-portal-gnome).
- **Clipboard history**: the last 50 copies, text and images, in an island page
  (Mod+V in `contrib/niri.kdl`). Type to filter, Enter or click to copy one back.
  Each entry can be pinned (pinned entries come first and stay when you clear the
  history) or removed.
  It needs `wl-clipboard`; without it, the page says so. The history stays in memory only, and copies that password
  managers mark as secret are skipped.
- **Settings app**: `nirikara-settings` edits the config file. The shell reloads it at once.
  Like GNOME Settings, it has one sidebar with a search entry: the main pages, then every
  module and plugin with its own page. `--module <id>` opens a module's page.
  It also sets dark style, the accent color (GNOME presets), fonts and text size for every
  GTK app. These are the GNOME settings, so GNOME and the shell share them.
- **Keyboard shortcuts**: Settings > Keyboard sets the shell's shortcuts
  (launcher, clipboard, quick settings, calendar, screen capture, system monitor, power
  menu, lock). Defaults: Mod+Space launcher, Mod+V clipboard, Mod+S quick settings,
  Mod+N calendar, Ctrl+Shift+Escape system monitor, Mod+L lock, Mod+Comma settings,
  Ctrl+Alt+Tab focus the shell,
  and the media keys (volume, microphone, brightness, play / next / previous), which
  also work on the lock screen.
  A button resets a changed shortcut. A module's page shows its own shortcut too, and a
  module that is off leaves its keys free. niri runs binds, so
  the app writes them to `~/.config/niri/nirikara-binds.kdl` and checks the file with
  `niri validate`. Include it once, at the end of `config.kdl`:
  `include optional=true "nirikara-binds.kdl"`.
- **Keyboard access**: like GNOME, Ctrl+Alt+Tab gives the keyboard to the island, then
  to each bar of the focused screen (workspaces, tray, dock), then back to the windows.
  Tab and the arrows move between items, Enter or Space opens one, Escape gives the
  keyboard back. Icon-only buttons have names for screen readers (Orca).

## Layout

| Crate | What it holds |
|---|---|
| `crates/config` | The TOML config, shared by the shell and the settings app |
| `crates/core` | The framework: the island, quick settings and wings hosts, the module API, niri and dark style, shared widgets |
| `crates/modules` | The features, one folder each: `network/`, `bluetooth/`, `sound/`, `battery/`, `brightness/`, `power_profiles/`, `dark_style/`, `notifications/`, `launcher/`, `clipboard/`, `power/`, `workspaces/`, `dock/`, `tray/`, `background/`, `capture/`, `monitor/` |
| `crates/shell` | The shell binary: starts the modules |
| `crates/settings` | The settings app |
| `crates/gallery` | The gallery: each component on fake data, for design work |
| `crates/plugin` | The plugin API: GObject interfaces with a C ABI, for plugins and the shell |
| `plugins/updates` | A plugin: pending system updates (`checkupdates`, Arch); a click runs the update command |
| `plugins/kdeconnect` | A plugin: your phone through KDE Connect (battery, and a page with its actions) |

A module holds everything about one feature: its service, its status icon,
tile, island page or wing, its CSS, its settings rows, and its gallery knobs
and stories. It registers these pieces in a `Registry`; the hosts in `core`
place them. The order is the list in `crates/modules/src/lib.rs`.

To leave a module out, list its id in the config, or use the switches in the
settings app: each module has its page in the sidebar, under Modules (or
Plugins), with its switch and its own options. A module that is off does not run at all. A change
applies at once: the shell stops or starts the module, without restarting.

```toml
[modules]
disabled = ["tray", "bluetooth"]
```

Services expose their state as an `Observable`. UI code subscribes to it.

## Plugins

A plugin is a module loaded from files, with libpeas: you can add one without
rebuilding the shell. It turns on and off like the built-in modules. See
[docs/PLUGINS.md](docs/PLUGINS.md) to install one or write one.

## Requirements

GTK 4.20+, libadwaita 1.8+, gtk4-layer-shell, niri 26.04+ (for layer blur),
and at runtime: NetworkManager (`nmcli`), PipeWire (`wpctl`, `pactl`), UPower,
BlueZ, power-profiles-daemon, logind.

## Try it in a nested session

```sh
./scripts/nested.sh
```

This builds the shell and opens it in a niri window, with its own D-Bus
session, so it does not touch your real session or fight another shell for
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
cargo run -p nirikara-gallery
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
scripts/install.sh
```

It builds nirikara and installs it for your user: the binaries in `~/.local/bin`, the
plugins in `~/.local/share/nirikara/plugins/`, the settings app's launcher entry, the
niri rules in `~/.config/niri/nirikara.kdl`, and a systemd unit (kept if you already have one).
Run it again to update: it restarts the shell if it runs. It never uses sudo. At the
end it prints what is left, for example:

- the two include lines for `~/.config/niri/config.kdl` (`nirikara.kdl` for the rules,
  `nirikara-binds.kdl` for the shortcuts that Settings > Keyboard writes);
- `systemctl --user enable --now nirikara`, to start it with niri;
- the optional PAM files for the lock screen, copied with sudo.

## If the lock screen crashes

niri keeps the screens locked and shows a plain color. Start the lock again from
another TTY (Ctrl+Alt+F3, log in), then unlock with your password:

```sh
WAYLAND_DISPLAY=wayland-1 nirikara-lock
```

(`wayland-1` is the usual name; `ls $XDG_RUNTIME_DIR` shows yours.)

## Commands

`nirikara` starts the shell. The running shell has one action per page:
`launcher`, `clipboard`, `quick-settings`, `calendar`, `capture`, `power-menu`, and `quit`.

For keybinds, call them over D-Bus. It takes about 10 ms:

```sh
gapplication action dev.nirikara.Shell launcher
```

`nirikara launcher` does the same, but starts a new process first (about 75 ms).

## Not done yet

- Bluetooth: no typed PIN for old devices (use `bluetoothctl`).
- Polkit prompt: PAM runs a fingerprint step before the password, not side by side
  (polkit's helper runs one PAM service only).
- Dark style and accent: they set the GNOME `color-scheme` and `accent-color`. Apps
  follow them, unless a `~/.config/gtk-{3,4}.0/gtk.css` forces fixed colors.
- Custom accent colors: GNOME only has presets, so a custom color needs a `gtk.css` override.
- Clipboard: pinned entries are lost when the shell restarts (nothing is written to disk).
