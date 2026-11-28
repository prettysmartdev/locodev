# 2. Configure repositories and variants

## Select repositories and variants

Profiles have a `default_variant` and top-level variants that select repo variants:

```toml
schema = 1
name = "example"
default_variant = "dev"

[variants.dev]
api = "dev"
web = "dev"
```

See [the complete profile](../examples/fullstack.toml) for commands, prerequisites, probes, tests, readiness, dependency requirements and service URLs. A selected variant must include every required dependency with the correct variant. Validation rejects unknown fields, missing references, conflicts and cycles before launching processes.

## Build and launch services

For compiled services, use an ordered `build` array on the repo variant. Every build must succeed before launch, on both `up` and each lcd-managed restart. Build timeouts contribute to the startup budget; failures stop the affected startup/reload and appear in `lcd logs <repo>`. No build-cache freshness is assumed.

```toml
[repos.api.variants.dev]
build = [{ argv = ["cargo", "build", "--bin", "api"], timeout_secs = 120 }]
command = { argv = ["./target/debug/api"] }
requires_present = ["schemas"]
reload = "restart"
watch = ["src", "Cargo.toml"]

[repos.schemas]
path = "schemas"
```

## Require a checkout without starting it

`requires_present` checks a repo directory but never selects variants or runs that repo's prerequisites/build/start commands. A source-only repo may omit `variants`. Runtime `dependencies` still require explicit variant selections. If a presence-required repo is independently selected to run, that selection still applies. Presence alone does not watch files. A managed consumer can declare `watch_inputs = { source_repo = ["src"] }` for a repository named in its `requires_present` or runtime `dependencies`; this never starts or builds a presence-only provider. See [the complete compiled example](../examples/compiled.toml).

## Build artifacts without starting their provider

Use `requires_build = { schemas = "client" }` on a consumer variant and a named `repos.schemas.artifacts.client` command array on its provider. The provider needs no service variants: lcd runs its prerequisites, acquires its mutation lease and builds the artifact before the consumer. Conflicting artifact selections fail static validation. Providers are build-only in the selected profile variant; use ordinary variant `build` steps for a selected service.

Managed restarts rerun required artifact builds. Rebuilding a shared artifact restarts all its consumers and their runtime dependent closure. Source watching is explicit through `watch_inputs`; exclude generated outputs. See [the artifact-only example](../examples/artifact.toml).

## Command arguments and timeouts

Commands use `argv` arrays, optional `env` overrides, and `timeout_secs` (default 30 for finite commands). No shell interpolation is implicit. Service commands run until stopped; their timeout field is not a service lifetime. Readiness commands retry until their deadline. Repos without readiness commands report running, not verified application health.

## Name service URLs

Service URLs are named maps on a repo, with optional overrides on each repo variant:

```toml
[repos.web.urls]
app = "http://localhost:3000"
admin = "http://localhost:3000/admin"
```

Only absolute http(s) URLs are accepted. Opening uses `open` on macOS or `xdg-open` on Linux. URLs remain printable when no browser launcher is installed.

## Author and validate profiles with an agent

Use [skills/locodev/SKILL.md](../skills/locodev/SKILL.md) for thorough repo investigation, complete variant discovery, initial setup, and rerunning setup to update/fix an existing profile from current repo evidence.

`lcd validate --profile /path/to/profile.toml` checks the strict schema and **all** profile variants without executing profile commands, checking repo/tool availability, opening URLs or creating runtime state. It requires an explicit profile name/path and exits nonzero on errors. It works before the repos exist. Static validity does not prove builds or services work; `doctor`, `probe`, `test`, and `up` execute commands and are separate runtime checks.

---

[Guide contents](README.md) · [Previous: 1. Install and start your environment](01-getting-started.md) · [Next: 3. Run your daily workflow](03-daily-workflow.md)
