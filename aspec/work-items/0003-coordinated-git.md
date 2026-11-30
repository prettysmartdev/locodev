# Work Item: Feature

Title: Coordinated Git changes, group push and linked draft PRs
Status: complete — coordinated Git workflow and bounded recovery implemented
Depends on: 0001, 0004, 0007

## Summary

Let developers inspect, pull, prepare branches, author per-repo commits, push a selected group and create coordinated PRs through gh without leaving the CLI/TUI. A shared operation record must make partial success and recovery visible.

## User Stories

As a developer changing interconnected repos, I want one shared branch name with per-repo overrides, so related work is recognizable without forcing identical repository histories. I want to review changed files and draft each commit message independently. I want to author each PR title/body inline, create draft PRs by default, and link sibling PRs so reviewers can understand the group.

## Confirmed decisions

- Each repo uses its own origin and upstream/base branch; do not assume a common remote URL or default branch name.
- Propose one shared branch name for repositories with changes, editable per repo. Validate with git check-ref-format before mutation.
- PRs are drafts by default and link sibling PRs. Title and body authoring are available inline in both terminal interfaces.
- The bootstrap deferral is historical; this is now a remaining implementation item with complete prerequisites. Do not add placeholder commands.

## Completion evidence

The shared `git ACTION GROUP INPUT` contract now implements inspect, prepare, durable inline edit/save, show, reviewed commit, resumable push, draft PR creation and independent sibling-link updates. [Executable usage and recovery](../coordinated-git.md) documents script inputs, CLI multiline prompts, the TUI document editor, explicit revision submission and supported restrictions.

- Schema 4 stores revision-checked groups and incomplete editor drafts outside ordinary journal pruning (128 groups/environment, 1 MiB/document). Schema-2/3 migration regressions preserve prior operations and unknown-payload semantics.
- Exact bounded Git capture and whole-file preflight retain canonical paths, source branches, HEAD, index/worktree fingerprints, selected trees and destinations. Temporary-index planning does not alter staging. Native `commit --only` preserves unrelated staging; literals include leading hyphens and newlines. Partially staged selections and unstaged new files require explicit manual preparation.
- Common Git-directory locks extend existing worktree/operation exclusion. Detached workers retain immutable context and persist acceptance before acknowledgement, phases, per-repo outcomes and errors. Git children inherit mutation locks so frontend/worker loss cannot grant concurrent mutation while an owned child still runs. Unsafe operations retain explicit down/run/up policy.
- Commit trailers plus exact parent/tree/branch/message checks reconcile missing commit responses. Push retries inspect remote refs and skip confirmed successes; upstream configuration follows confirmed pushes. PR retries discover repository/head/base identity before creation. Fakeable gh calls use argument arrays and private body files, default to drafts and reread current bodies for owned-section link replacement.
- CLI and TUI use the same catalogue, typed command and payload fingerprint. TUI text survives detach even while TOML is incomplete; CLI authoring saves completed lines. Group progress is rendered in shared operation output. No profile schema extensions or automatic stash/reset/rebase/force-push were introduced.

Verification on Linux: `make check` passes all 73 tests, `cargo build --workspace --locked` passes, and `git diff --check` passes. Git tests cover two local bare origins with one rejected push, retained staging/untracked files, changed reviews, partial staging, lost commit/push/PR responses, fake-gh title/body fidelity and retryable sibling links, linked-worktree exclusion, migration/capacity/CAS, bounded exact captures and command parity. `scripts/git-smoke.py` checks detached real-binary execution and multiline TUI draft detach/reconnect/submit; `scripts/terminal-smoke.py` checks the existing terminal lifecycle. Tests never contact real Git/PR services.

Explicit limitations: selection is whole-file; unresolved histories, hooks that alter reviewed trees and unsupported origins require manual reconciliation. Effects freeze group drafts; changed selections use a new group. Git/gh calls have finite budgets and fail closed on capture overflow. There is no automatic group eviction at capacity. PR body updates have gh's ordinary concurrent-edit semantics rather than a remote atomic compare-and-swap. These restrictions are documented in the executable workflow, not hidden recovery actions.

## Follow-up: dependency-ordered submission and CI lock regression

