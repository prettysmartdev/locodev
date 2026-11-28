//! Shared application policy; terminal adapters translate requests and render results.
mod adapters;
mod commands;
mod context;
pub use adapters::System;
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

pub trait ProcessAdapter: Send + Sync {
    fn launch(&self, context: &EnvironmentContext) -> Result<()>;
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
}
impl Application {
    pub fn new(
        context: EnvironmentContext,
        process: Arc<dyn ProcessAdapter>,
        browser: Arc<dyn BrowserAdapter>,
    ) -> Self {
        Self {
            context: Arc::new(context),
            process,
            browser,
        }
    }
    pub fn context(&self) -> &EnvironmentContext {
        &self.context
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
        mut progress: impl FnMut(Progress),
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
        let engine = self.context.engine();
        let durable = matches!(
            command,
            Command::Up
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
                let id = db.begin(self.context.generation(), command.name())?;
                Ok((db, id))
            })();
            match started {
                Ok((db, id)) => {
                    store = Some(db);
                    operation = Some(id);
                    progress(Progress::Started { operation: id });
                }
                Err(e) if matches!(command, Command::Down) => storage_error = Some(e),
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
        let result = self.dispatch(&command, |text| {
            if let Some(operation) = operation {
                progress(Progress::Message { operation, text });
            }
        });
        let outcome = if result.is_ok() {
            Outcome::Completed
        } else if matches!(command, Command::Up | Command::Down) {
            Outcome::Uncertain
        } else {
            Outcome::Failed
        };
        if let (Some(db), Some(id)) = (&mut store, operation) {
            if let Err(error) = db.finish(&engine.key, id, outcome) {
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
            .map(|(text, log)| Response {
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
        progress: impl FnMut(String),
    ) -> Result<(String, Option<PathBuf>)> {
        let e = self.context.engine();
        let text = match command {
            Command::Validate => Self::validate(
                Path::new(&self.context.generation().profile),
                Some(&e.variant),
            )?,
            Command::Up => {
                self.process.launch(&self.context)?;
                e.request("status")?
            }
            Command::Down => e.request("down")?,
            Command::Status => {
                let mut text = e.status();
                match self.observations() {
                    Ok(observations) => {
                        for mut observation in observations {
                            if observation.generation != e.generation() {
                                observation.outcome = lcd_engine::observations::Outcome::Stale;
                            }
                            text += &observation.display(lcd_engine::observations::now());
                        }
                    }
                    Err(error) => text += &format!("Evidence unavailable: {error}\n"),
                }
                match self.snapshot() {
                    Ok(snapshot) => {
                        if let Some(operation) = snapshot.operations.first() {
                            text += &format!(
                                "Last operation #{} {}: {:?} (history, not live evidence)\n",
                                operation.id, operation.command, operation.outcome
                            );
                        }
                    }
                    Err(error) => text += &format!("History unavailable: {error}\n"),
                }
                text
            }
            Command::Doctor | Command::Probe | Command::Pull | Command::Test => {
                e.action(command.name(), progress)?;
                format!("{} complete\n", command.name())
            }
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
                return Ok((String::new(), Some(path)));
            }
        };
        Ok((text, None))
    }
}
