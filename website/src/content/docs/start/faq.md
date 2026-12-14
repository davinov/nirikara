---
title: FAQ
description: Short answers to common questions about nirikara.
sidebar:
  order: 4
---

## Can I make it look the way I want?

Only up to a point. nirikara is opinionated: it is made to its author's taste,
with one look close to GNOME. You can turn each module off, pick the accent
color, the style and the background, change the shortcuts and add plugins. You
cannot restyle the island, move the bars or rearrange the pages. If you want a
shell you can shape at will, another niri shell will suit you better.

## What does it replace?

A bar (Waybar), a notification daemon (mako, dunst), an app launcher (fuzzel),
a lock screen (swaylock), a polkit agent, a clipboard manager and volume pop-ups.
Each one is a module: turn off the ones you want to keep from another tool.

## Does it need GNOME?

No. It uses GTK and libadwaita, like GNOME apps, and the same system services
(NetworkManager, UPower, BlueZ…). It does not need GNOME Shell or a GNOME
session. It sets GNOME's style, accent color and fonts, so GNOME apps follow
your choices.

## Does it work with Sway, Hyprland or another compositor?

No. It talks to niri directly, for workspaces, windows, the overview and
outputs.

## Does it work with several screens?

Yes. The island and the wings show on every screen.

## How much memory and CPU does it use?

On our test machine, about 90 MB of memory (PSS), a few minutes after start.
At idle, the CPU use is near zero, except while the animated background shows:
then a few percent of one core. The background stops when a window covers it,
and in power-saver mode. Choose a picture or a plain color to save more.

## Where are my settings?

In `~/.config/nirikara/config.toml`. The settings app writes this file, and the
shell picks up changes at once. You can also edit it by hand: see
[Configuration](../../use/configuration/).

## Is it stable?

It is young. Use it every day if you like, but expect changes between versions.
There are no packages yet: you build it from the source.

## How do I remove it?

See [Uninstall](../install/#uninstall).
