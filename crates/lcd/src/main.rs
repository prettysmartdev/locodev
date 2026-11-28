#[cfg(not(unix))]
compile_error!("lcd currently supports macOS and Linux");
mod tui;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use lcd_engine::Engine;
use lcd_profile::Profile;
use std::{
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Parser, Clone)]
#[command(version, about = "Local development across connected repositories")]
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
    #[command(subcommand)]
    command: Option<Action>,
}
#[derive(Subcommand, Clone)]
enum Action {
    /// Statically check all profile variants; requires --profile, executes no commands
    Validate,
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
        let profile = Profile::read(&path)?;
        lcd_plan::validate_all(&profile)?;
        if let Some(variant) = &args.variant {
            lcd_plan::plan(&profile, variant)?;
        }
        println!(
            "Valid: {} ({} profile variants checked; static validation only)",
            path.display(),
            profile.variants.len()
        );
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let path = select_profile(&args, &home, &cwd)?;
    let profile = Profile::read(&path)?;
    let variant = args
        .variant
        .clone()
        .unwrap_or_else(|| profile.default_variant.clone());
    lcd_plan::plan(&profile, &variant)?;
    let root = profile.locate(&cwd)?;
    let engine = Engine::new(profile, root, home, &path, variant)?;
    let resolved = Args {
        profile: Some(path.canonicalize()?.to_string_lossy().into()),
        variant: Some(engine.variant.clone()),
        home: Some(engine.home.clone()),
        command: None,
    };
    match args.command.unwrap_or(Action::Tui) {
        Action::Validate => unreachable!("static validation returns before runtime initialization"),
        Action::Urls => {
            for step in lcd_plan::plan(&engine.profile, &engine.variant)? {
                for (name, url) in
                    lcd_profile::urls(&engine.profile.repos[&step.repo], &step.variant)
                {
                    println!("{}  {name}  {url}", step.repo);
                }
            }
        }
        Action::Open { repo, name } => {
            let steps = lcd_plan::plan(&engine.profile, &engine.variant)?;
            let step = steps
                .iter()
                .find(|s| s.repo == repo)
                .context("repo is not selected in this profile variant")?;
            let urls = lcd_profile::urls(&engine.profile.repos[&repo], &step.variant);
            open_url(urls.get(&name).context("unknown URL name; run lcd urls")?)?;
        }
        Action::Plan => {
            for (repo, users) in lcd_plan::presence_requirements(&engine.profile, &engine.variant)?
            {
                println!(
                    "{repo}: present required by {}  {}",
                    users.join(", "),
                    engine
                        .root
                        .join(&engine.profile.repos[&repo].path)
                        .display()
                );
            }
            for step in lcd_plan::plan(&engine.profile, &engine.variant)? {
                println!(
                    "{}:{}  {}  ({} build steps -> run)",
                    step.repo,
                    step.variant,
                    engine
                        .root
                        .join(&engine.profile.repos[&step.repo].path)
                        .display(),
                    engine.profile.repos[&step.repo].variants[&step.variant]
                        .build
                        .len()
                );
            }
        }
        Action::Up => {
            up(&engine, &resolved)?;
            print!("{}", engine.status());
        }
        Action::Down => print!("{}", engine.request("down")?),
        Action::Status => print!("{}", engine.status()),
        Action::Doctor => engine.action("doctor", progress)?,
        Action::Probe => engine.action("probe", progress)?,
        Action::Pull => engine.action("pull", progress)?,
        Action::Test => engine.action("test", progress)?,
        Action::Logs { repo, follow } => logs(&engine, repo.as_deref(), follow)?,
        Action::Tui => tui::run(engine, resolved)?,
        Action::Supervise => {
            let cancelled = Arc::new(AtomicBool::new(false));
            let signal = cancelled.clone();
            ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
            engine.supervise(cancelled)?;
        }
    }
    Ok(())
}
fn progress(message: String) {
    if io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
        println!("\x1b[36m{message}\x1b[0m");
    } else {
        println!("{message}");
    }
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
fn child_command(args: &Args) -> Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    if let Some(home) = &args.home {
        command.arg("--home").arg(home);
    }
    if let Some(profile) = &args.profile {
        command.arg("--profile").arg(profile);
    }
    if let Some(variant) = &args.variant {
        command.arg("--variant").arg(variant);
    }
    Ok(command)
}
fn up(engine: &Engine, args: &Args) -> Result<()> {
    if engine.request("status").is_ok() {
        bail!("environment already running; use lcd down before selecting or starting a variant");
    }
    engine.check_paths()?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(engine.log())?;
    let mut command = child_command(args)?;
    command
        .arg("supervise")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    use std::os::unix::process::CommandExt;
    // Detach the supervisor from this terminal session.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let budget: u64 = lcd_plan::plan(&engine.profile, &engine.variant)?
        .iter()
        .map(|step| {
            let repo = &engine.profile.repos[&step.repo];
            repo.prerequisites
                .iter()
                .map(|c| c.timeout_secs + 1)
                .sum::<u64>()
                + repo.variants[&step.variant]
                    .build
                    .iter()
                    .map(|c| c.timeout_secs + 1)
                    .sum::<u64>()
                + repo.variants[&step.variant]
                    .ready
                    .as_ref()
                    .map_or(0, |c| c.timeout_secs + 2)
        })
        .sum();
    let deadline = Instant::now() + Duration::from_secs(budget + 15);
    let interactive = io::stderr().is_terminal();
    let mut tick = 0;
    loop {
        if let Some(status) = child.try_wait()? {
            if interactive {
                eprint!("\r\x1b[2K");
            }
            bail!(
                "startup failed ({status}); inspect {} or lcd logs",
                engine.log().display()
            );
        }
        if engine.request("status").is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            unsafe {
                libc::kill(child.id() as i32, libc::SIGTERM);
            }
            bail!("startup deadline exceeded; stopping supervisor; inspect lcd logs");
        }
        if interactive {
            eprint!(
                "\r{} Starting {} / {} …",
                ["|", "/", "-", "\\"][tick % 4],
                engine.profile.name,
                engine.variant
            );
            io::stderr().flush()?;
            tick += 1;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if interactive {
        eprint!("\r\x1b[2K");
    }

    Ok(())
}
fn logs(engine: &Engine, repo: Option<&str>, follow: bool) -> Result<()> {
    let path = if let Some(repo) = repo {
        ensure!(
            engine.profile.repos.contains_key(repo),
            "unknown repo {repo}"
        );
        engine.repo_log(repo)
    } else {
        engine.log()
    };
    let mut file = fs::File::open(&path)
        .with_context(|| format!("no logs at {}; run lcd up first", path.display()))?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(64 * 1024)))?;
    let cancel = Arc::new(AtomicBool::new(false));
    if follow {
        let signal = cancel.clone();
        ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    }
    loop {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        print!("{}", safe_text(&String::from_utf8_lossy(&bytes)));
        io::stdout().flush()?;
        if !follow || cancel.load(Ordering::Relaxed) {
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

fn open_url(url: &str) -> Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let status = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("cannot launch {opener}; open {url} manually"))?;
    ensure!(
        status.success(),
        "browser launch failed; open {url} manually"
    );
    Ok(())
}
