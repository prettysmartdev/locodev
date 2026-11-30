# Coordinated Git

`lcd git ACTION GROUP INPUT` is the shared CLI/TUI workflow. `INPUT` is explicit, including `''` for an action without input. Existing `lcd pull` still executes configured pull commands under the same mutation compatibility policy.

```sh
lcd git inspect api ''                  # current porcelain-v2 evidence, quoted records
lcd git prepare checkout feature/cart  # durable group; proposes one branch per selected repo
lcd git edit checkout ''               # inline CLI authoring, saved after each completed line
lcd git show checkout ''               # review selections, refs, drafts and revision
lcd git commit checkout 2              # use the actual revision returned by show/save
lcd git show checkout ''               # wait for "commit completed"; note new revision
lcd git push checkout 7                # use the new revision, not this illustrative number
lcd git show checkout ''
lcd git pr checkout 12                 # separately submit authored draft PRs
lcd git show checkout ''
lcd git links checkout 17              # separately retry sibling-link updates
```

Every effects command acknowledges worker acceptance. `show` reports completion, per-repo errors, confirmed results and the current revision. Detached workers continue after the frontend exits. If startup fails before the worker can acquire ownership, inspect `data/git-worker.log` in the selected home. Stop services explicitly with `lcd down` before reviewing/applying Git changes; restart with `lcd up` afterward. Managed Git uses both canonical worktree leases and common Git-directory leases, shared with configured mutations. All participating environments must use the same data home.

In the TUI, press Ctrl+G or choose **git** in the command palette. **New change** asks only for a shared branch name, then opens repository and file checkboxes. Existing changes are selected by branch, phase and repository names. Tab/Shift+Tab switches repositories; arrows select a field or file; Enter/Space toggles a checkbox or opens a field. Branch, remote, base, commit message, PR title and PR body have dedicated editors. Multiline fields wrap at word boundaries; all four arrows navigate visual lines, including soft wraps. Home/End move to the visual line ends. Esc returns to the form, preserving edits. Ctrl+S on the form validates and shows a readable review. Drafts save automatically and reopen after detach.

All Git steps use appropriately sized rounded modals with a title, subtitle, repository scope and footer actions. Commit, push, PR and links load the selected change afresh and show a readable review. Enter opens a separate confirmation with affected repositories and destinations; Ctrl+Y executes the reviewed revision, while Esc returns to review. Repeated Enter does not execute. IDs, revisions and serialized documents are carried internally. **Review change** and result modals refresh durable per-repository progress automatically without blocking input; failed reads retain the previous snapshot and display a retry notice. Closing a modal does not cancel a detached worker. **Edit change** restores the saved form. Files that require manual reconciliation are marked with an explanation. The ordinary palette remains available for status/down and other actions.

CLI inline authoring accepts per-repo branches, bases, file selections, messages, titles and multiline bodies. A line containing `.` ends multiline input; blank initial input retains the existing value. The compact file prompt uses comma-separated paths. For paths containing commas/newlines, or complete editing of every field, use the TUI file picker and forms or explicit document input:

```sh
lcd git show checkout '' > /tmp/checkout.toml
# Edit the document: keep only participating [[repos]] entries, select files,
# and author message/title/body. Leave worker-owned outcome fields unchanged.
lcd git save checkout "$(cat /tmp/checkout.toml)"
```

A repo's nonempty `branch` overrides the shared branch. Set it to `""` before saving to inherit the group branch. Each repo has its own remote and base; base is discovered from origin/HEAD when available and must otherwise be authored. Remove unwanted repositories before the first commit. An empty file selection explicitly includes a clean repo with existing commits. New untracked files must first be staged explicitly with Git. Staged deletions (including the old paths of staged renames) can be selected by their original paths. Selection is whole-file: partially staged selected paths, directories and path traversal are rejected before effects. Ordinary literal filenames, including leading hyphens and embedded newlines, are supported in TOML. Unselected staging and untracked files survive.

