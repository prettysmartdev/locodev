---
name: locodev
description: Investigate interconnected repositories and create, update, or repair a complete lcd TOML profile. Discover supported variants, build/run requirements, presence-only dependencies, readiness, reload behavior, and service URLs; statically validate every profile variant without executing project commands.
---

# Create or reconcile a locodev profile

Use this skill when asked to set up an lcd environment or update/fix an existing profile from current repository state. Treat setup as one complete discovery-to-validation task, not a request for a generic template. On a rerun, perform discovery again; the old profile is evidence of intent, not proof that commands and relationships still work.

## 1. Establish scope and preserve existing intent

Find the relevant workspace and repository roots, the requested environment, and any existing `~/.locodev/*.toml` profile or explicitly supplied profile path. Read applicable repository instructions. Inspect existing profile variants, overrides, custom commands and URLs before editing. Keep unrelated profiles and user changes intact. Record the original content so an intended edit can be reviewed/recovered; do not silently replace an existing profile with an example.

Use connected/local evidence before asking for missing paths. Ask targeted questions only where evidence cannot establish the intended repos, supported mode, credentials source or environment choice. Continue independent investigation while awaiting answers. Never invent a production/test target or a missing repo just to finish a profile.

## 2. Investigate every relevant repository deeply

Use `rg --files` and targeted searches, then read actual source/configuration. Do not stop after a root README or assume all repos use the same toolchain. For each repo inspect, where applicable:

- README, contributor/setup/troubleshooting docs and relevant architecture notes.
- Cargo/package manifests, workspace definitions, lockfiles, Makefiles, task runners and the scripts they invoke. Determine command working directories and whether wrappers build, watch, fork or daemonize.
- CI jobs and test configuration for real build/test invocations, feature flags and prerequisite versions.
- Dockerfiles, compose/Tilt/devcontainer configuration, service entrypoints and local infrastructure declarations.
- `.env.example` and other non-secret config samples, CLI option parsing, health routes, URL/port definitions and configuration defaults. Record required variable names; do not copy credential values into TOML or diagnostics.
- Cross-repo imports, path dependencies, generated clients/schemas, code generation, mounted directories, symlinks and references to sibling repositories.
- Native watcher behavior, watched inputs, ignored/generated outputs, rebuild responsibility and restart/readiness semantics.

Trace each cross-repo reference into the other repo and inspect its side of the contract. Follow newly discovered relevant repositories until the dependency inventory is complete. Investigate code/report/document evidence relevant to how the repos fit together, but do not import unrelated modes simply because they exist in a monorepo. Read-only Git inspection can clarify branch/worktree context; never mutate Git state as part of discovery.

Build an evidence table with repo path, role, source references, prerequisites, build commands, foreground service commands, readiness, test/probe commands, ports/URLs and supported variants. Distinguish documented behavior from inference and unresolved questions. Do not run project scripts, installation hooks, builds, probes or services merely to discover what they do: read them first.

## 3. Resolve relationships and enumerate useful variants

For each relationship decide explicitly:

| Requirement | Current profile encoding | Meaning |
| --- | --- | --- |
| A needs B's running service in a specific mode | `dependencies = { B = "mode" }` on A's repo variant; select B's variant in the top-level variant | B starts/readies before A's build/start |
| A only needs B's checkout/files present | `requires_present = ["B"]` on A's repo variant | Validate B's configured directory; do not select B or execute its commands |
| A must compile/generate before it starts | Ordered `build = [{ argv = [...] }]` on A's repo variant | Build A successfully before every lcd-owned launch |

See [artifact-only example](../../examples/artifact.toml). Artifact source watching uses explicit `watch_inputs`; exclude generated outputs.

