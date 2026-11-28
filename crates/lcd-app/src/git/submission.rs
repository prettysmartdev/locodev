use super::*;
use std::collections::BTreeMap;

/// Use the runtime plan, never the editable document order. Retain transitive
/// prerequisites even when intermediate repositories are outside the group.
pub(super) fn submission_order(
    profile: &lcd_profile::Profile,
    variant: &str,
    group: &Group,
) -> Result<Vec<(usize, Vec<usize>)>> {
    let plan = lcd_plan::plan(profile, variant)?;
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
        if let Some(index) = group.repos.iter().position(|r| r.repo == step.repo) {
            let required = order
                .iter()
                .filter_map(|(prior, _): &(usize, Vec<usize>)| {
                    dependencies
                        .contains(&group.repos[*prior].repo)
                        .then_some(*prior)
                })
                .collect();
            order.push((index, required));
        }
        ancestors.insert(step.repo, dependencies);
    }
    ensure!(
        order.len() == group.repos.len(),
        "group contains duplicate or unselected repositories"
    );
    Ok(order)
}

impl Application {
    pub(super) fn submit_pr(&self, id: &str, repo: &mut Repo, dependencies: &str) -> Result<()> {
        let path = self.git_path(&repo.repo)?;
        if repo.pr.is_empty() {
            let existing = self.git_host.execute(
                &path,
                &[
                    "pr",
                    "list",
                    "--repo",
                    &host_repo(&repo.origin)?,
                    "--head",
                    &repo.branch,
                    "--base",
                    &repo.base,
                    "--state",
                    "all",
                    "--json",
                    "url",
                    "--jq",
                    ".[].url",
                ],
            )?;
            let urls: Vec<_> = existing.lines().filter(|s| !s.is_empty()).collect();
            ensure!(
                urls.len() <= 1,
                "multiple PRs match this head/base; reconcile manually"
            );
            if let Some(url) = urls.first() {
                ensure!(valid_url(url), "unexpected PR URL; reobserve before retry");
                repo.pr = (*url).into();
            } else {
                // The dependency PR URL is present at creation, without requiring
                // a later sibling-links operation to make the relationship visible.
                let authored = if dependencies.is_empty() {
                    repo.body.clone()
                } else {
                    links(&repo.body, id, dependencies)?
                };
                let body = body_file(&authored)?;
                let url = self.git_host.execute(
                    &path,
                    &[
                        "pr",
                        "create",
                        "--repo",
                        &host_repo(&repo.origin)?,
                        "--head",
                        &repo.branch,
                        "--base",
                        &repo.base,
                        "--draft",
                        "--title",
                        &repo.title,
                        "--body-file",
                        body.path().to_str().context("temporary path")?,
                    ],
                )?;
                ensure!(valid_url(&url), "unexpected PR URL; reobserve before retry");
                repo.pr = url;
                return Ok(());
            }
        }
        ensure!(
            valid_url(&repo.pr),
            "unexpected PR URL; reobserve before retry"
        );
        // Existing or reconciled PRs may predate dependency linking. Preserve
        // their current authored body and make a failed link update retryable.
        if !dependencies.is_empty() {
            let original = self.git_host.execute(
                &path,
                &["pr", "view", &repo.pr, "--json", "body", "--jq", ".body"],
            )?;
            let next = links(&original, id, dependencies)?;
            if next != original {
                let body = body_file(&next)?;
                self.git_host.execute(
                    &path,
                    &[
                        "pr",
                        "edit",
                        &repo.pr,
                        "--body-file",
                        body.path().to_str().context("temporary path")?,
                    ],
                )?;
            }
        }
        Ok(())
    }
}
fn valid_url(url: &str) -> bool {
    url.starts_with("https://") && !url.contains('\n')
}
