# Work Item: Feature

Title: Coordinated Git changes, group push and linked draft PRs
Status: planned — explicitly deferred by the maintainer during bootstrap
Depends on: 0001, 0004, 0007

## Summary

Let developers inspect, pull, prepare branches, author per-repo commits, push a selected group and create coordinated PRs through gh without leaving the CLI/TUI. A shared operation record must make partial success and recovery visible.

## User Stories

As a developer changing interconnected repos, I want one shared branch name with per-repo overrides, so related work is recognizable without forcing identical repository histories. I want to review changed files and draft each commit message independently. I want to author each PR title/body inline, create draft PRs by default, and link sibling PRs so reviewers can understand the group.

## Confirmed decisions

- Each repo uses its own origin and upstream/base branch; do not assume a common remote URL or default branch name.
- Propose one shared branch name for repositories with changes, editable per repo. Validate with git check-ref-format before mutation.
- PRs are drafts by default and link sibling PRs. Title and body authoring are available inline in both terminal interfaces.
- Implement this in the next pass, not as placeholder commands in the bootstrap.

## Implementation Details

1. **Inspect and plan.** Use machine-readable Git output (porcelain v2 with NUL delimiters where supported). Observe staged, unstaged and untracked files, current branch/detached HEAD, upstream, ahead/behind, merge/rebase/conflict state, origin, and existing PR. Show the selected group and proposed actions. Preflight every repository and gh authentication before effects. Separate fetch from changes to worktrees.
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

## Edge Case Considerations

Dirty index, untracked files, filenames with spaces/newlines, no commits, detached HEAD, divergent histories, hooks failing, protected branches, authentication expiry, changed remote refs, renamed default branches, partial pushes, interrupted commit/editor, PR created but response lost, preexisting PR, conflicting body edits, gh unavailable and frontend reconnection. Preserve native reload behavior when Git changes trigger watched files; coordinate with environment mutation leases.

## Test Considerations

Use local bare origin repos and temporary clones; no real pushes or PRs in tests. Fake the gh boundary to verify title/body fidelity, draft defaults, existing-PR discovery, sibling-link edits and retries. Cover a two-repo push with one rejection, recovery without duplicate commits, restart between each journal boundary, and exact CLI/TUI command parity. Every failure retains an actionable recovery path. Run make check.

## Codebase Integration

Uses 0001's shared commands and durable operation model, 0004's ownership/compatibility and profile-generation policy, and 0007's typed Git observations. Follow ../architecture/grand-architecture.md. Git mechanics belong below command policy; frontend editors only collect input and render results.

## Documentation

Document non-atomic group behavior, explicit recovery choices, draft PR defaults, data retention and how to resume. Mark only actually shipped commands as available.
