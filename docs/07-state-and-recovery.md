# 7. Understand state and recover from failures

## Data locations and process lifetime

Data lives under `~/.locodev/data/`: SQLite operation history, supervisor sockets/locks, supervisor diagnostics and per-repo/per-generation log streams. `lcd logs` without a repo reads supervisor diagnostics. Live status comes from the supervisor, not historical SQLite events. Failed startup rolls back processes it launched; an unexpected service exit stops the rest of the environment. An unexpected foreground exit retains ownership fences because descendants may have escaped; inspect the recovery instructions before retrying up.

## Configuration snapshots

CLI and TUI dispatch through the same typed application service. A resolved session keeps its canonical profile/workspace identity, variant and configuration snapshot; startup passes that snapshot to the detached supervisor. Browsers open only on an explicit `open`/Ctrl+B request. A failed launcher leaves the URL and manual-opening instructions.

## Durable and uncertain operations

The versioned SQLite store migrates bootstrap history transactionally. Effectful commands save intent before execution and a terminal outcome afterwards. `status` also shows the latest journal outcome, explicitly separate from live supervisor evidence. An intent without a confirmed result is **uncertain**; this includes interrupted clients and lost acknowledgements. Do not treat an old running event or a desired running state as permission to signal or adopt a process.

## History retention and diagnostics

Per environment, new writes retain at most 1,024 events, observations and operation records (migration itself preserves all legacy history). Uncertain operations are never silently evicted: reaching the operation capacity blocks new effects until reconciliation. Generation metadata is retained while referenced by an operation or desired state. Journals contain configuration fingerprints, structured outcomes and bounded, sanitized probe/build diagnostics. They do not dump command argv or environment maps; explicitly configured environment values are redacted from finite-command diagnostics. Do not write secrets to service or probe output. The application snapshot/replay API returns a consistent cursor, bounded ordered pages and an explicit resync snapshot for expired cursors; the TUI reports resynchronization on reconnect.

## Storage failures

Busy, full, corrupt or incompatible stores produce actionable errors and are never silently replaced. New effects require a durable intent. `down` still contacts the live supervisor to clean up its owned processes when persistence fails, but reports the storage failure rather than acknowledging a durable success. Keep the database and restore access/free space or a known-good backup; supervisor loss uses the conservative recovery procedure below.

## Control a known environment and retry requests

Use `lcd --environment ENV_ID status` or `down` to control a known environment if its source was deleted or is invalid; the ID is printed by status. Private snapshot files (0600 under the 0700 data directory) contain the full resolved configuration, so keep secrets out of profiles. The SQLite journal contains only fingerprints and outcomes. `--request-id ID` deduplicates retries of the same command, generation and arguments while its operation remains in the bounded journal; an uncertain retry observes the existing operation rather than repeating effects. Changed arguments (including an apply review token or browser target) with the same ID fail before effects. Request records migrated from database schema 2 have no argument fingerprint and cannot be retried automatically: inspect the recorded operation and current state before using a fresh ID for a deliberate new operation. This conflict rule also applies to `down`; genuine storage failures still permit best-effort live cleanup. Only a versioned SHA-256 fingerprint of command arguments is stored, not their text. Database schema 3 is not readable by older lcd versions.

## Recover after supervisor loss

After supervisor SIGKILL, OS locks disappear but `repo-*.owner` fences remain. A replacement supervisor refuses to launch overlapping services. The fence names the environment, generation and ownership journal; Linux journals include `/proc` identity evidence, while unsupported identity evidence is explicitly unavailable. **No persisted PID is used for adoption or signals.** Inspect the recorded launch context and process tree with OS tools, verify and stop surviving foreground services manually, and only then remove the named owner fences. Do not remove locks, fences or the database merely because their timestamps are old. Concurrent recovery attempts remain serialized by the environment/repository locks. A missing supervisor, escaped/daemonized foreground service or uncertain cleanup is reported as unknown/unowned, not stopped.

## Current limits

Commands must remain foreground processes in their original process group; arbitrary daemon adoption is unsupported. Terminal search covers bounded retained content. Reload uses bounded metadata polling and quiet debounce; transient changes between scans are not guaranteed to be observed. Recovery deliberately requires manual verification after supervisor loss; it never signals a persisted PID.

---

[Guide contents](README.md) · [Previous: 6. Inspect logs and service health](06-logs-and-health.md) · [Next: 8. Develop and verify locodev](08-development.md)