A presence-only repo can contain just `path` and omit `variants`. Merely requiring B's presence does not select B's runtime variants, run its prerequisites, add runtime dependency cycles, or subscribe to its file changes. If B is separately selected to run, that explicit request still applies. A presence-only relationship is not a substitute for an actual artifact-build dependency. Use `requires_build = { provider = "artifact" }` with a named provider `artifacts` command array for finite artifact-only builds; provider variants are unnecessary. The provider prerequisites and ordered artifact commands run under mutation leases before the consumer. Conflicting artifact names for a shared provider fail static validation. If a needed build-only/cross-repo orchestration pattern cannot be represented, explain the gap and use a confirmed repository-owned wrapper or request a design decision; do not invent unsupported TOML fields or hide the missing action in a readiness probe.

Enumerate the relevant supported modes from evidence: mock versus real backends, optional infrastructure, feature flags, development versus locally useful compiled modes, and supported subset environments. Define repo variants for meaningful command/config changes, then top-level variants that select compatible combinations. Include all modes relevant to the requested local workflow, not an untested Cartesian product. Every runtime dependency must be explicitly selected with the required variant. Explain excluded modes and unresolved incompatibilities. Choose a supported default with the user’s established preferences.

## 4. Write the profile using the implemented schema

Check this checkout's `crates/lcd-profile/src/lib.rs`, `crates/lcd-plan/src/lib.rs` and `lcd --help` when available; future installed versions may differ. The current schema is strict and rejects unknown fields. The examples are illustrative, not commands to copy without investigation.

- Root: `schema = 1`, `name`, `default_variant`, `[variants.NAME]`, and `[repos.NAME]`; optional absolute `root` belongs before any TOML table header.
- Repo: relative `path` with no `.`/`..`, optional `prerequisites` (command array), `probe`, `pull`, `test`, `urls` map, and `variants` tables. Repo paths share a workspace root, inferred from a matching repo path suffix unless `root` is explicit.
- Repo variant: required foreground `command`; optional ordered `build` array, `ready`, runtime `dependencies` map, `requires_present` array, `reload`, `watch` and `urls` overrides.
- Command: nonempty `argv`, optional string `env` map and positive `timeout_secs` (default 30). Arrays do not expand `~`, `$VAR`, globs, pipes or shell operators. Invoke a shell explicitly only when the inspected command actually requires it. Commands run from that repo's directory.
- Service lifetime is not limited by its command timeout; build/probe/test commands are finite. Give real builds adequate budgets. Build output is available in the repo's logs; failure prevents launch.
- `reload = "native"` lets the native dev tool own source-change rebuild/reload. Declared initial build commands still run at lcd launch. Do not add a second lcd watch loop around a native watcher.
- `reload = "restart"` requires explicit repo-relative `watch` paths; lcd rebuilds before managed restart. Exclude build outputs, generated files, dependency caches and logs. Only affected runtime dependent closures restart. Optional `watch_inputs = { provider = ["src"] }` requires a declared presence/runtime dependency; optional `watch_exclude` lists relative subtree prefixes in each watched repository. Scans use metadata with 10,000-entry/64-level limits and 300 ms quiet debounce. Avoid symlinks and generated output loops.
- `reload = "none"` does not watch. Presence alone does not imply reload.
- Use finite readiness commands checking the actual service, not process existence alone. A missing readiness check means readiness is unknown. Never use mutating setup as a health/state probe.
- URLs must be named absolute http(s) addresses supported by the selected mode. Variant URLs override repo defaults by name. They are not automatic browser launches.

Consult [full-stack example](../../examples/fullstack.toml) and [compiled/presence-only example](../../examples/compiled.toml). Adapt every command, path, port and prerequisite to evidence. Keep secrets out of the file and avoid network/mutation commands in checks.

## 5. Statically validate without executing the profile

Use an installed lcd version supporting `validate`, or build this tool from its trusted checkout when building lcd itself is authorized. Building lcd is separate from static profile validation and may fetch Rust dependencies. Never fall back to `up`, `doctor`, `probe`, `test` or `plan` as if they were the static checker.

```sh
lcd validate --profile /absolute/path/to/profile.toml
```

