use crate::{BrowserAdapter, EnvironmentContext, GitWorkerHandle};
use anyhow::{Result, bail};
use std::{
    thread,
    time::{Duration, Instant},
};
pub struct System;
impl BrowserAdapter for System {
    fn open(&self, url: &str) -> Result<()> {
        lcd_engine::browser::open(url)
    }
}
pub fn await_start(context: &EnvironmentContext, child: &mut dyn GitWorkerHandle) -> Result<()> {
    let engine = context.engine();
    let mut budget: u64 = lcd_plan::plan(&engine.profile, &engine.variant)?
        .iter()
        .map(|step| {
            let repo = &engine.profile.repos[&step.repo];
            repo.prerequisites
                .iter()
                .map(|c| c.timeout_secs + 1)
                .sum::<u64>()
                + repo.variants[&step.variant]
                    .build
                    .iter()
                    .map(|c| c.timeout_secs + 1)
                    .sum::<u64>()
                + repo.variants[&step.variant]
                    .ready
                    .as_ref()
                    .map_or(0, |c| c.timeout_secs + 2)
        })
        .sum();
    let mut providers = std::collections::BTreeSet::new();
    for step in lcd_plan::plan(&engine.profile, &engine.variant)? {
        for (provider, artifact) in
            &engine.profile.repos[&step.repo].variants[&step.variant].requires_build
        {
            if providers.insert(provider.clone()) {
                budget = budget.saturating_add(
                    engine.profile.repos[provider]
                        .prerequisites
                        .iter()
                        .chain(&engine.profile.repos[provider].artifacts[artifact])
                        .map(|c| c.timeout_secs + 1)
                        .sum::<u64>(),
                );
            }
        }
    }
    let deadline = Instant::now() + Duration::from_secs(budget + 15);
    loop {
        if let Some(status) = child.exited()? {
            let diagnostic = lcd_engine::logs::read(&engine.log(), None)
                .map(|p| p.text)
                .unwrap_or_default();
            bail!(
                "startup failed ({status}); inspect {} or lcd logs: {diagnostic}",
                engine.log().display()
            );
        }
        if engine.request("ready").is_ok_and(|s| s == "ready") {
            break;
        }
        if Instant::now() >= deadline {
            let _ = engine.down();
            bail!("startup deadline exceeded; stopping supervisor; inspect lcd logs");
        }
        thread::sleep(Duration::from_millis(100));
    }

    Ok(())
}
