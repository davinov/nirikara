# Agents

Read [README.md](README.md) first: it says what the shell is, how the crates are laid out, and how to run it.
This file only adds what an agent needs on top of it.

## Rules

- The shell is opinionated: one look, few options. Do not add a setting unless the issue asks for it.
- niri owns its own settings (blur, hot corners, gaps…). The shell does not copy them.
- The target is Arch Linux, rolling. Use recent GTK and libadwaita freely. No workarounds for old versions.
- Most readers are not native English speakers. In comments, commits, issues and PRs, write short, plain sentences with common words.
- Commit subjects: imperative and sentence case, with no prefix. For example, "Show the privacy icons right after the clock".
- Keep PR descriptions short: what changes and why. Link the issue. No "Generated with" footer.
- Open the PR yourself (`gh pr create`), after the checks below pass.

## Check your work

CI ([check.yml](.github/workflows/check.yml)) runs these. Run them before you open a PR:

```sh
cargo clippy --all-targets -- -D warnings -A clippy::type_complexity
cargo test
scripts/headless.sh screenshot.png
```

`scripts/headless.sh` starts the shell in a real niri session, with no screen and no GPU, and saves a screenshot.
`scripts/nested.sh` and the gallery open windows. Use them only when you run on a desktop.

## UI changes

- Each new page, popup or state gets a gallery story (`reg.gallery_story`), on fake data.
- Take a screenshot of each story, and look at it:

  ```sh
  scripts/headless.sh shots/<name>.png target/debug/nirikara-gallery --story "<story title>"
  ```

- Also test it in the real shell. Open the page and drive it with steps, then take shots.
  The script's header lists the steps. For example:

  ```sh
  scripts/headless.sh shots/qs-down.png --do 'gapplication action dev.nirikara.Shell quick-settings' \
      --shot shots/qs.png --do 'wtype -k Down'
  ```

  The page actions are in `crates/settings/src/binds.rs`. The real session has no system bus in CI:
  network, battery and Bluetooth show as missing. Use the gallery for those states.

- Show them in the PR: once it is open, run `uploads attach shots/*.png`. It uploads the images and shows them in one comment on the PR. Run it again after new shots: it updates that comment.
- The bar is the rest of the shell: it must look like it belongs in GNOME.
  Compare with [the screenshots](website/src/assets/shots/) and with the closest page (media, screenshots, quick settings).
  - Use libadwaita widgets and style classes (`boxed-list`, `pill`, `suggested-action`…) before your own CSS.
  - Reuse `nirikara_core::widgets` (headers, tiles, sliders) and the same spacing as the other pages.
  - Icons over raw names: show what a user knows (a model name, an icon), not only `eDP-1`.
- Fix what looks wrong in your screenshot before you open the PR. Say in the PR what still looks off.

## Tools

You may install a tool with `pacman` to test your change, when it is small and comes from Arch's official repositories (core, extra).
Never use the AUR or a script from the web.
If the change depends on the tool, also add it to the package lists in [agent.yml](.github/workflows/agent.yml) and [check.yml](.github/workflows/check.yml).

## Repository

- The repository uses SHA-256 object IDs. `actions/checkout` cannot fetch it: workflows clone with git.
- Never touch the user's real session: no `loginctl`, and no `niri msg` without a nested session.
