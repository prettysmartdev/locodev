# Project foundation

Name: locodev. Executable: `lcd`. Platforms: macOS and Linux.

Purpose: make a development environment spanning interconnected repositories understandable and repeatable from any participating repository. A profile in `~/.locodev/*.toml` describes repository locations, profile variants, repository variants, dependencies, prerequisites, state probes, commands, readiness, tests, reload ownership and named service URLs.

A profile has a default top-level variant. Each top-level variant explicitly selects repository variants; runtime dependencies validate the selection. Presence-only requirements validate another checkout without running its commands. Ordered per-variant build steps precede initial launch and managed restarts. Missing requirements, conflicting variants and cycles are actionable errors, never silently repaired by guessing. A variant may select only part of the profile.

`lcd` opens the ratatui TUI. CLI commands offer the same operations. Services run in the background; attaching to or detaching from logs does not change their lifetime. The TUI has repository tabs, overall status, details, live logs and Ctrl shortcuts. Named URLs are available in both interfaces and open only on user action.

Use idiomatic Rust, small modules and narrow crates. Persist operation history and eventual reconciled state in `~/.locodev/data/db.sqlite`. Never use historical database state as proof that a process is currently alive. Prefer a simple local supervisor over a distributed scheduler.

Read [grand architecture](architecture/grand-architecture.md) for the desired end state and design tenets. [Work items](work-items/README.md) track implementation gaps, acceptance criteria and sequencing. Read [testing](devops/testing.md) before changing checks.
