# locodev work items

Six implementation items cover the [desired architecture](../architecture/grand-architecture.md). They group closely coupled contracts while retaining bounded implementation checkpoints and all acceptance criteria. Items 0001, 0007 and 0004 are complete; the remaining items are planned. Completion evidence is recorded in each item.

Local files are awman's task source. Copy [0000-template.md](0000-template.md) for new tasks. IDs are stable; implementation order follows dependencies, not numeric order. Complete each checkpoint with focused verification before proceeding. Run `make check` for code changes and proportionate checks for documentation-only work.

## Implementation order and ownership

| Order | Work item | Depends on | Scope |
| --- | --- | --- | --- |
| 1 | [0001 — Shared commands and durable state (complete)](0001-command-lifecycle.md) | — | Application API, immutable context, direct frontend dispatch, storage boundary/migrations and operation/event journal |
| 2 | [0007 — Logs and state observations (complete)](0007-bounded-logs.md) | 0001 | Log retention/rotation/backpressure/replay, typed probes, freshness and health/Git/toolchain evidence |
| 3 | [0004 — Lifecycle, ownership and recovery (complete)](0004-responsive-lifecycle.md) | 0001, 0007 | Cancellation, repository leases, operation compatibility, profile generations and verified crash recovery |
| 4 | [0002 — Builds and dependency-aware reload](0002-reload-observability.md) | 0001, 0004, 0007 | Build/presence/runtime requirements, bounded change detection, source watches, debounce and affected-dependent rebuild/restart |
| 5 | [0008 — Complete terminal experience](0008-terminal-experience.md) | 0001, 0002, 0004, 0007 | CLI/TUI parity, role/build progress, scrolling/search, command palette and generation/recovery controls |
| 6 | [0003 — Coordinated Git](0003-coordinated-git.md) | 0001, 0004, 0007 | Shared/per-repo branches, commit/PR editors, recoverable group pushes and linked draft PRs |

This is a valid default sequence. Git does not need to wait for all terminal polish; its inline editors are part of 0003. Each item owns a coherent subsystem, with checkpoints so it can be implemented in reviewable changes. Combining these further would couple application/storage, process safety, filesystem scheduling, rendering and remote Git effects into overly broad tasks.

## Deficiency coverage

| Deficiency or temporary measure | Owner |
| --- | --- |
| Shared dispatch, immutable context and application-owned launch/browser policy | 0001 complete |
| Storage boundary, migrations and bounded operation/event journal | 0001 complete; conservative orphan reconciliation completed in 0004 |
| Responsive status/down and cancellable lifecycle | 0004 complete |
| Supervisor loss, stale ownership, escaped/daemonized services | 0004 complete; conservative unknown/unowned fences and verified manual recovery |
| Overlapping profiles and operation compatibility | 0004 complete; 0003 reuses its Git compatibility policy |
| Frozen profiles, edited/deleted sources and reviewed generation changes | 0004 complete |
| Whole-file polling, no debounce, whole-graph restart | 0002 |
| Build phases, failed rebuild handling, presence-only dependencies and cross-repo input watches | 0002; baseline builds/presence checks are implemented, scheduling/schema extensions remain |
| Bounded logs, backpressure and cursor/rotation contracts | 0007 complete |
| Typed state probes and freshness | 0007 complete |
| Read-only log attachment instead of stdin/PTY | Intentional contract, preserved by 0007; no implicit PTY feature request |
| Scrolling, command discovery, per-repo roles/build progress and complete frontend parity | 0008 |
| Reconnection during pending work and recovered stream/generation state | 0001 journal, 0004 ownership, 0007 streams, 0008 UI |
| Coordinated Git operations | 0003 |
| Keeping static validation and profile-authoring skill aligned with schema | 0001 shared validator contract, 0002 dependency/build rules, 0004 profile generations; each schema change updates skills/locodev and examples |

## Consolidation record

Former 0005 (durable state) is included in 0001. Former 0006 (leases), 0010 (recovery) and 0011 (profile generations) are included in 0004. Former 0009 (typed probes) is included in 0007. Superseded files were removed so awman does not treat them as additional tasks. The retained IDs and filenames preserve existing entry points.

## Completion discipline

Close an item only when its acceptance criteria pass and user documentation matches actual behavior. Record unresolved cases here or in a specifically linked follow-up, never as progress notes in the ideal architecture. Preserve working frontend detach/reconnect and static checker non-execution guarantees. A future API, arbitrary daemon adoption and interactive service stdin/PTY remain outside scope.
