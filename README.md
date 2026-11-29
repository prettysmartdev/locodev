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

The [terminal interface](docs/04-terminal-interface.md) has live repository status tabs, bottom status pills and full-color terminal logs. Use Ctrl+A/Ctrl+D to switch repositories and Ctrl+P to fuzzy-search commands. Ctrl+C opens shutdown confirmation (Ctrl+C again confirms, Esc cancels); Ctrl+Q opens detach confirmation (Ctrl+Q again confirms, Esc cancels; services keep running).

## Learn more

- [Ordered user guide](docs/README.md) — setup, configuration, everyday use and recovery.
- [Example profiles](examples/) — full-stack and compiled-service configurations.
- [Development guide](docs/08-development.md) — build, test and contribute.

locodev is an initial working bootstrap. Service commands must stay in the foreground. See [current limits and recovery](docs/07-state-and-recovery.md).
