# nirikara — plan

A discreet desktop shell for niri, written in Rust with GTK4 + libadwaita.
The look follows GNOME. The main element is a "dynamic island".

## Design

- One glass pane at the top center of each output: the **island**.
  - Idle: clock, plus a few small status icons (battery, network, sound).
  - It grows on events: new notification, media. Volume and brightness show in a
    small glass pane that slides out under it (the OSD), so the island keeps its content.
  - Click: it expands into the **quick settings** panel.
- Optional small "wings": workspaces (a vertical glass pane on the left edge), tray (top right).
- No full-width bar. Windows use the whole screen except the island height.
- Blur comes from niri, not from GTK: the shell draws a semi-transparent
  background, and a niri `layer-rule` adds `background-effect { blur true }`
  on our layer namespaces (niri 26.04 already supports this; your config uses it on windows).
- Colors and widgets come from libadwaita, so light/dark mode follows the system.

## Stack

| Need | Choice |
|---|---|
| UI | `gtk4`, `libadwaita` crates |
| Layer surfaces | `gtk4-layer-shell` crate (system lib 1.3.0 is installed) |
| niri (workspaces, focused window, outputs) | `niri-ipc` crate |
| D-Bus | GIO's own D-Bus (`gio::DBusConnection`, `gio::DBusProxy`) |
| Config | TOML in `~/.config/nirikara/config.toml`, `serde` + `toml` |
| Commands from keybinds | `gio::Application` actions over D-Bus: `nirikara launcher` calls the running instance. No custom IPC. |

## Data sources (all already running on this machine)

| Feature | Source |
|---|---|
| Time | `glib::DateTime` + timer |
| Battery | UPower (D-Bus) |
| Power profiles | power-profiles-daemon (D-Bus) |
| Brightness | read `/sys/class/backlight`, write with logind `Session.SetBrightness` (no root, no udev rule) |
| Wi-Fi, VPN | NetworkManager, through `nmcli` |
| Bluetooth | BlueZ (D-Bus) |
| Sound | `pactl` (pipewire-pulse) and `wpctl`; levels from `parec` on the output monitor |
| Power off / reboot / suspend / lock | logind (D-Bus); lock is `loginctl lock-session`, our lock answers it |
| Light/dark | GSettings `org.gnome.desktop.interface color-scheme`; the portal forwards it to apps |
| Notifications | We own `org.freedesktop.Notifications` (GIO D-Bus server) |
| Media | MPRIS players (D-Bus) |
| Clipboard | `wl-paste --watch` and `wl-copy` (wl-clipboard) |
| Screenshots | niri's `screenshot` action (its own UI) |
| Screen and sound recording | ScreenCast portal, then `gst-launch-1.0` (`pipewiresrc`, `pulsesrc`, openh264, Opus) |
| System monitor | `/proc` (stat, meminfo, net/dev, each process), `/sys` (hwmon, power_supply), disk usage through GIO |
| Tray | StatusNotifierItem watcher + host (`system-tray` crate, used by ironbar) |
| Apps for launcher | `gio::AppInfo::all()` + simple fuzzy match |

## Milestones

Status (2026-12-13): milestones 0 to 13, 15 and 16 are built and tested in a nested niri.
14 (plugins) is in progress. See "Done since" for the rest.

Changes from the first plan:
- The wings are one surface per glass pane, so the blur stays inside the glass panes.
- Workspaces are vertical, like niri's: a glass pane centered on the left edge, which reserves its width.
- NetworkManager is read through `nmcli`, sound through `wpctl`/`pactl`: much less code than D-Bus.
- Open panels close on a click outside through an invisible full-screen surface.

Each milestone is usable on its own. We stop and test on niri after each one.

0. **Skeleton** — cargo project, one layer surface per output, island glass pane with clock,
   CSS, niri layer-rule for blur. Run it next to another shell to compare.
1. **Status** — battery, network, sound, brightness icons in the island.
   OSD: a small pane under the island when volume or brightness changes.
2. **Quick settings** — island expands into a panel: volume and brightness sliders,
   Wi-Fi / Bluetooth / VPN toggles with lists, power profile, dark mode toggle, power menu.
3. **Notifications** — daemon, popups inside the island, history in quick settings, do-not-disturb.
4. **Launcher** — `nirikara launcher` opens a centered search with keyboard focus.
5. **Tray** — SNI icons and menus in the right wing.
6. **Settings app** — a window that edits the TOML config, laid out like GNOME
   Settings (see "Settings sidebar" below). The shell reloads the file when it changes.
