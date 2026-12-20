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

- Each new page or popup gets a gallery story (`reg.gallery_story`), on fake data.
  So does a state that is hard to reach in the real shell: an error, an empty list, a device prompt.
- Options do not get their own story. A settings page is one story, whatever its options show or hide.
  Otherwise there would be one story for each combination of settings.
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

  To hover, click or scroll, use `--do 'nirikara-pointer move X Y'`, `click` and `scroll`.
  The page actions are in `crates/settings/src/binds.rs`. The real session has no system bus in CI:
  network, battery and Bluetooth show as missing. Fake them with `--mock` (python-dbusmock), and send
  notifications with `notify-send`. The script's header has examples. The gallery also covers these states.

- Show them in the PR: run `uploads put --destination screenshots --format markdown shots/*.png`. It uploads the images and prints one `![name](url)` line per image.
  Paste these lines in the PR description, or in the comment that talks about them, as if you had dropped the images in GitHub's editor.
- New UI must match the rest of the shell, and look like it belongs in GNOME.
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

- Never touch the user's real session: no `loginctl`, and no `niri msg` without a nested session.

## Review guidelines

For reviewers of a PR (Codex reviews every PR):

- The diff does what the linked issue asks, and nothing more.
- It follows the rules above: no new setting the issue does not ask for, nothing that niri already owns.
- Each new page or popup, and each state that is hard to reach, has a gallery story. Do not ask for a story per option of a settings page. The UI uses libadwaita and `nirikara_core::widgets`, and names a user knows.
- Look for what breaks on real hardware: several outputs, batteries, devices that come and go while the shell runs.
- Security code (lock, polkit, passwords) and CI changes need a careful read: say so when a PR touches them.
- Comments, commits and the PR text use short, plain sentences.