Grouped effects use the existing runtime plan rather than editable document order. PR submission confirms dependency PR URLs before opening dependents and includes those links in the initial body. Failure or response loss blocks dependent submission until retry reconciles the dependency; unrelated repos continue. Existing dependent bodies preserve external edits. Regression coverage includes reversed document order, initial-body links, rejected/lost dependency responses, existing PRs, transitive dependencies through omitted repos and presence-only requirements.

The failed macOS push job (`141030493627`) reported `cancellation_before_launch_has_no_effects`: immediate `down` could still find the environment lock busy. Environment lock guards now explicitly unlock before closing, so a descriptor duplicated by a concurrent fork cannot extend ownership after supervisor cleanup. A deterministic duplicate-descriptor regression covers this lifetime, without adding sleeps or weakening the lifecycle assertion. Follow-up validation: `make check` (78 tests), workspace build, Git editor/worker smoke and `git diff --check` pass on Linux.

## Architecture boundary review

The Git implementation was audited against the grand architecture and refactored without changing CLI grammar, request fingerprints or schema-4 documents:

- Shared Group/Repo records and persistence serialization moved to `lcd-store/groups`.
- Pure subset/dependency traversal moved to `lcd-plan/subset`; its tests use nonexistent paths and commands without executing anything.
- Git command construction, selection evidence, temporary indexes and commit files moved behind `lcd-engine/git::Repository` and the Git evidence functions. Auth/discovery/create/body operations use the typed `lcd-engine/gh::GitHost` interface; the raw executable boundary remains separately fakeable.
- Generic detach/handoff/reaping moved to `lcd-engine/detached`. Binary wiring builds the internal worker invocation and injects concrete adapters. Application-owned acceptance policy consumes a narrow worker handle and typed durable state.
- Group ordering, reviewed-state comparisons, mutation compatibility, reconciliation, draft defaults, dependency blocking and owned-link policy remain in `lcd-app`. Frontends collect/edit input and render results; no retry or recovery policy moved into either frontend.

The existing local-origin, fake-gh, lost-response, dependency-order and terminal regressions verify the refactor. New tests cover typed store round trips/corruption and durable worker acceptance; adapter injection is retained through reconnect, variant selection and apply. Validation: `make check` (80 tests), workspace build, Git/editor and terminal smoke tests, and `git diff --check` pass on Linux. Cargo metadata confirms only downward workspace dependencies; `lcd-plan` depends only on `lcd-profile`, and `lcd-store` has no dependency on other workspace crates.

## Historical baseline and implementation plan

The sections below preserve the original baseline and checkpoints; the completion evidence above supersedes their planned-status wording.

## Current baseline (reviewed at f27df6a)

`crates/lcd-engine/src/observations.rs` already supplies bounded local Git evidence; it is diagnostic text, not a complete reviewed mutation plan. `Command::Pull` runs configured arbitrary commands via `Engine::action`. Preserve that behavior while routing managed Git through the same compatibility policy. No branch/commit/push/PR command, gh adapter, durable change group or draft editor exists.

0004 provides canonical working-file leases, crash fences and retained request deduplication in SQLite schema 2. Unsafe mutations require explicit shutdown; there is no live watcher pause/resume API. Separate Git worktrees have independent leases, so shared-ref/common-Git-directory exclusion must be added for coordinated Git mutations. Existing leases are internal engine mechanisms; expose a narrow shared interface rather than duplicating locks in application or frontend code.

`Store::begin_request` now binds command, generation and a versioned argument fingerprint (database schema 3). The shared application fingerprints all typed command inputs; new Git commands must include their reviewed refs, selections and group/step identity in that exhaustive contract. Legacy schema-2 requests lack payload evidence and fail closed without losing their operations. Supervisor-owned lifecycle completion does not provide a durable worker for Git effects: define the owner and reconnection behavior for accepted Git operations.

## Completed prerequisite: payload-aware request identity

Implemented against merged PR #5 (`c067299`). Changed arguments now fail before effects, including `down` conflicts; identical retries preserve completed, failed and uncertain outcomes. SHA-256 with versioned length framing avoids persisting argument text. Migration retains legacy requests with an explicit unknown payload rather than guessing. Request retention remains bounded by the existing operation journal; no Git drafts or mutations ship in this checkpoint.

