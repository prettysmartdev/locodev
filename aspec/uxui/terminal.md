# Terminal experience

CLI: no arguments opens the TUI. Explicit commands work in scripts; ambiguous profile discovery prompts only with a terminal. `--profile`, `--variant` and `--home` are global flags. Errors identify a next action. Color is optional; pipes are plain. Up reports success only after readiness.

TUI: repository tabs include service and presence-only roles. Tab/Shift+Tab selects a repo; F6 focuses details, logs or separate operation output. Compact layouts retain the overview and focused pane. Up/down, PageUp/PageDown and Home/End navigate; left/right scroll horizontally. `/` searches the retained pane, `n` advances matches, `f` toggles following. Bounded history eviction is visible and never stops service output.

Ctrl+H/F1 opens the shared command palette. Argument prompts collect repo/URL names; `variant` selects a proposed profile variant without relabelling running services. Ctrl+G previews, Ctrl+A applies the reviewed token. Ctrl+D cancels lifecycle work and shuts down while other requests remain observable. Ctrl+Q/Ctrl+C detach even inside prompts. Operation IDs keep concurrent completions distinct. Normal exits and handled errors restore terminal modes and cursor.

Both adapters consume typed shared repo states and review tokens, with freshness-aware evidence and explicit recovery guidance. IO runs off the TUI thread; bounded progress queues report gaps. Generation changes reset log identity and stale previews while retaining repo selection when possible.

A repo URL has a descriptive name (app, admin, api, console). Variant URL values override repo defaults by name. The URL remains visible if a browser launcher is unavailable. Opening is explicit and separate from service readiness.
