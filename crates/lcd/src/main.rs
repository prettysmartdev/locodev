#[cfg(not(unix))]
compile_error!("lcd currently supports macOS and Linux");
mod adapters;
mod cli;
mod tui;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use lcd_app::{Application, Command, EnvironmentContext, System};
use lcd_profile::Profile;
use std::{
    fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Parser, Clone)]
#[command(version, about = "Local development across connected repositories", after_help = command_help())]
struct Args {
    /// Profile name in ~/.locodev or an explicit TOML path
    #[arg(short, long, global = true)]
    profile: Option<String>,
    /// Top-level profile variant (defaults to default_variant)
    #[arg(short, long, global = true)]
    variant: Option<String>,
    /// Override ~/.locodev (also useful for isolated development/tests)
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    #[arg(long, hide = true, global = true)]
    snapshot_root: Option<PathBuf>,
    /// Durable environment ID for status/down when the profile is unavailable
    #[arg(long, global = true)]
    environment: Option<String>,
    /// Stable retry identity for an effectful request
    #[arg(long, global = true)]
    request_id: Option<String>,
    #[arg(long, hide = true, global = true)]
    operation_id: Option<i64>,
    #[command(subcommand)]
    command: Option<Action>,
}
#[derive(Subcommand, Clone)]
enum Action {
    /// Cancel an accepted operation without detaching the frontend
    Cancel { operation: i64 },
    #[command(hide = true)]
    TaskWorker { action: String, operation: i64 },
    #[command(hide = true)]
    GitFilesWorker { repo: String, operation: i64 },
    /// Coordinated Git: files/file-action/inspect/prepare/show/save/commit/push/pr/links
    Git {
        action: String,
        group: String,
        input: String,
    },
    #[command(hide = true)]
    GitWorker {
        group: String,
        phase: String,
        revision: i64,
    },
    /// Statically check all profile variants; requires --profile, executes no commands
    Validate,
    /// Preview a validated default-variant generation change
    Preview,
    /// Apply the generation ID returned by preview
    Apply { generation: String },
    /// Launch services in the background
    Up,
    /// Stop services in reverse dependency order
    Down,
    /// Show live supervisor status
    Status,
    /// Validate profile and display dependency order without executing commands
    Plan,
    /// Check toolchain prerequisites
    Doctor,
    /// Run repository state probes
    Probe,
    /// Fast-forward repositories using their configured pull commands
    Pull,
    /// Run configured tests
    Test,
    /// Read logs; --follow attaches until Ctrl+C without stopping services
    Logs {
        repo: Option<String>,
        #[arg(short, long)]
        follow: bool,
        /// Resume the stream token printed by --print-cursor
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long)]
        print_cursor: bool,
    },
    /// List named service URLs for the selected profile variant
    Urls,
    /// Open a named service URL in your default browser
    Open { repo: String, name: String },
    /// Open the terminal interface (also the default command)
    Tui,
    #[command(hide = true)]
    Supervise,
}
fn main() {
    if let Err(error) = entry() {
        eprintln!("lcd: {error:#}");
        std::process::exit(1);
    }
}
fn entry() -> Result<()> {
    let args = Args::parse();
    let home = args.home.clone().unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".locodev")
    });
    // Keep validation before discovery/runtime initialization: it must work even
    // when no repo directories exist and the state home is unwritable or absent.
    if matches!(args.command, Some(Action::Validate)) {
        ensure!(
            args.profile.is_some(),
            "static validation requires --profile NAME or --profile /path/to/profile.toml"
        );
        let path = select_profile(&args, &home, Path::new("."))?;
        print!("{}", Application::validate(&path, args.variant.as_deref())?);
        return Ok(());
    }
    if let Some(root) = &args.snapshot_root {
        ensure!(
            matches!(
                args.command,
                Some(
                    Action::Supervise
                        | Action::GitWorker { .. }
                        | Action::GitFilesWorker { .. }
                        | Action::TaskWorker { .. }
                )
            ),
            "snapshot input is only for supervise"
        );
        let mut source = String::new();
        io::stdin().read_to_string(&mut source)?;
        let file_input = if matches!(args.command, Some(Action::GitFilesWorker { .. })) {
            let (profile_source, input) = source
                .split_once('\0')
                .context("Missing file worker payload")?;
            let input = input.to_owned();
            source = profile_source.to_owned();
            Some(input)
        } else {
            None
        };
        let path = args
            .profile
            .as_ref()
            .context("supervisor profile missing")?;
        let variant = args
            .variant
            .as_ref()
            .context("supervisor variant missing")?;
        let context = EnvironmentContext::from_snapshot(
            Path::new(path),
            root.clone(),
            home,
            variant.clone(),
            source,
        )?;
        let context = context.with_operation(args.operation_id);
        if let Some(Action::GitFilesWorker { repo, operation }) = &args.command {
            return Application::new(
                context,
                Arc::new(adapters::Processes),
                Arc::new(System),
                Arc::new(lcd_engine::gh::SystemGitHost),
            )
            .git_files_worker(
                repo,
                file_input.as_deref().context("Missing file request")?,
                *operation,
            );
        }
        if let Some(Action::TaskWorker { action, operation }) = &args.command {
            return Application::new(
                context,
                Arc::new(adapters::Processes),
                Arc::new(System),
                Arc::new(lcd_engine::gh::SystemGitHost),
            )
            .task_worker(action, *operation);
        }
        if let Some(Action::GitWorker {
            group,
            phase,
            revision,
        }) = args.command
        {
            return Application::new(
                context,
                Arc::new(adapters::Processes),
                Arc::new(System),
                Arc::new(lcd_engine::gh::SystemGitHost),
            )
            .git_worker_owned(&group, &phase, revision);
        }
        return supervise(context.engine());
    }
    let cwd = std::env::current_dir()?;
    let context = if let Some(key) = &args.environment {
        EnvironmentContext::saved(&home, key)?
    } else {
        let path = select_profile(&args, &home, &cwd)?;
        EnvironmentContext::connect(&path, &cwd, home, args.variant.as_deref())?
    };
    let app = Application::new(
        context,
        Arc::new(adapters::Processes),
        Arc::new(System),
        Arc::new(lcd_engine::gh::SystemGitHost),
    );
    match args.command.unwrap_or(Action::Tui) {
        Action::Git {
            action,
            group,
            input: _,
        } if action == "edit" => {
            let command = cli::edit_git(&app, &group)?;
            println!(
                "{}",
                safe_text(&cli::execute(&app, command, args.request_id.as_deref())?.text)
            );
        }
        Action::GitFilesWorker { .. } => anyhow::bail!("file workers require a snapshot payload"),
        Action::TaskWorker { action, operation } => app.task_worker(&action, operation)?,
        Action::Tui => tui::run(app)?,
        Action::Supervise => supervise(app.context().engine())?,
        Action::GitWorker {
            group,
            phase,
            revision,
        } => app.git_worker_owned(&group, &phase, revision)?,
        action => {
            let (cursor, print_cursor) = match &action {
                Action::Logs {
                    cursor,
                    print_cursor,
                    ..
                } => (cursor.clone(), *print_cursor),
                _ => (None, false),
            };
            let follow = matches!(action, Action::Logs { follow: true, .. });
            let response = cli::execute(&app, request(action), args.request_id.as_deref())?;
            print!("{}", response.text);
            if let Some(path) = response.log {
                logs(&path, follow, cursor.as_deref(), print_cursor)?;
            }
        }
    }
    Ok(())
}
fn supervise(engine: &lcd_app::runtime::Runtime) -> Result<()> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let signal = cancelled.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    let result = engine.supervise(cancelled);
    if let Err(error) = &result {
        let mut log = lcd_engine::logs::Writer::new(&engine.log())?;
        log.append(lcd_engine::logs::safe(&format!("Supervisor failed: {error:#}\n")).as_bytes())?;
    }
    result
}
fn select_profile(args: &Args, home: &Path, cwd: &Path) -> Result<PathBuf> {
    if let Some(name) = &args.profile {
        let path = PathBuf::from(name);
        return Ok(
            if path.extension().is_some() || path.components().count() > 1 {
                path
            } else {
                home.join(format!("{name}.toml"))
            },
        );
    }
    let entries=fs::read_dir(home).with_context(|| format!("no profiles at {}; copy examples/fullstack.toml there and edit it, then use --profile NAME",home.display()))?;
    let mut paths = entries
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort();
    let mut candidates = Vec::new();
    for path in paths {
        if path.extension().is_some_and(|e| e == "toml") {
            match Profile::read(&path) {
                Ok(p) => {
                    if let Ok(root) = p.locate(cwd) {
                        let cwd = cwd.canonicalize()?;
                        if p.repos
                            .values()
                            .any(|r| cwd.starts_with(root.join(&r.path)))
                        {
                            candidates.push(path);
                        }
                    }
                }
                Err(error) => eprintln!("Skipping {}: {error:#}", path.display()),
            }
        }
    }
    match candidates.len() {
        0 => bail!(
            "no profile matches {}; use --profile NAME or configure repository paths",
            cwd.display()
        ),
        1 => Ok(candidates.remove(0)),
        _ => {
            ensure!(
                io::stdin().is_terminal() && io::stderr().is_terminal(),
                "multiple profiles match; specify --profile: {}",
                candidates
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            for (index, path) in candidates.iter().enumerate() {
                eprintln!("{}: {}", index + 1, path.display());
            }
            eprint!("Choose profile [1-{}]: ", candidates.len());
            io::stderr().flush()?;
            let mut answer = String::new();
            io::stdin().read_line(&mut answer)?;
            let index: usize = answer
                .trim()
                .parse()
                .context("enter a profile number, or use --profile NAME")?;
            candidates
                .get(index.wrapping_sub(1))
                .cloned()
                .context("profile selection out of range")
        }
    }
}
fn request(action: Action) -> Command {
    match action {
        Action::Git {
            action,
            group,
            input,
        } => Command::Git {
            action,
            group,
            input,
        },
        Action::Cancel { operation } => Command::Cancel { operation },
        Action::TaskWorker { .. } => unreachable!("internal worker"),
        Action::GitWorker { .. } | Action::GitFilesWorker { .. } => unreachable!("internal worker"),
        Action::Preview => Command::Preview,
        Action::Apply { generation } => Command::Apply { generation },
        Action::Validate => Command::Validate,
        Action::Up => Command::Up,
        Action::Down => Command::Down,
        Action::Status => Command::Status,
        Action::Plan => Command::Plan,
        Action::Doctor => Command::Doctor,
        Action::Probe => Command::Probe,
        Action::Pull => Command::Pull,
        Action::Test => Command::Test,
        Action::Urls => Command::Urls,
        Action::Open { repo, name } => Command::Open { repo, name },
        Action::Logs { repo, .. } => Command::Logs { repo },
        Action::Tui | Action::Supervise => unreachable!("frontend selection precedes dispatch"),
    }
}
fn logs(path: &Path, follow: bool, token: Option<&str>, print_cursor: bool) -> Result<()> {
    let stream = path
        .file_name()
        .context("invalid log stream")?
        .to_string_lossy();
    let mut cursor = if let Some(token) = token {
        let (identity, offset) = token
            .rsplit_once(':')
            .context("invalid cursor token; use --print-cursor")?;
        ensure!(
            identity == stream,
            "cursor belongs to a different repository or generation; replay retained logs without --cursor"
        );
        Some(offset.parse::<u64>().context("invalid cursor offset")?)
    } else {
        None
    };
    let cancel = Arc::new(AtomicBool::new(false));
    if follow {
        let signal = cancel.clone();
        ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    }
    loop {
        let page = Application::log_page(path, cursor)?;
        cursor = Some(page.cursor);
        if page.gap {
            eprintln!("[lcd] log gap: requested range expired; resumed retained output");
        }
        print!("{}", page.text);
        io::stdout().flush()?;
        if !follow || cancel.load(Ordering::Relaxed) {
            if print_cursor {
                eprintln!("{stream}:{}", page.cursor);
            }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
/// Strip terminal control sequences emitted by untrusted subprocesses.
fn safe_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}

fn command_help() -> String {
    format!(
        "Shared application commands: {}",
        lcd_app::CATALOGUE
            .iter()
            .map(|c| {
                let args = c.arguments.join(" ");
                format!(
                    "{}{}{}",
                    c.name,
                    if args.is_empty() { "" } else { " " },
                    args
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    #[test]
    fn cli_and_tui_translate_to_the_same_requests() {
        for (key, name) in [('v', "validate"), ('t', "test"), ('l', "plan")] {
            let parsed = Args::try_parse_from(["lcd", name]).unwrap();
            assert_eq!(
                request(parsed.command.unwrap()),
                tui::shortcut(key).unwrap()
            );
        }
        let cli = Args::command();
        for command in lcd_app::CATALOGUE {
            let args: Vec<String> = match command.name {
                "git" => vec!["show".into(), "group".into(), "".into()],
                "open" => vec!["api".into(), "web".into()],
                "apply" => vec!["review-token".into()],
                "cancel" => vec!["1".into()],
                "logs" => vec!["api".into()],
                _ => vec![],
            };
            let mut argv = vec!["lcd".to_string(), command.name.into()];
            argv.extend(args.clone());
            assert_eq!(
                request(Args::try_parse_from(argv).unwrap().command.unwrap()),
                Command::from_arguments(command.name, &args).unwrap()
            );
            assert!(tui::palette_names().contains(&command.name));
            assert!(
                cli.find_subcommand(command.name).is_some(),
                "missing {}",
                command.name
            );
        }
    }
}
