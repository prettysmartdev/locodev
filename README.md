# locodev

`lcd` runs local development environments spanning connected repositories. Rust CLI + ratatui TUI for macOS and Linux. This is an initial working bootstrap; see the limitations below.

## Install and configure

```sh
cargo install --path crates/lcd --locked
mkdir -p ~/.locodev
cp examples/fullstack.toml ~/.locodev/fullstack.toml
```

Edit the profile for your repos and commands. The example expects sibling `api/` and `web/` directories. Paths are relative to their common workspace root, inferred when you run lcd inside either repo (including subdirectories). Set an absolute `root` if inference is ambiguous or you want to launch explicitly from elsewhere.

Profiles have a `default_variant` and top-level variants that select repo variants:

```toml
schema = 1
name = "example"
default_variant = "dev"

[variants.dev]
api = "dev"
web = "dev"
```

See [the complete profile](examples/fullstack.toml) for commands, prerequisites, probes, tests, readiness, dependency requirements and service URLs. A selected variant must include every required dependency with the correct variant. Validation rejects unknown fields, missing references, conflicts and cycles before launching processes.

For compiled services, use an ordered `build` array on the repo variant. Every build must succeed before launch, on both `up` and each lcd-managed restart. Build timeouts contribute to the startup budget; failures stop startup/reload and appear in `lcd logs <repo>`. No build-cache freshness is assumed.

```toml
[repos.api.variants.dev]
build = [{ argv = ["cargo", "build", "--bin", "api"], timeout_secs = 120 }]
command = { argv = ["./target/debug/api"] }
requires_present = ["schemas"]
reload = "restart"
watch = ["src", "Cargo.toml"]

[repos.schemas]
path = "schemas"
```

`requires_present` checks a repo directory but never selects variants or runs that repo's prerequisites/build/start commands. A source-only repo may omit `variants`. Runtime `dependencies` still require explicit variant selections. If a presence-required repo is independently selected to run, that selection still applies. Presence alone does not watch files; cross-repo source watches remain planned. See [the complete compiled example](examples/compiled.toml).

Commands use `argv` arrays, optional `env` overrides, and `timeout_secs` (default 30 for finite commands). No shell interpolation is implicit. Service commands run until stopped; their timeout field is not a service lifetime. Readiness commands retry until their deadline. Repos without readiness commands report running, not verified application health.

## Use

From any configured repository:

```sh
lcd validate --profile fullstack # static check of every profile variant; no execution/state writes
lcd plan                       # inspect selected variants and startup order
lcd doctor                     # toolchain prerequisites
lcd up                         # start background services; wait for readiness
lcd                            # open TUI, including for an already running env
lcd status
lcd logs api --follow           # attach to a repo's output; Ctrl+C detaches
lcd urls                       # named service URLs
lcd open web app                # open one in your default browser
lcd probe                      # run state probes
lcd down                       # stop owned processes in reverse order
lcd pull                       # run all selected repos' pull commands
lcd test                       # run all selected repos' test commands
lcd --profile fullstack --variant api_only plan
```

`--profile` accepts a name or TOML path. If multiple profiles match, lcd prompts in a terminal and requires an explicit choice in scripts. `--home PATH` relocates profiles and data for testing. Pull/test currently require the environment to be stopped; missing commands fail preflight before any repo is changed. There is no implicit Git commit, stash, reset, push or PR operation.

Service URLs are named maps on a repo, with optional overrides on each repo variant:

```toml
[repos.web.urls]
app = "http://localhost:3000"
admin = "http://localhost:3000/admin"
```

Only absolute http(s) URLs are accepted. Opening uses `open` on macOS or `xdg-open` on Linux. URLs remain printable when no browser launcher is installed.

## Terminal interface

