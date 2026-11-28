# Work Item: Task

Title: Complete CLI and TUI experience
Status: complete
Depends on: 0001, 0002, 0004, 0007

## Summary

Expose the shared engine completely and make long sessions usable through both terminal interfaces. This item owns presentation and interaction, not supervisor policy.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Render shared snapshots/events, including building and presence-only repository roles.
2. Add independent scrolling/search/follow and command palette/variant controls.
3. Verify parity, small terminals, cancellation, detach/reconnect and terminal restoration.

## Pre-implementation baseline (reviewed at f27df6a)

0001/0007/0004/0002 are complete. Extend the following implementation rather than repeating their work:

- `crates/lcd/src/tui.rs` dispatches directly to `Application`, polls status/replay on a worker, and reads bounded cursor log pages. Ctrl+D already works while busy; Ctrl+G previews and Ctrl+A applies a reviewed generation. After an action, `Application::reconnect` reloads the saved context. Ctrl+Q/Ctrl+C detach.
- `crates/lcd-app/src/commands.rs` contains `Preview`/`Apply` and the shared catalogue. CLI already supports `--environment`, `--variant` and retained `--request-id`. Cancellation uses down; recovery is an explicit unknown/unowned state with manual instructions, not automatic adoption or a shipped recover command.
- `lcd-plan::phases` provides typed presence/build/launch/readiness plans; the application currently formats them as text. Live control status is also text, `Response` has no typed preview token, and `Progress::Message` contains text. TUI currently extracts the apply token from prose and accumulates progress until completion. Structured presentation data still needs a shared application boundary.
- Logs have bounded retention, replay/gaps and sanitization already. TUI logs and operation output are tail-only; tabs show selected services, not presence-only repos. The schema rejects empty top-level selections; preserve that validation rather than inventing empty-service profile support here.

## Checkpoint contracts

1. Add typed application view data for current repo states/roles, phase progress, running versus desired generation, review tokens and recovery instructions. Keep lifecycle/lease/retry policy in app/engine; do not parse human-readable status or preview strings in the UI. Use existing store snapshots/replay and evidence freshness, adding the minimum event fields required for rendering. Handle replay gaps by resynchronizing. Show unaffected services accurately during a partial reload failure.
2. Add bounded incremental progress delivery, separate scroll/search/follow state for logs and operation output, and stable repo selection by identity across reconnects. Scope cached log cursors/buffers by environment, generation and repo. Pausing follow must not stop services or grow memory without bound; disclose dropped/expired history and the search range. Replace the single completion-driven busy boolean with operation-aware UI state so overlapping down and startup completions cannot clear the wrong operation or replace a newer preview.
3. Build a selectable palette from the catalogue, including argument entry, disabled reasons, explicit variant selection and reviewed apply. Make existing Ctrl+G/Ctrl+A discoverable. Preserve down-as-cancellation and detach semantics; never automatically remove recovery fences. Use shared application APIs for selecting the proposed variant and reconnecting to another generation. CLI/TUI must expose equivalent inputs and outcomes, including recovery guidance. Git editors remain owned by 0003; integrate its registered commands when present without making it a prerequisite.

## Implementation Details

### Scrollable terminal views and complete command access

TUI output/logs are not scrollable and progress is coarse. Direct application dispatch, responsive down and preview/apply already work. Remaining work is structured live rendering, searchable views, complete command/argument discovery and interactive profile-variant selection.

Use shared snapshots/events to render per-repo states and roles (including presence-only), build/start/readiness phases, progress, failures and recovery actions. Add independently scrollable/searchable logs and operation output, follow/pause/resume, and stable selection while updates arrive. Keep environment overview visible and avoid overwriting authored text or viewed history on refresh.

Add a command palette from the shared catalogue, visible Ctrl shortcuts and explicit cancel-versus-detach actions. Expose all application operations, including plan, state refresh, generation/variant preview/apply and service URL selection/opening. Prompt for ambiguity only in interactive modes; scripts retain explicit flags and actionable errors.

CLI uses readable in-place progress on terminals and plain ordered output through pipes, honoring NO_COLOR. TUI handles resize/small windows and restores terminal modes/cursor on normal exits and handled errors. Reopening displays actual running generation and reconnects streams without creating duplicate operations. Browser launch remains an explicit shared command.

## Acceptance Criteria

- Every supported application command is reachable through both CLI and TUI with equivalent inputs/results.
- Rendering/key handling stays responsive during probes, high log volume and cancellation; follow can pause without stopping services.
- Progress is visible before completion. Concurrent startup/down responses cannot clear another active operation or reuse a stale review token; a changed generation resets the appropriate log cursor and keeps repo selection stable.
- Paused/searching views remain bounded and show retention gaps. Presence-only repositories have useful details without claiming a running service.
- Small/resized layouts retain access to controls, selected URLs, errors and scrollable content.
- Normal detach and abrupt frontend loss leave services intact; reconnect restores actual status, generation and retained logs.

## Test Considerations

Extend frontend command mapping tests in `crates/lcd/src/main.rs`, application contracts in `crates/lcd-app/tests/commands.rs`, and the isolated `scripts/smoke.py` / `scripts/lifecycle-smoke.py` fixtures. Add view-state and rendering tests alongside the TUI.

Use ratatui TestBackend for sizes/selection/scrolling and fake event streams for responsiveness. Retain a few bounded PTY tests for terminal restoration and reconnect; test CLI non-TTY/NO_COLOR output. Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.

## Completion evidence

- `lcd-engine/view` reports typed per-repo prerequisites/build-step/start/readiness/running/stopping/degraded state independently of the control worker. `lcd-app/view` supplies service/presence roles, fresh evidence, running/desired identity and typed review tokens. Both frontends use it; TUI no longer extracts apply tokens or repo states from prose. Applied environment identity is returned for reconnection after root changes.
- The shared catalogue drives the selectable palette and argument forms. Variant selection uses the application layer, followed by explicit preview/apply. Ctrl+D remains available during work and inside modals; Ctrl+Q/Ctrl+C detach. Request identities and view revisions prevent an old completion/refresh from clearing another operation or restoring stale inputs.
- Repository details, logs and operation output have separate bounded scrolling/search/follow state, horizontal navigation and explicit history gaps. Log identity includes environment/generation/repo, partial lines survive replay page boundaries, and slow UI progress uses a bounded queue with drop notices. Source-only repos show presence rather than service health. Compact layouts retain focused-pane and palette access; normal/error teardown restores modes and cursor.
- Tests extend all-command CLI/TUI argument parity, typed previews and changed-input rejection, blocked-work phase observation, unaffected running state after reload failure, buffer/search/retention, overlapping operation responses and small/resized rendering. The isolated terminal smoke covers palette input, presence-only selection, search, variant apply, busy down, restoration, reconnect and piped/NO_COLOR output.
- Verification: `make check` (59 tests), locked workspace build, `scripts/smoke.py`, `scripts/lifecycle-smoke.py`, `scripts/terminal-smoke.py` and `git diff --check` on Linux. macOS is checked by the existing CI matrix. Tests require Unix socket/process support; the managed sandbox's socket-timeout restriction requires running these isolated fixtures outside it.

Operational limits: search is limited to the retained 32 KiB pane, and very long lines/expired output are explicitly truncated. UI progress overflow reports a gap instead of blocking service capture. Down cancels supervisor lifecycle work; it does not promise cancellation of arbitrary standalone test/pull commands. Orphan recovery remains the verified manual procedure from 0004. Coordinated Git and its draft editors remain in 0003.
