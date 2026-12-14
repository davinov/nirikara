---
title: Troubleshooting
description: What to do when something goes wrong.
sidebar:
  order: 3
---

## The lock screen crashed

niri keeps the screens locked. Go to another TTY (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F3</kbd>),
log in, and run:

```sh
WAYLAND_DISPLAY=wayland-1 nirikara-lock
```

## Logs

The shell runs as a systemd user service:

```sh
journalctl --user -u nirikara -f
```
