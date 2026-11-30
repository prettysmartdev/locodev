# 4. Use the terminal interface

## Navigate repositories and logs

Repository tabs include services, artifact providers and presence-only checkouts. Ctrl+A/Ctrl+D selects the previous/next repo (Tab/Shift+Tab also work); F6 switches between details, logs and operation output. On small terminals only the focused pane is shown, with the environment and controls retained. Up/down and PgUp/PgDn scroll; long terminal lines wrap at the pane width; Home/End jump to the beginning/following tail. `/` searches retained content, `n` finds the next match and `f` pauses/resumes follow. Each pane uses a vt100 terminal grid with 512 scrollback rows (up to 500 columns) and reports discarded history; search covers that retained view, not all historical files.

## Run commands

Ctrl+P (or F1) opens a centered command palette; type to fuzzy-search, use arrows to select and Enter to run commands with argument prompts and busy/preview requirements. It includes every shared command and a `variant` selector. Choose `preview` in the palette to preview the selected variant; review the plan in operation output, then choose `apply` in the palette to apply its typed review token. Ctrl+B prompts for a repository and named URL before explicitly opening it. Choose `up` in the palette to start services. Ctrl+C opens a shutdown dialog (even while busy); press Enter to cancel lifecycle work and stop services while keeping the TUI open, Ctrl+C again to stop and exit the TUI, or Esc to cancel the dialog. Choose `pull` in the palette to pull. Ctrl+T tests, choose `doctor` in the palette to check prerequisites, choose `probe` in the palette to probe, Ctrl+V validates and Ctrl+L shows the plan. Ctrl+Q opens detach confirmation (Ctrl+Q again confirms, Esc cancels; services keep running), including from an input prompt.

Repository tabs show live phases with green/yellow/red lights, including build progress and presence-only status. Rounded status pills at the bottom show environment/generation, variant/drift, runtime operation and notices. Narrow screens keep the selected repo visible and show one focused pane.

## Read progress

Live per-repository phases show prerequisites, numbered builds, starting/readiness, running and failed reload closures. Unaffected services remain visible as running during partial failure. All command, snapshot and log reads run outside drawing/key handling. Progress delivery is bounded and reports dropped messages; completed requests cannot clear another active operation or restore an obsolete review token. CLI terminal progress updates in place; piped output stays plain and `NO_COLOR` disables colors.

Git draft loading and saving also run off the input thread. Edits coalesce into a bounded queue; the editor shows saving, saved or an error. Submit and normal detach flush pending drafts first. The cancel palette action accepts an operation ID and remains available while another command is busy.

## Detach and reconnect

Closing or crashing the CLI/TUI leaves the separate supervisor, services and accepted finite/Git workers running. Reopen lcd from a participating repo to regain status, logs and stop control. If an applied configuration removes the selected log repository, the TUI switches to an available service and refreshes status for the new generation. Log attachment is read-only; it does not attach service stdin.

---

[Guide contents](README.md) · [Previous: 3. Run your daily workflow](03-daily-workflow.md) · [Next: 5. Rebuild and reload services](05-reload.md)

Ctrl+S swaps the large pane between Live logs and Operation output. Scroll either pane with the mouse wheel. Ctrl+G opens the Git card menu. Every subsequent step uses a rounded modal with a title, short explanation, repository scope, and footer controls. Commit/push/PR/link actions use Enter to continue from review to a separate confirmation, then Ctrl+Y to execute; Esc returns to review. Result and read-only review modals refresh repository progress automatically, including partial failures. Closing them does not stop background work. Ctrl+O opens the current profile variant’s named URLs; arrows select and Enter opens the browser. In the Git editor, Ctrl+S still saves for review.

Ctrl+U opens start confirmation (Enter starts, Esc cancels). A second Ctrl+C exits after successful shutdown and draft saving; errors keep the TUI open for inspection and retry.

Git changes are selected by branch and repository names; internal IDs and revisions are never typed. New change asks for a branch, then opens repository/file checkboxes. Tab switches repositories; arrows select fields and files; Enter edits a field or toggles a checkbox. Commit messages and PR bodies have word-aware wrapping, Unicode-aware left/right movement and up/down movement across visual wrapped lines. Home/End follow visual lines. Esc returns to the form with edits preserved; Ctrl+S on the form validates and shows the review. Drafts save automatically. Each effect loads fresh evidence and requires Enter on its review screen.


Git **Working files** is shown before new drafts and before a selected change's
review. F also opens it from Git forms, reviews, confirmations and results.
Tab/Shift+Tab switches repositories; Space selects files, Ctrl+A selects all
in the current repo, and Enter chooses stage, unstage, current-branch commit,
stash, or discard. Every action requires a path-scoped Ctrl+Y confirmation.
File actions use a compact rounded picker with short descriptions; message
editors and file lists have more room. Confirmations name the action and keep
the repository, current branch, selected-file count, and controls visible.
Ctrl+N continues the workflow with remaining files as-is. Commit messages use
Ctrl+S to continue to confirmation. R refreshes file evidence. See
[working files](../aspec/coordinated-git.md#working-files) for semantics and CLI use.
