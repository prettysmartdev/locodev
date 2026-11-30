<p align="center">
  <img src="docs/images/locodev_logo.svg" width="500" alt="locodev logo">
  <br>
  <a href="https://github.com/prettysmartdev/locodev/actions/workflows/ci.yml"><img src="https://github.com/prettysmartdev/locodev/actions/workflows/ci.yml/badge.svg" alt="CI tests"></a>
</p>

# locodev

**Run your multi-repository development environment from one place.**

`lcd` brings connected repositories into one CLI and terminal interface on macOS and Linux.

- **Start together:** launch services in dependency order, with builds and readiness checks.
- **See what's happening:** inspect repository status, follow logs and open service URLs.
- **Keep working:** let services reload themselves or rebuild and restart affected services on changes.
- **Come back anytime:** services keep running when you close the interface; reconnect from any participating repo.

## Get started

From a checkout of this repository (the helper installs the pinned Rust toolchain if needed):

```sh
./scripts/cargo install --path crates/lcd --locked
mkdir -p ~/.locodev
cp examples/fullstack.toml ~/.locodev/fullstack.toml
```

Edit the profile for your repositories and commands. The example expects sibling `api/` and `web/` directories. Then, from either repository:

```sh
lcd validate --profile fullstack # check your configuration
lcd doctor                     # check service and artifact-provider prerequisites
lcd up                         # start services
lcd                            # open the terminal interface
lcd down                       # stop services when you're done
```

See the [setup guide](docs/01-getting-started.md) for workspace paths and your first session, or use the [profile-authoring skill](skills/locodev/SKILL.md) to configure your repositories with an agent.

The [terminal interface](docs/04-terminal-interface.md) has live repository status tabs, bottom status pills and full-color terminal logs. Use Ctrl+A/Ctrl+D to switch repositories and Ctrl+P to fuzzy-search commands. Ctrl+C opens shutdown choices (Enter stops services and stays; Ctrl+C again stops and exits; Esc cancels); Ctrl+Q opens detach confirmation (Ctrl+Q again confirms, Esc cancels; services keep running).

## Learn more

- [Ordered user guide](docs/README.md) — setup, configuration, everyday use and recovery.
- [Example profiles](examples/) — full-stack and compiled-service configurations.
- [Development guide](docs/08-development.md) — build, test and contribute.

locodev is an initial working bootstrap. Service commands must stay in the foreground. See [current limits and recovery](docs/07-state-and-recovery.md).

### Terminal controls

Ctrl+S swaps the large pane between Live logs and Operation output and focuses it.
Mouse-wheel scrolling targets the pane under the pointer; F6 and PgUp/PgDn also
navigate panes. Ctrl+G (or **git** in the Ctrl+P palette) opens a large, centered
Git modal with rounded action cards. Each card has a short title and subtitle; use all four arrow keys to move through the grid, Enter to
choose, and Esc to close. Narrow terminals use one column, and shorter terminals
scroll the cards to keep the selection visible. Actions include inspect, new
change, review, edit, commit, push, draft PRs, and links.

Every Git step uses a rounded modal with a short title, explanation, repository
scope, and actions at the bottom. Small branch and field prompts use compact
modals; file selection, multiline editors, reviews, and results use larger ones.
Tab/Shift+Tab changes repositories in the form; the header names the repository
being edited and the included repositories. Esc leaves a field while preserving
its draft. Ctrl+S on the form validates and saves the selection for review.

**Working files** is available before creating a new change, when opening a
change for review/commit/push/PR/link updates, and with **F** from forms, reviews,
confirmations, and results. Tab/Shift+Tab selects a repository. The list shows
untracked files and separate index/working-copy status for tracked files.
Space selects files; Ctrl+A selects all actionable files in that repository;
Enter opens **Add / stage**, **Unstage**, **Commit on current branch**, **Stash**,
and **Discard**. An empty selection uses the highlighted file. Each action shows
its exact paths and current branch and requires Ctrl+Y; Esc cancels.

Before a new change, cleanup commits stay on the **current branch**. Ctrl+N
continues with remaining files as-is; creating the draft does not switch branches.
Stashes include selected tracked/untracked files and preserve their staged state;
the result shows the stash ID and restoration command. Discard permanently
restores selected tracked files/index entries to HEAD and deletes selected new
files. Unrelated files and staging are preserved. File changes invalidate prior
reviews: save and review an unfinished change again before committing it.
Already committed groups keep their original commit IDs; prepare a new change
to submit newer commits. See [Git file actions](aspec/coordinated-git.md#working-files)
for CLI use and recovery.

Commit, push, PR creation, and link updates show a review, then a separate
confirmation listing the affected repositories and destinations. Enter continues
to confirmation; **Ctrl+Y confirms**, and Esc returns to review. Repeated Enter
cannot run an important action. Creating a new draft does not create branches;
that happens when committing. IDs and revisions are handled internally.

Results and **Review change** refresh repository progress automatically, including
partial successes and errors. Closing a progress modal leaves background work
running. Use arrows or PgUp/PgDn to scroll; results also support Home/End.
Status refresh failures are shown while the last observed state remains visible.
All text respects `NO_COLOR`.

Ctrl+O (or **urls** in the palette) lists named URLs for the current profile
variant across repositories; use arrows and Enter to open one in the browser.
Configured URLs are listed without claiming that their HTTP endpoints are healthy.
Start services, probe state, and preview variant changes using **up**, **probe**,
and **preview** in the palette; **apply** applies a reviewed variant preview.

Ctrl+U opens a start dialog: Enter runs `up`, Esc cancels. A second Ctrl+C stops
services and exits the TUI after shutdown and draft saving succeed. Shutdown
errors leave the TUI open for inspection and retry. `doctor` remains in the palette.
