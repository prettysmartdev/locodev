//! Binary protocol wiring; policy remains in lcd-app, process mechanics in lcd-engine.
use anyhow::Result;
use lcd_app::{EnvironmentContext, ProcessAdapter, System};
pub struct Processes;
impl ProcessAdapter for Processes {
    fn launch_git(
        &self,
        context: &EnvironmentContext,
        group: &str,
        phase: &str,
        revision: i64,
    ) -> Result<Box<dyn lcd_app::GitWorkerHandle>> {
        let e = context.engine();
        let args = vec![
            "--home".into(),
            e.home.as_os_str().to_owned(),
            "--profile".into(),
            context.generation().profile.clone().into(),
            "--variant".into(),
            e.variant.clone().into(),
            "--snapshot-root".into(),
            e.root.as_os_str().to_owned(),
            "git-worker".into(),
            group.into(),
            phase.into(),
            revision.to_string().into(),
        ];
        Ok(Box::new(GitWorker(lcd_engine::detached::spawn(
            &std::env::current_exe()?,
            &args,
            context.source().as_bytes(),
            &e.home.join("data/git-worker.log"),
        )?)))
    }

    fn launch(&self, context: &EnvironmentContext) -> Result<()> {
        System.launch(context)
    }
    fn launch_operation(&self, context: &EnvironmentContext, operation: Option<i64>) -> Result<()> {
        System.launch_operation(context, operation)
    }
}
struct GitWorker(lcd_engine::detached::DetachedChild);
impl lcd_app::GitWorkerHandle for GitWorker {
    fn exited(&mut self) -> Result<Option<String>> {
        self.0.exited()
    }
}
