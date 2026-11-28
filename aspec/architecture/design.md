# Implementation map

`lcd-profile` parses TOML, rejects invalid references/paths/URLs, and infers the workspace root from repository path suffixes. Explicit absolute `root` removes ambiguity.

`lcd-plan` validates selected repo variants and creates a stable topological plan. Dependencies start first; shutdown visits the plan in reverse. Profile variants explicitly choose all required repos.

`lcd-engine` executes bounded commands and supervises long-running services in separate Unix process groups. Each canonical profile/workspace pair has an OS file lock and Unix socket. Live status comes from that supervisor. SQLite uses WAL, a busy timeout and an append-only events table. Per-repo logs use deterministic file names under the data directory.

`lcd` adapts commands and terminal input. `lcd up` detaches a supervisor; no-argument `lcd` opens the TUI. CLI plain output works through pipes and respects NO_COLOR. Browser opening delegates to `open` on macOS or `xdg-open` on Linux.

See [grand architecture](grand-architecture.md) for desired boundaries and contracts, and the [work-item index](../work-items/README.md) for known gaps and implementation sequencing. Do not turn current placement into a permanent layering rule.
