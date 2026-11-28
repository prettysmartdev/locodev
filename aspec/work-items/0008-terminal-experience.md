# Work Item: Task

Title: Complete CLI and TUI experience
Status: planned
Depends on: 0001, 0002, 0004, 0007

## Summary

Expose the shared engine completely and make long sessions usable through both terminal interfaces. This item owns presentation and interaction, not supervisor policy.

## Implementation Checkpoints

Complete these checkpoints in order within the item; keep each change reviewable and independently verified. The item closes when all acceptance criteria pass.

1. Render shared snapshots/events, including building and presence-only repository roles.
2. Add independent scrolling/search/follow and command palette/variant controls.
3. Verify parity, small terminals, cancellation, detach/reconnect and terminal restoration.

## Implementation Details

### Scrollable terminal views and complete command access

TUI output/logs are not scrollable, progress is coarse, and status polling spawns CLI subprocesses. Command discovery, cancellation and profile-variant switching need complete frontend support.

Use shared snapshots/events to render per-repo states and roles (including presence-only), build/start/readiness phases, progress, failures and recovery actions. Add independently scrollable/searchable logs and operation output, follow/pause/resume, and stable selection while updates arrive. Keep environment overview visible and avoid overwriting authored text or viewed history on refresh.

Add a command palette from the shared catalogue, visible Ctrl shortcuts and explicit cancel-versus-detach actions. Expose all application operations, including plan, state refresh, generation/variant preview/apply and service URL selection/opening. Prompt for ambiguity only in interactive modes; scripts retain explicit flags and actionable errors.

CLI uses readable in-place progress on terminals and plain ordered output through pipes, honoring NO_COLOR. TUI handles resize/small windows and restores terminal modes/cursor on normal exits and handled errors. Reopening displays actual running generation and reconnects streams without creating duplicate operations. Browser launch remains an explicit shared command.

## Acceptance Criteria

- Every supported application command is reachable through both CLI and TUI with equivalent inputs/results.
- Rendering/key handling stays responsive during probes, high log volume and cancellation; follow can pause without stopping services.
- Small/resized layouts retain access to controls, selected URLs, errors and scrollable content.
- Normal detach and abrupt frontend loss leave services intact; reconnect restores actual status, generation and retained logs.

## Test Considerations

Use ratatui TestBackend for sizes/selection/scrolling and fake event streams for responsiveness. Retain a few bounded PTY tests for terminal restoration and reconnect; test CLI non-TTY/NO_COLOR output. Follow [testing guidance](../devops/testing.md); run `make check`. Fixtures must use isolated temporary homes and clean up on failure. Do not add timing-sensitive sleeps or external-service requirements.

## Codebase Integration

Follow the [grand architecture](../architecture/grand-architecture.md). The work-item index defines scope ownership and prerequisites. Do not duplicate another item's command, store, lease, probe or presentation logic. Preserve explicit failure recovery and user-owned files/processes.

## Documentation

Update README/examples and relevant implementation guidance to match shipped behavior. Record verification and remaining acceptance cases here; keep the grand architecture purely about the ideal end state.
