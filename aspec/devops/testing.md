# Tests and CI

Run `make check`: rustfmt check, clippy with warnings denied, and workspace tests using Cargo.lock. The pinned toolchain is shared by development, the agent image and CI. CI runs the same checks on Ubuntu and macOS.

Tests must use temporary profiles, workspace roots and data homes. Do not mutate HOME or process-wide environment in concurrent Rust tests. No real Git remotes, network listeners on fixed ports, installed Node tools or live developer services are required. Fixture commands may use POSIX sh explicitly; production commands never get an implicit shell.

Prefer pure table-driven graph/schema tests and a few lifecycle integration tests. Poll an observable condition with a deadline instead of fixed startup sleeps. Every spawned fixture must be cleaned up on failure. Test errors and rollback, not just successful execution. A changed subprocess or watcher path justifies lifecycle tests; a wording change does not.

No release pipeline is bootstrapped yet. Add artifact builds and checksum publication once the runtime contract stabilizes; avoid importing awman's VM/browser release matrix.

For an optional end-to-end terminal check, run `make build && python3 scripts/smoke.py` (Python 3.11+). It exercises background startup, sibling-repo reconnection, log/URL listing, normal detach and abrupt TUI termination at two terminal sizes, immediate post-down commands and failed startup. It uses a temporary home and fixture services. It does not open a real browser or contact Git remotes.

After building, `python3 scripts/lifecycle-smoke.py` checks generation changes, safe-test compatibility, frontend loss during startup, supervisor SIGKILL and concurrent fenced recovery using isolated local processes. It verifies fixture process identity before manual cleanup; no developer services are used.

`python3 scripts/terminal-smoke.py` exercises the 0008 palette, argument prompts, search, presence-only details, variant preview/apply, resize, down during pending work, terminal restoration and plain piped/NO_COLOR output. It uses an isolated temporary profile and a small screen reader for ratatui cursor/erase output; it needs no external services.

`python3 scripts/git-smoke.py` verifies all eight Git card flows, multiline draft detach/reconnect, explicit confirmation and cancellation, live push progress across reopening the review, and hosting failures with a fake gh, using a temporary data home and local bare origin. Rust Git regressions exercise two-repo partial pushes, response-loss reconciliation, unrelated staging, unusual filenames, stale review rejection, fake gh creation/link retries, shared-worktree exclusion, draft retention and schema-3 migration.

On minimal cloud images, `make` uses `scripts/cargo`, which bootstraps rustup and the pinned toolchain if Cargo is absent. First use needs curl and package-manager network access; subsequent verification can run offline. `Dockerfile.dev` includes Python for the terminal fixtures. Persist the project image or invoke `make build` in the reusable environment's setup to prepare future sessions.

Architecture regressions now live at their owning layers: lifecycle/build tests in `lcd-app/tests`, pure artifact planning in `lcd-plan`, explicit desired-state transactions in `lcd-store`, and real detached-worker loss/cancellation in `lcd/tests/operations.rs`. The TUI draft test holds a SQLite write lock while the input-side queue remains usable, then verifies flush of the latest text.


`python3 scripts/git-files-smoke.py` exercises per-file CLI and TUI actions with
two isolated repositories, current-branch cleanup before a new draft, stale
untracked-content rejection, request replay, stash restoration, preservation of
unrelated index entries, and a confirmed commit surviving observer loss while
holding its mutation lease. Engine tests cover partial staging, literal unusual
names, selected stash trees, deletion of selected new files/symlinks, and commit
hook failures. No user repositories or remote services are touched.
