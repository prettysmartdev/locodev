mod evidence;
pub mod runtime;
mod tasks;
// Shared application policy; terminal adapters translate requests and render results.
mod adapters;
mod commands;
mod context;
mod git;
pub use git::{
    GitEdit, GitFile, GitFileAction, GitHost, GitWorkingFile, GitWorktree, Group as GitGroup,
};
mod view;
pub use adapters::{System, await_start};
use anyhow::{Context, Result, ensure};
pub use commands::{CATALOGUE, Command, CommandInfo};
pub use context::EnvironmentContext;
use lcd_profile::Profile;
pub use lcd_store::Replay;
use lcd_store::{Outcome, Store};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
pub use view::{Preview, RepoState, RepoView, View};

type Dispatch = (String, Option<PathBuf>, Option<Preview>, Option<String>);

pub trait GitWorkerHandle: Send {
    fn exited(&mut self) -> Result<Option<String>>;
}
pub trait ProcessAdapter: Send + Sync {
    fn launch_task(
        &self,
        _context: &EnvironmentContext,
        _action: &str,
        _id: i64,
    ) -> Result<Box<dyn GitWorkerHandle>> {
        anyhow::bail!("finite worker unavailable")
    }
    fn launch_git_files(
        &self,
        _context: &EnvironmentContext,
        _repo: &str,
        _input: &str,
        _operation: i64,
    ) -> Result<Box<dyn GitWorkerHandle>> {
        anyhow::bail!("Git file worker unavailable")
    }
    fn launch_git(
        &self,
        _context: &EnvironmentContext,
        _group: &str,
        _phase: &str,
        _revision: i64,
    ) -> Result<Box<dyn GitWorkerHandle>> {
        anyhow::bail!("Git worker unavailable")
    }
    fn launch(&self, context: &EnvironmentContext) -> Result<()>;
    fn launch_operation(
        &self,
        context: &EnvironmentContext,
        _operation: Option<i64>,
    ) -> Result<()> {
        self.launch(context)
    }
}
pub trait BrowserAdapter: Send + Sync {
    fn open(&self, url: &str) -> Result<()>;
}
#[derive(Debug, Clone)]
pub enum Progress {
    Started { operation: i64 },
    Message { operation: i64, text: String },
    Finished { operation: i64, outcome: Outcome },
}
#[derive(Debug)]
pub struct Response {
    /// Destination identity after an applied workspace/root change.
    pub environment: Option<String>,
    pub preview: Option<Preview>,
    pub request_id: String,
    pub operation: Option<i64>,
    pub text: String,
    pub log: Option<PathBuf>,
}
#[derive(Debug)]
pub struct ApplicationError {
    pub request_id: String,
    pub operation: Option<i64>,
    pub outcome: Outcome,
    pub message: String,
}
impl std::fmt::Display for ApplicationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for ApplicationError {}
#[derive(Clone)]
pub struct Application {
    context: Arc<EnvironmentContext>,
    process: Arc<dyn ProcessAdapter>,
    browser: Arc<dyn BrowserAdapter>,
    git_host: Arc<dyn GitHost>,
}
impl Application {
    pub fn new(
        context: EnvironmentContext,
        process: Arc<dyn ProcessAdapter>,
        browser: Arc<dyn BrowserAdapter>,
        git_host: Arc<dyn GitHost>,
    ) -> Self {
        Self {
            context: Arc::new(context),
            process,
            browser,
            git_host,
        }
    }
    pub fn with_git_host(mut self, host: Arc<dyn GitHost>) -> Self {
        self.git_host = host;
        self
    }
    pub fn reconnect(&self) -> Result<Self> {
        let e = self.context.engine();
        let mut context = EnvironmentContext::saved(&e.home, &e.key)?;
        context.desired_variant = self.context.desired_variant.clone();
        Ok(Self::new(
            context,
            self.process.clone(),
            self.browser.clone(),
            self.git_host.clone(),
        ))
    }
    pub fn reconnect_environment(&self, key: &str) -> Result<Self> {
        let context = EnvironmentContext::saved(&self.context.engine().home, key)?;
        Ok(Self::new(
            context,
            self.process.clone(),
            self.browser.clone(),
            self.git_host.clone(),
        ))
    }
    pub fn context(&self) -> &EnvironmentContext {
        &self.context
    }
    /// Raw terminal replay for emulator consumers; never write directly to stdout.
    pub fn terminal_log_page(path: &Path, cursor: Option<u64>) -> Result<lcd_engine::logs::Page> {
        lcd_engine::logs::read_terminal(path, cursor)
    }
    pub fn log_page(path: &Path, cursor: Option<u64>) -> Result<lcd_engine::logs::Page> {
        lcd_engine::logs::read(path, cursor)
    }
    pub fn observations(&self) -> Result<Vec<lcd_engine::observations::Observation>> {
        self.context.engine().evidence()
    }
    pub fn snapshot(&self) -> lcd_store::Result<lcd_store::Snapshot> {
        Store::open(&self.context.engine().home.join("data/db.sqlite"))?
            .snapshot(&self.context.engine().key)
    }
    pub fn replay(&self, cursor: i64, limit: usize) -> lcd_store::Result<lcd_store::Replay> {
        Store::open(&self.context.engine().home.join("data/db.sqlite"))?.replay(
            &self.context.engine().key,
            cursor,
            limit,
        )
    }
    pub fn validate(path: &Path, variant: Option<&str>) -> Result<String> {
        let profile = Profile::read(path)?;
        lcd_plan::validate_all(&profile)?;
        if let Some(variant) = variant {
            lcd_plan::plan(&profile, variant)?;
        }
        Ok(format!(
            "Valid: {} ({} profile variants checked; static validation only)\n",
            path.display(),
            profile.variants.len()
        ))
    }
    pub fn execute(
        &self,
        command: Command,
        progress: impl FnMut(Progress),
    ) -> std::result::Result<Response, ApplicationError> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let request_id = format!(
            "{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        self.execute_request(&request_id, command, progress)
    }
    pub fn execute_request(
        &self,
        request_id: &str,
        command: Command,
        mut progress: impl FnMut(Progress),
    ) -> std::result::Result<Response, ApplicationError> {
        let request_id = request_id.to_owned();
        let engine = self.context.engine();
        let durable = matches!(
            command,
            Command::Git { .. }
                | Command::Cancel { .. }
                | Command::Apply { .. }
                | Command::Up
                | Command::Down
                | Command::Doctor
                | Command::Probe
                | Command::Pull
                | Command::Test
                | Command::Open { .. }
        );
        let mut store = None;
        let mut operation = None;
        let mut storage_error = None;
        if durable {
            let started = (|| -> Result<_> {
                let mut db = Store::open(&engine.home.join("data/db.sqlite"))?;
                let desired = match command {
                    Command::Up => Some(lcd_store::DesiredState::Running {
                        generation: self.context.generation().id.clone(),
                    }),
                    Command::Down => Some(lcd_store::DesiredState::Stopped {
                        generation: self.context.generation().id.clone(),
                    }),
                    _ => None,
                };
                let (id, previous) = db.begin_transition(
                    self.context.generation(),
                    command.name(),
                    Some(&request_id),
                    &command.request_fingerprint(),
                    desired,
                )?;
                Ok((db, id, previous))
            })();
            match started {
                Ok((_, id, Some(outcome))) => {
                    return if outcome == Outcome::Completed {
                        Ok(Response {
                            request_id,
                            operation: Some(id),
                            text: format!(
                                "Operation #{id}: {outcome:?} (existing outcome; effects not repeated)\n"
                            ),
                            log: None,
                            preview: None,
                            environment: None,
                        })
                    } else {
                        Err(ApplicationError {
                            request_id,
                            operation: Some(id),
                            outcome,
                            message: format!(
                                "Operation #{id}: {outcome:?}; observe status or cancel with down; effects not repeated"
                            ),
                        })
                    };
                }
                Ok((db, id, None)) => {
                    store = Some(db);
                    operation = Some(id);
                    progress(Progress::Started { operation: id });
                }
                Err(e)
                    if matches!(command, Command::Down)
                        && !e
                            .downcast_ref::<lcd_store::StoreError>()
                            .is_some_and(|e| e.kind == lcd_store::Failure::RequestConflict) =>
                {
                    storage_error = Some(e)
                }
                Err(e) => {
                    return Err(ApplicationError {
                        request_id: request_id.clone(),
                        operation: None,
                        outcome: Outcome::Failed,
                        message: format!("{e:#}"),
                    });
                }
            }
        }
        let result = self.dispatch(&command, operation, |text| {
            if let Some(operation) = operation {
                progress(Progress::Message { operation, text });
            }
        });
        let asynchronous = matches!(&command, Command::Git { action, .. } if ["commit", "push", "pr", "links"].contains(&action.as_str()));
        let file_action =
            matches!(&command, Command::Git { action, .. } if action == "file-action");
        let mut outcome = if asynchronous || file_action {
            Outcome::Uncertain
        } else if result.is_ok() {
            Outcome::Completed
        } else if matches!(
            command,
            Command::Up
                | Command::Down
                | Command::Pull
                | Command::Test
                | Command::Doctor
                | Command::Probe
        ) {
            Outcome::Uncertain
        } else {
            Outcome::Failed
        };
        if let (Some(db), Some(id)) = (&mut store, operation) {
            if (file_action
                || matches!(
                    command,
                    Command::Up | Command::Pull | Command::Test | Command::Doctor | Command::Probe
                ))
                && let Ok(snapshot) = db.snapshot(&engine.key)
                && let Some(saved) = snapshot.operations.iter().find(|o| o.id == id)
                && saved.outcome != Outcome::Uncertain
            {
                outcome = saved.outcome;
            }
            if !asynchronous && let Err(error) = db.finish(&engine.key, id, outcome) {
                return Err(ApplicationError {
                    request_id: request_id.clone(),
                    operation,
                    outcome: Outcome::Uncertain,
                    message: format!(
                        "effect result could not be committed; operation {id} uncertain: {error}"
                    ),
                });
            }
            progress(Progress::Finished {
                operation: id,
                outcome,
            });
        }
        if let Some(error) = storage_error {
            return Err(ApplicationError {
                request_id: request_id.clone(),
                operation,
                outcome: Outcome::Uncertain,
                message: format!(
                    "cleanup attempted through live supervisor; result: {result:?}; store unavailable: {error:#}"
                ),
            });
        }
        result
            .map(|(text, log, preview, environment)| Response {
                environment,
                preview,
                request_id: request_id.clone(),
                operation,
                text,
                log,
            })
            .map_err(|error| ApplicationError {
                request_id: request_id.clone(),
                operation,
                outcome,
                message: format!("{error:#}"),
            })
    }
    fn dispatch(
        &self,
        command: &Command,
        operation: Option<i64>,
        progress: impl FnMut(String),
    ) -> Result<Dispatch> {
        let e = self.context.engine();
        let text = match command {
            Command::Git {
                action,
                group,
                input,
            } => self.git_command_operation(action, group, input, operation)?,
            Command::Preview | Command::Apply { .. } => {
                let desired = self.context.proposed()?;
                desired.engine().check_paths()?;
                let id = desired.generation().id.clone();
                let preview = self.preview_for(&desired);
                let token = preview.token.clone();
                if let Command::Apply { generation } = command {
                    ensure!(
                        *generation == token,
                        "desired profile changed since review; run lcd preview again"
                    );
                    self.execute(Command::Down, ignore_progress as fn(Progress))?;
                    let next = Self::new(
                        desired,
                        self.process.clone(),
                        self.browser.clone(),
                        self.git_host.clone(),
                    );
                    let response=next.execute(Command::Up, ignore_progress as fn(Progress)).with_context(|| format!("generation {id} failed after stopping {}; previous private snapshot retained; inspect logs and preview before retry", e.generation()))?;
                    return Ok((
                        response.text,
                        None,
                        None,
                        Some(next.context.engine().key.clone()),
                    ));
                } else {
                    return Ok((preview.text.clone(), None, Some(preview), None));
                }
            }

            Command::Validate => Self::validate(
                Path::new(&self.context.generation().profile),
                Some(&e.variant),
            )?,
            Command::Up => {
                self.process.launch_operation(&self.context, operation)?;
                e.request("status")?
            }
            Command::Down => e.down()?,
            Command::Cancel { operation } => self.cancel_operation(*operation)?,
            Command::Status => {
                let mut text = self.view()?.text();
                match self.snapshot() {
                    Ok(snapshot) => {
                        if let Some(op) = snapshot.operations.first() {
                            text += &format!(
                                "Last operation #{} {}: {:?} (history, not live evidence)\n",
                                op.id, op.command, op.outcome
                            );
                        }
                    }
                    Err(error) => text += &format!("History unavailable: {error}\n"),
                }
                text
            }
            Command::Doctor | Command::Probe | Command::Pull | Command::Test => self.execute_task(
                command.name(),
                operation.context("durable operation missing")?,
                progress,
            )?,
            Command::Plan => {
                let mut text = String::new();
                for (repo, users) in lcd_plan::presence_requirements(&e.profile, &e.variant)? {
                    text += &format!(
                        "{repo}: present required by {}  {}\n",
                        users.join(", "),
                        e.root.join(&e.profile.repos[&repo].path).display()
                    );
                }
                for s in lcd_plan::plan(&e.profile, &e.variant)? {
                    text += &format!(
                        "{}:{}  {}  ({} build steps -> run)\n",
                        s.repo,
                        s.variant,
                        e.root.join(&e.profile.repos[&s.repo].path).display(),
                        e.profile.repos[&s.repo].variants[&s.variant].build.len()
                    );
                }
                for phase in lcd_plan::phases(&e.profile, &e.variant)? {
                    text += &format!("  phase: {phase:?}\n");
                }
                text
            }
            Command::Urls => {
                let mut text = String::new();
                for s in lcd_plan::plan(&e.profile, &e.variant)? {
                    for (name, url) in lcd_profile::urls(&e.profile.repos[&s.repo], &s.variant) {
                        text += &format!("{}  {name}  {url}\n", s.repo);
                    }
                }
                text
            }
            Command::Open { repo, name } => {
                let steps = lcd_plan::plan(&e.profile, &e.variant)?;
                let step = steps
                    .iter()
                    .find(|s| &s.repo == repo)
                    .context("repo is not selected in this profile variant")?;
                let urls = lcd_profile::urls(&e.profile.repos[repo], &step.variant);
                let url = urls.get(name).context("unknown URL name; run lcd urls")?;
                self.browser
                    .open(url)
                    .with_context(|| format!("browser launch failed; open {url} manually"))?;
                format!("Opened {url}\n")
            }
            Command::Logs { repo } => {
                let path = if let Some(repo) = repo {
                    ensure!(e.profile.repos.contains_key(repo), "unknown repo {repo}");
                    e.repo_log(repo)
                } else {
                    e.log()
                };
                return Ok((String::new(), Some(path), None, None));
            }
        };
        Ok((text, None, None, None))
    }
}

fn ignore_progress(_: Progress) {}
