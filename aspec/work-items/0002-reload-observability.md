# Work Item: Task

Title: Build-aware dependency planning and managed reload
Status: planned
Depends on: 0001, 0004, 0007

## Summary

Finish typed repository requirements and efficient build/reload scheduling. Preserve the implemented build-before-launch and presence-only dependency behavior while replacing whole-graph restart and whole-file polling.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Specify and validate phase requirements and ownership, including presence-only repos.
2. Implement bounded change detection and deterministic invalidation/build/restart plans.
3. Connect cancellation, readiness and failure recovery to the shared lifecycle.

## Implementation Details

### Bounded dependency-aware reload

Reload reads whole watched files on each poll and restarts the entire graph. Bounded incremental change detection, debounce and dependent-only restart are missing.

Replace whole-content snapshots with bounded incremental fingerprints or native watch events behind one watcher interface, including an overflow/rescan path. Explicit watch paths and exclusions prevent generated output loops. Bound scan memory/work and coalesce edits with a documented debounce policy.

Compute the changed service's reverse dependency closure. Stop affected dependents first and restart dependencies first, gating each on readiness. Preserve unaffected services. Coalesce edits during a restart into a subsequent generation rather than launching overlapping restarts. Serialize with operation leases and reconcile changes after paused Git/test operations.

Native reload owns its service: lcd does not restart it merely because source files changed. Failed managed reload reports the affected state, stops unusable dependents, leaves unaffected services alone and offers retry. Log storage/streams belong to 0007; terminal presentation belongs to 0008.

### Build phases and repository relationship kinds

The profile now supports ordered variant `build` commands and `requires_present` repository names alongside runtime `dependencies`. Preserve compatibility with those fields. A presence requirement validates the configured directory without selecting a variant or executing prerequisites/build/start/readiness from that repo. Source-only repos may have no variants. Explicit selection of the same repo as a service is a separate, stronger request; presence must not suppress it. Presence edges do not create runtime ordering cycles.

Model presence checks, finite builds, service launch and readiness as distinct plan phases. Execute all declared builds in order before that repo's launch, after prerequisite runtime dependencies are ready. Build failures/timeouts prevent that launch and dependent launches; no stale artifact is treated as a successful new build. Journal phase outcomes, retain diagnostics and roll back only owned processes, never arbitrary generated/source files.

On managed reload, stop the affected services, rebuild invalidated repos and then launch in dependency/readiness order. Source changes during build are retained for a subsequent cycle. Keep native build/reload ownership explicit: lcd runs declared initial build steps, but does not duplicate the native tool's source-change rebuild loop. Build caching is not assumed; any future skip requires explicit, validated freshness evidence.

Allow explicit cross-repo source watch declarations so a consumer can rebuild when inputs in a presence-only repo change. Mere presence implies neither a watch nor a build/run action in that repo. Validate watched ownership/path boundaries and exclude generated outputs to prevent build loops. The repository role, build phases and requirements must be exposed in shared snapshots/plans for CLI/TUI display. Finalize any additional schema fields with examples before implementing them.

## Acceptance Criteria

- One edit burst causes one reload cycle; events during that cycle are neither lost nor executed concurrently.
- Only the changed managed service and its dependent closure restart, in readiness-respecting order.
- Native reload services receive no lcd source-change restarts; generated/excluded files cannot create restart loops.
- Deleted/renamed files, watch overflow and large files are handled with bounded resources and observable errors.

- Initial up and managed restart both execute ordered builds before launch; a failed/timed-out build cannot launch that repo or its dependents using stale outputs.
- A presence-only repo with no variants satisfies the plan when its path exists. A missing path fails before effects; its configured commands never run just because it is required to exist.
- Presence-only edges do not add runtime ordering/cycles or implicitly activate a variant; explicitly selected service requirements still apply independently.
- Declared cross-repo input changes rebuild the consumer without building/running the presence-only provider; edits during build cause a subsequent bounded cycle.
- Native reload owns its source rebuild loop without duplicate lcd builds; generated build outputs cannot trigger a restart storm.

## Test Considerations

Inject watcher events and a clock for deterministic debounce/order tests. Add a bounded local fixture proving native noninterference and preservation of unaffected services. Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.

## Implementation Baseline

The bootstrap implements `build` and `requires_present`, including initial build and full-graph managed-restart builds, path preflight, build diagnostics and startup-budget accounting. Remaining work includes typed phase/event representation, cancellable builds (0004), bounded dependency-aware invalidation, cross-repo source watches, and role-aware terminal presentation (0008). This item remains planned until all acceptance criteria pass.