7. **Switch over** — a systemd user unit tied to niri.

## Known hard parts

- Closing a panel on click outside: layer shell has no such event. Plan: a fullscreen
  transparent layer surface behind the open panel catches the click.
- Keyboard focus: launcher needs `KeyboardMode::Exclusive`, panels `OnDemand`.
- Island resize animation: the layer surface size changes with the content;
  we animate the content and keep a fixed exclusive zone.
- Multi-monitor: one island per output, follow hotplug via `gdk::Display` monitors.

## Next milestones (planned 2026-12-12)

Order: the gallery first, because it makes the other three easier to build.

8. **Gallery** — a "storybook" for the shell's components. See below. **Done.**
9. **Background** — the wallpaper. **Done.**
10. **Clipboard manager** — history in an island page. **Done.**
11. **Lock screen** — the hardest one, because it is about security. **Done.**
12. **Keybindings** — edit the shell's shortcuts in the settings app. **Done.**
13. **Modules** — one folder per feature (service, UI pieces, settings, gallery),
    registered in a `Registry`; `[modules] disabled` turns one off. Each module runs in
    a `Scope`: turning it off stops its services, D-Bus names and windows, without
    restarting the shell. **Done.**
14. **Plugins** — modules loaded from files with libpeas, so anyone can add one on their
    machine, in Rust, C, Python or JavaScript. In progress. See below.
15. **Polkit agent** — the password prompt when an app asks for admin rights, in the
    island. **Done.** See below.
16. **Screen and sound capture** — a module, not a plugin: everyone needs it, and it
    needs nothing else installed. **Done.** A camera button in the quick settings header
    opens a capture page. Screenshot opens niri's own screenshot UI. Record Screen asks the
    ScreenCast portal for a screen or a window. Record Sound records the microphone. While
    recording, a red timer shows in the island. `gst-launch-1.0` records (no GStreamer
    bindings); SIGINT stops it, so the file always ends cleanly, even when the shell dies.
    Not tested: the portal's picker (it needs a click).
17. **Dock** — a module, as a wing on the bottom edge (`Side::Bottom`), so it gets the
    glass, attached mode and slides. **Done.** Pinned apps (GNOME's `favorite-apps`
    with GNOME Shell, `[dock] pinned` without), then running apps, matched to desktop
    files by app id, StartupWMClass or the id's last part. Hide modes: while a window has
    the focus (and is under it, when niri gives its place: floating windows on 26.04,
    tiled ones too after it), always, never (it then reserves its space). An 8 px strip on the bottom edge, under the dock, shows a hidden dock. A
    hidden dock waits just past the edge, still mapped, and slides once per change.
18. **Keyboard access** — like GNOME's Ctrl+Alt+Tab. **Done.** The `focus-shell`
    action (`core/src/focus.rs`) gives exclusive keyboard to the island, then each
    shown wing of the focused screen (left, top, right, bottom), then none. The new
    bar takes the keyboard before the old one lets go: in between, niri would focus a
    window. Escape gives it back; so does a window or workspace focus change (an
    activated item), read from niri's events, which report no focused window while a
    layer has the keyboard. The island's click zones are flat buttons (a plain box
    never takes the focus), so Tab reaches them and Enter or Space opens the page. Icon-only widgets get an accessible name (`widgets::name`).

### Done since (not planned as milestones)

- **Media controls**: MPRIS players. While one plays or is paused, the idle island shows
  its cover and three bars that follow the bass, mids and highs. A click opens the media
  page: cover, title, progress, previous / play / next, and arrows for several players.
- **System monitor** (module): a button in the quick settings header opens a Monitor
  page (rings for CPU, memory, temperature and disk; network; battery drain; the busiest apps, grouped by the app that started them,
  with End) and a button to Resources. Alerts grow the island only when something
  matters, after a set time, once until the cause goes away. Readings from `/proc` and
  `/sys`, no daemon. Each alert has its switch, limit and duration in the module's
  settings page; "Don't Warn Again" on an alert turns it off from there.
- **Workspaces scroll**: scrolling over the workspaces wing goes to the next or previous
  workspace of that screen. A switch on the Workspaces page turns it off.
- **Nested session**: Mod is Alt (`mod-key-nested`), and apps started through D-Bus open
  inside it (`dbus-update-activation-environment --all` on its private bus).
