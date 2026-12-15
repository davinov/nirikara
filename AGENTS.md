# Agents

Read [README.md](README.md) first: it says what the shell is, how the crates are laid out, and how to run it.
This file only adds what an agent needs on top of it.

## Rules

- The shell is opinionated: one look, few options. Do not add a setting unless the issue asks for it.
- niri owns its own settings (blur, hot corners, gaps…). The shell does not copy them.
- The target is Arch Linux, rolling. Use recent GTK and libadwaita freely. No workarounds for old versions.
- Most readers are not native English speakers. In comments, commits, issues and PRs, write short, plain sentences with common words.
- Commit subjects: imperative and sentence case, with no prefix. For example, "Show the privacy icons right after the clock".
- Keep PR descriptions short: what changes and why. Link the issue.

## Check your work

CI ([check.yml](.github/workflows/check.yml)) runs these. Run them before you open a PR:

```sh
cargo clippy --all-targets -- -D warnings -A clippy::type_complexity
cargo test
scripts/headless.sh screenshot.png
```

`scripts/headless.sh` starts the shell in a real niri session, with no screen and no GPU, and saves a screenshot.
Look at the screenshot. For a visible change, attach it to the PR.
`scripts/nested.sh` and the gallery open windows. Use them only when you run on a desktop.

## Repository

- The repository uses SHA-256 object IDs. `actions/checkout` cannot fetch it: workflows clone with git.
- Never touch the user's real session: no `loginctl`, and no `niri msg` without a nested session.
