# Working on locodev

Read `aspec/foundation.md` and `aspec/architecture/grand-architecture.md` for product decisions and desired architecture. `aspec/architecture/design.md` maps the current code; `aspec/work-items/README.md` tracks known gaps and sequencing.

- Build with `cargo build --workspace --locked`; verify with `make check`.
- Keep Rust crates and modules small. Pure graph planning must not execute commands or depend on terminals/SQLite.
- New behavior belongs in the shared application/engine path, with CLI and TUI adapters. Do not add independent orchestration policy to the TUI.
- Use isolated temporary homes and repositories in tests. Never test against the user's ~/.locodev or launch their actual services.
- Preserve process ownership and bounded cleanup. Never stop a process using only a persisted PID.
- Update README/examples for user behavior. Keep the grand architecture purely about the desired end state; put deficiencies, migration steps and completion evidence in aspec/work-items. Mark planned work as planned.
- `.awman/README.md` describes local agent setup. Do not commit credentials, generated agent state or local profile data.

## Git identity

Before committing, run `./scripts/setup-git-identity.sh`. All human authors,
committers and co-author trailers must use `Connor Hicks <connorjhicks@gmail.com>`
(the verified `cohix` identity). Do not use inherited Git identity settings or add
agent co-author trailers. Never bypass the identity hooks. GitHub's standard
merge committer is allowed. CI checks the full reachable history.
