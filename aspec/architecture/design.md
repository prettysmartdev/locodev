# Implementation map

`lcd-profile` parses TOML, rejects invalid references/paths/URLs, and infers the workspace root from repository path suffixes. Explicit absolute `root` removes ambiguity.

`lcd-plan` validates selected repo variants and creates a stable topological plan. Dependencies start first; shutdown visits the plan in reverse. Profile variants explicitly choose all required repos.

`lcd-engine` executes bounded commands and supervises long-running services in separate Unix process groups. Each canonical profile/workspace pair has an OS file lock and Unix socket. Live status comes from that supervisor. Runtime observations are written through `lcd-store`; the engine contains no SQL. Per-repo/per-generation logs use bounded rotated segments under the private data directory. `logs` drains byte streams independently of observers, sanitizes incrementally and exposes bounded cursor replay to both frontends. `observations` executes bounded finite captures, interprets probes and observes machine-readable local Git state. Typed evidence lives in the lower-layer store and is included in transactional snapshots; status distinguishes live supervisor evidence from fresh/stale historical checks.

`lcd-store` owns schema version 1, transactional migration of the bootstrap events table, desired state, generation fingerprints, operation intents/outcomes and typed observation events. Store errors distinguish busy, full, corrupt, migration and unavailable failures. Snapshot reads use a single transaction; replay pages are bounded and expired cursors return a snapshot. Retention keeps 1,024 entries per environment, refusing new work rather than evicting uncertain operations. Referenced generations (including the desired generation) survive pruning.

`lcd-app` owns immutable resolved context, typed commands/results/errors/progress, the shared command catalogue and dispatch. Narrow process and browser adapters keep supervisor launch and explicit URL opening below presentation. Source snapshots are passed to supervisors through stdin, without storing profile secrets in the journal. Every request gets an ID; effectful requests additionally receive a stable SQLite operation ID. Intent and terminal event writes are atomic with operation state; an interrupted intent stays uncertain. Recovery/adoption and generation-change workflows remain in 0004.

`lcd` adapts commands and terminal input. `lcd up` detaches a supervisor; no-argument `lcd` opens the TUI. CLI plain output works through pipes and respects NO_COLOR. Both frontends call `lcd-app` directly; TUI refreshes use shared status and snapshot/event replay. The system browser adapter delegates to `open` on macOS or `xdg-open` on Linux with a ten-second budget.

See [grand architecture](grand-architecture.md) for desired boundaries and contracts, and the [work-item index](../work-items/README.md) for known gaps and implementation sequencing. Do not turn current placement into a permanent layering rule.
