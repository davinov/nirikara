---
title: Code and gallery
description: How the code is organized, and how to work on the look.
sidebar:
  order: 1
---

## The gallery

```sh
cargo run -p nirikara-gallery
```

The gallery shows each part of the shell on fake data: the island pages, the
wings, the dock, the lock screen and the settings app. Its Hardware tab
changes the fake state (battery, network, a login with a fingerprint...).
Style sheets reload when you save them.

To see the real shell, use the [nested session](../nested/).

## The crates

| Folder | What it holds |
|---|---|
| `crates/core` | The island, the wings, glass panes and the module API |
| `crates/modules` | One folder per feature |
| `crates/config` | The config file and its defaults |
| `crates/settings` | The settings app |
| `crates/lock` | The lock screen, a separate program |
| `crates/gallery` | The gallery |
| `crates/shell` | The `nirikara` program |
| `crates/plugin` | The plugin API |
| `plugins/` | The plugins that come with nirikara |

## Checks

```sh
cargo clippy --all-targets
cargo test
```
