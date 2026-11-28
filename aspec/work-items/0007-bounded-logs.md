# Work Item: Task

Title: Bounded logs and typed state observations
Status: planned
Depends on: 0001

## Summary

Provide the shared observable data plane: bounded reconnectable logs and typed, fresh health/Git/toolchain evidence. Presentation and mutation workflows remain outside this item.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Implement retention, rotation, cursors and backpressure with byte-stream tests.
2. Implement typed probes, freshness and status aggregation using the shared observation contract.

## Implementation Details

### Bounded logs, rotation and reconnectable streams

Per-repo logs have no retention limits, and attachment lacks an explicit backpressure/replay contract.

Provide per-repo/per-generation log streams with bounded disk retention, bounded in-memory buffers and explicit cursors. Define rotation, maximum bytes/files and truncation behavior with validated defaults. A slow or disconnected observer cannot block a service pipe or grow memory without bound. Report dropped/expired ranges and allow replay from retained data.

CLI follow and TUI subscriptions share the same stream interface. Handle rotation, partial UTF-8, binary output and terminal control sequences incrementally; do not permit cursor/clipboard/title escape sequences from services to affect the host terminal. Preserve raw diagnostics only under a documented safe access path.

Surface disk-full and read failures without asserting successful durable capture. Use private state/log permissions. Attaching and detaching only manage observers. Read-only attachment is intentional: interactive service stdin/PTY control is not required by the log-attachment contract and is outside this item's scope.

### Typed state probes and evidence-based status

Probes currently return raw output. Readiness, process liveness, Git state and toolchain checks are not distinct typed observations.

Define observations with kind, subject, generation, timestamp, outcome, diagnostic and freshness. Separate readiness, liveness, prerequisite availability and repository/Git state. Model success, failure, timeout, unavailable and stale/unknown explicitly.

Extend strict profile validation with explicit probe interpretation rules while preserving existing raw command output as diagnostics. Document exit-status and structured-output contracts; never infer health from arbitrary text. Add local Git observation through machine-readable output, preserving detached/conflicted/dirty distinctions. Bound execution/output and scheduling; sanitize diagnostics and avoid secret-bearing command/env dumps.

Application aggregation derives status from relevant evidence without altering selected variants. CLI and TUI consume the same snapshot and expose probe failures and retry actions. Missing readiness means running with readiness unknown, not healthy. A presence-only repo is present/missing, never running/healthy; finite build outcomes are distinct from service health. Probes diagnose externally observed services but do not confer ownership.

## Acceptance Criteria

- Long-running/high-output services remain within configured disk/memory budgets; a stalled viewer cannot stall them.
- Following across rotation and reconnecting from a cursor either returns retained output in order or explicitly reports a gap.
- Split escape sequences, invalid UTF-8 and control output cannot execute terminal actions.
- Multiple observers can disconnect/crash independently without changing service lifetime.
- A running process with failed readiness is distinguishable from a ready service; a stale observation cannot appear freshly healthy.
- Malformed output, nonzero exit, timeout and missing tool produce distinct actionable results.
- Dirty/conflicted Git state and unavailable toolchains are visible without changing the profile variant.
- Both terminal interfaces show equivalent states and preserve bounded diagnostic output.

## Test Considerations

Use temporary small retention limits, fake slow readers and chunked byte fixtures; test rotation, cursor expiry and disk errors without timing-heavy output floods.

Test parser/aggregation tables with an injected clock, local temporary Git repos and finite fixture commands. No external network or installed project toolchains.

Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.