Verification: application regressions cover browser target changes, apply review-token changes, identical replay, fresh requests and no dispatch on conflicts. Store tests cover schema-2 migration, reopen across all outcomes, generation/payload/version mismatches and concurrent conflicting requests. Validation on Linux: `make check` (65 tests), `cargo build --workspace --locked` and `git diff --check` pass. A fixed fingerprint vector guards version-1 compatibility. The full Git acceptance criteria below remain open.


## Implementation checkpoints

1. Define the shared inspect/prepare/group command inputs/results and CLI grammar with concrete interactive/script examples before mutation. Reuse observations but perform fresh preflight of HEAD, index, worktree, upstream and remote state. Add a durable group/draft/per-repo-step store through `lcd-store` migrations. Protect unfinished drafts and uncertain effects from ordinary history pruning, with an explicit bounded retention policy.
2. Add reviewed branch/staging/commit operations. Acquire worktree and shared Git metadata leases in deterministic order and revalidate the reviewed refs/index/selected content. Preserve unrelated staging and untracked files; specify whole-file versus partial-stage behavior and reject unsupported ambiguous selection before mutation. Use argument arrays and `--` or NUL-delimited pathspec input for filenames, including leading hyphens and newlines. Persist identity before effects and reconcile a commit that succeeded before its response was saved.
3. Implement group pushes with explicit refspecs, durable per-repo outcomes and a worker/resume contract independent of terminal sessions. Observe uncertain remote results before retrying, preserving confirmed successes. Keep unsafe operations behind the existing explicit stop/run/restart policy; active watchers must never see half-applied changes. Include Git-specific reviewed inputs in the shared payload-aware retry identity before mutations depend on it.
4. Add fakeable gh discovery/create/update adapters and CLI/TUI inline commit/PR editors. Require gh/auth for PR operations only, not local preparation/commit or Git-only push. Discover existing PRs by repository and head/base identity before creation. Re-read bodies before updating the owned sibling-link section, preserving unrelated edits. Make link updates independently retryable. 0008 now supplies the palette and typed presentation boundary; register Git actions there and extend `Command::from_arguments` and parity tests alongside the new group view/editors.

This item can start now; 0008 is also complete. Optional profile defaults are not required for the initial workflow: explicit remote/base inputs and discovery can supply them. Any added fields must update strict validation, examples and `skills/locodev/SKILL.md` together. Keep automatic stash/reset/rebase/force-push out of the default flow; manual repair followed by reobserve/retry is a valid recovery path.

## Implementation Details

1. **Inspect and plan.** Use machine-readable Git output (porcelain v2 with NUL delimiters where supported). Observe staged, unstaged and untracked files, current branch/detached HEAD, upstream, ahead/behind, merge/rebase/conflict state, origin, and existing PR. Show the selected group and proposed actions. Preflight every repository before effects; preflight gh availability/authentication for PR operations. Separate fetch from changes to worktrees.
2. **Prepare changes.** Propose branches only for repos requiring commits; let the developer include clean repos with existing commits. Review file selection/staging and message drafts per repo. Preserve user staging and untracked files. Persist unfinished drafts and the user's explicit selections. Do not automatically commit arbitrary files. Offer explicit stash, commit, discard, or stop choices where appropriate; destructive choices must show exact affected paths and require confirmation.
3. **Reconcile.** A dirty tree, detached HEAD, missing origin/upstream, conflicting branch name, ongoing merge or rejected push is an actionable state. Offer deliberate fetch, merge/rebase, continue/abort or manual-edit/retry paths. Never auto-reset, silently stash, rebase or force-push. A force-with-lease recovery, if added, must show the expected remote commit and require explicit consent. Recheck the observed HEAD/index/worktree before applying a reviewed plan.
4. **Push group.** Commit locally before network mutations. Push each selected branch to its own origin with explicit refspec and upstream handling. Persist each success immediately. The group is not a cross-server transaction: if repo B rejects after A succeeds, retain A's success, explain B's failure and retry only unfinished steps. Do not undo a successful push to simulate atomicity.
5. **PR authoring.** Use gh with argument arrays and temporary body files, never interpolate title/body into shell code. Support per-repo base branch, editable title and multiline body, preview and submit. Create drafts by default. Record each PR URL/number as soon as creation succeeds. Resolve existing PRs before retrying to avoid duplicates.
6. **Coordinate links.** After all available PR URLs are known, append/update one clearly delimited coordination section in each PR body. Preserve authored content and unrelated edits. Partial link failures are independently retryable. Use a stable local group ID; show missing sibling PRs explicitly until created.
7. **Resume.** Store operation ID, repo identity, reviewed refs, phases, drafts and remote results in SQLite. On CLI/TUI reconnection, reobserve Git/gh state and reconcile with the journal before offering resume. Never mistake a missing response for proof that a remote mutation failed. Frontend crashes must not lose authored text or trigger duplicate commits/pushes/PRs.

