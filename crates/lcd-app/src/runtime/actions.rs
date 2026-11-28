use super::*;
impl Runtime {
    pub fn action(&self, action: &str, mut progress: impl FnMut(String)) -> Result<()> {
        if action == "doctor" || action == "probe" {
            return self.probe(action == "doctor", progress);
        }
        self.check_paths()?;
        let steps = plan(&self.profile, &self.variant)?;
        // Preflight the entire operation before making changes.
        if action == "pull" || action == "test" {
            for step in &steps {
                let repo = &self.profile.repos[&step.repo];
                ensure!(
                    if action == "pull" {
                        repo.pull.is_some()
                    } else {
                        repo.test.is_some()
                    },
                    "{}: no {action} command defined; add repos.{}.{action}",
                    step.repo,
                    step.repo
                );
            }
        }
        // One mutating operation per environment; checks may run beside services.
        let _lock = if action == "pull" || action == "test" {
            if action == "test"
                && steps
                    .iter()
                    .all(|s| self.profile.repos[&s.repo].test_safe_while_running)
            {
                Some(self.safe_test_leases()?)
            } else {
                Some(self.leases(false)?)
            }
        } else {
            None
        };
        if lcd_engine::cancellation::owned()
            && let Some(leases) = &_lock
        {
            leases.protect_children()?;
        }
        let mut failed = false;
        for step in steps {
            let repo = &self.profile.repos[&step.repo];
            let commands: Vec<&Command> = match action {
                "doctor" => repo.prerequisites.iter().collect(),
                "probe" => repo.probe.iter().collect(),
                "pull" => repo.pull.iter().collect(),
                "test" => repo.test.iter().collect(),
                _ => bail!("unknown action {action}"),
            };
            for command in commands {
                progress(format!("{}: {action} …", step.repo));
                let output = run(command, &self.root.join(&repo.path)).with_context(|| {
                    format!(
                        "{}: {action} failed; fix the command or prerequisite and retry",
                        step.repo
                    )
                });
                let output = match output {
                    Ok(output) => {
                        self.record(&step.repo, &format!("{action} completed"))?;
                        output
                    }
                    Err(error) => {
                        if error.is::<OwnershipLost>() {
                            return Err(error);
                        }
                        self.record(&step.repo, &format!("{action} failed"))?;
                        progress(format!("{error:#}"));
                        failed = true;
                        continue;
                    }
                };
                if !output.trim().is_empty() {
                    progress(output);
                }
            }
            progress(format!("{}: {action} complete", step.repo));
        }
        ensure!(
            !failed,
            "{action} failed for one or more repositories; successful per-repo outcomes retained; correct the failed commands before retry"
        );
        Ok(())
    }
}
