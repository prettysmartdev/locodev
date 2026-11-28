# 5. Rebuild and reload services

## Choose who owns reload

`reload = "native"` lets Next.js, Tilt and other services own their rebuild/reload loop; lcd runs declared initial build steps only when it launches the service. `reload = "none"` leaves processes alone. To let lcd restart services, use `reload = "restart"` and an explicit `watch = ["src", "config.toml"]` list on the repo variant. lcd scans metadata (inode, size, modification/change timestamps) every 100 ms and coalesces edits after 300 ms of quiet. Only changed managed consumers and their runtime dependent closure stop/rebuild/restart, in dependency/readiness order. Unaffected services stay running. Edits during builds are detected in the next scan; cycles never overlap. Each restarted repo reruns its build commands before launching. A failed build stops the affected closure, preserves other services, and reports degraded status; fix the inputs and edit a watched file to retry, or use `lcd down`.

## Watch paths and cross-repository inputs

Use `watch_exclude = ["src/generated", "target"]` for relative subtree prefixes (no globs), applied within each watched repository. Declare cross-repo inputs with `watch_inputs = { source_repo = ["src"] }`. Paths must be relative without dot/parent components; symlinks are not followed. Each scan is capped at 10,000 visited entries and 64 directory levels across all consumers; file contents are never read. Overflow/permission errors are visible and trigger automatic rescan; narrow paths/exclude outputs to recover. Polling observes persistent metadata changes, not every transient write-and-delete between scans. Native services receive no source-triggered lcd restarts, though a changed runtime dependency can still require their restart.

---

[Guide contents](README.md) · [Previous: 4. Use the terminal interface](04-terminal-interface.md) · [Next: 6. Inspect logs and service health](06-logs-and-health.md)