Repo tabs show details and live logs; the environment summary stays visible. Left/right or Tab selects a repo. Up/down selects a URL; Ctrl+B opens it. Ctrl+U starts, Ctrl+D stops, Ctrl+P pulls, Ctrl+T tests, Ctrl+O checks prerequisites, Ctrl+S probes, Ctrl+V statically validates, Ctrl+L shows the plan, Ctrl+H lists the shared command catalogue and Ctrl+Q detaches. Long operations run outside the render loop.

Closing or crashing the CLI/TUI leaves the separate supervisor and services running. Reopen lcd from a participating repo to regain status, logs and stop control. Log attachment is read-only; it does not attach service stdin.

## Reload and state

`reload = "native"` lets Next.js, Tilt and other services own their rebuild/reload loop; lcd runs declared initial build steps only when it launches the service. `reload = "none"` leaves processes alone. To let lcd restart services, use `reload = "restart"` and an explicit `watch = ["src", "config.toml"]` list on the repo variant. This initial implementation polls those file contents every 500ms and rebuilds/restarts the entire selected graph when they change. Each restarted repo reruns its build commands before launching; a failed build never launches that repo with stale outputs. Avoid watching generated outputs or large directories.

Data lives under `~/.locodev/data/`: SQLite operation history, supervisor sockets/locks, supervisor diagnostics and per-repo/per-generation log streams. `lcd logs` without a repo reads supervisor diagnostics. Live status comes from the supervisor, not historical SQLite events. Failed startup rolls back processes it launched; an unexpected service exit stops the rest of the environment. Correct the reported cause, then retry up.

CLI and TUI dispatch through the same typed application service. A resolved session keeps its canonical profile/workspace identity, variant and configuration snapshot; startup passes that snapshot to the detached supervisor. Browsers open only on an explicit `open`/Ctrl+B request. A failed launcher leaves the URL and manual-opening instructions.

The versioned SQLite store migrates bootstrap history transactionally. Effectful commands save intent before execution and a terminal outcome afterwards. `status` also shows the latest journal outcome, explicitly separate from live supervisor evidence. An intent without a confirmed result is **uncertain**; this includes interrupted clients and lost acknowledgements. Do not treat an old running event or a desired running state as permission to signal or adopt a process.

Per environment, new writes retain at most 1,024 events, observations and operation records (migration itself preserves all legacy history). Uncertain operations are never silently evicted: reaching the operation capacity blocks new effects until reconciliation. Generation metadata is retained while referenced by an operation or desired state. Journals contain configuration fingerprints, structured outcomes and bounded, sanitized probe/build diagnostics. They do not dump command argv or environment maps; explicitly configured environment values are redacted from finite-command diagnostics. Do not write secrets to service or probe output. The application snapshot/replay API returns a consistent cursor, bounded ordered pages and an explicit resync snapshot for expired cursors; the TUI reports resynchronization on reconnect.

Busy, full, corrupt or incompatible stores produce actionable errors and are never silently replaced. New effects require a durable intent. `down` still contacts the live supervisor to clean up its owned processes when persistence fails, but reports the storage failure rather than acknowledging a durable success. Keep the database and restore access/free space or a known-good backup; automatic orphan reconciliation remains part of work item 0004.

## Bounded logs and observed state

Service stdout/stderr are drained independently of observers into private (0700 directories, 0600 files) sanitized streams. Each repository and configuration generation retains at most four 256 KiB segments (1 MiB); supervisor diagnostics have the same default budget. Optional top-level `logs = { segment_bytes = 65536, files = 4 }` lowers the service budget. Validation requires 1024–262144 bytes per segment and 1–4 files. Rotation removes the oldest segment before allocating its replacement. Existing bootstrap `.log` files are left untouched and are no longer written.

CLI follow and TUI use the same 32 KiB replay pages. Slow or disconnected readers hold no writer lock and cannot accumulate a service-output queue. Cursors identify a stream and byte position; expired positions report a gap and resume retained data. `lcd logs api --print-cursor` prints a resume token on stderr; pass it to `lcd logs api --cursor TOKEN --follow --print-cursor`. Tokens are specific to a repository/configuration generation. A default attachment starts at the retained tail. Ctrl+C prints the final token when requested. Old generations remain available in their private data directories; each has its own bounded stream.

