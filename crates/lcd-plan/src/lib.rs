//! Pure, deterministic variant resolution and topological ordering.
use anyhow::{Context, Result, bail};
use lcd_profile::Profile;
mod subset;
use std::collections::BTreeMap;
pub use subset::subset_order;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub repo: String,
    pub variant: String,
}
pub fn plan(profile: &Profile, variant: &str) -> Result<Vec<Step>> {
    let current = profile.variants.get(variant).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown profile variant {variant}; available: {}",
            profile
                .variants
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let mut artifacts = BTreeMap::new();
    for (name, mode) in current {
        for (provider, artifact) in &profile.repos[name].variants[mode].requires_build {
            anyhow::ensure!(
                !current.contains_key(provider),
                "{name}:{mode}: artifact provider {provider} must be build-only in profile variant {variant}; use variant build steps for a selected service"
            );
            if let Some((previous, owner)) =
                artifacts.insert(provider, (artifact, format!("{name}:{mode}")))
            {
                anyhow::ensure!(
                    previous == artifact,
                    "artifact conflict: {owner} requires {provider}:{previous}, but {name}:{mode} requires {provider}:{artifact}"
                );
            }
        }
    }
    for (name, mode) in current {
        for (dep, required) in &profile.repos[name].variants[mode].dependencies {
            match current.get(dep) {
                Some(actual) if actual == required => {}
                Some(actual) => bail!(
                    "variant conflict: {name}:{mode} requires {dep}:{required}, but profile variant {variant} selects {dep}:{actual}"
                ),
                None => bail!(
                    "profile variant {variant} must select dependency {dep}:{required} required by {name}:{mode}"
                ),
            }
        }
    }
    let mut result = Vec::new();
    let mut visiting = Vec::new();
    fn visit(
        name: &str,
        p: &Profile,
        modes: &BTreeMap<String, String>,
        visiting: &mut Vec<String>,
        result: &mut Vec<Step>,
    ) -> Result<()> {
        if result.iter().any(|s| s.repo == name) {
            return Ok(());
        }
        if visiting.iter().any(|n| n == name) {
            visiting.push(name.into());
            bail!("dependency cycle: {}", visiting.join(" -> "));
        }
        visiting.push(name.into());
        for dep in p.repos[name].variants[&modes[name]].dependencies.keys() {
            visit(dep, p, modes, visiting, result)?;
        }
        visiting.pop();
        result.push(Step {
            repo: name.into(),
            variant: modes[name].clone(),
        });
        Ok(())
    }
    for name in current.keys() {
        visit(name, profile, current, &mut visiting, &mut result)?;
    }
    Ok(result)
}
/// Static validation only: no filesystem access, commands, probes, or runtime state.
pub fn validate_all(profile: &Profile) -> Result<()> {
    profile.validate()?;
    for name in profile.variants.keys() {
        plan(profile, name).with_context(|| format!("profile variant {name} is invalid"))?;
    }
    Ok(())
}
/// Presence requirements do not become service-ordering edges or select variants.
pub fn presence_requirements(
    profile: &Profile,
    variant: &str,
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut required: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for step in plan(profile, variant)? {
        let config = &profile.repos[&step.repo].variants[&step.variant];
        for name in config
            .requires_present
            .iter()
            .chain(config.requires_build.keys())
        {
            let users = required.entry(name.clone()).or_default();
            if !users.contains(&step.repo) {
                users.push(step.repo.clone());
            }
        }
    }
    Ok(required)
}
/// Repositories whose prerequisites gate startup, including shared build-only providers.
pub fn prerequisite_repositories(
    profile: &Profile,
    variant: &str,
) -> Result<std::collections::BTreeSet<String>> {
    let mut repos = std::collections::BTreeSet::new();
    for step in plan(profile, variant)? {
        repos.extend(
            profile.repos[&step.repo].variants[&step.variant]
                .requires_build
                .keys()
                .cloned(),
        );
        repos.insert(step.repo);
    }
    Ok(repos)
}

