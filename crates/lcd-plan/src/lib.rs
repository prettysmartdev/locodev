//! Pure, deterministic variant resolution and topological ordering.
use anyhow::{Context, Result, bail};
use lcd_profile::Profile;
use std::collections::BTreeMap;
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
        for name in &profile.repos[&step.repo].variants[&step.variant].requires_present {
            let users = required.entry(name.clone()).or_default();
            if !users.contains(&step.repo) {
                users.push(step.repo.clone());
            }
        }
    }
    Ok(required)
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
