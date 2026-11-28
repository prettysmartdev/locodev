# Working on locodev

Read `aspec/foundation.md` and `aspec/architecture/grand-architecture.md` for product decisions and desired architecture. `aspec/architecture/design.md` maps the current code; `aspec/work-items/README.md` tracks known gaps and sequencing.

- Build with `cargo build --workspace --locked`; verify with `make check`.
- Keep Rust crates and modules small. Pure graph planning must not execute commands or depend on terminals/SQLite.
- New behavior belongs in the shared application/engine path, with CLI and TUI adapters. Do not add independent orchestration policy to the TUI.
- Use isolated temporary homes and repositories in tests. Never test against the user's ~/.locodev or launch their actual services.
- Preserve process ownership and bounded cleanup. Never stop a process using only a persisted PID.
- Update README/examples for user behavior. Keep the grand architecture purely about the desired end state; put deficiencies, migration steps and completion evidence in aspec/work-items. Mark planned work as planned.
- `.awman/README.md` describes local agent setup. Do not commit credentials, generated agent state or local profile data.

## Agent Git identity

When Codex creates commits for cohix, use `Connor Hicks <connorjhicks@gmail.com>`
for both author and committer. Never use `connor.itouch@gmail.com` or the
DeeJayHicks identity, including in co-author trailers. Before each commit, verify
`git var GIT_AUTHOR_IDENT` and `git var GIT_COMMITTER_IDENT`; environment defaults
can be reset between sessions. Set repository-local identity explicitly when
needed, and do not add agent co-author trailers.

This instruction applies only to Codex's commits for cohix. Other contributors
may use their own identities; do not enforce an identity allowlist, change their
attribution, or install identity hooks or CI restrictions.