Save performs preflight and records HEAD, canonical path, source branch, index/worktree fingerprint, selected tree and destination. Review the resulting document before submitting its revision. Dirty trees are allowed with explicit file selections; detached HEADs, merge/rebase state, conflicts, existing conflicting target branches, changed reviewed inputs and different/multiple push URLs require manual repair. `git save` does not stage user files: it computes the selected tree in a temporary index. The application adds a `Locodev-Group` trailer to authored commit messages for recovery. Hooks execute as in ordinary Git; a hook that changes the reviewed tree requires manual reconciliation.

Pushes use explicit commit-to-branch refspecs and record upstream configuration after confirmation. The group is **not atomic across repositories**. A successful push is retained when another rejects. Show the group, repair the failed remote or authorization, and submit `push` with the current revision; only unfinished pushes run. A missing response is uncertain: the worker observes the destination before retrying. No stash, reset, rebase, force-push or automatic shutdown occurs. Once effects begin, drafts/selections are frozen; use a new group for changed inputs, retaining the prior group's outcomes.

Grouped PRs follow the selected runtime dependency plan, regardless of the order of `[[repos]]` entries in an edited draft. If A requires B, B's PR is created or discovered first; A's initial PR body includes B's confirmed URL in the coordination section. A failed or uncertain B submission blocks A while independent repositories can continue. Resume discovers any PR created before its response was lost. Transitive runtime dependencies inside the group retain this ordering even when intermediate repositories are omitted; presence-only requirements do not impose PR order. Existing dependent PRs are updated using their current body, preserving unrelated authored edits. The separate `links` action still adds or refreshes all sibling links.

Only PR/link actions require `gh` and authentication. PR destinations must be HTTPS or `git@host:owner/repo` origins; local bare remotes work for commits/pushes. Credential-bearing HTTP URLs are rejected; use credential helpers. Titles and bodies travel through argument arrays and private body files. PRs are drafts. Discovery by repository/head/base precedes creation, including after a lost response. Multiple matching PRs require manual reconciliation. Links live between `<!-- locodev:GROUP:start -->` and `<!-- locodev:GROUP:end -->`; each update reads the current body and preserves content outside that section. Missing siblings appear as pending. Retry `links` independently after repairing failures or creating missing PRs. As with `gh pr edit`, concurrent edits during the remote update itself are not an atomic compare-and-swap.

Schema 4 stores groups and editor drafts independently from the ordinary operation journal. Pruning operation history never deletes them. Storage is capped at 128 groups per environment and 1 MiB per group document/editor draft; capacity exhaustion refuses new groups instead of discarding uncertain outcomes. Existing groups remain resumable at capacity. Keep/export this database when migrating data homes; automatic group deletion is deliberately absent. Finite Git/gh calls have a 60-second budget and exact-output limits (1 MiB stdout, 64 KiB stderr); exceeded limits fail closed rather than returning truncated review data. If a worker is killed while Git survives, inherited mutation locks block conflicting work until the child exits; manually investigate a stuck child rather than deleting locks or inferring ownership from a saved PID.

Groups now retain the reviewed configuration generation. Saving or executing a group under a different generation, or an older group without that evidence, fails before effects; preserve the old document and prepare/review a new group. Resume unchanged groups with the original configuration. Locks cover only group worktrees and their common Git directories, allowing independent groups to proceed.

PR reconciliation validates the reviewed commit and typed PR state. An unrelated closed/merged PR on a reused branch does not satisfy a new submission. Created PR bodies include a stable submission marker, allowing a lost response to be reconciled even if that particular PR subsequently closed. Open PRs with a different head require manual reconciliation.

Accepted Git operations remain uncertain in the operation journal until the worker commits its terminal result. `lcd cancel OPERATION` cancels the owned worker's current Git/gh command; inspect the group's partial outcome and reobserve before retrying. Detach remains observation-only. TUI draft saves occur off the input thread, expose saving/errors and flush before review or normal detach.
