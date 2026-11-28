//! Strict profile schema and repository discovery. Relative paths share one anchor.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogPolicy {
    pub segment_bytes: u64,
    pub files: usize,
}
impl Default for LogPolicy {
    fn default() -> Self {
        Self {
            segment_bytes: 262144,
            files: 4,
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub schema: u32,
    #[serde(default)]
    pub logs: LogPolicy,
    pub name: String,
    /// Absolute workspace root, or inferred by matching any repository path suffix.
    pub root: Option<PathBuf>,
    pub repos: BTreeMap<String, Repo>,
    pub default_variant: String,
    pub variants: BTreeMap<String, BTreeMap<String, String>>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    /// Named finite artifact builds; selecting one never starts a service.
    #[serde(default)]
    pub artifacts: BTreeMap<String, Vec<Command>>,
    #[serde(default)]
    pub urls: BTreeMap<String, String>,
    pub path: PathBuf,
    #[serde(default)]
    pub prerequisites: Vec<Command>,
    pub probe: Option<Command>,
    #[serde(default)]
    pub probe_format: ProbeFormat,
    pub pull: Option<Command>,
    pub test: Option<Command>,
    /// Explicit promise that tests do not mutate watched/runtime files.
    #[serde(default)]
    pub test_safe_while_running: bool,
    #[serde(default)]
    pub variants: BTreeMap<String, Variant>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    #[serde(default)]
    pub requires_build: BTreeMap<String, String>,
    #[serde(default)]
    pub urls: BTreeMap<String, String>,
    /// Finite commands executed in order before every lcd-owned launch.
    #[serde(default)]
    pub build: Vec<Command>,
    /// Directory requirements only; these do not select or execute variants.
    #[serde(default)]
    pub requires_present: Vec<String>,
    pub command: Command,
    pub ready: Option<Command>,
    #[serde(default)]
    pub ready_format: ProbeFormat,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub reload: Reload,
    #[serde(default)]
    pub watch: Vec<PathBuf>,
    /// Explicit consumer inputs, keyed by a required repository.
    #[serde(default)]
    pub watch_inputs: BTreeMap<String, Vec<PathBuf>>,
    /// Relative subtree prefixes, applied within each watched repository.
    #[serde(default)]
    pub watch_exclude: Vec<PathBuf>,
}
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProbeFormat {
    #[default]
    ExitStatus,
    Structured,
}
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reload {
    #[default]
    None,
    Native,
    Restart,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub argv: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}
fn default_timeout() -> u64 {
    30
}
impl Command {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.argv.is_empty() && !self.argv[0].is_empty(),
            "command argv must contain an executable"
        );
        ensure!(self.timeout_secs > 0, "timeout_secs must be positive");
        Ok(())
    }
}
impl Profile {
    pub fn read(path: &Path) -> Result<Self> {
        let source = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read profile {}", path.display()))?;
        Self::parse(&source).with_context(|| format!("invalid profile {}", path.display()))
    }
    pub fn parse(source: &str) -> Result<Self> {
        let p: Self = toml::from_str(source)?;
        p.validate()?;
        Ok(p)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1024..=262144).contains(&self.logs.segment_bytes)
                && (1..=4).contains(&self.logs.files),
            "logs require segment_bytes 1024..262144 and files 1..4"
        );
        ensure!(
            self.schema == 1,
            "unsupported schema {}; expected 1",
            self.schema
        );
        ensure!(!self.name.trim().is_empty(), "profile name cannot be empty");
        ensure!(
            !self.repos.is_empty(),
            "profile must define at least one repo"
        );
        if let Some(root) = &self.root {
            ensure!(root.is_absolute(), "root must be absolute");
        }
        ensure!(
            self.variants.contains_key(&self.default_variant),
            "unknown default profile variant {}",
            self.default_variant
        );
        for (variant, selection) in &self.variants {
            ensure!(
                !selection.is_empty(),
                "profile variant {variant} must select at least one repo"
            );
            for (repo, mode) in selection {
                ensure!(
                    self.repos
                        .get(repo)
                        .is_some_and(|r| r.variants.contains_key(mode)),
                    "profile variant {variant}: unknown selection {repo}:{mode}"
                );
            }
        }
        let mut paths = std::collections::BTreeSet::new();
        for (name, repo) in &self.repos {
            ensure!(!name.is_empty(), "repo name cannot be empty");
            ensure!(
                !repo.test_safe_while_running || repo.test.is_some(),
                "{name}: test_safe_while_running requires a test command"
            );
            ensure!(
                !repo.path.as_os_str().is_empty()
                    && repo
                        .path
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_))),
                "{name}: path must be a relative path without '.' or '..'"
            );
            ensure!(
                paths.insert(&repo.path),
                "duplicate repository path {}",
                repo.path.display()
            );

            for (artifact, steps) in &repo.artifacts {
                ensure!(
                    !artifact.is_empty() && !steps.is_empty(),
                    "{name}: artifact builds need a name and at least one step"
                );
                for command in steps {
                    command
                        .validate()
                        .with_context(|| format!("{name}:{artifact}: invalid artifact build"))?;
                }
            }
            for command in repo
                .prerequisites
                .iter()
                .chain(repo.probe.iter())
                .chain(repo.pull.iter())
                .chain(repo.test.iter())
            {
                command.validate()?;
            }
            ensure!(
                repo.probe_format == ProbeFormat::ExitStatus || repo.probe.is_some(),
                "{name}: structured probe_format requires a probe command"
            );
            validate_urls(&repo.urls)?;
            for (variant_name, variant) in &repo.variants {
                validate_urls(&variant.urls)?;
                variant.command.validate()?;
                ensure!(
                    variant.ready_format == ProbeFormat::ExitStatus || variant.ready.is_some(),
                    "{name}:{variant_name}: structured ready_format requires a readiness command"
                );
                for build in &variant.build {
                    build
                        .validate()
                        .with_context(|| format!("{name}:{variant_name}: invalid build command"))?;
                }
                for (provider, artifact) in &variant.requires_build {
                    ensure!(
                        self.repos
                            .get(provider)
                            .is_some_and(|r| r.artifacts.contains_key(artifact)),
                        "{name}:{variant_name}: unknown artifact requirement {provider}:{artifact}"
                    );
                }
                for dep in &variant.requires_present {
                    ensure!(
                        self.repos.contains_key(dep),
                        "{name}:{variant_name}: unknown presence dependency {dep}"
                    );
                }
                if variant.reload == Reload::Restart {
                    ensure!(
                        !variant.watch.is_empty() || !variant.watch_inputs.is_empty(),
                        "{name}:{variant_name}: restart reload requires explicit watch paths"
                    );
                }
                for (provider, paths) in &variant.watch_inputs {
                    ensure!(
                        variant.requires_present.contains(provider)
                            || variant.requires_build.contains_key(provider)
                            || variant.dependencies.contains_key(provider),
                        "{name}:{variant_name}: watch_inputs.{provider} requires an explicit presence or runtime dependency"
                    );
                    ensure!(
                        !paths.is_empty(),
                        "{name}:{variant_name}: watch_inputs.{provider} needs paths"
                    );
                }
                for path in variant
                    .watch
                    .iter()
                    .chain(&variant.watch_exclude)
                    .chain(variant.watch_inputs.values().flatten())
                {
                    ensure!(
                        !path.as_os_str().is_empty()
                            && path
                                .components()
                                .all(|c| matches!(c, std::path::Component::Normal(_))),
                        "watch paths must be relative without '.' or '..'"
                    );
                }
                if let Some(ready) = &variant.ready {
                    ready.validate()?;
                }
                for (dep, mode) in &variant.dependencies {
                    let target = self.repos.get(dep).with_context(|| {
                        format!("{name}:{variant_name}: unknown dependency {dep}")
                    })?;
                    ensure!(
                        target.variants.contains_key(mode),
                        "{name}:{variant_name}: unknown dependency variant {dep}:{mode}"
                    );
                }
            }
        }
        Ok(())
    }
    pub fn locate(&self, cwd: &Path) -> Result<PathBuf> {
        if let Some(root) = &self.root {
            return root
                .canonicalize()
                .context("configured root does not exist");
        }
        let cwd = cwd.canonicalize()?;
        let mut roots = std::collections::BTreeSet::new();
        for ancestor in cwd.ancestors() {
            for repo in self.repos.values() {
                if ancestor.ends_with(&repo.path) {
                    let mut root = ancestor.to_path_buf();
                    for _ in repo.path.components() {
                        root.pop();
                    }
                    roots.insert(root);
                }
            }
        }
        match roots.len() {
            1 => Ok(roots.into_iter().next().unwrap()),
            0 => bail!(
                "current directory does not match this profile; run inside a configured repo or set root"
            ),
            _ => bail!("ambiguous workspace roots; set an absolute root in the profile"),
        }
    }
}
fn validate_urls(urls: &BTreeMap<String, String>) -> Result<()> {
    for (name, value) in urls {
        let url = url::Url::parse(value).with_context(|| format!("invalid URL {name}: {value}"))?;
        ensure!(
            !name.trim().is_empty()
                && matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some(),
            "URL {name} must be a named absolute http(s) URL"
        );
    }
    Ok(())
}
pub fn urls(repo: &Repo, variant: &str) -> BTreeMap<String, String> {
    let mut urls = repo.urls.clone();
    urls.extend(repo.variants[variant].urls.clone());
    urls
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn example_validates() {
        Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap();
    }
    #[test]
    fn rejects_unknown_fields() {
        assert!(Profile::parse("schema=1\nname='x'\ntypo=true").is_err());
    }
    #[test]
    fn rejects_parent_paths() {
        let source = include_str!("../../../examples/fullstack.toml")
            .replace("path = \"api\"", "path = \"../api\"");
        assert!(
            Profile::parse(&source)
                .unwrap_err()
                .to_string()
                .contains("relative path")
        );
    }
    #[test]
    fn urls_override_by_variant_and_reject_non_http() {
        let mut p = Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap();
        let repo = p.repos.get_mut("web").unwrap();
        repo.variants
            .get_mut("dev")
            .unwrap()
            .urls
            .insert("app".into(), "https://localhost:4443".into());
        assert_eq!(urls(repo, "dev")["app"], "https://localhost:4443");
        repo.urls
            .insert("unsafe".into(), "file:///etc/passwd".into());
        assert!(p.validate().unwrap_err().to_string().contains("http(s)"));
    }
    #[test]
    fn presence_reference_and_build_commands_are_validated() {
        let mut p = Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap();
        let variant = p
            .repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap();
        variant.requires_present.push("missing".into());
        assert!(
            p.validate()
                .unwrap_err()
                .to_string()
                .contains("unknown presence dependency")
        );
        let variant = p
            .repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap();
        variant.requires_present.clear();
        variant.build.push(Command {
            argv: vec![],
            env: BTreeMap::new(),
            timeout_secs: 1,
        });
        assert!(
            p.validate()
                .unwrap_err()
                .to_string()
                .contains("invalid build command")
        );
    }
    #[test]
    fn validates_observation_schema_and_retention_limits() {
        let source = include_str!("../../../examples/fullstack.toml");
        assert!(
            Profile::parse(&source.replace("segment_bytes = 262144", "segment_bytes = 0")).is_err()
        );
        assert!(Profile::parse(&source.replace("files = 4", "files = 5")).is_err());
        assert!(
            Profile::parse(&source.replace(
                r#"probe_format = "exit_status""#,
                r#"probe_format = "guess_text""#
            ))
            .is_err()
        );
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    #[test]
    fn cross_repo_inputs_require_declared_dependency_and_bounded_paths() {
        let mut p = Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap();
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap()
            .watch_inputs
            .insert("web".into(), vec!["src".into()]);
        assert!(
            p.validate()
                .unwrap_err()
                .to_string()
                .contains("explicit presence")
        );
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap()
            .requires_present
            .push("web".into());
        p.validate().unwrap();
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap()
            .watch_exclude
            .push("../outside".into());
        assert!(p.validate().unwrap_err().to_string().contains("relative"));
    }
}
