# 4. Use the terminal interface

## Navigate repositories and logs

Repository tabs include services, artifact providers and presence-only checkouts. Tab/Shift+Tab selects a repo; F6 switches between details, logs and operation output. On small terminals only the focused pane is shown, with the environment and controls retained. Up/down and PgUp/PgDn scroll; left/right scroll long lines horizontally; Home/End jump to the beginning/following tail. `/` searches retained content, `n` finds the next match and `f` pauses/resumes follow. Each pane is bounded to 32 KiB and reports discarded history; search covers that retained view, not all historical files.

## Run commands

Ctrl+H (or F1) opens the selectable command palette with argument prompts and busy/preview requirements. It includes every shared command and a `variant` selector. Ctrl+G previews the selected variant; review the plan in operation output, then Ctrl+A applies its typed review token. Ctrl+B prompts for a repository and named URL before explicitly opening it. Ctrl+U starts, Ctrl+D cancels lifecycle work and stops services (even while busy), Ctrl+P pulls, Ctrl+T tests, Ctrl+O checks prerequisites, Ctrl+S probes, Ctrl+V validates and Ctrl+L shows the plan. Ctrl+Q/Ctrl+C detach, including from an input prompt.

## Read progress

Live per-repository phases show prerequisites, numbered builds, starting/readiness, running and failed reload closures. Unaffected services remain visible as running during partial failure. All command, snapshot and log reads run outside drawing/key handling. Progress delivery is bounded and reports dropped messages; completed requests cannot clear another active operation or restore an obsolete review token. CLI terminal progress updates in place; piped output stays plain and `NO_COLOR` disables colors.

Git draft loading and saving also run off the input thread. Edits coalesce into a bounded queue; the editor shows saving, saved or an error. Submit and normal detach flush pending drafts first. The cancel palette action accepts an operation ID and remains available while another command is busy.

## Detach and reconnect

Closing or crashing the CLI/TUI leaves the separate supervisor, services and accepted finite/Git workers running. Reopen lcd from a participating repo to regain status, logs and stop control. If an applied configuration removes the selected log repository, the TUI switches to an available service and refreshes status for the new generation. Log attachment is read-only; it does not attach service stdin.

---

[Guide contents](README.md) · [Previous: 3. Run your daily workflow](03-daily-workflow.md) · [Next: 5. Rebuild and reload services](05-reload.md)
