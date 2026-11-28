use super::*;

impl Application {
    pub(super) fn submit_pr(&self, id: &str, repo: &mut Repo, dependencies: &str) -> Result<()> {
        let path = self.git_path(&repo.repo)?;
        let marker = format!("<!-- locodev-submission:{id}/{} -->", repo.repo);
        if repo.pr.is_empty() {
            let candidates =
                self.git_host
                    .find_prs(&path, &repo.origin, &repo.branch, &repo.base)?;
            let owned: Vec<_> = candidates
                .iter()
                .filter(|p| p.body.contains(&marker) && p.head_ref_oid == repo.commit)
                .collect();
            ensure!(
                owned.len() <= 1,
                "multiple PRs belong to this submission; reconcile manually"
            );
            let urls: Vec<_> = if owned.is_empty() {
                candidates
                    .iter()
                    .filter(|p| p.state == lcd_engine::gh::PullRequestState::Open)
                    .collect()
            } else {
                owned
            };
            ensure!(
                urls.len() <= 1,
                "multiple PRs match this head/base; reconcile manually"
            );
            if let Some(pr) = urls.first() {
                ensure!(
                    pr.head_ref_oid == repo.commit,
                    "existing PR head differs from reviewed commit; reconcile manually"
                );
                let url = &pr.url;
                ensure!(valid_url(url), "unexpected PR URL; reobserve before retry");
                repo.pr = url.clone();
            } else {
                // The dependency PR URL is present at creation, without requiring
                // a later sibling-links operation to make the relationship visible.
                let authored = if dependencies.is_empty() {
                    repo.body.clone()
                } else {
                    links(&repo.body, id, dependencies)?
                };
                let authored = format!("{authored}\n\n{marker}");
                let url = self.git_host.create_pr(
                    &path,
                    lcd_engine::gh::PullRequestDraft {
                        origin: &repo.origin,
                        head: &repo.branch,
                        base: &repo.base,
                        title: &repo.title,
                        body: &authored,
                        draft: true,
                    },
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
            let original = self.git_host.read_body(&path, &repo.pr)?;
            let next = links(&original, id, dependencies)?;
            if next != original {
                self.git_host.update_body(&path, &repo.pr, &next)?;
            }
        }
        Ok(())
    }
}
fn valid_url(url: &str) -> bool {
    url.starts_with("https://") && !url.contains('\n')
}
