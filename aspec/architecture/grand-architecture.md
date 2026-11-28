# locodev grand architecture

Status: desired architecture and design tenets.

## Purpose

locodev makes development environments spanning interconnected repositories predictable, observable and recoverable. One Rust executable, `lcd`, provides equivalent CLI and ratatui TUI operations on macOS and Linux. Profiles describe the environment; a local supervisor owns its runtime; frontends give the developer control without owning service lifetime.

## Tenets

1. **One operation contract.** CLI and TUI translate input and render output from the same typed application commands. Scheduling, retries, validation, recovery and persistence policy live below presentation.
2. **Dependencies point downward.** Model/storage cannot import engine or frontend types. Engines cannot import application or UI types. Narrow interfaces provide clocks, processes, stores and event sinks where needed; pure functions remain pure.
3. **Plan before effects.** Resolve the profile, workspace and selected variant into an immutable, deterministic plan before mutation. Validate dependency requirements and prerequisites. Stable order does not depend on hash-map iteration or discovery order. Conflicts name their responsible repo and variant.
4. **Explicit context.** Every operation carries canonical profile/workspace identity, a validated configuration snapshot, selected profile variant, generation and operation ID. Working-directory inference happens once at the entry boundary.
5. **Own what you stop.** Process handles and verifiable runtime identity establish ownership. Persisted numeric PIDs, executable names, occupied ports and historical events alone never authorize signals or adoption. Repository leases exclude conflicting owners across profiles.
6. **Observed state is evidence.** Desired state, process liveness, readiness, Git state and toolchain availability are separate facts with provenance and freshness. Missing or stale evidence is unknown. Probes never silently select a different variant.
7. **Failure has a recovery path.** Errors identify repo, phase, cause and next action. Commands, probes, retries and shutdown are bounded and cancellable. Cleanup affects only owned resources. Partial success is retained and visible; success acknowledgements describe completed effects.
8. **Reload has one owner.** Native reload belongs to the service. Managed reload watches explicit paths, bounds resource use, coalesces changes and restarts only the required dependent closure in readiness-respecting order.
9. **Observation does not own lifetime.** Logs, browser links and frontends are observers. Detachment or frontend failure does not stop services. Bounded retention and backpressure prevent observers from destabilizing the runtime. Service output cannot execute terminal control actions.
10. **Fast verification is architecture.** Pure behavior is tested directly; lifecycle tests use isolated homes, local fixtures, controlled clocks and bounded condition polling. CI uses the same small fmt/clippy/test gate on macOS and Linux. Checks validate behavior rather than implementation details.
11. **Small, comprehensible Rust.** Use explicit enums and structs at stateful boundaries, pure functions for transformations, RAII for cleanup and small modules with clear ownership. Introduce abstractions and crate boundaries for concrete responsibilities.
12. **Configuration is a contract.** Versioned strict schemas, precise validation and argument arrays make behavior reviewable. Secrets belong in environment/credential sources, not profiles, journals or diagnostics. Unknown configuration fails explicitly; runtime configuration never changes silently.

## Layers and ownership

| Layer | Owns | Does not own |
| --- | --- | --- |
| 0: model and storage | Profiles, immutable contexts, observations, command/event data, storage interfaces, SQLite schema/migrations and filesystem persistence | Scheduling, command policy or presentation |
| 1: mechanisms | Pure dependency planning, process identity/ownership, probes, Git/gh adapters, watchers, log streams, leases and browser launching | Frontend choices or application workflow policy |
| 2: application | Shared command catalogue, lifecycle transitions, operation compatibility, cancellation, recovery, generation changes and coordinated Git workflows | Terminal input/rendering or raw persistence implementation |
| 3: presentation | CLI parsing/output, TUI input/rendering, editors and user choices | Independent orchestration, retry or recovery rules |
| 4: wiring | Binary startup, adapter construction, signals and frontend selection | Business logic |