- **Settings sidebar**, like GNOME Settings: one sidebar with a search entry, the main
  pages (Appearance, Background, Keyboard, About), then each module under "Modules" and
  each plugin under "Plugins". A module's page has one sentence on what the module adds,
  its switch, then its own options. Plugins take the sentence from their `.plugin` file.
  A narrow window shows one side at a time. `--module <id>` opens one (the Monitor
  page's Alert Settings button).
- **Sound glow** (module): a soft light from the bottom of each screen while sound plays,
  drawn by a shader on the Bottom layer, a quarter of the screen high at half
  resolution. It hides after 1.5 s of silence.
- **Bluetooth**: scan and pair from the page (with code prompts), forget a device,
  and be discoverable while the page is open.
- **Sound devices**: output and input choice, and the Bluetooth profile and codec.
- **Island**: two glass opacities (at rest, and open), and click zones with a hover
  and pressed highlight.
- **Animations**: a login intro (the wallpaper fades in, the island and wings slide in);
  wings slide in and out when they come and go, other module windows fade.

### 8. Gallery — done

A separate app, `nirikara-gallery`, like Storybook or GTK's Widget Factory.

- Sidebar: one entry ("story") per component: island idle, OSD, notification popup,
  quick settings, Wi-Fi / Bluetooth / VPN pages, calendar, launcher, power menu,
  workspaces wing, tray wing, and later the lock screen and clipboard.
- Center: the component in a normal window, on a sample wallpaper, with the shell CSS.
- Right side: "knobs" that change the fake data: battery level and charging, volume
  and mute, Wi-Fi list, a button to send a fake notification, light/dark (for this
  window only, through `adw::StyleManager`, not the system setting).
- Hot reload: in the gallery, `style.css` is read from the source tree and reloaded
  when it changes. The GTK Inspector (`GTK_DEBUG=interactive`) also works for live CSS edits.
- No blur: the gallery window is opaque, and only the compositor can blur.
- Tray icons are fake (theme icons and a sample menu): their clicks reach no app.
- Later, if useful: render every story to PNG, for screenshot comparisons.

Work needed in the existing code:
- `Services::fake()`: every service gets a fake mode. Its state is a sample value,
  and its setters only update the `Observable` (no `wpctl`, no D-Bus).
  The state already lives in `Observable`s, so this is mostly constructors.
- `Shell::headless()` makes a shell with no windows and an in-memory config.
  `Island::embedded()` builds the island without a layer window, so the gallery puts it
  in a normal window. (Simpler than a new context type: the components did not change.)
- The shell crate is now a library plus the binary, and the gallery uses the library.
- New crate `crates/gallery`. Each story is one line.

### 9. Background — done

- The shell's own `[background]` config: an image, its fit (zoom, fit, stretch, center)
  and a color. Not GNOME's keys: a generative mode comes next, and needs its own settings.
- Two layer surfaces per output on the `Background` layer, sharing one texture:
  niri draws one inside each workspace, and a `layer-rule` with `place-within-backdrop true`
  puts the other behind the workspaces in the overview (`nirikara-backdrop`).
  The shell blurs that copy itself (CSS `filter: blur`): niri cannot, nothing is behind it.
- Images load off the main thread. GTK loads the GNOME `.jxl` wallpapers through glycin.
- Settings app: a Background page. The gallery stage uses the same background.
- Another shell may draw its own wallpaper: run one shell at a time.
- A generative mode: soft drifting colors with a fold, drawn by a shader on the GPU,
  with presets (Amber, Night, Indigo) and a dark palette for each. Two patterns over
  the colors: a fold, or glass hexagons that drift and turn. Done.

### 10. Clipboard manager — done

- Watch: `wl-paste --watch` (niri supports the data-control protocol, `wl-clipboard` is installed).
  On each change, read the list of types, then the text or the image.
- History: the last 50 entries (text and images), newest first, no duplicates.
- Skip entries marked as secret by password managers (`x-kde-passwordManagerHint` type).
- New island page, `clipboard` action (bind it to Mod+V): a search field and the list,
  like the launcher. Enter puts the entry back with `wl-copy`. Delete removes it. A button clears all.
- Persistence: in memory only at first. On disk (`~/.cache/nirikara/`) only if you want it:
  see the open questions.

### 11. Lock screen — done

- Protocol: `ext-session-lock-v1` (niri supports it) through the `gtk4-session-lock` crate.
  The system library is already installed with `gtk4-layer-shell` 1.3.
  With this protocol niri keeps the screen locked even if our process crashes.
- Its own binary, `nirikara-lock`, not inside the shell. A bug in the shell
  then cannot unlock the session, and the lock can be tested alone.
- Password check: PAM, through a small crate (`pam-client`), with a `nirikara`
  PAM service file in `contrib/` (`auth include login`, like swaylock).
- UI, GNOME style: the blurred wallpaper, the clock, the date, then a password field
  after a key press. Battery and notification count, but no notification content.
- When it locks:
  - `loginctl lock-session` and the island's lock button: the shell listens to logind's
    `Lock` signal and starts the lock binary. (The old `commands.lock` setting is gone:
    another locker can answer logind instead, with our Screen Lock module turned off.)
  - Before sleep: a logind delay inhibitor, so the screen is locked before suspend.
  - After idle time: `ext-idle-notify-v1` (niri supports it). A setting for the delay,
    and another one to turn off the screen (`niri msg action power-off-monitors`).
- Fingerprint, security keys and smart cards: the lock shows PAM's full conversation
  (shared with the polkit agent), so they work when PAM has them. The fingerprint can
  run as a second PAM service beside the password (like GNOME), so both work at once.
  The polkit prompt can't: polkit's helper runs one service only.

### 12. Keybindings — done

niri reads the keybinds, not the shell. So the settings app writes them in a niri file.

- The settings app owns one file: `~/.config/niri/nirikara-binds.kdl`, with a `binds {}` block.
  You add `include "nirikara-binds.kdl"` once at the end of your `config.kdl`.
  (`nirikara.kdl` is the copy of `contrib/niri.kdl`, with the layer rules.)
  niri watches its config files and reloads them, so a change applies at once.
  (Tested: niri 26.04 accepts `include`, and binds from both files merge.)
- A "Keyboard" page in the settings app, like GNOME's "Keyboard Shortcuts":
  one row per shell action (launcher, clipboard, quick settings, calendar, screen capture,
  system monitor, power menu, lock). An action that belongs to a module also shows on
  that module's page, and leaves the binds file while the module is off.
  Click a row, press the new keys, done. Backspace turns a shortcut off, Escape cancels.
  Each action has a default (Mod+Space launcher, Mod+L lock…), and a button resets it.
  The media keys are there too: volume through `wpctl`, brightness and play / next /
  previous through the shell's app actions (`Registry::action`), allowed when locked.
  Keys are written as `Mod`, so they are Super in the session and Alt in a nested one;
  `scripts/nested.sh` builds its binds from the same list (`--print-binds`).
- Binds call `gapplication action dev.nirikara.Shell <action>` (about 10 ms).
- Conflicts: the settings app shows a warning when the keys are already bound in `config.kdl`.
- The file is written on each change, then `niri validate` checks it. If niri refuses it,
  the old file is restored and the settings app shows the error.
- Not planned: editing all of niri's binds (focus, move, workspaces). They stay in `config.kdl`.

### 14. Plugins (libpeas) — in progress

Plugins let a user add a module without rebuilding the shell, like gedit or GNOME
Builder do. The guide is `docs/PLUGINS.md`.

Built (API 1):
- **libpeas** loads them, through its C API (there are no maintained Rust bindings
  for libpeas 2). A plugin is a folder with a `.plugin` file and its library, in
  `$NIRIKARA_PLUGINS`, `~/.local/share/nirikara/plugins/` or
  `/usr/lib/nirikara/plugins/`. Its `X-Niri-Shell-API` key must match the shell's.
- **Each plugin is a module** (`plugin.<name>`): it shows in Settings > Modules and
  turns on and off like the others. Only the `.plugin` files are read at start; the
  library loads when the module starts, and stays loaded once off (GLib cannot
  unload its types; only its objects go).
- **The API** is the `nirikara-plugin` crate: GObject interfaces with a C
  layout, registered by the shell at run time. Plugins find them by name, so they
  link nothing from the shell and need only the same API version, not the same
  compiler or crates. Each interface has one `create` method that returns a widget:
  `NirikaraStatusIcon` (island), `NirikaraIslandPage` (a page its status icon
  opens), `NirikaraQuickTile` (quick settings), `NirikaraPrefs` (a row on the
  plugin's settings page), and `NirikaraGalleryKnobs` (gallery only). A `Tile`
  helper builds tiles like the shell's. A plugin's options live in `config.toml`,
  under `[plugins.<module>]`.
- **Gallery**: it loads plugins too. `is_gallery()` tells a plugin to run no service
  and show fake data; its knobs go in the Hardware tab.
- **Plugins in this repository**: System Updates (`checkupdates`, Arch), and KDE
  Connect (a tile with the phone's battery, and an island icon by default only when
  it is low; a page to ring it, send the clipboard, browse its files, or open the
  KDE Connect app), through `kdeconnectd`.
  Valent has its own D-Bus API; KDE Connect is what is paired here.

Next:
- More extension points: island page, clock badge, settings rows, gallery stories.
- Python and JavaScript: libpeas has their loaders, but the interfaces need a
  typelib (a hand-written GIR, compiled with `g-ir-compiler`).
- KDE Connect: send a file, phone notifications.
- Other plugin ideas: Tailscale or WireGuard tile, Syncthing status, night light
  (`wlsunset`), weather in the calendar, calendar events (Evolution Data Server),
  CPU / RAM / temperature, Podman containers, color picker, Pomodoro timer.

Notes:
- Cost: none for Rust or C plugins (an indirect call). A Python or JavaScript plugin
  will start its interpreter (about 20–40 MB).
- Risk: a plugin runs inside the shell. If it blocks, the island freezes; if it
  crashes, the shell restarts (systemd). Process-isolated "script modules" (a program
  that talks to the shell over D-Bus) stay possible later.
- Rejected: loading Rust `.so` files with Rust types across the boundary. Rust has no
  stable binary interface, so every shell update would break every plugin.

### 15. Polkit agent — done

Built with polkit's own `libpolkit-agent-1` for the talk with the helper: since polkit
126 the helper is started through a systemd socket, not setuid, and the library handles
both. The PAM conversation (`core::auth`) is shared with the lock screen, so the lock
shows PAM's questions and messages too.

When an app asks for admin rights (GNOME Disks, a system network connection,
`pkexec`), polkit needs an agent in the session to ask for the password. Without
one, the action fails with "Not authorized". polkit-gnome is archived, so the shell
gets its own, like GNOME Shell.

- A **polkit module**. It registers itself as the session's agent
  (`RegisterAuthenticationAgent`) and exports `org.freedesktop.PolicyKit1.AuthenticationAgent`.
  Turned off, it unregisters, so another agent can take over.
- **It never checks anything itself.** For each request it starts polkit's
  `polkit-agent-helper-1` with the request's cookie, through polkit's agent library. The helper runs PAM (`polkit-1`
  service) and tells polkit the result. The agent only shows PAM's messages and passes
  the answers along.
- **A generic PAM conversation**, shared with the lock screen: any number of prompts
  (label, hidden or not), info messages ("Place your finger on the reader", "Touch your
  security key"), error messages, then another try. So fingerprint (`pam_fprintd`),
  FIDO keys (`pam_u2f`) and smart cards work if PAM has them, with no extra code. The
  lock screen gains them too.
- **The prompt** is an island page: the app's message, who it asks for (the admin
  user), the PAM messages, a password field, Cancel and Authenticate. Several requests
  wait in a queue.
- **Modal island**: while the prompt shows, the rest of every screen is dimmed and
  blurred, clicks outside do nothing, and the keyboard goes only to the island. Escape
  cancels. It uses the full-screen catcher the island already has for open panels,
  with a dim background and its own niri blur rule. It makes the prompt clearly the
  system's, and keeps a stray click from cancelling it. The power menu's confirmations
  could use it too.
- Limit: PAM runs its methods one after the other. With `pam_fprintd` first, the
  prompt waits for the finger (or its timeout) before asking for the password. polkit's
  helper runs one PAM service only, so this stays. The lock screen runs the
  fingerprint as a second service beside the password.
- Gallery: an Authentication story with a fake request. The Hardware tab's Login
  section (fingerprint reader, security key, smart card) sets the steps of a fake PAM
  run, used by this story and the Lock screen story. "wrong" fails.

## Out of scope for now

Desktop widgets, calendar events.

## Decisions

- Workspaces in the left wing: yes.
- One island per output. Popups and OSD show on the focused output only.
- Clipboard history stays in memory only: it can hold secrets that password managers
  do not mark.
- Lock screen idle delay: 5 minutes by default, then screens off after 30 more seconds.
  Both are settings.
- Keybindings: only the shell's actions. niri's own binds stay in `config.kdl`.
- niri owns its own settings (blur, hot corners, gaps): the shell does not copy them.
