# 3. Run your daily workflow

## Command reference

From any configured repository:

```sh
lcd validate --profile fullstack # static check of every profile variant; no execution/state writes
lcd plan                       # inspect selected variants and startup order
lcd doctor                     # toolchain prerequisites
lcd up                         # start background services; wait for readiness
lcd                            # open TUI, including for an already running env
lcd status
lcd cancel 42                  # explicitly cancel accepted operation #42
lcd logs api --follow           # attach to a repo's output; Ctrl+C detaches
lcd urls                       # named service URLs
lcd open web app                # open one in your default browser
lcd probe                      # run state probes
lcd down                       # stop owned processes in reverse order
lcd pull                       # run all selected repos' pull commands
lcd test                       # run all selected repos' test commands
lcd --profile fullstack --variant api_only plan
```

`--profile` accepts a name or TOML path. If multiple profiles match, lcd prompts in a terminal and requires an explicit choice in scripts. `--home PATH` relocates profiles and data for testing. Pull and tests conservatively require overlapping services to be stopped; tests explicitly declared `test_safe_while_running = true` on every selected repository can run alongside services. The declaration promises no changes to watched sources or runtime/build artifacts. Conflicts show a stop/run/restart plan; services are never stopped implicitly. Missing commands fail preflight before any repo is changed. There is no implicit Git commit, stash, reset, push or PR operation.



## Stop and cancel work

Status and down remain available during prerequisites, builds, readiness and reload. `down` cancels startup/reload prerequisites, builds and readiness commands, terminates owned groups in reverse dependency order, and releases repository ownership before acknowledging success. Graceful termination gets 200 ms, followed by SIGKILL and a bounded reap budget. Cleanup/storage failures return an error. Ctrl+C opens shutdown confirmation while the TUI is busy; a second Ctrl+C confirms and Esc cancels. Detaching a frontend does not cancel accepted supervisor work; status includes its operation ID. Startup and reload outcomes are committed by the supervisor even when their initiating frontend disappears.

Pull, test, doctor and probe run in detached workers. Losing the observing CLI/TUI preserves their repository leases and durable outcomes. `lcd cancel OPERATION` cancels finite or Git work and waits for owned command cleanup; inspect its durable outcome before retrying. `down` does not implicitly cancel independent tests or Git actions. Status identifies the latest operation; both interfaces expose cancel.

## Work with overlapping repositories

Canonical worktree leases are acquired in sorted order before effects. Symlinks and paths inside the same Git working tree share ownership; separate Git worktrees have independent working-file ownership. All participating profiles must use the same data home; `--home` creates an isolated ownership namespace. Read-only logs/status coexist with services. Unsafe mutations hold exclusive operation leases; declared safe tests hold shared operation leases. Unsafe commands run only after explicit shutdown, so no watcher observes partially applied changes; restarting takes a fresh watch snapshot. Failed pull/test commands retain per-repo outcomes.

## Review and apply configuration changes

Running snapshots retain the resolved profile, root, variant and digest. Reconnection uses these details even after editing defaults/URLs/commands. `lcd status` reports source drift. To change generations, run `lcd preview` (optionally `--variant NAME`), review its stop/restart plan, then `lcd apply REVIEW_TOKEN` with the same variant selection. The token binds both the running and proposed generation digests. The entire proposed graph is validated before shutdown; a changed digest rejects apply. External effects are not rolled back, and failed launch remains visible. The previous snapshot remains in `data/ENV-GENERATION.snapshot.toml`. In the TUI, the palette’s `preview` action previews and the palette’s `apply` action applies the most recently displayed preview; reconnection refreshes the running details.

## Coordinate Git changes across repositories

[Coordinated Git](../aspec/coordinated-git.md) provides durable groups, reviewed whole-file commits, shared branch names with per-repo overrides, detached resumable pushes, inline CLI/TUI commit and PR drafts, and linked draft PRs. Start with `lcd git prepare GROUP BRANCH`, author with `lcd git edit GROUP ''`, and review with `lcd git show GROUP ''`. Commit/push/PR/link actions require the current reviewed group revision. Group operations are not atomic across origins; successful per-repo outcomes survive failures and frontend loss.

---

[Guide contents](README.md) · [Previous: 2. Configure repositories and variants](02-profiles.md) · [Next: 4. Use the terminal interface](04-terminal-interface.md)
