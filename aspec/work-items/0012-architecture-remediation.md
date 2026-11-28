# Architecture review remediation

Status: complete. Review baseline: `56eccef`; the subsequent documentation reorganization on main is incorporated before publication.

## Findings and resolution

| Finding | Resolution and regression evidence |
| --- | --- |
| Frontend-owned finite mutations | Detached finite workers retain inherited repository leases and durable outcomes; real-binary tests kill the observer, reject conflicting startup, and verify eventual completion. Explicit `cancel OPERATION` reaps owned work before releasing leases. |
| Context inference and stale liveness | Reconnect matches canonical profile identity outside the workspace; multiple matches require an explicit environment. Liveness comes only from a generation-checked typed view. Tests edit/delete the source and reconnect from an unrelated directory. |
| Historical PR adoption | Typed state/head/body evidence distinguishes open reviewed work, unrelated historical PRs and owned response-loss recovery. Tests cover closed/merged branches, wrong heads and closure after a lost response. |
| Lifecycle and binary layering | Application runtime owns lifecycle, compatibility, reload and recovery decisions. Engine supplies process, snapshot, watcher, browser, Git and explicit-path lease mechanisms. Binary wiring constructs worker invocations. Lifecycle tests moved to the application layer. |
| Storage command/presentation policy | Desired state is an explicit transaction input; application owns evidence formatting and freshness display. Tests verify transaction atomicity and that command names alone cannot change desired state. |
| Diagnostic-driven ownership decisions | Typed OwnershipLost errors propagate through cleanup and lifecycle policy. A regression emits all former trigger words during an ordinary build failure and verifies fences are released. |
| TUI persistence on input thread | Bounded coalescing draft worker, asynchronous loading, visible save status and flush-before-submit/detach. Test holds a SQLite writer lock while input-side updates continue, then verifies the latest draft is durable. |
| Unfrozen Git planning context | Groups bind to the reviewed generation; changed and legacy identities fail before effects. Regression changes configuration and verifies no branch mutation. |
| Overbroad Git lease scope | Application supplies the group repository set. Shared Git metadata exclusion remains; disjoint group leases succeed concurrently. |

The desired architecture's artifact-only build gap is also covered: named provider artifact command arrays, distinct requires_build requirements, pure conflict/phase validation, provider prerequisites/leases, failure-gated launch, explicit source watches and shared-consumer reload invalidation. Providers are build-only in a selected profile variant; selected services use their own variant build steps.

## Second review

Rechecked new worker acceptance/outcome boundaries, cancellation cleanup, progress after journal retention, context identity, draft flush ordering and PR response loss. Fixed misleading mutation-lock diagnostics, unbounded cancellation/shutdown observer lists, missing artifact startup budgets, and PR closure after lost responses. Inherited mutation leases remain held by surviving finite/Git children after worker loss. No signals are authorized by persisted PIDs.

The final pass preserved typed ownership loss through finite/probe/Git workers and stopped subsequent group effects when cleanup is uncertain. Worker panics and ownership loss remain uncertain in the journal, rather than becoming ordinary failures. A regression injects cleanup failure, checks durable uncertainty and verifies no dependent PR effect. macOS CI also exposed a fixture that bypassed canonical context resolution; the fixture now uses canonical identities and tests reconnection through a symlink on both platforms.

## Verification

Linux: `make check` passes the dependency-layer guard, fmt, clippy with warnings denied and 94 tests. `cargo build --workspace --locked`, artifact-example static validation and `git diff --check` pass. All four isolated real-binary smoke scripts pass: basic lifecycle/terminal, lifecycle recovery, terminal interaction and Git editor/detached workers. No developer profiles or remote Git/gh services were used. macOS is covered by the unchanged CI matrix; it was not executed locally.

`make` now bootstraps the pinned Rust toolchain when Cargo is absent; the project image includes Python for smoke tests. The current cloud instance also has Rust on PATH. Editing/publishing the reusable cloud source configuration is not exposed by the available connector, so source-configuration promotion is not claimed.