This reads and validates TOML, schema, references, command definitions, URL formats, every top-level variant's dependency selection and runtime cycles. It executes no profile commands, checks no repo existence/tool availability, opens no browser and creates no runtime data. An explicit `--profile` is required; a profile name under `--home`/`~/.locodev` also works. Exit 0 means structurally valid; nonzero means fix the reported issue and rerun. `--variant` does not bypass checking the other variants.

Run validation after the final edit, not only against a draft. If the installed checker lacks newly needed fields, report the version mismatch and use the matching checker rather than removing required behavior to get a green result. Static success cannot prove correct executable names, environment values, build success, port availability, service health or semantic compatibility; verify those against the discovery evidence and state the remaining runtime limits.

## 6. Optional runtime verification, only within authorization

When runtime execution is requested/authorized, isolate fixtures first (`--home` pointing at a temporary directory) and use bounded local commands. Test missing presence-only paths, command non-execution for those repos, build ordering, build failure/timeout and rebuild-before-restart. Check native reload noninterference and missing runtime dependency errors. Do not run a user's actual profile, pull changes, install dependencies, or touch real services merely because this skill was invoked to author/validate a profile.

For an explicitly authorized real environment test, inspect the plan, run prerequisites/build/start checks with appropriate limits, verify each supported variant, confirm readiness and log attachment, and clean up only processes owned by that test. Surface risks/required inputs before mutations whose scope is not already authorized. Never claim every variant was runtime-tested if only static validation ran.

## 7. Finish the one-pass setup or reconciliation

Deliver the complete profile at the requested destination, not just suggestions. Explain the chosen default, other supported variants, runtime versus presence-only relationships, build/reload ownership and key URLs. Include exact validation commands/results, evidence references and any runtime checks actually performed.

On an update/fix, summarize changes from the prior profile: changed repo paths/commands, added/removed variants, corrected dependencies, build steps, ports and reload behavior. Preserve deliberate customizations unless evidence or user direction calls for changing them; flag conflicts rather than silently deleting them. A running environment retains its own processes: do not imply saving a TOML file applied it. Explain the supported stop/start procedure and do not execute it without authorization.

Close with unresolved questions or unsupported behavior only when evidence cannot resolve them. The goal is a usable, statically checked profile in one pass, with truthful limits and no hidden service execution.

## Observation schema (0007)

Profiles may set top-level `logs = { segment_bytes = 262144, files = 4 }`; valid ranges are 1024–262144 bytes and 1–4 files. Keep output budgets explicit when reducing retention. On repositories, `probe_format` and on variants, `ready_format`, accept `exit_status` (default) or `structured`. Structured commands must emit only TOML `status = "success"` or `status = "failure"` on combined stdout/stderr, without extra fields. Never infer health from arbitrary diagnostic text. Missing readiness is unknown. `doctor` refreshes prerequisites; `probe` refreshes state/readiness and local Git evidence. Status expires evidence after 30 seconds. Keep secrets out of command output; diagnostics are sanitized and bounded, not a secret store. Static validation still executes none of these checks.

## Lifecycle schema and generation changes (0004)

Repository `test_safe_while_running = true` is optional and defaults false; it requires a `test` command. Set it only with evidence that tests do not mutate watched files, shared runtime state or build artifacts. Otherwise retain the conservative stop/run/restart policy. Keep services foreground and in their process group; daemon adoption is unsupported. Running profiles are frozen private snapshots. Saving a profile never applies it: authorized changes use `lcd preview` / `lcd apply GENERATION_ID` with an explicit variant when needed. Validate all variants first. A deleted/invalid file does not prevent `--environment ENV_ID status/down`. After supervisor loss, respect the named ownership fences and require verified manual cleanup; never infer takeover permission from PID or lease age.

Artifact providers are build-only within the selected profile variant; use ordinary variant `build` steps for a selected service. Rebuilding a shared artifact restarts all of its consumers and their runtime dependent closure.
