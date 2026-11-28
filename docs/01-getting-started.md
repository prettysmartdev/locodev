# 1. Install and start your environment

Install `lcd` from a checkout of this repository with the pinned Rust toolchain. macOS and Linux are supported.

```sh
./scripts/cargo install --path crates/lcd --locked
mkdir -p ~/.locodev
cp examples/fullstack.toml ~/.locodev/fullstack.toml
```

Edit the profile for your repos and commands. The example expects sibling `api/` and `web/` directories. Paths are relative to their common workspace root, inferred when you run lcd inside either repo (including subdirectories). Set an absolute `root` if inference is ambiguous or you want to launch explicitly from elsewhere.

## Start your first session

From one of the repositories configured in your profile:

```sh
lcd validate --profile fullstack
lcd plan
lcd doctor
lcd up
lcd
```

Validation checks the profile without running project commands. Review the plan and prerequisite results before starting services. `lcd up` starts services in dependency order and waits for configured readiness checks; bare `lcd` opens the terminal interface.

Closing the terminal interface leaves services running. Reopen it with `lcd`, or stop the environment with `lcd down`.

When reusing a profile across workspaces, commands from a participating checkout target that workspace even if another is running. An explicit profile can still reconnect to its sole live workspace from outside participating checkouts; use `--environment ID` to choose one explicitly.

---

[Guide contents](README.md) · [Next: 2. Configure repositories and variants](02-profiles.md)
