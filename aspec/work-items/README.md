# locodev work items

Six implementation items cover the [desired architecture](../architecture/grand-architecture.md). They group closely coupled contracts while retaining bounded implementation checkpoints and all acceptance criteria. All six items (0001, 0007, 0004, 0002, 0008 and 0003) are complete. Completion evidence is recorded in each item.

Local files are awman's task source. Copy [0000-template.md](0000-template.md) for new tasks. IDs are stable; implementation order follows dependencies, not numeric order. Complete each checkpoint with focused verification before proceeding. Run `make check` for code changes and proportionate checks for documentation-only work.

## Implementation order and ownership

| Order | Work item | Depends on | Scope |
| --- | --- | --- | --- |
| 1 | [0001 — Shared commands and durable state (complete)](0001-command-lifecycle.md) | — | Application API, immutable context, direct frontend dispatch, storage boundary/migrations and operation/event journal |
| 2 | [0007 — Logs and state observations (complete)](0007-bounded-logs.md) | 0001 | Log retention/rotation/backpressure/replay, typed probes, freshness and health/Git/toolchain evidence |
| 3 | [0004 — Lifecycle, ownership and recovery (complete)](0004-responsive-lifecycle.md) | 0001, 0007 | Cancellation, repository leases, operation compatibility, profile generations and verified crash recovery |
| 4 | [0002 — Builds and dependency-aware reload (complete)](0002-reload-observability.md) | 0001, 0004, 0007 | Build/presence/runtime requirements, bounded change detection, source watches, debounce and affected-dependent rebuild/restart |
| 5 | [0008 — Complete terminal experience (complete)](0008-terminal-experience.md) | 0001, 0002, 0004, 0007 | CLI/TUI parity, role/build progress, scrolling/search, command palette and generation/recovery controls |
| 6 | [0003 — Coordinated Git (complete)](0003-coordinated-git.md) | 0001, 0004, 0007 | Shared/per-repo branches, commit/PR editors, recoverable group pushes and linked draft PRs |

This is a valid default sequence. Git does not need to wait for all terminal polish; its inline editors are part of 0003. Each item owns a coherent subsystem, with checkpoints so it can be implemented in reviewable changes. Combining these further would couple application/storage, process safety, filesystem scheduling, rendering and remote Git effects into overly broad tasks.

## Pre-0008 review — 2026-11-28

