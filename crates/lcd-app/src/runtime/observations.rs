use anyhow::{Result, ensure};
trait DisplayEvidence {
    fn display(&self, now: u64) -> String;
}
impl DisplayEvidence for lcd_store::evidence::Observation {
    fn display(&self, now: u64) -> String {
        crate::evidence::display(self, now)
    }
}
use lcd_plan::{plan, presence_requirements};
use lcd_store::Store;
impl super::Runtime {
    pub fn evidence(&self) -> Result<Vec<lcd_engine::observations::Observation>> {
        let mut evidence = Store::open(&self.home.join("data/db.sqlite"))?.evidence(&self.key)?;
        let live = self.view().ok();
        for step in plan(&self.profile, &self.variant)? {
            let live = live
                .as_ref()
                .and_then(|v| v.repos.get(&step.repo))
                .is_some_and(|r| r.state == lcd_engine::view::RepoState::Running);
            evidence.push(lcd_engine::observations::Observation {
                kind: lcd_engine::observations::Kind::Liveness,
                subject: step.repo,
                generation: self.generation(),
                timestamp: lcd_engine::observations::now(),
                outcome: if live {
                    lcd_engine::observations::Outcome::Success
                } else {
                    lcd_engine::observations::Outcome::Unknown
                },
                diagnostic: if live {
                    "live supervisor reports running"
                } else {
                    "supervisor unavailable; history does not establish liveness"
                }
                .into(),
            });
        }
        Ok(evidence)
    }
    pub fn save_probe(
        &self,
        subject: &str,
        kind: lcd_engine::observations::Kind,
        result: lcd_engine::observations::Execution,
    ) -> Result<lcd_engine::observations::Observation> {
        let observation = lcd_engine::observations::Observation {
            kind,
            subject: subject.into(),
            generation: self.generation(),
            timestamp: lcd_engine::observations::now(),
            outcome: result.outcome,
            diagnostic: result.diagnostic,
        };
        Store::open(&self.home.join("data/db.sqlite"))?.save_evidence(&self.key, &observation)?;
        Ok(observation)
    }
    pub fn probe(&self, doctor: bool, mut progress: impl FnMut(String)) -> Result<()> {
        use lcd_engine::observations::{Execution, Kind, Outcome};
        let mut failed = false;
        let mut failures = Vec::new();
        for (name, _) in presence_requirements(&self.profile, &self.variant)? {
            let present = self.root.join(&self.profile.repos[&name].path).is_dir();
            let o = self.save_probe(
                &name,
                Kind::Presence,
                Execution {
                    outcome: if present {
                        Outcome::Success
                    } else {
                        Outcome::Failure
                    },
                    diagnostic: if present {
                        "present"
                    } else {
                        "missing; clone repository at configured path"
                    }
                    .into(),
                },
            )?;
            failed |= !present;
            progress(crate::evidence::display(
                &o,
                lcd_engine::observations::now(),
            ));
        }
        let steps = if doctor {
            lcd_plan::prerequisite_repositories(&self.profile, &self.variant)?
                .into_iter()
                .map(|repo| lcd_plan::Step {
                    repo,
                    variant: String::new(),
                })
                .collect()
        } else {
            plan(&self.profile, &self.variant)?
        };
        for step in steps {
            let repo = &self.profile.repos[&step.repo];
            let variant = repo.variants.get(&step.variant);
            let cwd = self.root.join(&repo.path);
            let checks = if doctor {
                repo.prerequisites
                    .iter()
                    .map(|c| (Kind::Prerequisite, c, false))
                    .collect::<Vec<_>>()
            } else {
                repo.probe
                    .iter()
                    .map(|c| {
                        (
                            Kind::State,
                            c,
                            repo.probe_format == lcd_profile::ProbeFormat::Structured,
                        )
                    })
                    .chain(variant.into_iter().flat_map(|v| {
                        v.ready.iter().map(move |c| {
                            (
                                Kind::Readiness,
                                c,
                                v.ready_format == lcd_profile::ProbeFormat::Structured,
                            )
                        })
                    }))
                    .collect()
            };
            if !doctor && variant.is_none_or(|v| v.ready.is_none()) {
                progress(
                    self.save_probe(
                        &step.repo,
                        Kind::Readiness,
                        Execution {
                            outcome: Outcome::Unknown,
                            diagnostic: "no readiness criterion configured".into(),
                        },
                    )?
                    .display(lcd_engine::observations::now()),
                );
            }
            for (index, (kind, command, structured)) in checks.into_iter().enumerate() {
                let subject = if doctor {
                    format!("{} prerequisite {}", step.repo, index + 1)
                } else {
                    step.repo.clone()
                };
                let o = self.save_probe(
                    &subject,
                    kind,
                    lcd_engine::observations::interpret(
                        lcd_engine::observations::execute(command, &cwd),
                        structured,
                    ),
                )?;
                ensure!(
                    o.outcome != Outcome::OwnershipUnknown,
                    lcd_engine::ownership::OwnershipLost::error(o.diagnostic.clone())
                );
                failed |= o.outcome != Outcome::Success;
                if o.outcome != Outcome::Success {
                    failures.push(crate::evidence::display(
                        &o,
                        lcd_engine::observations::now(),
                    ));
                }
                progress(crate::evidence::display(
                    &o,
                    lcd_engine::observations::now(),
                ));
            }
            if !doctor {
                progress(
                    self.save_probe(
                        &step.repo,
                        Kind::Repository,
                        lcd_engine::observations::git(&cwd),
                    )?
                    .display(lcd_engine::observations::now()),
                );
            }
        }
        ensure!(
            !failed,
            "one or more checks failed: {}; inspect typed evidence and retry lcd probe or lcd doctor",
            failures.join("; ")
        );
        Ok(())
    }
}
