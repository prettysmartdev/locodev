# Work Item: Task

Title: Reliable lifecycle, ownership and recovery
Status: complete
Depends on: 0001, 0007

## Summary

Complete the supervisor state machine, including cancellation, cross-profile ownership, profile generations and recovery. These share ownership/generation invariants and must not implement competing notions of a running environment.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Make startup/build/reload/shutdown responsive and cancellable with bounded cleanup.
2. Add repository leases and operation compatibility without weakening ownership.
3. Freeze running profile generations; validate and apply explicit changes while retaining control of old generations.
4. Reconcile supervisor loss using verified identity and the same leases/generation journal.

## Implementation Details

### Responsive lifecycle control and cancellation

Before 0004, synchronous startup/reload delayed status/down and cancellation was incomplete. The implemented independent control loop and cancellable worker are described in the completion evidence.

Make supervisor control responsive while prerequisites, service launches, readiness checks and reloads execute. Run builds as well as probes through cancellable operation handles and emit phase transitions. Status reads and log observers do not wait on an operation lock.

Define desired/building/starting/ready/degraded/stopping/stopped/unknown transitions, plus a distinct present-only repository role. Give commands, readiness retries and graceful shutdown explicit budgets. Down requests cancellation of startup/reload, stops dependent processes in reverse order, terminates probes and reaps owned children. Escalate only for verified owned processes. Roll back only resources started by the failed operation.

A duplicate request with the same operation ID returns its existing outcome. Conflicting operations return an actionable busy result. Client detachment is not cancellation. A down success acknowledgement occurs only after cleanup and mutation ownership release; cleanup failure remains visible with retry information.

### Repository leases and safe operations while running

Before 0004, environment locks did not exclude overlapping profiles and pull/test used blanket refusal. Canonical worktree leases and explicit safe-test compatibility now implement the contract below.

Canonicalize repository/worktree identities and acquire leases in stable order for every affected repo. A conflicting profile receives the owning environment and a recovery action. Acquire the complete lease set before side effects; release partial acquisitions on failure. Distinguish live service ownership from temporary operation mutation leases. Handle aliases, symlinks and Git worktrees explicitly.

Replace blanket pull/test refusal with a documented compatibility policy shared by both frontends. State reads and logs can coexist with services. Arbitrary test/pull commands are conservatively mutating by default; a validated explicit capability may declare tests safe alongside services. Pulls and unsafe tests offer a stop/run/restart plan and never stop services implicitly. Hold the operation lease through completion and coordinate watcher suspension/rescan to prevent half-applied file changes from triggering reload.

Live owner loss uses this item's evidence-based recovery checkpoint; lease age or a stale PID alone never authorizes takeover.

### Supervisor-loss reconciliation and safe ownership recovery

Live-supervisor reconnection works. Supervisor SIGKILL can leave services alive; persistent fences now block replacement launch and provide manual recovery instructions. Persisted PIDs never authorize adoption or signals.

Journal generation and process ownership evidence at spawn, including platform-verifiable process identity and launch context. Reconcile unfinished operations, live supervisor availability, leases and probe observations before admitting a replacement owner. Serialize recovery so competing frontends cannot start duplicate environments.

Define a macOS/Linux ownership mechanism that survives or safely diagnoses supervisor loss. Verify stable process identity rather than numeric PID alone before adopting or signaling. When supported evidence permits recovery, restore status/log/control and show the recovered generation. When it does not, classify processes unknown/unowned, prevent conflicting launches and present concrete manual recovery steps. Never sweep processes by executable name or ports.

Detect and report services that escape/daemonize beyond the supported ownership model. Do not pretend they were stopped. Keep the foreground-service contract explicit; arbitrary daemon adoption is not required. Preserve the already-supported live-supervisor reconnection path.

### Profile generations, schema contracts and variant changes

Private frozen snapshots and environment-ID control now preserve running identity after source edits/deletion. Schema 1 remains strict and compatible; preview/apply binds reviewed running and proposed generation digests.

Freeze a validated profile snapshot, canonical identity, selected top-level variant and content digest into each runtime generation. Reconnection displays the running snapshot, even if the file/default variant changed. Show desired-versus-running drift explicitly. Status and down must remain available when the profile has been edited, removed or become invalid, through durable environment identity.

Preserve the implemented static `validate` contract and add generation-aware preview/apply semantics for profile and variant changes through shared commands. Validate the entire proposed graph first; applying a changed generation uses a reviewed stop/restart plan and lease transfer. Preserve the previous snapshot and report partial failure; do not silently relabel existing processes or promise automatic rollback of external effects.

Exercise schema 1 with representative native reload, managed reload, subset-variant and service-URL profiles. Document paths, command environments/timeouts, dependency requirements and URL overrides precisely. Unknown versions/fields fail with locations and next actions. Add migrations only when a schema change actually needs them; preserve compatible existing profiles.

