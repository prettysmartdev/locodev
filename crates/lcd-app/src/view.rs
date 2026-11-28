//! Shared read models and reviewed inputs for terminal adapters.
use crate::*;
use lcd_engine::observations::{Observation, now};
pub use lcd_engine::view::{LiveView, RepoProgress, RepoState};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Preview {
    pub token: String,
    pub variant: String,
    pub text: String,
}
#[derive(Debug, Clone)]
pub struct RepoView {
    pub artifact: Option<String>,
    pub name: String,
    pub variant: Option<String>,
    pub path: PathBuf,
    pub present: bool,
    pub progress: RepoProgress,
    pub builds: usize,
    pub urls: BTreeMap<String, String>,
    pub evidence: Vec<Observation>,
}
#[derive(Debug, Clone)]
pub struct View {
    pub environment: String,
    pub generation: String,
    pub variant: String,
    pub proposed_variant: Option<String>,
    pub variants: Vec<String>,
    pub live: Option<LiveView>,
    pub drift: bool,
    pub notice: String,
    pub repos: Vec<RepoView>,
}
impl View {
    pub fn summary(&self) -> String {
        format!(
            "Environment {} generation {} variant {}\n{}{}{}\n{}",
            self.environment,
            self.generation,
            self.variant,
            self.live
                .as_ref()
                .map_or("unknown: supervisor unavailable".into(), |v| format!(
                    "{} · operation #{}",
                    v.phase, v.operation
                )),
            if self.drift {
                " · desired profile differs/unavailable"
            } else {
                ""
            },
            self.proposed_variant
                .as_ref()
                .filter(|v| *v != &self.variant)
                .map_or(String::new(), |v| format!(
                    " · proposed variant {v} (preview before apply)"
                )),
            self.notice
        )
    }
    pub fn text(&self) -> String {
        let mut text = self.summary();
        for repo in &self.repos {
            text += &format!("\n{}\n{}", repo.title(), repo.details());
        }
        text.push('\n');
        text
    }
}
impl RepoView {
    pub fn title(&self) -> String {
        match &self.variant {
            Some(variant) => format!(
                "{}:{}  {}",
                self.name,
                variant,
                if self.progress.state == RepoState::Running {
                    "running; readiness evidence below".into()
                } else {
                    format!("{:?}", self.progress.state)
                }
            ),
            None if self.artifact.is_some() => format!(
                "{}: artifact {} ({:?})",
                self.name,
                self.artifact.as_deref().unwrap_or(""),
                self.progress.state
            ),
            None => format!(
                "{}: present-only ({})",
                self.name,
                if self.present { "present" } else { "missing" }
            ),
        }
    }
    pub fn details(&self) -> String {
        let mut text = format!(
            "{}\nBuild step {}/{}\n",
            self.path.display(),
            self.progress.build_step,
            self.builds
        );
        for (name, url) in &self.urls {
            text += &format!("{name}: {url}\n");
        }
        for evidence in &self.evidence {
            text += &crate::evidence::display(evidence, now());
        }
        text
    }
}
impl Application {
    pub fn select_variant(&self, variant: &str) -> Result<Self> {
        let e = self.context.engine();
        let profile = Profile::read(&e.profile_path)?;
        lcd_plan::validate_all(&profile)?;
        lcd_plan::plan(&profile, variant)?;
        let mut context = EnvironmentContext::from_snapshot(
            &e.profile_path,
            e.root.clone(),
            e.home.clone(),
            e.variant.clone(),
            self.context.source().into(),
        )?;
        context.desired_variant = Some(variant.into());
        Ok(Self::new(
            context,
            self.process.clone(),
            self.browser.clone(),
            self.git_host.clone(),
        ))
    }
    pub fn preview(&self) -> Result<Preview> {
        let desired = self.context.proposed()?;
        desired.engine().check_paths()?;
        Ok(self.preview_for(&desired))
    }
    pub(crate) fn preview_for(&self, desired: &EnvironmentContext) -> Preview {
        let token = format!(
            "{}:{}",
            self.context.generation().id,
            desired.generation().id
        );
        let text = format!(
            "Stop generation {} in reverse dependency order; release leases; start generation {} variant {} in dependency order. External effects are not rolled back. Apply with: lcd apply {token}\n",
            self.context.generation().id,
            desired.generation().id,
            desired.engine().variant
        );
        Preview {
            token,
            variant: desired.engine().variant.clone(),
            text,
        }
    }
    pub fn view(&self) -> Result<View> {
        let e = self.context.engine();
        let (live, mut notice) = match e.view() {
            Ok(view) => {
                let notice = view.diagnostic.clone();
                (Some(view), notice)
            }
            Err(error) => (
                None,
                format!(
                    "{error:#}. Use lcd --environment {} down for ownership-fence recovery instructions. Never remove fences without verified manual cleanup.",
                    e.key
                ),
            ),
        };
        let evidence = match self.observations() {
            Ok(evidence) => evidence,
            Err(error) => {
                notice += &format!("\nEvidence unavailable: {error}");
                vec![]
            }
        };
        let mut repos = BTreeMap::new();
        for (name, _) in lcd_plan::presence_requirements(&e.profile, &e.variant)? {
            repos.insert(name, None);
        }
        for step in lcd_plan::plan(&e.profile, &e.variant)? {
            repos.insert(step.repo, Some(step.variant));
        }
        let repos = repos
            .into_iter()
            .map(|(name, variant)| {
                let config = &e.profile.repos[&name];
                let path = e.root.join(&config.path);
                let progress = live
                    .as_ref()
                    .and_then(|v| v.repos.get(&name))
                    .cloned()
                    .unwrap_or(RepoProgress {
                        state: RepoState::Unknown,
                        build_step: 0,
                    });
                let builds = variant
                    .as_ref()
                    .map_or(0, |v| config.variants[v].build.len());
                let urls = variant
                    .as_ref()
                    .map_or_else(BTreeMap::new, |v| lcd_profile::urls(config, v));
                let evidence = evidence
                    .iter()
                    .filter(|o| o.subject == name)
                    .cloned()
                    .map(|mut o| {
                        if o.generation != e.generation() {
                            o.outcome = lcd_engine::observations::Outcome::Stale;
                        }
                        o
                    })
                    .collect();
                let artifact = lcd_plan::plan(&e.profile, &e.variant)
                    .unwrap_or_default()
                    .iter()
                    .find_map(|s| {
                        e.profile.repos[&s.repo].variants[&s.variant]
                            .requires_build
                            .get(&name)
                            .cloned()
                    });
                RepoView {
                    artifact,
                    name,
                    variant,
                    present: path.is_dir(),
                    path,
                    progress,
                    builds,
                    urls,
                    evidence,
                }
            })
            .collect();
        let variants = Profile::read(&e.profile_path)
            .map(|p| p.variants.into_keys().collect())
            .unwrap_or_default();
        Ok(View {
            environment: e.key.clone(),
            generation: e.generation(),
            variant: e.variant.clone(),
            proposed_variant: self.context.desired_variant.clone(),
            variants,
            live,
            drift: e.drift(),
            notice,
            repos,
        })
    }
}