## Proposed interface (not shipped)

CLI: a Git status/prepare/commit/push/PR command family plus a guided coordinated flow; exact names should be finalized with examples before implementation. Support explicit flags/body files for scripts and inline terminal editors for interactive use. Existing simple lcd pull should route through this shared Git application layer once implemented.

TUI: an environment-level Git group view and repo detail panels with a selectable change list, multiline commit and PR editors, previews, progress and recoverable failure actions. Closing or detaching preserves drafts and any running operation. Use the same application commands and events as CLI.

## Profile additions (proposal)

An explicit per-repo Git section may define remote (default origin), base branch override and branch prefix. PR templates and default titles may be profile defaults with per-repo overrides. Do not use arbitrary shell snippets for managed Git operations; keep existing custom commands clearly separate. Finalize these fields with strict validation, docs and examples before changing schema 1.

## Acceptance Criteria

- A two-repo change group can use a shared branch name with a per-repo override, separately authored commit messages and independently previewed file selections.
- A rejection after another repo pushes successfully preserves that success and resumes only unfinished steps without duplicate commits or destructive recovery.
- Inline per-repo PR titles/bodies create draft PRs by default; sibling links preserve authored content and partial link updates are retryable.
- Restart at any journal boundary reconciles Git/gh state before retrying, including a PR created before its response was recorded.
- Both terminal interfaces use the same operation contract and preserve unfinished drafts on detach.
- Shared Git metadata mutations cannot race through separate worktrees; changed review inputs or reuse of a request ID with different inputs fails before effects.
- Unrelated staging and untracked files survive; partially staged or unusual filenames are handled deliberately or rejected before mutation. Local Git workflows remain usable without gh.
- Drafts and uncertain remote outcomes survive retention and frontend loss without duplicate commits, pushes or PRs.

## Edge Case Considerations

Dirty index, untracked files, filenames with spaces/newlines, no commits, detached HEAD, divergent histories, hooks failing, protected branches, authentication expiry, changed remote refs, renamed default branches, partial pushes, interrupted commit/editor, PR created but response lost, preexisting PR, conflicting body edits, gh unavailable and frontend reconnection. Preserve native reload behavior when Git changes trigger watched files; coordinate with environment mutation leases.

## Test Considerations

Use local bare origin repos and temporary clones; no real pushes or PRs in tests. Fake the gh boundary to verify title/body fidelity, draft defaults, existing-PR discovery, sibling-link edits and retries. Cover a two-repo push with one rejection, recovery without duplicate commits, restart between each journal boundary, and exact CLI/TUI command parity. Every failure retains an actionable recovery path. Run make check.

## Codebase Integration

Uses 0001's shared commands and durable operation model, 0004's ownership/compatibility and profile-generation policy, and 0007's typed Git observations. Follow ../architecture/grand-architecture.md. Git mechanics belong below command policy; frontend editors only collect input and render results.

## Documentation

Document non-atomic group behavior, explicit recovery choices, draft PR defaults, data retention and how to resume. Mark only actually shipped commands as available.


## Follow-up: explicit working-file actions

Working-file preparation is now available through shared `git files` and
`git file-action` commands and the TUI's Working files modal. New drafts and
change review/commit flows expose per-repository tracked/untracked files, with
explicit selected-file stage, unstage, current-branch commit, stash and discard.
This supersedes the initial completion note requiring external preparation of
untracked/partially staged files. Every mutation is confirmed and revalidated
under repository/common-directory leases in an owned detached worker. Selected
stash trees exclude unrelated staged entries; no cleanup is automatic.

Evidence: engine/application regressions cover stale untracked content, partial
staging, unusual literal paths, exact selected stash trees and restoration,
unrelated index preservation, generation/lease rejection, and failed commit
hooks. `scripts/git-files-smoke.py` exercises both frontends and a commit that
survives observer loss. Existing group workers and their recorded commit IDs
remain independent; newer commits after a group has started require a new group.