/// Runtime dependents are invalidated in stable dependency-first order.
pub fn affected(
    profile: &Profile,
    variant: &str,
    changed: &std::collections::BTreeSet<String>,
) -> Result<Vec<Step>> {
    let steps = plan(profile, variant)?;
    let mut invalid = changed.clone();
    // Rebuilding a shared artifact also invalidates every consumer of that artifact.
    // Iterate to a fixed point before touching processes, then retain stable plan order.
    loop {
        let before = invalid.len();
        let providers: std::collections::BTreeSet<_> = steps
            .iter()
            .filter(|s| invalid.contains(&s.repo))
            .flat_map(|s| {
                profile.repos[&s.repo].variants[&s.variant]
                    .requires_build
                    .keys()
                    .cloned()
            })
            .collect();
        for step in &steps {
            let config = &profile.repos[&step.repo].variants[&step.variant];
            if config.dependencies.keys().any(|d| invalid.contains(d))
                || config
                    .requires_build
                    .keys()
                    .any(|p| providers.contains(p) || invalid.contains(p))
            {
                invalid.insert(step.repo.clone());
            }
        }
        if invalid.len() == before {
            break;
        }
    }
    Ok(steps
        .into_iter()
        .filter(|s| invalid.contains(&s.repo))
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Present(String),
    Artifact {
        repo: String,
        artifact: String,
        index: usize,
    },
    Build {
        repo: String,
        index: usize,
    },
    Launch(String),
    Readiness(String),
}
/// The same phase plan is available to both presentation adapters.
pub fn phases(profile: &Profile, variant: &str) -> Result<Vec<Phase>> {
    let mut result: Vec<_> = presence_requirements(profile, variant)?
        .into_keys()
        .map(Phase::Present)
        .collect();
    let mut built = std::collections::BTreeSet::new();
    for step in plan(profile, variant)? {
        let config = &profile.repos[&step.repo].variants[&step.variant];
        for (provider, artifact) in &config.requires_build {
            if built.insert(provider.clone()) {
                for index in 0..profile.repos[provider].artifacts[artifact].len() {
                    result.push(Phase::Artifact {
                        repo: provider.clone(),
                        artifact: artifact.clone(),
                        index,
                    });
                }
            }
        }
        for index in 0..config.build.len() {
            result.push(Phase::Build {
                repo: step.repo.clone(),
                index: index + 1,
            });
        }
        result.push(Phase::Launch(step.repo.clone()));
        if config.ready.is_some() {
            result.push(Phase::Readiness(step.repo));
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> Profile {
        Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap()
    }
    #[test]
    fn dependencies_first() {
        let steps = plan(&profile(), "dev").unwrap();
        assert_eq!(
            steps.iter().map(|s| s.repo.as_str()).collect::<Vec<_>>(),
            ["api", "web"]
        );
        assert_eq!(steps[0].variant, "dev");
    }
    #[test]
    fn cycle_has_path() {
        let mut p = profile();
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap()
            .dependencies
            .insert("web".into(), "dev".into());
        assert!(
            plan(&p, "dev")
                .unwrap_err()
                .to_string()
                .contains("api -> web -> api")
        );
    }
    #[test]
    fn rejects_conflicting_requirements() {
        let mut p = profile();
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap()
            .dependencies
            .insert("api".into(), "mock".into());
        assert!(
            plan(&p, "dev")
                .unwrap_err()
                .to_string()
                .contains("conflict")
        );
    }
    #[test]
    fn profile_variant_selects_only_its_repositories() {
        let steps = plan(&profile(), "api_only").unwrap();
        assert_eq!(
            steps,
            vec![Step {
                repo: "api".into(),
                variant: "mock".into()
            }]
        );
    }
    #[test]
    fn missing_dependency_is_actionable() {
        let mut p = profile();
        p.variants.get_mut("dev").unwrap().remove("api");
        assert!(
            plan(&p, "dev")
                .unwrap_err()
                .to_string()
                .contains("must select dependency api:dev")
        );
    }
    #[test]
    fn presence_does_not_select_or_traverse_service_variants() {
        let mut p = profile();
        p.repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("mock")
            .unwrap()
            .requires_present
            .push("web".into());
        // web:dev requires api:dev, which must not be pulled in by mere presence.
        let steps = plan(&p, "api_only").unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].variant, "mock");
        assert_eq!(
            presence_requirements(&p, "api_only").unwrap()["web"],
            vec!["api"]
        );
    }
}

#[cfg(test)]
mod reload_tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn affected_closure_is_dependency_ordered_and_presence_is_not_an_edge() {
        let p = Profile::parse(include_str!("../../../examples/fullstack.toml")).unwrap();
        let names = |changed: &str| {
            affected(&p, "dev", &BTreeSet::from([changed.into()]))
                .unwrap()
                .into_iter()
                .map(|s| s.repo)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("api"), ["api", "web"]);
        assert_eq!(names("web"), ["web"]);
        assert!(names("unselected").is_empty());
        assert!(
            phases(&p, "dev")
                .unwrap()
                .contains(&Phase::Launch("api".into()))
        );
    }
}