Lower layers never depend on higher layers. Shared data types may be consumed by multiple higher layers. The application composes mechanisms through narrow interfaces and emits typed results/events. Frontends invoke application commands directly, without using the CLI executable as an internal transport. The engine is independent of clap, ratatui and any future presentation modality. Layer boundaries need not each become a separate crate.

## Profiles, planning and generations

Profiles live in `~/.locodev/*.toml`. Each defines a default top-level variant; each top-level variant explicitly selects the participating repository variants. Runtime dependencies validate that selection. Presence-only dependencies require another configured checkout to exist without selecting its variant, building it or starting it; such repositories may have no runtime variants. Presence edges do not impose runtime ordering or imply file watching. Explicitly selecting the same repo to run is a separate requirement. Missing requirements, incompatible variants and cycles are errors, never invitations to guess. Subset environments are valid when their dependencies are complete.

Repository paths resolve against a common workspace root, inferred from any participating repo or configured explicitly. Ambiguous profile selection is interactive only in a terminal; scripts specify the profile. Profiles describe commands, ordered finite build steps, prerequisites, readiness, state probes, tests, typed dependency requirements, reload ownership and named service URLs. A presence-only dependency is distinct from an artifact build requirement and from a running-service dependency. Commands have explicit arguments, environments and finite-operation budgets.

A running generation retains its validated configuration snapshot. Editing a file or requesting a different variant does not relabel running processes. Desired-versus-running drift is visible. Configuration changes have explicit validate, preview and apply operations; all validation precedes side effects. A missing or invalid source file does not prevent status or shutdown of a known environment.

Static profile validation is a pure operation over the profile: it checks schema, command definitions, paths as syntax, named references, every top-level variant and runtime dependency cycles without executing commands, accessing repository state, opening URLs or creating runtime data. It works before repositories/tools exist. Static validity does not claim runtime readiness. An agent-facing skill investigates all relevant repositories and supported modes, writes or reconciles a complete evidence-based profile, and validates the final result; reruns preserve intentional customizations while reconciling current repository evidence.

## Lifecycle and operation control

The supervisor owns background services independently of all CLI/TUI sessions. Dependency order determines startup. Presence checks and prerequisites precede effects; each selected repo's ordered build steps must succeed before its service launches. Runtime dependency readiness gates dependent builds and launches. Build failures/timeouts are explicit and cannot authorize launch from stale artifacts. Shutdown stops dependents before dependencies. Status distinguishes desired, building, starting, ready, degraded, stopping, stopped and unknown, with per-repo detail.

Control requests and observation remain responsive during prerequisites, startup, readiness, reload and shutdown. Cancellation is an explicit operation, distinct from detachment. Down can cancel an in-progress launch/reload, stop owned resources, reap children and release mutation ownership before acknowledging success. Failed startup rolls back only resources created by that operation. Duplicate operation requests return the existing outcome rather than repeat effects.

Canonical repository leases prevent conflicting ownership across overlapping profiles. Temporary operation leases serialize mutations without unnecessarily blocking observations or independent repositories. A shared compatibility policy determines whether tests or repository changes can run alongside services. Arbitrary commands are conservative by default; explicitly declared safe behavior may run concurrently. Incompatible actions expose a stop/run/restart plan rather than stopping services implicitly. Watchers coordinate with repository mutations so partial writes do not trigger competing reloads.

Service commands stay within the declared process ownership model. Processes that escape or daemonize beyond that model are reported as unowned/unknown; cleanup never claims to have stopped what it cannot verify.

## Durable state and recovery

`~/.locodev/data/db.sqlite` holds versioned durable generations, operations, observations and ordered event history. Transactions and migrations preserve valid prior data. Intent and observed results are distinguishable so interrupted effects remain uncertain until reconciled. History retention is bounded. Storage errors are actionable, never silently treated as a new empty environment.

A client reconnects using stable environment identity, receives a consistent snapshot and ordered subsequent events, and resumes observation/control of the running generation. Event gaps trigger snapshot resynchronization. Frontend failure does not cancel accepted operations or erase durable drafts/results.

