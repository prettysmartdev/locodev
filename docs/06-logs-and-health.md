# 6. Inspect logs and service health

## Log retention

Service stdout/stderr are drained independently of observers into private (0700 directories, 0600 files) UTF-8 terminal streams. Each repository and configuration generation retains at most four 256 KiB segments (1 MiB); supervisor diagnostics have the same default budget. Optional top-level `logs = { segment_bytes = 65536, files = 4 }` lowers the service budget. Validation requires 1024–262144 bytes per segment and 1–4 files. Rotation removes the oldest segment before allocating its replacement. Existing bootstrap `.log` files are left untouched and are no longer written.

## Follow and resume logs

CLI follow and TUI use the same 32 KiB replay pages. Slow or disconnected readers hold no writer lock and cannot accumulate a service-output queue. Cursors identify a stream and byte position; expired positions report a gap and resume retained data. `lcd logs api --print-cursor` prints a resume token on stderr; pass it to `lcd logs api --cursor TOKEN --follow --print-cursor`. Tokens are specific to a repository/configuration generation. A default attachment starts at the retained tail. Ctrl+C prints the final token when requested. Old generations remain available in their private data directories; each has its own bounded stream.

## Output capture and failures

UTF-8 is decoded incrementally during capture and invalid bytes become replacement characters. Terminal sequences are retained for the TUI's vt100 emulator, which renders indexed/truecolor, text attributes, cursor movement, erasure and wide characters without forwarding controls to the host terminal. OSC clipboard/title sequences have no host effects. CLI output and diagnostics still use the sanitized `Application::log_page` API; `terminal_log_page` is exclusively for emulator consumers. Older captured logs cannot recover previously stripped colors. Disk or pipe failures appear in live status as capture failures; output is drained and discarded while storage fails, without claiming durable capture. Read failures are reported for retry. Attaching never grants stdin/PTY access or owns service lifetime.

## Check prerequisites and repository state

`lcd doctor` records each prerequisite independently. `lcd probe` refreshes configured state/readiness checks plus local Git evidence (`git status --porcelain=v2 --branch`), including detached, conflicted and dirty distinctions. Checks execute serially with their configured timeout; Git has a five-second budget. Finite command output uses a shared 64 KiB capture budget while continuing to drain excess output. Diagnostics are sanitized, bounded and marked when truncated.

## Structured check results

The default `probe_format = "exit_status"` on a repo and `ready_format = "exit_status"` on a variant interpret only the exit status; arbitrary text is diagnostic, never a health heuristic. Opt into `"structured"` to require the complete combined command output to be TOML containing exactly `status = "success"` or `status = "failure"`. Extra fields, malformed/truncated output and invalid status values are `Malformed`; nonzero exit, timeout and missing executable remain distinct `Failure`, `Timeout` and `Unavailable` results. Keep structured checks' stderr empty on success.

## Interpret health and stale evidence

Typed snapshots retain kind, subject, configuration generation, timestamp, outcome and diagnostic. Status marks evidence older than 30 seconds, from another generation, or from a future timestamp as stale. Refresh explicitly with `probe`/`doctor` (palette `probe` / `doctor`); status never schedules project commands. Live supervisor evidence establishes liveness separately. A running service without a readiness criterion has **unknown readiness**. Presence-only repositories are present/missing, and finite build outcomes remain separate from service health. Probe results never select another variant or grant process ownership. Failed checks remain visible in CLI/TUI status and include retry guidance.

---

[Guide contents](README.md) · [Previous: 5. Rebuild and reload services](05-reload.md) · [Next: 7. Understand state and recover from failures](07-state-and-recovery.md)

`lcd doctor` checks prerequisites for selected services and their required build-only artifact providers. Shared providers are checked once; presence-only requirements check directory existence without running that repository’s commands.
