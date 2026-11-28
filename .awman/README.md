# Local awman setup

This repository adapts the project configuration, Codex image and aspec/workflow conventions from [prettysmartdev/awman](https://github.com/prettysmartdev/awman), inspected 2026-11-28. It uses a Rust-only project image, local work items, the developer's model defaults and a verify-only workflow; no automatic commit/push/PR teardown is configured.

Install awman on your local machine using its [getting-started guide](https://github.com/prettysmartdev/awman/blob/main/docs/00-getting-started.md), for example `brew install prettysmartdev/tap/awman`. Have Docker (or your globally configured supported runtime) running and authenticate Codex locally.

From this repository:

```sh
awman config show
awman ready --build
awman
```

`runtime.baseImage` fixes the project image tag to `awman-locodev:latest`, matching `.awman/Dockerfile.codex`. `Dockerfile.dev` supplies Rust, clippy, rustfmt, make and the C compiler needed by bundled SQLite. The Codex image retains the upstream packaged-install layout and non-root runtime user. Authentication is supplied by awman at runtime, never baked into the image.

Create and execute work items when ready:

```sh
awman new spec
awman exec workflow aspec/workflows/implement.toml --work-item 0001 --worktree
# Or let your configured leader design a workflow:
awman exec workflow --dynamic --work-item 0001
```

The numbered items included here are planned follow-ups. Review one before executing it. `0000-template.md` is the template, not a task. Static steps inherit the configured agent/model; set preferred models in your own awman config. Runtime choice and credentials remain local/global settings.

Only configuration and source files are bootstrapped here. No agent workflow has been launched, no local credentials have been configured, and image build/auth readiness must be checked on the machine where awman will run.

Before creating commits in a fresh clone or agent environment, run
`./scripts/setup-git-identity.sh`. This pins the repository to cohix's verified
Git identity and enables commit/message/push hooks. Run it in each new clone;
Git does not automatically install versioned hooks. The `Git identity` CI job
also checks authors, committers and co-author trailers throughout history.