#[cfg(test)]
mod artifact_tests {
    use super::*;
    #[test]
    fn artifact_requirement_is_distinct_and_conflicts_fail_statically() {
        let mut profile = Profile::parse(include_str!("../../../examples/artifact.toml")).unwrap();
        validate_all(&profile).unwrap();
        let phases = phases(&profile, "dev").unwrap();
        let artifact = phases
            .iter()
            .position(|p| matches!(p, Phase::Artifact { repo, .. } if repo == "schemas"))
            .unwrap();
        let consumer = phases
            .iter()
            .position(|p| matches!(p, Phase::Launch(repo) if repo == "api"))
            .unwrap();
        assert!(artifact < consumer);
        assert_eq!(plan(&profile, "dev").unwrap().len(), 1);
        assert!(profile.repos["schemas"].variants.is_empty());
        let source = include_str!("../../../examples/artifact.toml");
        let extra = r#"
[repos.other]
path="other"
[repos.other.variants.dev]
command={argv=["must-not-run"]}
requires_build={schemas="other"}
"#;
        profile = Profile::parse(
            &(source
                .replace("api = \"dev\"", "api = \"dev\"\nother = \"dev\"")
                .replace(
                    "artifacts = { client =",
                    "artifacts = { other = [{ argv = [\"must-not-run\"] }], client =",
                )
                + extra),
        )
        .unwrap();
        assert!(
            validate_all(&profile)
                .unwrap_err()
                .to_string()
                .contains("profile variant dev")
        );
        assert!(
            plan(&profile, "dev")
                .unwrap_err()
                .to_string()
                .contains("artifact conflict")
        );
    }
}

#[cfg(test)]
mod shared_artifact_tests {
    use super::*;
    #[test]
    fn reload_rebuilds_every_consumer_of_a_shared_artifact() {
        let source = include_str!("../../../examples/artifact.toml")
            .replace("api = \"dev\"", "api = \"dev\"\nother = \"dev\"");
        let source = source
            + r#"
[repos.other]
path="other"
[repos.other.variants.dev]
command={argv=["never-run"]}
requires_build={schemas="client"}
"#;
        let mut profile = Profile::parse(&source).unwrap();
        profile
            .variants
            .get_mut("dev")
            .unwrap()
            .insert("other".into(), "dev".into());
        let affected = affected(
            &profile,
            "dev",
            &std::collections::BTreeSet::from(["api".into()]),
        )
        .unwrap();
        assert_eq!(
            affected.iter().map(|s| s.repo.as_str()).collect::<Vec<_>>(),
            ["api", "other"]
        );
    }
}