Baseline: fetched `origin/main` at `f27df6aa538eea6db8256ca2f9c268507e46f004`, including merged [0004 / PR #3](https://github.com/prettysmartdev/locodev/pull/3) and [0002 / PR #4](https://github.com/prettysmartdev/locodev/pull/4). The earlier review of the stale `abc6f73` checkout is superseded. Before the next implementation, fetch and compare the working revision with current main; do not infer remaining work from an old checkout alone.

| Item | Rechecked implementation and evidence | Result |
| --- | --- | --- |
| 0001 | `lcd-app` direct command dispatch and immutable context; `lcd-store` migrations, transactions/replay; application and journal regression tests | Complete; schema 2 is a subsequent 0004 addition |
| 0007 | `lcd-engine/logs`, `observations`, store evidence; rotation/gap/sanitization/freshness tests | Complete; rendering refinements remain in 0008 |
| 0004 | Independent `control` worker, cancellable captures, `leases`, `generation`, conditional down and readiness handshake; lifecycle tests and lifecycle smoke | Complete; conservative manual recovery, not automatic adoption |
| 0002 | `watch` bounded metadata scanner/debounce, pure `affected`/`phases`, selected-process reload and build tests | Complete; retry is a subsequent watched edit, not a separate retry command |
| 0008 | Shared presentation, palette, scrolling/search, variant preview/apply and terminal smoke | Complete |
| 0003 | Shared Git group commands, durable drafts/workers, common metadata leases, reviewed commits, partial pushes and linked draft PRs; local-origin and fake-gh regressions | Complete; whole-file selection and explicit manual recovery for unsupported states |

Each item retains its original implementation checkpoints and completion evidence. 0008 owns the typed presentation boundary needed to render existing policy; it must preserve down-as-cancellation and manual recovery. 0003 owns shared-Git-directory exclusion, payload-aware retry identity, durable Git execution/drafts and inline editors. It must preserve the existing explicit shutdown requirement for unsafe mutations; there is no watcher pause API to assume.

Completed items retain their original contracts and completion evidence. Their old deficiency paragraphs are labelled historical; they are not requests to reimplement shipped behavior. Artifact-only provider builds are not a shipped schema capability or an added acceptance criterion in this review; the implemented build contract is ordered builds on selected service variants, separate from presence checks and explicit source watches.

Verification for this review: source/test/document cross-checks, local link/reference/dependency checks and `git diff --check`. A local `make check` attempt could not start because `cargo` is unavailable. Separately verified [PR #4 CI run 46154221796](https://github.com/prettysmartdev/locodev/actions/runs/46154221796): `make check` succeeded on both Ubuntu and macOS for PR head `377d633`; this is upstream evidence, not a new local run or proof of every recovery case.

0008 has since completed the typed presentation boundary, palette/variant controls, bounded searchable panes and terminal verification described in its completion evidence. 0003 is now the next implementation item. The table above records the review baseline, not a request to repeat completed work.

## Deficiency coverage

| Deficiency or temporary measure | Owner |
| --- | --- |
| Shared dispatch, immutable context and application-owned launch/browser policy | 0001 complete |
| Storage boundary, migrations and bounded operation/event journal | 0001 complete; conservative orphan reconciliation completed in 0004 |
| Responsive status/down and cancellable lifecycle | 0004 complete |
| Supervisor loss, stale ownership, escaped/daemonized services | 0004 complete; conservative unknown/unowned fences and verified manual recovery |
| Overlapping profiles and operation compatibility | 0004 complete; 0003 reuses its Git compatibility policy |
| Frozen profiles, edited/deleted sources and reviewed generation changes | 0004 complete |
| Bounded metadata scans, debounce and dependent-only restart | 0002 complete |
| Build phases, failed rebuild handling, presence-only dependencies and cross-repo input watches | 0002 complete |
| Bounded logs, backpressure and cursor/rotation contracts | 0007 complete |
| Typed state probes and freshness | 0007 complete |
| Read-only log attachment instead of stdin/PTY | Intentional contract, preserved by 0007; no implicit PTY feature request |
| Scrolling, command discovery, per-repo roles/build progress and complete frontend parity | 0008 complete |
| Reconnection during pending work and recovered stream/generation state | 0001 journal, 0004 ownership, 0007 streams, 0008 UI |
| Coordinated Git operations and shared Git metadata exclusion | 0003 complete |
| Payload-aware retry identity and legacy request migration | 0003 prerequisite complete |
| Keeping static validation and profile-authoring skill aligned with schema | 0001 shared validator contract, 0002 dependency/build rules, 0004 profile generations; each schema change updates skills/locodev and examples |

## Consolidation record

Former 0005 (durable state) is included in 0001. Former 0006 (leases), 0010 (recovery) and 0011 (profile generations) are included in 0004. Former 0009 (typed probes) is included in 0007. Superseded files were removed so awman does not treat them as additional tasks. The retained IDs and filenames preserve existing entry points.

## Completion discipline

Close an item only when its acceptance criteria pass and user documentation matches actual behavior. Record unresolved cases here or in a specifically linked follow-up, never as progress notes in the ideal architecture. Preserve working frontend detach/reconnect and static checker non-execution guarantees. A future API, arbitrary daemon adoption and interactive service stdin/PTY remain outside scope.

## Architecture remediation after 0003

[0012 — Architecture review remediation](0012-architecture-remediation.md) closes the cross-cutting review findings: application-owned lifecycle policy, explicit storage transitions, detached/cancellable finite work, verified generation and PR evidence, asynchronous drafts and scoped Git leases. It also adds named artifact-only requirements and an automated workspace dependency-layer guard. Its evidence supersedes earlier statements that artifact-only builds and finite-operation cancellation are unimplemented.
