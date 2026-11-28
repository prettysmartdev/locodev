# 8. Develop and verify locodev

Run checks from the repository root:

```sh
make check  # dependency layers, formatting, clippy, tests
make build
```

`make` and `scripts/cargo` bootstrap the pinned Rust toolchain when Cargo is absent; first use requires curl and network access. The development image includes the C compiler, make, Python and Rust components. For reusable cloud configurations, use that image or run `make build` during setup.

The pinned Rust toolchain and Cargo.lock make local and CI checks consistent. Linux and macOS CI run the same small suite. Tests use temporary profiles and local fixture processes, never your development environments.

Start with [aspec/foundation.md](../aspec/foundation.md) and the [desired grand architecture](../aspec/architecture/grand-architecture.md). [Local awman setup](../.awman/README.md) includes the adapted images/configuration and workflow for subsequent work. No workflow or real profile is launched during bootstrap.

Additional isolated lifecycle checks: `python3 scripts/lifecycle-smoke.py` after `cargo build --workspace --locked`.

---

[Guide contents](README.md) · [Previous: 7. Understand state and recover from failures](07-state-and-recovery.md)