## Acceptance Criteria

- Status and down are serviced during a blocked readiness probe; injected scheduler tests show control does not wait for the probe deadline.
- Cancel before launch, between dependency launches, during a build, readiness and reload leaves no owned fixture process or held mutation lock.
- Repeated down/cancel is safe; up never succeeds before selected readiness criteria pass.
- A CLI/TUI crash does not cancel supervisor-owned work; a replacement frontend can observe its operation ID and control it.
- Two profiles addressing the same canonical repo cannot launch independent conflicting service owners; failed acquisition makes no changes.
- Disjoint repo operations proceed without unnecessary global blocking, and opposite acquisition orders cannot deadlock.
- Safe declared tests can run while services remain active; unsafe operations show an explicit stop/run/restart plan before effects.
- A failed pull/test preserves per-repo outcomes and releases its operation leases; watcher resumption does not hide file changes.
- After supervisor SIGKILL, a new frontend either regains verified control or exposes an actionable unknown/unowned state without duplicate launch.
- PID reuse, stale sockets/locks and matching unrelated processes cannot cause an unrelated process to be adopted or signaled.
- Two simultaneous recovery attempts produce at most one owner and consistent durable results.
- A frontend crash during startup/reload and reconnection from a sibling repo preserves correct operation/generation identity; escaped children are reported truthfully.
- Editing defaults, commands, paths or URLs does not change the identity/details of already running services.
- A malformed or deleted profile cannot prevent explicit status/down of a known running environment.
- Invalid variant changes have no side effects; a valid applied change produces one correctly identified generation with accurate progress and failure state.
- Documented example profiles validate, and CLI/TUI preview the same plan and compatibility warnings.

## Test Considerations

Use controllable probes, fake clocks and local process fixtures with bounded polling. Cover simultaneous commands, failed rollback, signal escalation and immediate commands after down.

Use isolated overlapping/disjoint profiles, path aliases and local Git worktrees. Control concurrency with barriers, not sleeps. Verify compatibility and watcher coordination through fake adapters.

Use isolated process fixtures and fake platform identity adapters to force PID-reuse and stale-evidence cases. Test supervisor crash at journal boundaries with bounded cleanup on macOS/Linux; never use real developer services.

Use profile snapshot fixtures, edits during running operations and missing-file cases. Test generation transitions with fake processes/leases and pure schema fixtures.

Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.

## Completion evidence

- The socket/control loop is independent of the lifecycle worker. Cancellable finite commands cover prerequisites, builds and readiness, including managed reload. `down` cleans owned groups before releasing leases and acknowledging; failures remain visible. Exit inspection keeps children unreaped with WNOWAIT until group signals finish, so recycled persisted PIDs are never used.
- Sorted canonical worktree leases exclude overlapping profiles and aliases. Temporary mutation leases coexist only with explicitly declared safe tests; unsafe commands return a stop/run/restart plan. No active watcher sees unsafe mutation because those operations require explicit shutdown. Per-repo command outcomes survive failures.
- Crash fences precede service effects and survive supervisor death. Spawn journals include generation, cwd and available platform identity evidence. Recovery deliberately implements the acceptance criterion's **unknown/unowned/manual recovery** branch, not automatic adoption. Missing identity, stale sockets, old PIDs and competing recovery attempts cannot authorize signals or duplicate launch. Foreground process-group ownership remains mandatory.
- Private frozen snapshots survive source edits/deletion. Shared preview/apply validates the entire desired graph and binds the reviewed running/proposed digests; conditional down rejects a changed running generation. Previous snapshots survive partial failure. CLI environment IDs and TUI reconnection retain control/details. Schema 1 remains compatible; the optional safe-test capability is validated and documented. SQLite migration 2 adds atomic request-ID deduplication within retained history.
- `make check` passes formatting, warning-free clippy and 48 tests on Linux. Tests cover blocked prerequisite/build/readiness/reload cancellation, cancellation before launch, rollback, lease aliases/disjoint roots/crash fences, deleted snapshots, request replay and storage failure during cleanup. Existing build/reload and evidence suites remain passing.
- `cargo build --workspace --locked`, `git diff --check`, the existing terminal smoke at two sizes and `scripts/lifecycle-smoke.py` pass. The added smoke exercises safe/unsafe commands, generation preview/apply, invalid/deleted source, initiating-client SIGKILL during readiness, supervisor SIGKILL and simultaneous replacement attempts.

Operational boundaries: all cooperating profiles must use the same data home; separate Git worktrees have independent working-file leases. Arbitrary escaped daemons are unsupported and are never adopted. Recovery fences require verified manual cleanup before removal. Full terminal command discovery/variant selection remains in 0008. Incremental/debounced reload was subsequently completed by 0002. macOS verification is supplied by the existing CI matrix rather than claimed as a local run.
