# Work Item: Task

Title: Shared application contracts and durable state
Status: complete
Depends on: none

## Summary

Replace frontend subprocess dispatch with one typed application API and a durable operation/event store. This is one foundation item: its API and journal contracts are designed together, before lifecycle policy expands.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Extract context, commands, events and adapters while preserving all existing operations.
2. Add versioned storage, migrations and snapshot/event replay behind that contract.

## Implementation Details

### Shared application commands and frontend parity

Before 0001, TUI actions invoked CLI subprocesses and supervisor/browser policy lived in main.rs. The shared application boundary below is implemented; see completion evidence.

Create an immutable EnvironmentContext carrying canonical profile identity, workspace root, selected profile variant and generation. Resolve context once at entry. Define typed commands, results, errors and progress events with stable operation IDs. Keep planning pure.

Move supervisor launch, browser-opening policy, command selection and operation wiring below presentation. CLI and TUI call the same application service; the TUI no longer spawns lcd for actions or periodic status. A shared command catalogue supplies supported actions and argument metadata without importing clap or ratatui into the engine. Frontends own input/editors and rendering only. Use narrow interfaces for process, browser and event adapters.

Split responsibilities into small modules; introduce crates only where a dependency boundary justifies one. The persistence checkpoint below completes storage; lifecycle scheduling and recovery belong to 0004.

### Durable operation state and storage boundaries

Before 0001, SQLite stored append-only engine history without migrations or durable operation state. The storage boundary below is implemented; 0004 subsequently extended it to schema 2.

Define typed persisted environment generations, operation records, observations, event sequence numbers and terminal outcomes. Put storage schema and migrations behind a small lower-layer store interface; engine/application policy consumes it without embedding SQL in frontends.

Preserve existing history through a versioned transactional migration. Persist intent before effects and results after observations; mark interrupted phases uncertain rather than asserting completion. Keep desired state, historical observations and live evidence separate. Provide bounded snapshot-plus-event replay with a detectable sequence gap and snapshot resync path.

Specify transactions and retention for operation/event history. Handle busy, disk-full, migration and corrupt-state errors explicitly without silently recreating the database or inferring services are stopped. An unavailable store prevents new operations requiring durable ownership; preserve live control/cleanup of already owned processes. Orphan reconciliation is owned by the recovery checkpoint in 0004.

## Acceptance Criteria

- CLI and TUI submit equivalent typed requests and receive equivalent operation outcomes for every existing action, including plan, probes and URL opening.
- No TUI action or status path launches an lcd subprocess. No frontend decides retry, launch or dependency policy.
- A browser launcher failure retains the URL and actionable error; no browser opens without a user request.
- Existing command names, global flags, profile ambiguity behavior and attach/detach semantics remain intact. `validate` checks every profile variant without commands, repo inspection, browser launch or runtime state writes; it remains callable before any environment exists.
- An existing bootstrap database migrates without losing event history; a failed migration leaves a usable prior version or an explicit recoverable error.
- Restart at each operation journal boundary produces completed, failed or uncertain state correctly; historical running events never imply current liveness.
- A reconnecting client obtains a consistent snapshot and ordered subsequent events without silent omissions.
- Storage errors cannot produce a false success acknowledgement or stop an unrelated process.

## Test Considerations

Use fake application/process/browser boundaries to compare frontend requests and results; retain a small CLI/TUI smoke test. Assert the crate dependency direction without building a general-purpose architecture framework.

Use temporary SQLite databases, injected write failures and migration fixtures. Test transaction rollback and reconnect sequence gaps without real services.

Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.

## Completion evidence

Implemented both checkpoints in `lcd-app` and `lcd-store`. CLI and TUI share typed requests and the catalogue; all TUI subprocess dispatch is removed. Context is immutable and supervisor startup receives the resolved source snapshot through a pipe. Validation retains its standalone static path. Browser failures retain usable URLs.

Schema version 1 preserves bootstrap history in a transaction and separates desired state, generation fingerprints, uncertain intent, terminal outcomes and historical observations. Transactions keep operation/event writes atomic; bounded snapshots/replay detect retention gaps. Busy, full, corrupt and unsupported schemas are explicit failures. Live cleanup remains available when journaling fails, with no false success acknowledgement.

Verification on Linux: `make check`, `cargo build --workspace --locked`, and `python3 scripts/smoke.py`. Added frontend request/catalogue parity, fake browser/process, immutable snapshot, migration/restart boundary, rollback, replay gap/pagination, busy/corrupt/disk-full and storage-failed shutdown coverage. The smoke test covers background startup, sibling reconnection, logs/URLs, two terminal sizes, detach/abrupt TUI exit, down and failed startup. macOS remains covered by the repository CI matrix, not locally exercised.

The subsequent 0004 completed cancellation/leases, generation changes and conservative manual orphan recovery; 0007 completed typed evidence and bounded log streams. Automatic orphan adoption remains unsupported. Journal generation records deliberately retain fingerprints rather than argv/environment secrets. These are the existing subsequent-item boundaries, not claims of recovery or liveness from historical data.
