use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default)]
    pub generation: String,
    pub revision: i64,
    pub branch: String,
    pub started: bool,
    pub phase: String,
    pub worker_error: String,
    pub repos: Vec<Repo>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub repo: String,
    pub path: std::path::PathBuf,
    pub source_branch: String,
    pub branch: String,
    pub remote: String,
    pub base: String,
    pub files: Vec<String>,
    pub message: String,
    pub title: String,
    pub body: String,
    pub review: String,
    pub head: String,
    pub tree: String,
    pub origin: String,
    pub commit: String,
    pub pushed: bool,
    pub pr: String,
    pub linked: bool,
    pub error: String,
}
