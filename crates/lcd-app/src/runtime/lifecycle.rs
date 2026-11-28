use super::*;
impl Runtime {
    pub(super) fn work(
        &self,
        cancelled: &AtomicBool,
        phase: &Mutex<String>,
        capture_error: &Arc<Mutex<Option<String>>>,
    ) -> Result<()> {
        self.check_paths()?;
        let steps = plan(&self.profile, &self.variant)?;
        for step in &steps {
            self.set_repo_state(&step.repo, RepoState::Desired, 0);
        }
        let mut running = Running::default();
        let result = (|| -> Result<()> {
            let mut changes = watch::Changes::new(self.scan()?);
            let clock = Instant::now();
            let mut failed = std::collections::BTreeSet::new();
            let mut before_scan_error = None;
            let mut prerequisite_repos: std::collections::BTreeSet<_> =
                steps.iter().map(|s| s.repo.clone()).collect();
            for step in &steps {
                prerequisite_repos.extend(
                    self.profile.repos[&step.repo].variants[&step.variant]
                        .requires_build
                        .keys()
                        .cloned(),
                );
            }
            for name in &prerequisite_repos {
                let step = Step {
                    repo: name.clone(),
                    variant: String::new(),
                };
                for command in &self.profile.repos[&step.repo].prerequisites {
                    *phase.lock().unwrap() = format!("{}: prerequisites", step.repo);
                    self.set_repo_state(&step.repo, RepoState::Prerequisites, 0);
                    let result = observations::execute_cancel(
                        command,
                        &self.root.join(&self.profile.repos[&step.repo].path),
                        cancelled,
                    );
                    ensure!(
                        result.outcome != observations::Outcome::OwnershipUnknown,
                        OwnershipLost::error(result.diagnostic.clone())
                    );
                    self.save_probe(
                        &step.repo,
                        observations::Kind::Prerequisite,
                        observations::Execution {
                            outcome: result.outcome,
                            diagnostic: result.diagnostic.clone(),
                        },
                    )?;
                    ensure!(
                        result.outcome == observations::Outcome::Success,
                        "{}: prerequisite failed: {}",
                        step.repo,
                        result.diagnostic
                    );
                }
            }
            self.start(&steps, &mut running, cancelled, capture_error, phase)?;
            let mut last_watch = Instant::now();
            while !cancelled.load(Ordering::Relaxed) {
                for (name, child) in &mut running.children {
                    if let Some(status) = exited(child).context(OwnershipLost)? {
                        self.record(
                            name,
                            "unknown: foreground service exited; inspect escaped descendants",
                        )?;
                        return Err(OwnershipLost::error(format!(
                            "{name} exited unexpectedly ({status}); inspect descendants before recovery"
                        )));
                    }
                }
                if last_watch.elapsed() >= watch::INTERVAL {
                    let next = match self.scan() {
                        Ok(next) => {
                            if let Some(previous) = before_scan_error.take() {
                                *phase.lock().unwrap() = previous;
                            }
                            next
                        }
                        Err(error) => {
                            if before_scan_error.is_none() {
                                before_scan_error = Some(phase.lock().unwrap().clone());
                            }
                            *phase.lock().unwrap() = format!("degraded: {error:#}");
                            last_watch = Instant::now();
                            thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                    };
                    let changed = changes.observe(next, clock.elapsed());
                    if !changed.is_empty() {
                        let mut affected =
                            lcd_plan::affected(&self.profile, &self.variant, &changed)?;
                        // A later edit retries any failed closure too, so dependencies cannot
                        // be launched while a prerequisite remains stopped.
                        let mut names = changed;
                        names.extend(failed.iter().cloned());
                        if !failed.is_empty() {
                            affected = lcd_plan::affected(&self.profile, &self.variant, &names)?;
                        }
                        let generation = lcd_store::Generation {
                            id: self.generation(),
                            environment: self.key.clone(),
                            profile: self.profile_path.to_string_lossy().into(),
                            root: self.root.to_string_lossy().into(),
                            variant: self.variant.clone(),
                            configuration: format!("fingerprint:{}", self.generation()),
                        };
                        let id = Store::open(&self.home.join("data/db.sqlite"))?
                            .begin(&generation, "reload")?;
                        self.active_operation.store(id, Ordering::Relaxed);
                        *phase.lock().unwrap() = "stopping for reload".into();
                        let names: std::collections::BTreeSet<_> =
                            affected.iter().map(|s| s.repo.clone()).collect();
                        for name in &names {
                            self.set_repo_state(name, RepoState::Stopping, 0);
                        }
                        running.stop_selected(&names)?;
                        match self.start(&affected, &mut running, cancelled, capture_error, phase) {
                            Ok(()) => {
                                failed.clear();
                            }
                            Err(error) => {
                                if error.is::<OwnershipLost>() {
                                    return Err(error);
                                }
                                running.stop_selected(&names)?;
                                Store::open(&self.home.join("data/db.sqlite"))?.finish(
                                    &self.key,
                                    id,
                                    lcd_store::Outcome::Failed,
                                )?;
                                self.record("*", &format!("reload failed: {error:#}"))?;
                                for name in &names {
                                    self.set_repo_state(name, RepoState::Degraded, 0);
                                }
                                *phase.lock().unwrap() = format!(
                                    "degraded: reload failed for {names:?}: {error:#}; fix inputs and edit a watched file to retry, or lcd down"
                                );
                                failed = names;
                            }
                        }
                        // Restore global dependency order for eventual reverse-order shutdown.
                        running
                            .children
                            .sort_by_key(|(name, _)| steps.iter().position(|s| &s.repo == name));
                    }
                    last_watch = Instant::now();
                }
                thread::sleep(Duration::from_millis(20));
            }
            *phase.lock().unwrap() = "stopping".into();
            Ok(())
        })();
        for (name, _) in &running.children {
            self.set_repo_state(name, RepoState::Stopping, 0);
        }
        running.stop()?;
        result
    }
    fn start(
        &self,
        steps: &[Step],
        running: &mut Running,
        cancelled: &AtomicBool,
        capture_error: &Arc<Mutex<Option<String>>>,
        phase: &Mutex<String>,
    ) -> Result<()> {
        self.check_paths()?;
        let mut artifacts = std::collections::BTreeSet::new();
        for step in steps {
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            for (provider, artifact) in &variant.requires_build {
                if !artifacts.insert(provider.clone()) {
                    continue;
                }
                let provider_repo = &self.profile.repos[provider];
                for (index, command) in provider_repo.artifacts[artifact].iter().enumerate() {
                    *phase.lock().unwrap() =
                        format!("{provider}:{artifact}: building artifact for {}", step.repo);
                    self.set_repo_state(provider, RepoState::Building, index + 1);
                    let result = observations::execute_cancel(
                        command,
                        &self.root.join(&provider_repo.path),
                        cancelled,
                    );
                    ensure!(
                        result.outcome != observations::Outcome::OwnershipUnknown,
                        OwnershipLost::error(result.diagnostic.clone())
                    );
                    self.save_probe(
                        provider,
                        observations::Kind::Build,
                        observations::Execution {
                            outcome: result.outcome,
                            diagnostic: result.diagnostic.clone(),
                        },
                    )?;
                    ensure!(
                        result.outcome == observations::Outcome::Success,
                        "{provider}:{artifact}: artifact build {} failed for {}: {}; fix inputs and retry",
                        index + 1,
                        step.repo,
                        result.diagnostic
                    );
                }
                self.set_repo_state(
                    provider,
                    RepoState::Built,
                    provider_repo.artifacts[artifact].len(),
                );
            }
            let cwd = self.root.join(&repo.path);
            let log = Arc::new(Mutex::new(logs::Writer::with_limits(
                &self.repo_log(&step.repo),
                self.profile.logs.segment_bytes,
                self.profile.logs.files,
            )?));
            for (index, build) in variant.build.iter().enumerate() {
                ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
                *phase.lock().unwrap() = format!("{}: building", step.repo);
                self.set_repo_state(&step.repo, RepoState::Building, index + 1);
                self.record(&step.repo, "building")?;
                log.lock()
                    .unwrap()
                    .append(format!("[lcd] build step {}\n", index + 1).as_bytes())?;
                let build_result = observations::execute_cancel(build, &cwd, cancelled);
                ensure!(
                    build_result.outcome != observations::Outcome::OwnershipUnknown,
                    OwnershipLost::error(build_result.diagnostic.clone())
                );
                self.save_probe(
                    &step.repo,
                    observations::Kind::Build,
                    observations::Execution {
                        outcome: build_result.outcome,
                        diagnostic: format!(
                            "build step {}: {}",
                            index + 1,
                            build_result.diagnostic
                        ),
                    },
                )?;
                match if build_result.outcome == observations::Outcome::Success {
                    Ok(build_result.diagnostic)
                } else {
                    Err(anyhow::anyhow!(
                        "build {:?}: {}",
                        build_result.outcome,
                        build_result.diagnostic
                    ))
                } {
                    Ok(output) => log.lock().unwrap().append(output.as_bytes())?,
                    Err(error) => {
                        log.lock()
                            .unwrap()
                            .append(format!("[lcd] build failed: {error:#}\n").as_bytes())?;
                        self.record(&step.repo, "build_failed")?;
                        return Err(error).with_context(|| format!("{}:{}: build step {} failed; fix the build and retry lcd up (see lcd logs {})", step.repo, step.variant, index + 1, step.repo));
                    }
                }
            }
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            *phase.lock().unwrap() = format!("{}: starting", step.repo);
            self.set_repo_state(&step.repo, RepoState::Starting, 0);
            let mut process = process(&variant.command, &cwd);
            process.stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = process.spawn().with_context(|| {
                format!(
                    "{}: cannot launch configured service; check executable",
                    step.repo
                )
            })?;
            running.captures.push((
                step.repo.clone(),
                logs::capture(
                    child.stdout.take().unwrap(),
                    log.clone(),
                    capture_error.clone(),
                ),
            ));
            running.captures.push((
                step.repo.clone(),
                logs::capture(child.stderr.take().unwrap(), log, capture_error.clone()),
            ));
            running.children.push((step.repo.clone(), child));
            self.journal_child(&step.repo, running.children.last().unwrap().1.id(), &cwd)?;
            if let Some(check) = &variant.ready {
                self.set_repo_state(&step.repo, RepoState::Readiness, 0);
                // A readiness probe is bounded; nonzero exit means startup failed.
                let deadline = Instant::now() + Duration::from_secs(check.timeout_secs);
                loop {
                    ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
                    let mut attempt = check.clone();
                    attempt.timeout_secs = deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs()
                        .max(1);
                    let observation = self.save_probe(
                        &step.repo,
                        observations::Kind::Readiness,
                        observations::interpret(
                            observations::execute_cancel(&attempt, &cwd, cancelled),
                            variant.ready_format == lcd_profile::ProbeFormat::Structured,
                        ),
                    )?;
                    ensure!(
                        observation.outcome != observations::Outcome::OwnershipUnknown,
                        OwnershipLost::error(observation.diagnostic.clone())
                    );
                    if observation.outcome == observations::Outcome::Success {
                        break;
                    }
                    ensure!(
                        Instant::now() < deadline,
                        "{}: readiness {:?}: {}; retry lcd probe",
                        step.repo,
                        observation.outcome,
                        observation.diagnostic
                    );
                    thread::sleep(Duration::from_millis(100));
                    for (name, child) in &mut running.children {
                        ensure!(
                            exited(child).context(OwnershipLost)?.is_none(),
                            OwnershipLost::error(format!(
                                "{name} exited before readiness; inspect lcd logs"
                            ))
                        );
                    }
                }
            } else {
                self.save_probe(
                    &step.repo,
                    observations::Kind::Readiness,
                    observations::Execution {
                        outcome: observations::Outcome::Unknown,
                        diagnostic: "no readiness criterion configured".into(),
                    },
                )?;
            }
            for (name, child) in &mut running.children {
                ensure!(
                    exited(child).context(OwnershipLost)?.is_none(),
                    OwnershipLost::error(format!("{name} exited during startup; inspect lcd logs"))
                );
            }
            self.record(&step.repo, "running")?;
            self.set_repo_state(&step.repo, RepoState::Running, 0);
        }
        let id = self.active_operation.load(Ordering::Relaxed);
        if id > 0 {
            Store::open(&self.home.join("data/db.sqlite"))?.finish(
                &self.key,
                id,
                lcd_store::Outcome::Completed,
            )?;
        }
        *phase.lock().unwrap() = "ready".into();
        Ok(())
    }
}
