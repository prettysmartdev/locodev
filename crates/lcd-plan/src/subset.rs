use crate::*;
use anyhow::ensure;
use std::collections::BTreeSet;
/// Use the runtime plan, never the editable document order. Retain transitive
/// prerequisites even when intermediate repositories are outside the group.
pub fn subset_order(
    profile: &lcd_profile::Profile,
    variant: &str,
    repos: &[&str],
) -> Result<Vec<(usize, Vec<usize>)>> {
    let plan = crate::plan(profile, variant)?;
    let mut ancestors: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut order = Vec::new();
    for step in plan {
        let mut dependencies = BTreeSet::new();
        for name in profile.repos[&step.repo].variants[&step.variant]
            .dependencies
            .keys()
        {
            dependencies.insert(name.clone());
            dependencies.extend(ancestors[name].iter().cloned());
        }
        if let Some(index) = repos.iter().position(|r| *r == step.repo) {
            let required = order
                .iter()
                .filter_map(|(prior, _): &(usize, Vec<usize>)| {
                    dependencies.contains(repos[*prior]).then_some(*prior)
                })
                .collect();
            order.push((index, required));
        }
        ancestors.insert(step.repo, dependencies);
    }
    ensure!(
        order.len() == repos.len(),
        "group contains duplicate or unselected repositories"
    );
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subset_preserves_transitive_runtime_order_and_ignores_presence_edges() {
        let mut profile = Profile::parse(
            r#"
schema=1
name="subset"
default_variant="dev"
[variants.dev]
a="dev"
b="dev"
middle="dev"
[repos.a]
path="nonexistent/a"
[repos.a.variants.dev]
command={argv=["must-never-run"]}
dependencies={middle="dev"}
[repos.middle]
path="nonexistent/middle"
[repos.middle.variants.dev]
command={argv=["must-never-run"]}
dependencies={b="dev"}
[repos.b]
path="nonexistent/b"
[repos.b.variants.dev]
command={argv=["must-never-run"]}
"#,
        )
        .unwrap();
        assert_eq!(
            subset_order(&profile, "dev", &["a", "b"]).unwrap(),
            vec![(1, vec![]), (0, vec![1])]
        );
        assert_eq!(
            subset_order(&profile, "dev", &["a"]).unwrap(),
            vec![(0, vec![])]
        );
        assert!(subset_order(&profile, "dev", &["a", "a"]).is_err());
        assert!(subset_order(&profile, "dev", &["unknown"]).is_err());
        let mode = profile
            .repos
            .get_mut("a")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap();
        mode.dependencies.clear();
        mode.requires_present.push("b".into());
        assert_eq!(
            subset_order(&profile, "dev", &["a", "b"]).unwrap(),
            vec![(0, vec![]), (1, vec![])]
        );
    }
}