Supervisor-loss recovery reconciles the journal, live process evidence, repository leases and probes before taking control. Only verified process identity permits adoption or signals. Insufficient evidence produces an explicit unknown/unowned state, prevents conflicting launches and provides concrete recovery instructions. Recovery is serialized so competing clients cannot create duplicate owners. Historical running records alone never establish liveness.

## Reload, logs and observations

Managed reload uses bounded incremental change detection, explicit exclusions and debouncing. It handles event overflow by resynchronizing. The changed service and its required dependent closure rebuild and restart in plan order; unaffected services remain running. Edits during a restart are coalesced into subsequent work. Failed reload identifies affected services and exposes retry without hiding partial state. Native reload, including its source-change rebuild loop, remains under the service's control. Declared lcd initial builds run before launch. Managed restarts rerun required builds before launch; source edits during a build are retained for the next cycle. Generated outputs do not trigger build/restart loops. Watching source inputs in a presence-only repo is explicit and rebuilds the consumer without building or starting the provider.

Per-repo, per-generation logs have bounded disk retention and bounded streaming buffers. Slow observers cannot block service output or cause unbounded memory growth. Cursors support replay and reconnect; expired or dropped ranges are explicit. Rotation, invalid UTF-8 and split terminal control sequences are handled safely. Attachment is read-only observation; interactive service stdin/PTY control is not part of this contract.

Typed probes distinguish success, failure, timeout, unavailable and stale observations. Readiness, liveness, Git status and prerequisites retain their own semantics. Missing readiness criteria mean readiness is unknown, not that the application is healthy. Diagnostic output is bounded and sanitized; observation does not grant ownership or mutate the selected variant.

## Terminal experience

Bare `lcd` opens the TUI. CLI commands support scripts through explicit inputs, plain output when piped and actionable nonzero failures. Terminal output uses optional color and in-place progress, honoring NO_COLOR. Both interfaces expose the same supported actions and outcomes from the shared command catalogue.

The TUI offers repository tabs, an environment overview, per-repo roles, build/start/readiness status and progress, scrollable/searchable logs, separate operation output and discoverable Ctrl shortcuts. A command palette exposes every application action, including planning, cancellation, recovery and profile-variant selection. Drawing and key handling remain responsive during long operations and high output. Resize and small terminals retain access to controls. Normal exits and handled errors restore terminal state.

Named http(s) service URLs are visible in both interfaces, with repo defaults and variant overrides. Browser opening is explicit; an unavailable launcher leaves a usable URL and recovery guidance. Closing a browser, log attachment or TUI does not alter service lifetime.

## Coordinated Git changes

A durable change group associates per-repo origins, reviewed file selections, branch names, commit drafts, push outcomes and PR metadata. A shared branch name is proposed with per-repo overrides. The developer authors commit messages and PR titles/bodies inline in either terminal interface; scripts provide equivalent explicit inputs.

Git observations and preflight precede mutation. Dirty trees, detached HEADs, divergence, conflicts and rejected pushes produce deliberate recovery choices. No implicit stash, reset, rebase or force-push occurs. Revalidate reviewed repository state before applying changes. Preserve staging, untracked files and successful prior operations.

Group pushes and PR creation are not atomic across origins. Journal each success, reobserve uncertain results and retry only unfinished work without duplicate commits or PRs. Use gh argument arrays and body files to preserve authored text. PRs are drafts by default and contain sibling links in a clearly delimited coordination section that preserves unrelated content. Link-update failures are independently retryable. Frontend reconnection restores drafts and the group's observed progress.

## Verification contract

Every lifecycle or configuration change includes observable failure/recovery criteria and equivalent CLI/TUI behavior. Tests never launch the developer's real environment or use their data home. Git tests use local bare origins; gh and browser boundaries are faked. Concurrency uses controllable synchronization, and process fixtures are cleaned up on failure. Documentation and examples describe executable contracts; the architecture defines desired behavior independently of implementation progress.