UTF-8 is decoded incrementally during capture, invalid bytes become replacement characters, and ESC/C0/C1 controls other than newline/tab are removed before storage and again before display. Escape payloads may appear as inert text. Raw binary/control diagnostics are **not retained**; inspect sanitized segment files through `lcd logs` or the shared `Application::log_page` API. Disk or pipe failures appear in live status as capture failures; output is drained and discarded while storage fails, without claiming durable capture. Read failures are reported for retry. Attaching never grants stdin/PTY access or owns service lifetime.

`lcd doctor` records each prerequisite independently. `lcd probe` refreshes configured state/readiness checks plus local Git evidence (`git status --porcelain=v2 --branch`), including detached, conflicted and dirty distinctions. Checks execute serially with their configured timeout; Git has a five-second budget. Finite command output uses a shared 64 KiB capture budget while continuing to drain excess output. Diagnostics are sanitized, bounded and marked when truncated.

The default `probe_format = "exit_status"` on a repo and `ready_format = "exit_status"` on a variant interpret only the exit status; arbitrary text is diagnostic, never a health heuristic. Opt into `"structured"` to require the complete combined command output to be TOML containing exactly `status = "success"` or `status = "failure"`. Extra fields, malformed/truncated output and invalid status values are `Malformed`; nonzero exit, timeout and missing executable remain distinct `Failure`, `Timeout` and `Unavailable` results. Keep structured checks' stderr empty on success.

Typed snapshots retain kind, subject, configuration generation, timestamp, outcome and diagnostic. Status marks evidence older than 30 seconds, from another generation, or from a future timestamp as stale. Refresh explicitly with `probe`/`doctor` (Ctrl+S/Ctrl+O); status never schedules project commands. Live supervisor evidence establishes liveness separately. A running service without a readiness criterion has **unknown readiness**. Presence-only repositories are present/missing, and finite build outcomes remain separate from service health. Probe results never select another variant or grant process ownership. Failed checks remain visible in CLI/TUI status and include retry guidance.

## Current limits and next work

This bootstrap is not yet a production-hardened supervisor. Startup/reload probes can delay control requests. Commands must stay in their process group and must not daemonize. Supervisor SIGKILL/orphan recovery and cross-profile repository leases remain planned. TUI output still needs scrolling, richer progress and a command palette. Reload scans are not yet incremental or debounced. Profiles should remain unchanged while an environment runs.

[Coordinated Git](aspec/work-items/0003-coordinated-git.md) is specified for the next pass: per-repo origin operations, shared branch names with overrides, commit/PR editors, recoverable group pushes, and linked draft PRs. These commands are not shipped yet.

## Development

```sh
make check  # formatting, clippy, tests
make build
```

The pinned Rust toolchain and Cargo.lock make local and CI checks consistent. Linux and macOS CI run the same small suite. Tests use temporary profiles and local fixture processes, never your development environments.

Start with [aspec/foundation.md](aspec/foundation.md) and the [desired grand architecture](aspec/architecture/grand-architecture.md). [Local awman setup](.awman/README.md) includes the adapted images/configuration and workflow for subsequent work. No workflow or real profile is launched during bootstrap.

## Profile authoring with an agent

Use [skills/locodev/SKILL.md](skills/locodev/SKILL.md) for thorough repo investigation, complete variant discovery, initial setup, and rerunning setup to update/fix an existing profile from current repo evidence.

`lcd validate --profile /path/to/profile.toml` checks the strict schema and **all** profile variants without executing profile commands, checking repo/tool availability, opening URLs or creating runtime state. It requires an explicit profile name/path and exits nonzero on errors. It works before the repos exist. Static validity does not prove builds or services work; `doctor`, `probe`, `test`, and `up` execute commands and are separate runtime checks.
