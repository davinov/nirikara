---
title: Nested session
description: Run nirikara in a nested niri window, apart from your session.
sidebar:
  order: 2
---

You can try nirikara without changing your session. From a clone of the repository:

```sh
scripts/nested.sh
```

It builds the shell and runs it in a niri window. Your config is not touched.

In this window, <kbd>Mod</kbd> is <kbd>Alt</kbd>, because your session already uses <kbd>Super</kbd>:

| Keys | What it does |
|---|---|
| <kbd>Alt</kbd>+<kbd>Space</kbd> | App launcher |
| <kbd>Alt</kbd>+<kbd>S</kbd> | Quick settings |
| <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd> | Quit |
