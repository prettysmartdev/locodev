//! Live presentation data. Historical observations never supply process ownership.
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoState {
    Desired,
    Prerequisites,
    Building,
    Starting,
    Readiness,
    Running,
    Stopping,
    Degraded,
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoProgress {
    pub state: RepoState,
    pub build_step: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveView {
    pub environment: String,
    pub generation: String,
    pub variant: String,
    pub operation: i64,
    pub phase: String,
    pub diagnostic: String,
    pub repos: BTreeMap<String, RepoProgress>,
}
impl Engine {
    pub(crate) fn set_repo_state(&self, repo: &str, state: RepoState, build_step: usize) {
        self.repo_progress
            .lock()
            .unwrap()
            .insert(repo.into(), RepoProgress { state, build_step });
    }
    pub(crate) fn live_view(&self, phase: String, diagnostic: String) -> LiveView {
        LiveView {
            environment: self.key.clone(),
            generation: self.generation(),
            variant: self.variant.clone(),
            operation: self.active_operation.load(Ordering::Relaxed),
            phase,
            diagnostic,
            repos: self.repo_progress.lock().unwrap().clone(),
        }
    }
    pub fn view(&self) -> Result<LiveView> {
        let view: LiveView = toml::from_str(&self.request("view")?)?;
        ensure!(
            view.environment == self.key && view.generation == self.generation(),
            "running generation changed; reconnect"
        );
        Ok(view)
    }
}
