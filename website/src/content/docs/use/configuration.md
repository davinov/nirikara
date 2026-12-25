---
title: Configuration
description: The config file and its default values.
sidebar:
  order: 3
---

The settings app (<kbd>Mod</kbd>+<kbd>,</kbd>) changes everything below. You
can also edit the file by hand: `~/.config/nirikara/config.toml`. The shell
reloads it when it changes.

Leave out a key to keep its default. These are the defaults:

```toml title="~/.config/nirikara/config.toml"
[clock]
format = "%a %e %b  %H:%M"   # strftime format

[modules]
disabled = []                # module ids, for example ["dock", "glow"]

[idle]
lock_after = 300             # seconds, 0 to never lock
screens_off_after = 330
lock_grace = 5               # seconds of dimmed screen before the idle lock; input cancels it, 0 locks at once

[appearance]
black = false                # solid black panes; the dock and the open island keep some glass
opacity = 0.35               # glass opacity at rest
opacity_open = 0.6           # the same, when the island is open
attached = false             # attach the panes to the screen edges
ears = true                  # curved corners where attached panes meet the edge
always_dark = true           # stay dark in the light style, like GNOME; black panes always do
glass_light = true           # a faint light and rim on the glass
fullscreen_reveal = true     # over a fullscreen window, the screen edges show the panes

[background]                 # see the Background page
mode = "image"               # "image" or "generative"
image = ""
fit = "zoom"                 # "zoom", "fit", "stretch" or "center"
color = "#241f31"            # behind the image, and around it with "fit"
overview_blur = true

[background.generative]
pattern = "fold"             # "fold", "glass", "stripes" or "custom"
colors = ["#f8c825", "#f77f0c", "#e3242b", "#c051c8", "#3d82e0"]
colors_dark = ["#c64fcf", "#d51a25", "#2a3fb5", "#6a2ca0", "#2f6ee0"]
speed = 1.0
swirl = 1.0                  # fold and glass
hexagons = 5                 # glass only
size = 1.0                   # glass only
horizontal = false           # stripes only: stripes that go across
shader = ""                  # custom only: a GLSL fragment shader file

[notifications]
timeout_secs = 5
do_not_disturb = false
lock_screen = "count"        # "off", "count", "apps" or "full"

[monitor]
app = ""                     # the app the monitor page opens, empty for Resources
ignored_apps = []

[monitor.app_cpu]            # also memory, temperature and disk
on = true
limit = 90.0
minutes = 2

[workspaces]
scroll = true                # scroll on the wing to switch workspaces
hide = "intellihide"         # like the dock's, at the left edge

[dock]
hide = "intellihide"         # "intellihide", "autohide" or "never"
icon_size = 40
pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop", "org.gnome.Console.desktop"]

[launcher]
island_button = false        # an app grid button in the island

[window_title]
max_length = 40              # longer titles end with an ellipsis
icon = true                  # the app's icon before the title

[keybindings]                # action = "keys", set from Settings > Keyboard

[plugins.updates]            # each plugin's options, under its name
```

The [Background](../background/) page explains the `[background]` keys, and how
to write a custom shader.
