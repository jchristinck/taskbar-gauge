# TaskbarGauge

Structure, build and behavior are described in `README.md`.

- Everything in this project is in English: documentation, code comments, user interface, commit messages and branch names.
- Do not stop the running display without asking. It locks `taskbar-gauge.exe` in the project folder; `target/` is not affected.
- Only the user can give the final verdict on looks, mouse handling and the menu in the taskbar.

## Release

Parameters for the `release` skill.

- Project name in the tag: `TaskbarGauge`
- Version: `version` in `Cargo.toml` (instead of `pyproject.toml`).
- Changelog in English: `## [Unreleased]`, categories Added, Changed, Deprecated, Removed, Fixed, Security.
- Checks: `cargo test --locked` and `cargo build --release --locked`, both without warnings. No Docker.
- Companion files: `Cargo.lock` (contains the project's own version; `cargo update --workspace --offline` updates it).
- CI: none, and no local CI mark either.
- Deployment: none, the program only runs locally on Windows.
