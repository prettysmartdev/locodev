# Terminal experience

CLI: no arguments opens the TUI. Explicit commands work in scripts; ambiguous profile discovery prompts only with a terminal. `--profile`, `--variant` and `--home` are global flags. Errors identify a next action. Color is optional; pipes are plain. Up reports success only after readiness.

TUI: repository tabs across the top; environment summary; selected repo details, URLs and live logs. Left/right or Tab changes repo. Up/down chooses a URL, Ctrl+B opens it. Ctrl+U starts, Ctrl+D stops, Ctrl+P pulls, Ctrl+T tests, Ctrl+O checks prerequisites, Ctrl+S probes state, Ctrl+Q detaches. Network and process waits must not block drawing or key input.

A repo URL has a descriptive name (app, admin, api, console). Variant URL values override repo defaults by name. The URL remains visible if a browser launcher is unavailable. Opening is explicit and separate from service readiness.

Next: scrollable details and logs, independent operation output, visible cancellation, profile-variant switching, a command palette exposing every application command, and status events during startup rather than periodic CLI subprocesses.
